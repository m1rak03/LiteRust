//! Persist only browsing metadata here. Never save passwords or cookies in JSON.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use url::Url;

pub const OFFICE: &str = "literust://office";
pub const SETTINGS: &str = "literust://settings";
pub const APPEARANCE: &str = "literust://appearance";
pub const PASSWORDS: &str = "literust://passwords";
pub const ABOUT: &str = "literust://about";
pub const ACCOUNTS: &str = "literust://accounts";
pub fn service_panel(url: &str) -> Option<&'static str> {
    match url {
        OFFICE => Some("office"),
        SETTINGS => Some("settings"),
        BOOKMARKS => Some("bookmarks-manager"),
        DOWNLOADS => Some("downloads-manager"),
        APPEARANCE => Some("appearance"),
        PASSWORDS => Some("passwords"),
        ABOUT => Some("about-page"),
        ACCOUNTS => Some("accounts"),
        _ => None,
    }
}
pub const NEW_TAB: &str = "literust://newtab";
pub const BOOKMARKS: &str = "literust://bookmarks";
pub const HISTORY: &str = "literust://history";
pub const DOWNLOADS: &str = "literust://downloads";
pub const MAX_TABS: usize = 24;
pub const MAX_BOOKMARKS: usize = 1000;
const MAX_HISTORY: usize = 1500;
pub const MAX_DOWNLOADS: usize = 300;
const MAX_BOOKMARK_FOLDERS: usize = 64;
pub(crate) const MAX_BROWSER_DATA_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const MAX_URL_LEN: usize = 8192;
const MAX_ADBLOCK_EXCEPTIONS: usize = 256;
const DEFAULT_LIVE_TAB_BUDGET: u8 = 3;

fn default_live_tab_budget() -> u8 {
    DEFAULT_LIVE_TAB_BUDGET
}

pub fn valid_web_url(input: &str) -> bool {
    input.len() <= MAX_URL_LEN
        && !input.chars().any(char::is_control)
        && Url::parse(input).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        })
}

pub fn valid_tab_url(input: &str) -> bool {
    matches!(
        input,
        NEW_TAB
            | BOOKMARKS
            | HISTORY
            | DOWNLOADS
            | SETTINGS
            | APPEARANCE
            | PASSWORDS
            | ABOUT
            | ACCOUNTS
            | OFFICE
    ) || valid_web_url(input)
}

/// Host only, never URL userinfo/path. Explicitly no parent-domain inheritance:
/// allowing ads on example.org does NOT whitelist sub.example.org.
pub fn site_host(input: &str) -> Option<String> {
    if !valid_web_url(input) {
        return None;
    }
    Url::parse(input)
        .ok()?
        .host_str()
        .map(str::to_ascii_lowercase)
}

fn normalise_host(input: &str) -> Option<String> {
    // Only hostnames are persisted, not arbitrary URLs (so no path, credentials
    // or wildcard could sneak into the exception list from an edited JSON).
    if input.len() > 253
        || input.is_empty()
        || input
            .chars()
            .any(|c| matches!(c, '/' | '@' | '*' | '?' | '#' | '\\'))
    {
        return None;
    }
    let candidate = format!("https://{input}/");
    let host = site_host(&candidate)?;
    // Colons inside an IPv6 host are part of the address. A port is not
    // part of host_str(), so a stored host:port still cannot match here.
    if host != input.to_ascii_lowercase() {
        return None;
    }
    Some(host)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tab {
    #[serde(
        default,
        deserialize_with = "crate::goal_session::read_mark",
        skip_serializing_if = "Option::is_none"
    )]
    pub goal_mark: Option<crate::goal_session::Mark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    #[serde(default)]
    pub id: u64,
    pub url: String,
    pub title: String,
    // History is tab-local. WebView2 native history cannot be shared safely across
    // "sleeping" URL-only tabs that all reuse one live WebView.
    #[serde(default)]
    pub back: Vec<String>,
    #[serde(default)]
    pub forward: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll_position: Option<[i32; 2]>,
}

impl Default for Tab {
    fn default() -> Self {
        Self::new()
    }
}

impl Tab {
    pub fn new() -> Self {
        Self {
            id: 0,
            goal_mark: None,
            group: None,
            url: NEW_TAB.to_owned(),
            title: "Новая вкладка".into(),
            back: Vec::new(),
            forward: Vec::new(),
            scroll_position: None,
        }
    }
    pub fn web(url: &str) -> Self {
        Self {
            id: 0,
            goal_mark: None,
            group: None,
            url: url.into(),
            title: Self::title_for(url),
            back: Vec::new(),
            forward: Vec::new(),
            scroll_position: None,
        }
    }
    pub fn navigate(&mut self, next: &str) {
        if !valid_tab_url(next) || self.url == next {
            return;
        }
        if valid_tab_url(&self.url) {
            // A WebView callback can serialize the requested URL differently (e.g. a
            // default port). This isn't navigation: keep history, title and pending scroll.
            if matches!((Url::parse(&self.url), Url::parse(next)), (Ok(old), Ok(new)) if old == new)
            {
                self.url = next.to_owned();
                return;
            }
            self.back.push(self.url.clone());
        }
        if self.back.len() > 40 {
            self.back.remove(0);
        }
        self.forward.clear();
        self.url = next.into();
        self.scroll_position = None;
        self.title = match next {
            NEW_TAB | BOOKMARKS | HISTORY | DOWNLOADS | SETTINGS | APPEARANCE | PASSWORDS
            | ABOUT | ACCOUNTS | OFFICE => Self::internal(next).title,
            _ => Self::title_for(next),
        };
    }
    pub fn can_go_back(&self) -> bool {
        self.back.iter().any(|url| Self::can_revisit(url))
    }
    pub fn can_go_forward(&self) -> bool {
        self.forward.iter().any(|url| Self::can_revisit(url))
    }
    fn can_revisit(url: &str) -> bool {
        valid_tab_url(url)
            && (!valid_web_url(url) || crate::security::safe_top_level_navigation(url))
    }
    fn history_target(
        source: &mut Vec<String>,
        opposite: &mut Vec<String>,
        current: &str,
    ) -> Option<String> {
        let index = source.iter().rposition(|url| Self::can_revisit(url))?;
        // Cross (but retain) unusable legacy entries in their original
        // chronological order. They are never offered to the native view.
        opposite.push(current.to_owned());
        opposite.extend(source.drain(index + 1..).rev());
        source.pop()
    }
    pub fn go_back(&mut self) -> bool {
        if let Some(previous) = Self::history_target(&mut self.back, &mut self.forward, &self.url) {
            self.url = previous;
            self.scroll_position = None;
            self.title = Self::title_for(&self.url);
            true
        } else {
            false
        }
    }
    pub fn go_forward(&mut self) -> bool {
        if let Some(next) = Self::history_target(&mut self.forward, &mut self.back, &self.url) {
            self.url = next;
            self.scroll_position = None;
            self.title = Self::title_for(&self.url);
            true
        } else {
            false
        }
    }
    fn title_for(url: &str) -> String {
        match url {
            NEW_TAB | BOOKMARKS | HISTORY | DOWNLOADS | SETTINGS | APPEARANCE | PASSWORDS
            | ABOUT | ACCOUNTS | OFFICE => Self::internal(url).title,
            _ => Url::parse(url)
                .ok()
                .and_then(|value| value.host_str().map(str::to_owned))
                .unwrap_or_else(|| "Сайт".to_owned()),
        }
    }
    pub fn internal(url: &str) -> Self {
        let title = match url {
            OFFICE => "Офисный центр",
            SETTINGS => "Настройки",
            APPEARANCE => "Оформление",
            PASSWORDS => "Пароли",
            ABOUT => "О браузере",
            ACCOUNTS => "Аккаунты",
            BOOKMARKS => "Закладки",
            HISTORY => "История",
            DOWNLOADS => "Загрузки",
            _ => "Новая вкладка",
        };
        Self {
            id: 0,
            goal_mark: None,
            group: None,
            url: url.into(),
            title: title.into(),
            back: Vec::new(),
            forward: Vec::new(),
            scroll_position: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub added_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// Old clients replace both fields. Current editors name only the fields
/// changed against their last received snapshot, possibly none.
#[derive(Deserialize)]
pub struct BookmarkEdit {
    url: String,
    title: String,
    folder: Option<String>,
    fields: Option<Vec<BookmarkField>>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum BookmarkField {
    Title,
    Folder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visited_at: u64,
}

/// Only this UI preference is stored. A missing, unfamiliar or malformed
/// optional value must not invalidate an otherwise usable profile.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", from = "serde_json::Value")]
pub enum HistoryViewMode {
    #[default]
    List,
    Tree,
}

impl HistoryViewMode {
    fn is_list(&self) -> bool {
        *self == Self::List
    }
}

impl From<serde_json::Value> for HistoryViewMode {
    fn from(raw: serde_json::Value) -> Self {
        if raw.as_str() == Some("tree") {
            Self::Tree
        } else {
            Self::List
        }
    }
}

pub enum HistoryViewStore<'a> {
    PrivateSession,
    Profile {
        clear: &'a PendingHistoryClear,
        path: &'a Path,
    },
}

impl BrowserData {
    /// Called on the assembled window snapshot. Never fit/trim the graph to
    /// make room for a cosmetic preference, or publish on a failed write.
    pub fn commit_history_view(
        &mut self,
        mode: HistoryViewMode,
        store: HistoryViewStore<'_>,
    ) -> io::Result<()> {
        if self.history_view_mode == mode {
            return Ok(());
        }
        let previous = self.profile.clone();
        self.history_view_mode = mode;
        if let HistoryViewStore::Profile { clear, path } = store {
            if let Err(error) = clear.save_explicit(self, path) {
                self.profile = previous;
                return Err(error);
            }
        }
        Ok(())
    }
}

/// Process-local writeback state. A failure stays dirty without scheduling a
/// tight retry loop. A fresh edit, scheduled save, close or restart retries the
/// full assembled session; private windows never request a write.
#[derive(Default)]
pub struct ProfileWriteback {
    pending: bool,
}

impl ProfileWriteback {
    pub fn request(&mut self, private: bool, changed_or_due: bool, ending: bool) -> bool {
        let attempt = !private && (changed_or_due || ending);
        self.pending |= attempt;
        attempt
    }

    pub fn committed(&mut self) {
        self.pending = false;
    }

    pub fn permits_exit(&self, private: bool, clear: &PendingHistoryClear) -> bool {
        private || (!self.pending && !clear.visits && !clear.downloads)
    }
}

/// Clears are acknowledged only after the requested snapshot has been committed.
#[derive(Default)]
pub struct PendingHistoryClear {
    pub visits: bool,
    pub downloads: bool,
}

impl PendingHistoryClear {
    pub fn save(&mut self, data: &BrowserData, path: &Path) -> io::Result<Self> {
        data.commit_snapshot(path, self.visits || self.downloads)?;
        Ok(std::mem::take(self))
    }

    /// Install exactly the committed profile into the caller's assembled
    /// multi-window snapshot. Share this Rc with live windows only on success.
    pub fn save_fitted(&mut self, data: &mut BrowserData, path: &Path) -> io::Result<Self> {
        data.profile = data.commit_snapshot(path, self.visits || self.downloads)?;
        Ok(std::mem::take(self))
    }

    /// Explicit work edits must not evict browsing history just to fit a new
    /// task. Pending deletion needs its own successful backup-first commit
    /// before this independent transaction may write either profile file.
    pub fn save_explicit(&self, data: &BrowserData, path: &Path) -> io::Result<()> {
        if self.visits || self.downloads {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "history deletion pending",
            ));
        }
        let encoded = serde_json::to_vec(data).map_err(io::Error::other)?;
        if encoded.len() as u64 > MAX_BROWSER_DATA_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "browser state is too large",
            ));
        }
        let sealed = crate::protected_data::seal(&encoded)?;
        BrowserData::commit_encoded(path, false, &sealed)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadEntry {
    #[serde(default)]
    pub id: u64,
    pub url: String,
    pub file: String,
    pub status: String,
    pub started_at: u64,
    #[serde(default)]
    pub received: u64,
    #[serde(default)]
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    Running,
    Paused,
    Completed,
    Cancelled,
    #[default]
    Interrupted,
}

impl DownloadStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Загрузка",
            Self::Paused => "Приостановлено",
            Self::Completed => "Готово",
            Self::Cancelled => "Отменено",
            Self::Interrupted => "Прервано",
        }
    }
}

impl DownloadEntry {
    pub fn state(&self) -> DownloadStatus {
        match self.status.as_str() {
            "Загрузка" => DownloadStatus::Running,
            "Приостановлено" => DownloadStatus::Paused,
            "Готово" => DownloadStatus::Completed,
            "Отменено" => DownloadStatus::Cancelled,
            _ => DownloadStatus::Interrupted,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DownloadProgress {
    pub received: u64,
    pub total: Option<u64>,
    pub can_pause: bool,
    pub can_resume: bool,
    pub can_cancel: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadAction {
    Pause,
    Resume,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Customization {
    pub animations: bool,
    pub compact_tabs: bool,
    pub show_clock: bool,
    pub show_greeting: bool,
    pub wallpaper_dim: u8,
    pub accent: Option<u32>,
    pub background_color: Option<u32>,
    pub palette: [Option<u32>; 32],
    pub font_size: u8,
    pub corner_radius: u8,
    pub shortcut_count: u8,
    pub show_shortcuts: bool,
    pub show_services: bool,
    pub home_layout: u8,
    pub wallpaper_contain: bool,
    pub wallpaper_blur: u8,
    pub clock_24: bool,
    pub custom_tab_shape: bool,
}
impl Default for Customization {
    fn default() -> Self {
        Self {
            animations: true,
            compact_tabs: false,
            show_clock: true,
            show_greeting: true,
            wallpaper_dim: 55,
            accent: None,
            background_color: None,
            palette: [None; 32],
            font_size: 13,
            corner_radius: 12,
            shortcut_count: 10,
            show_shortcuts: true,
            show_services: true,
            home_layout: 0,
            wallpaper_contain: false,
            wallpaper_blur: 0,
            clock_24: true,
            custom_tab_shape: false,
        }
    }
}

impl Customization {
    pub fn validated(mut self) -> Self {
        self.wallpaper_dim = self.wallpaper_dim.min(90);
        self.background_color = self.background_color.filter(|v| *v <= 0xffffff);
        self.accent = self.accent.filter(|v| *v <= 0xffffff);
        self.font_size = self.font_size.clamp(12, 16);
        self.corner_radius = self.corner_radius.min(24);
        self.shortcut_count = self.shortcut_count.clamp(4, 20);
        self.home_layout = self.home_layout.min(2);
        self.wallpaper_blur = self.wallpaper_blur.min(20);
        self
    }
}
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Startup {
    #[default]
    Restore,
    NewTab,
    Home,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Ru,
    En,
}

impl Language {
    pub fn pick<'a>(self, russian: &'a str, english: &'a str) -> &'a str {
        match self {
            Self::Ru => russian,
            Self::En => english,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserSettings {
    pub language: Language,
    pub home_url: String,
    pub startup: Startup,
    pub home_in_new_tabs: bool,
    pub background_links: bool,
    pub history_enabled: bool,
    pub zoom_percent: u16,
}

/// Old toolbar clients and an explicit Reset replace the whole value. An
/// ordinary Save names the controls the user actually edited (possibly none).
#[derive(Deserialize)]
pub struct BrowserSettingsEdit {
    value: BrowserSettings,
    fields: Option<Vec<BrowserSettingsField>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum BrowserSettingsField {
    Language,
    HomeUrl,
    Startup,
    BackgroundLinks,
    HistoryEnabled,
    ZoomPercent,
}

impl BrowserSettingsEdit {
    /// Resolve against the native profile, not the snapshot held by the page.
    /// Same-field writes follow event order; other fields never overwrite peers.
    pub fn resolve(self, current: &BrowserSettings) -> Option<BrowserSettings> {
        let mut next = if let Some(fields) = self.fields {
            let mut merged = current.clone();
            for field in fields {
                match field {
                    BrowserSettingsField::Language => merged.language = self.value.language,
                    BrowserSettingsField::HomeUrl => {
                        merged.home_url.clone_from(&self.value.home_url)
                    }
                    BrowserSettingsField::Startup => merged.startup = self.value.startup,
                    BrowserSettingsField::BackgroundLinks => {
                        merged.background_links = self.value.background_links
                    }
                    BrowserSettingsField::HistoryEnabled => {
                        merged.history_enabled = self.value.history_enabled
                    }
                    BrowserSettingsField::ZoomPercent => {
                        merged.zoom_percent = self.value.zoom_percent
                    }
                }
            }
            merged
        } else {
            self.value
        };
        next.home_url = next.home_url.trim().to_owned();
        next.valid_home().then(|| next.validated())
    }
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            home_url: String::new(),
            startup: Startup::Restore,
            home_in_new_tabs: false,
            background_links: false,
            history_enabled: true,
            zoom_percent: 100,
        }
    }
}
impl BrowserSettings {
    pub fn valid_home(&self) -> bool {
        self.home_url.is_empty()
            || (valid_web_url(&self.home_url)
                && crate::security::safe_top_level_navigation(&self.home_url))
    }
    pub fn validated(mut self) -> Self {
        self.home_url = self.home_url.trim().to_owned();
        if !self.valid_home() {
            self.home_url.clear();
        }
        self.zoom_percent = self.zoom_percent.clamp(50, 200);
        self
    }
    pub fn home(&self) -> &str {
        if self.home_url.is_empty() {
            NEW_TAB
        } else {
            &self.home_url
        }
    }
}

/// Background colors are typed RGB values; arbitrary CSS is never accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackgroundStyle {
    pub mode: u8,
    pub color_a: u32,
    pub color_b: u32,
    pub angle: u16,
}
impl Default for BackgroundStyle {
    fn default() -> Self {
        Self {
            mode: 0,
            color_a: 0x182238,
            color_b: 0x5b3c88,
            angle: 135,
        }
    }
}
impl BackgroundStyle {
    pub fn validated(mut self) -> Self {
        self.mode = self.mode.min(3);
        self.color_a &= 0xffffff;
        self.color_b &= 0xffffff;
        self.angle = self.angle.min(360);
        self
    }
    pub fn css(self) -> String {
        let s = self.validated();
        match s.mode {
            1 => format!("background:#{:06x}!important", s.color_a),
            2 => format!(
                "background:linear-gradient({}deg,#{:06x},#{:06x})!important",
                s.angle, s.color_a, s.color_b
            ),
            3 => format!(
                "background:radial-gradient(ellipse at top left,#{:06x},#{:06x})!important",
                s.color_a, s.color_b
            ),
            _ => String::new(),
        }
    }
}

/// Indices refer to the bundled, fixed palette catalog; never arbitrary CSS.
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Appearance {
    pub design: u8,
    pub theme: u16,
}
impl Appearance {
    pub fn validated(self) -> Self {
        Self {
            design: if self.design < 30 { self.design } else { 0 },
            theme: if self.theme < 330 { self.theme } else { 0 },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub background_color: Option<u32>,
    pub accent: Option<u32>,
    pub palette: [Option<u32>; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserData {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub placement: Option<crate::window_session::Placement>,
    pub additional_windows: Vec<crate::window_session::WindowSession>,
    pub tab_groups: crate::tab_groups::TabGroups,
    pub split: Option<crate::split_view::SplitView>,
    #[serde(skip_serializing_if = "crate::workspaces::WindowWorkspaces::is_empty")]
    pub workspace: crate::workspaces::WindowWorkspaces,
    #[serde(flatten)]
    pub profile: std::rc::Rc<ProfileData>,
}

impl Default for BrowserData {
    fn default() -> Self {
        Self {
            tabs: vec![Tab::new()],
            active: 0,
            placement: None,
            additional_windows: Vec::new(),
            tab_groups: Default::default(),
            split: None,
            workspace: Default::default(),
            profile: Default::default(),
        }
    }
}

impl std::ops::Deref for BrowserData {
    type Target = ProfileData;

    fn deref(&self) -> &Self::Target {
        &self.profile
    }
}

impl std::ops::DerefMut for BrowserData {
    fn deref_mut(&mut self) -> &mut Self::Target {
        std::rc::Rc::make_mut(&mut self.profile)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileData {
    #[serde(skip_serializing_if = "crate::workspaces::Catalog::is_empty")]
    pub workspaces: crate::workspaces::Catalog,
    pub home: Option<crate::home::Dashboard>,
    pub sidebar: crate::layout::Sidebar,
    pub shortcuts: crate::shortcuts::Shortcuts,
    pub custom_icons: std::collections::BTreeMap<String, String>,
    pub app_icon_rgba: String,
    #[serde(default)]
    pub password_autosave: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_palette: Option<Palette>,
    pub saved_palettes: std::collections::BTreeMap<String, Palette>,
    pub customization: Customization,
    pub browser_settings: BrowserSettings,
    pub background: String,
    pub background_style: BackgroundStyle,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(skip_serializing_if = "crate::notes::Notebook::is_pristine")]
    pub notebook: crate::notes::Notebook,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_tools: Vec<String>,
    pub account_prompt_seen: bool,
    pub account_prompt_always: bool,
    pub search_engine: crate::navigation::SearchEngine,
    #[serde(default)]
    pub online_suggestions: bool,
    pub appearance: Appearance,
    pub dock_position: crate::layout::DockPosition,
    pub bookmarks: Vec<Bookmark>,
    pub bookmark_folders: Vec<String>,
    pub history: Vec<HistoryEntry>,
    #[serde(default, skip_serializing_if = "HistoryViewMode::is_list")]
    pub history_view_mode: HistoryViewMode,
    /// Optional independent observed branches; decoding validates only this field.
    /// A cleared tree keeps its issued IDs, but an untouched legacy profile need
    /// not spend any additional space on a default value.
    #[serde(
        default,
        skip_serializing_if = "crate::history_tree::HistoryTree::is_pristine"
    )]
    pub history_tree: crate::history_tree::HistoryTree,
    #[serde(
        default,
        skip_serializing_if = "crate::work_items::WorkItems::is_pristine"
    )]
    pub work_items: crate::work_items::WorkItems,
    #[serde(
        default,
        skip_serializing_if = "crate::goal_session::Sessions::is_empty"
    )]
    pub goal_sessions: crate::goal_session::Sessions,
    #[serde(
        default,
        skip_serializing_if = "crate::task_checkpoint::TaskCheckpoints::is_pristine"
    )]
    pub task_checkpoints: crate::task_checkpoint::TaskCheckpoints,
    #[serde(
        default,
        skip_serializing_if = "crate::page_evidence::EvidenceStore::is_pristine"
    )]
    pub page_evidence: crate::page_evidence::EvidenceStore,
    pub downloads: Vec<DownloadEntry>,
    pub cosmetic_filter: bool,
    pub network_blocking: bool,
    /// Exact hostnames for which experimental network blocking is turned off.
    /// No passwords, URLs, cookies or path data are stored in this list.
    pub adblock_exceptions: Vec<String>,
    #[serde(default = "default_live_tab_budget")]
    pub live_tab_budget: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_mode: Option<crate::tab_resources::Mode>,
    pub background_policy: crate::tab_resources::BackgroundPolicy,
    /// Retained for importing and opening profiles from earlier versions.
    pub auto_discard: bool,
}

impl Default for ProfileData {
    fn default() -> Self {
        Self {
            workspaces: Default::default(),
            home: None,
            sidebar: crate::layout::Sidebar::default(),
            shortcuts: crate::shortcuts::Shortcuts::default(),
            custom_icons: std::collections::BTreeMap::new(),
            app_icon_rgba: String::new(),
            password_autosave: false,
            base_palette: None,
            saved_palettes: Default::default(),
            customization: Customization::default(),
            browser_settings: BrowserSettings::default(),
            background: String::new(),
            background_style: BackgroundStyle::default(),
            notes: String::new(),
            notebook: Default::default(),
            hidden_tools: Vec::new(),
            account_prompt_seen: false,
            account_prompt_always: false,
            online_suggestions: false,
            search_engine: crate::navigation::SearchEngine::default(),
            appearance: Appearance::default(),
            dock_position: crate::layout::DockPosition::default(),
            bookmarks: vec![],
            bookmark_folders: vec![],
            history: vec![],
            history_view_mode: Default::default(),
            history_tree: Default::default(),
            work_items: Default::default(),
            goal_sessions: Default::default(),
            task_checkpoints: Default::default(),
            page_evidence: Default::default(),
            downloads: vec![],
            cosmetic_filter: false,
            network_blocking: false,
            adblock_exceptions: vec![],
            live_tab_budget: DEFAULT_LIVE_TAB_BUDGET,
            resource_mode: None,
            background_policy: Default::default(),
            auto_discard: false,
        }
    }
}

enum SnapshotSource {
    Current,
    Legacy,
    Backup(Vec<u8>),
    Missing,
}

impl BrowserData {
    pub fn active_workspace(&self) -> Option<&crate::workspaces::Workspace> {
        self.workspace
            .current
            .and_then(|id| self.workspaces.get(id))
    }

    pub fn active_home(&self) -> Option<&crate::home::Dashboard> {
        self.active_workspace()
            .and_then(|workspace| workspace.home.as_deref())
            .or(self.home.as_ref())
    }

    /// Clear active overrides without deleting the user's saved palettes.
    pub fn reset_colors(&mut self) {
        self.base_palette = None;
        self.customization.background_color = None;
        self.customization.accent = None;
        self.customization.palette = [None; 32];
        if let Some(id) = self.workspace.current {
            if let Some(space) = self.workspaces.get_mut(id) {
                space.display.accent = None;
            }
        }
    }

    pub fn display_customization(&self) -> Customization {
        let mut customization = self.customization;
        if let Some(base) = &self.base_palette {
            customization.background_color =
                customization.background_color.or(base.background_color);
            customization.accent = customization.accent.or(base.accent);
            for (color, fallback) in customization.palette.iter_mut().zip(base.palette) {
                *color = color.or(fallback);
            }
        }
        if let Some(space) = self.active_workspace() {
            customization.accent = space.display.accent.or(customization.accent);
            customization.compact_tabs = space
                .display
                .compact_tabs
                .unwrap_or(customization.compact_tabs);
        }
        customization
    }

    /// Locate a tab in the exact workspace that owns its cached view.
    pub fn tab_in_workspace(&self, workspace: crate::workspaces::Id, id: u64) -> Option<&Tab> {
        let current = self.workspace.current.unwrap_or(0);
        let tabs = if workspace == current {
            &self.tabs
        } else if workspace == 0 {
            &self.workspace.ordinary.as_ref()?.tabs
        } else {
            &self.workspaces.get(workspace)?.session.as_ref()?.tabs
        };
        tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_session(&self) -> crate::workspaces::TabSession {
        crate::workspaces::TabSession {
            tabs: self.tabs.clone(),
            tab_groups: self.tab_groups.clone(),
            split: self.split,
            active: self.active,
        }
    }

    pub fn exchange_tab_session(
        &mut self,
        mut session: crate::workspaces::TabSession,
    ) -> crate::workspaces::TabSession {
        std::mem::swap(&mut self.tabs, &mut session.tabs);
        std::mem::swap(&mut self.active, &mut session.active);
        std::mem::swap(&mut self.tab_groups, &mut session.tab_groups);
        std::mem::swap(&mut self.split, &mut session.split);
        session
    }

    pub fn apply_startup(&mut self, resume: bool) {
        if resume || self.browser_settings.startup == Startup::Restore {
            return;
        }
        // Startup preferences reset visible windows, while named workspaces
        // remain available through the workspace switcher.
        let mut saved = Vec::new();
        if let Some(id) = self.workspace.current {
            saved.push((id, self.tab_session()));
        }
        for window in std::mem::take(&mut self.additional_windows) {
            if let Some(id) = window.workspace.current {
                saved.push((
                    id,
                    crate::workspaces::TabSession {
                        tabs: window.tabs,
                        tab_groups: window.tab_groups,
                        split: window.split,
                        active: window.active,
                    },
                ));
            }
        }
        for (id, session) in saved {
            if let Some(space) = self.workspaces.get_mut(id) {
                space.session = Some(std::rc::Rc::new(session));
            }
        }
        self.workspace = Default::default();
        let url = if self.browser_settings.startup == Startup::Home {
            self.browser_settings.home()
        } else {
            NEW_TAB
        };
        self.tabs = vec![if valid_web_url(url) {
            Tab::web(url)
        } else {
            Tab::new()
        }];
        self.active = 0;
        self.tab_groups = Default::default();
        self.split = None;
    }

    fn read_validated(path: &Path) -> io::Result<(Self, Vec<u8>)> {
        let bytes = crate::profile::read_limited(path, MAX_BROWSER_DATA_BYTES)?;
        let data = crate::profile::decode_snapshot(&bytes)?;
        Ok((data, bytes))
    }

    fn read_data(path: &Path) -> io::Result<(Self, bool)> {
        let (data, bytes) = Self::read_validated(path)?;
        Ok((data, crate::protected_data::is_current_format(&bytes)))
    }

    /// Fail closed if existing files cannot be recovered.
    pub fn load(path: &Path) -> io::Result<Self> {
        Ok(Self::load_snapshot(path)?.0)
    }

    /// Call with the profile lock held. Preserve a damaged primary before restoring it.
    pub fn recover(path: &Path) -> io::Result<Self> {
        let (mut data, source) = Self::load_snapshot(path)?;
        if let SnapshotSource::Backup(raw) = source {
            data.restore_backup(path, Some(raw))?;
        }
        Ok(data)
    }

    /// Keep an existing sealed session intact until an actual change is saved.
    /// Legacy profiles and explicit startup resets are committed before browsing.
    /// As with recover(), call under the owning profile lock.
    pub fn load_for_startup(path: &Path, resume: bool) -> io::Result<Self> {
        let (mut data, source) = Self::load_snapshot(path)?;
        if matches!(source, SnapshotSource::Current | SnapshotSource::Legacy) {
            // A recent broken backup would otherwise be skipped by save()'s
            // refresh throttle. Check this exceptional window only at startup,
            // never read and decrypt the backup on every ordinary save.
            if let Err(error) = Self::repair_recent_backup(path) {
                // The validated primary stays usable even if an independent
                // backup repair could not be completed. Do not log paths/data.
                eprintln!("LiteRust metadata backup repair failed: {:?}", error.kind());
            }
        }
        let resets_session = !resume && data.browser_settings.startup != Startup::Restore;
        data.apply_startup(resume);
        if let SnapshotSource::Backup(raw) = source {
            data.restore_backup(path, (!resets_session).then_some(raw))?;
        } else if !matches!(source, SnapshotSource::Current) || resets_session {
            data.profile = data.commit_snapshot(path, false)?;
        }
        Ok(data)
    }

    fn backup_refresh_due(backup: &Path) -> bool {
        fs::metadata(backup)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_none_or(|elapsed| elapsed >= std::time::Duration::from_secs(120))
    }

    fn repair_recent_backup(path: &Path) -> io::Result<()> {
        let backup = path.with_extension("json.bak");
        if Self::backup_refresh_due(&backup)
            || !fs::symlink_metadata(&backup).is_ok_and(|metadata| metadata.is_file())
        {
            return Ok(());
        }
        match Self::read_data(&backup) {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {}
            Err(_) => return Ok(()),
        }
        // Validate the actual bytes to be preserved, then move (rather than
        // overwrite) the damaged backup before publishing the protected copy.
        let (previous, raw) = Self::read_validated(path)?;
        let protected = previous.protect_validated_original(raw)?;
        crate::profile::preserve_damaged(&backup)?;
        crate::profile::atomic_write(&backup, &protected)
    }

    fn restore_backup(&mut self, path: &Path, original: Option<Vec<u8>>) -> io::Result<()> {
        let current = original.filter(|raw| crate::protected_data::is_current_format(raw));
        let (bytes, fitted) = self.fitted_snapshot_or_original(current)?;
        crate::profile::preserve_damaged(path)?;
        crate::profile::atomic_write(path, &bytes)?;
        self.profile = fitted;
        Ok(())
    }

    fn load_snapshot(path: &Path) -> io::Result<(Self, SnapshotSource)> {
        let backup = path.with_extension("json.bak");
        match Self::read_data(path) {
            Ok((data, current)) => Ok((
                data.clean(),
                if current {
                    SnapshotSource::Current
                } else {
                    SnapshotSource::Legacy
                },
            )),
            Err(primary_error) if !crate::profile::can_try_backup(&primary_error) => {
                Err(primary_error)
            }
            Err(primary_error) => match Self::read_validated(&backup) {
                Ok((data, raw)) => Ok((data.clean(), SnapshotSource::Backup(raw))),
                Err(backup_error)
                    if primary_error.kind() == io::ErrorKind::NotFound
                        && backup_error.kind() == io::ErrorKind::NotFound =>
                {
                    Ok((Self::default().clean(), SnapshotSource::Missing))
                }
                Err(_) => Err(primary_error),
            },
        }
    }

    pub fn clean(mut self) -> Self {
        if self.home.as_ref().is_some_and(|home| !home.valid()) {
            self.home = None;
        }
        self.sidebar = std::mem::take(&mut self.sidebar).validated();
        self.custom_icons.retain(|key, value| {
            crate::icons::valid_target(key) && crate::icons::png_bytes(value).is_some()
        });
        while self.custom_icons.len() > 32 {
            self.custom_icons.pop_last();
        }
        if self.app_icon_rgba.len() > 22_000 {
            self.app_icon_rgba.clear();
        }

        self.background_style = self.background_style.validated();
        let mut legacy_notes = std::mem::take(&mut self.notes);
        self.notebook.clean(&mut legacy_notes);
        self.notes = legacy_notes;
        let hidden_tools = std::mem::take(&mut self.hidden_tools);
        self.hidden_tools = crate::page_tools::hidden_tools(hidden_tools);
        self.customization = self.customization.validated();
        self.browser_settings = std::mem::take(&mut self.browser_settings).validated();
        self.shortcuts.0.remove("fullscreen"); // Retire legacy fullscreen without resetting other assignments.
        self.shortcuts.add_window_shortcut();
        if !self.shortcuts.validate() {
            self.shortcuts = crate::shortcuts::Shortcuts::default();
        }
        self.appearance = self.appearance.validated();
        if !matches!(self.live_tab_budget, 1 | 3 | 5) {
            self.live_tab_budget = DEFAULT_LIVE_TAB_BUDGET;
        }
        crate::workspaces::validate_tabs(
            &mut self.tabs,
            &mut self.active,
            &mut self.tab_groups,
            &mut self.split,
        );
        self.workspaces.clean();
        crate::goal_session::reconcile(&mut self);
        // An archived evidence entry cannot survive a missing workspace and
        // later be accidentally shown in a reused numeric workspace slot.
        let allowed: std::collections::HashSet<u32> = self
            .workspaces
            .items()
            .iter()
            .map(|w| w.id)
            .chain([0])
            .collect();
        self.page_evidence
            .retain_workspaces(|id| allowed.contains(&id));
        let catalog = &self.profile.workspaces;
        let mut claimed = std::collections::HashSet::new();
        self.workspace.clean(catalog, &mut claimed);
        self.placement = self.placement.filter(|placement| placement.valid());
        self.additional_windows
            .truncate(crate::window_session::MAX_WINDOWS - 1);
        for window in &mut self.additional_windows {
            window.clean();
            window.workspace.clean(catalog, &mut claimed);
        }
        let mut seen_hosts = std::collections::HashSet::new();
        self.adblock_exceptions = std::mem::take(&mut self.adblock_exceptions)
            .into_iter()
            .filter_map(|value| normalise_host(&value))
            .filter(|host| seen_hosts.insert(host.clone()))
            .take(MAX_ADBLOCK_EXCEPTIONS)
            .collect();
        let mut folder_names = std::collections::HashSet::new();
        self.bookmark_folders = std::mem::take(&mut self.bookmark_folders)
            .into_iter()
            .filter_map(|name| bookmark_folder_name(&name))
            .filter(|name| folder_names.insert(name.to_lowercase()))
            .take(MAX_BOOKMARK_FOLDERS)
            .collect();
        let folders = self.bookmark_folders.clone();
        let mut seen_bookmarks = std::collections::HashSet::new();
        self.bookmarks.retain_mut(|b| {
            if !valid_web_url(&b.url) {
                return false;
            }
            b.url = Url::parse(&b.url)
                .map(|url| url.to_string())
                .unwrap_or_default();
            // The canonical form can grow past MAX_URL_LEN (e.g. escaped
            // Unicode). Reject it during the first clean, not on the next load.
            valid_web_url(&b.url) && seen_bookmarks.insert(b.url.clone())
        });
        self.bookmarks.truncate(MAX_BOOKMARKS);
        for b in &mut self.bookmarks {
            b.title = compact_title(&b.title);
            b.folder = b
                .folder
                .take()
                .and_then(|folder| bookmark_folder_name(&folder))
                .and_then(|folder| {
                    let key = folder.to_lowercase();
                    folders
                        .iter()
                        .find(|name| name.to_lowercase() == key)
                        .cloned()
                });
        }
        self.history.retain(|h| valid_web_url(&h.url));
        if self.history.len() > MAX_HISTORY {
            let excess = self.history.len() - MAX_HISTORY;
            self.history.drain(..excess);
        }
        for h in &mut self.history {
            h.title = compact_title(&h.title);
        }
        if self.downloads.len() > MAX_DOWNLOADS {
            let excess = self.downloads.len() - MAX_DOWNLOADS;
            self.downloads.drain(..excess);
        }
        // A previous process can terminate mid-download. Never leave a stale
        // indefinite "Downloading" label after restarting the browser.
        for (index, entry) in self.downloads.iter_mut().enumerate() {
            // Downloads from older versions used IDs scoped to a process.
            entry.id = index as u64 + 1;
            // Legacy metadata may still contain sensitive source parameters.
            // Preserve the entry and destination, but never expose that URL.
            entry.url = download_source(&entry.url);
            if matches!(
                entry.state(),
                DownloadStatus::Running | DownloadStatus::Paused
            ) {
                entry.status = "Прервано".into();
            }
        }
        self
    }

    /// Save a copy. Runtime callers use PendingHistoryClear::save_fitted to
    /// reconcile any graph-only eviction with the live shared profile.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.commit_snapshot(path, false).map(drop)
    }

    /// Explicit history deletion must not be undone by automatic recovery.
    /// Replace the recovery snapshot before committing the new primary; if
    /// writing the sanitized backup fails, report failure and leave the old
    /// primary intact. Explicit exports and migration archives are untouched.
    pub fn save_after_history_clear(&self, path: &Path) -> io::Result<()> {
        self.commit_snapshot(path, true).map(drop)
    }

    fn commit_snapshot(&self, path: &Path, clear: bool) -> io::Result<std::rc::Rc<ProfileData>> {
        let (encoded, fitted) = self.fitted_snapshot()?;
        Self::commit_encoded(path, clear, &encoded)?;
        Ok(fitted)
    }

    fn commit_encoded(path: &Path, clear: bool, encoded: &[u8]) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let backup = path.with_extension("json.bak");
        if clear {
            crate::profile::atomic_write(&backup, encoded)?;
        } else if Self::backup_refresh_due(&backup) {
            if let Ok((previous, raw)) = Self::read_validated(path) {
                let bytes = previous.protect_validated_original(raw)?;
                crate::profile::atomic_write(&backup, &bytes)?;
            }
        }
        crate::profile::atomic_write(path, encoded)
    }

    /// Preserve the bytes decoded with this document. A typed round-trip can
    /// lose future fields and expand defaults past the size limit.
    fn protect_validated_original(&self, raw: Vec<u8>) -> io::Result<Vec<u8>> {
        if crate::protected_data::is_current_format(&raw) {
            return Ok(raw);
        }
        match crate::protected_data::seal_with_size(&raw)? {
            Ok(sealed) => Ok(sealed),
            // Legacy plaintext may fit on disk but not once sealed. Retain the
            // previous bounded typed fallback only on a real envelope overflow.
            Err(_) => self.protected_snapshot(),
        }
    }

    fn fitted_snapshot(&self) -> io::Result<(Vec<u8>, std::rc::Rc<ProfileData>)> {
        self.fitted_snapshot_or_original(None)
    }

    /// Only an unchanged recovery can supply its validated, already protected
    /// source. Always prefer normalizing/fitting first, as for any other save.
    fn fitted_snapshot_or_original(
        &self,
        original: Option<Vec<u8>>,
    ) -> io::Result<(Vec<u8>, std::rc::Rc<ProfileData>)> {
        let limit = MAX_BROWSER_DATA_BYTES as usize;
        let mut fitted: Option<Self> = None;
        for attempt in 0..=3 {
            let current = fitted.as_ref().unwrap_or(self);
            let encoded = serde_json::to_vec(current).map_err(io::Error::other)?;
            let (overflow, error) = if encoded.len() > limit {
                (
                    encoded.len() - limit,
                    io::Error::new(io::ErrorKind::InvalidData, "browser state is too large"),
                )
            } else {
                match crate::protected_data::seal_with_size(&encoded)? {
                    Ok(sealed) => return Ok((sealed, current.profile.clone())),
                    Err(size) => (
                        size - limit,
                        io::Error::other("Encrypted metadata exceeds profile size limit"),
                    ),
                }
            };

            // A profile with only the ID high-water mark and no nodes cannot
            // shed more graph bytes. Never trim bookmarks, visits, or other data.
            if current.history_tree.nodes().is_empty() {
                // A compact backup may have fit before defaults were expanded.
                // Keep the ordinary cleaned in-memory profile and its original
                // on-disk document in this size-only case, never on I/O/DPAPI errors.
                if let Some(bytes) = original {
                    return Ok((bytes, self.profile.clone()));
                }
                return Err(error);
            }
            let tree_size = serde_json::to_vec(&current.history_tree)
                .map_err(io::Error::other)?
                .len();
            let next = fitted.get_or_insert_with(|| self.clone());
            // The exact graph JSON calculation normally needs at most one
            // correction per raw/sealed size gate. Bound repeated full-profile
            // serialization and DPAPI operations even if overhead varies.
            if attempt >= 2 {
                next.history_tree.clear();
            } else {
                next.history_tree
                    .fit_encoded_size(tree_size.saturating_sub(overflow))?;
            }
        }
        unreachable!("fitting either commits or removes every graph node")
    }

    fn protected_snapshot(&self) -> io::Result<Vec<u8>> {
        self.fitted_snapshot().map(|(bytes, _)| bytes)
    }

    /// Create a new account-bound backup of LiteRust metadata.
    pub fn backup_metadata(&self, path: &Path) -> io::Result<()> {
        use std::io::Write;
        let bytes = self.protected_snapshot()?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(error);
        }
        Ok(())
    }

    pub fn bookmarks_as_html(&self) -> String {
        // Standard Netscape format understood by Chrome and many other browsers.
        // Escape URLs and titles: even manually edited profile JSON is untrusted.
        let mut html = String::from("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>LiteRust bookmarks</TITLE>\n<H1>LiteRust bookmarks</H1>\n<DL><p>\n");
        let write_items = |html: &mut String, folder: Option<&str>| {
            for item in &self.bookmarks {
                if item.folder.as_deref() != folder || !valid_web_url(&item.url) {
                    continue;
                }
                html.push_str(&format!(
                    "<DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
                    escape_html(&item.url),
                    item.added_at,
                    escape_html(&item.title)
                ));
            }
        };
        write_items(&mut html, None);
        for folder in &self.bookmark_folders {
            html.push_str(&format!("<DT><H3>{}</H3>\n<DL><p>\n", escape_html(folder)));
            write_items(&mut html, Some(folder));
            html.push_str("</DL><p>\n");
        }
        html.push_str("</DL><p>\n");
        html
    }

    pub fn cycle_live_tab_budget(&mut self) -> u8 {
        self.live_tab_budget = match self.live_tab_budget {
            1 => 3,
            3 => 5,
            _ => 1,
        };
        self.live_tab_budget
    }

    pub fn adblock_exception_for(&self, url: &str) -> bool {
        site_host(url).is_some_and(|host| self.adblock_exceptions.contains(&host))
    }

    /// Returns the new exception state, or None for an unsupported/internal URL.
    pub fn toggle_adblock_exception(&mut self, url: &str) -> Option<bool> {
        let host = site_host(url)?;
        if let Some(index) = self
            .adblock_exceptions
            .iter()
            .position(|stored| stored == &host)
        {
            self.adblock_exceptions.remove(index);
            Some(false)
        } else if self.adblock_exceptions.len() < MAX_ADBLOCK_EXCEPTIONS {
            self.adblock_exceptions.push(host);
            Some(true)
        } else {
            None
        }
    }

    pub fn bookmarked(&self, url: &str) -> bool {
        let normalized = Url::parse(url).map(|u| u.to_string()).unwrap_or_default();
        self.bookmarks.iter().any(|b| b.url == normalized)
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str) {
        if !valid_web_url(url) {
            return;
        }
        let normalized = Url::parse(url).map(|u| u.to_string()).unwrap_or_default();
        let url = normalized.as_str();
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(pos);
        } else if valid_web_url(url) {
            if self.bookmarks.len() >= MAX_BOOKMARKS {
                return;
            }
            self.bookmarks.push(Bookmark {
                url: url.into(),
                title: compact_title(title),
                added_at: now(),
                folder: None,
            });
        }
    }

    pub fn update_bookmark(&mut self, edit: BookmarkEdit) -> bool {
        let changed = |field| {
            edit.fields
                .as_ref()
                .is_none_or(|fields| fields.contains(&field))
        };
        let move_folder = changed(BookmarkField::Folder);
        if move_folder
            && edit
                .folder
                .as_ref()
                .is_some_and(|name| !self.bookmark_folders.contains(name))
        {
            return false;
        }
        let Some(item) = self.bookmarks.iter_mut().find(|item| item.url == edit.url) else {
            return false;
        };
        if changed(BookmarkField::Title) {
            item.title = compact_title(edit.title.trim());
        }
        if move_folder {
            item.folder = edit.folder;
        }
        true
    }

    pub fn remove_bookmark(&mut self, url: &str) {
        self.bookmarks.retain(|bookmark| bookmark.url != url);
    }

    pub fn update_bookmark_folder(&mut self, previous: Option<&str>, name: Option<&str>) -> bool {
        let name = match name {
            Some(name) => match bookmark_folder_name(name) {
                Some(name) => Some(name),
                None => return false,
            },
            None => None,
        };
        let folders = &self.bookmark_folders;
        if let Some(name) = &name {
            if folders.iter().any(|current| {
                Some(current.as_str()) != previous && current.to_lowercase() == name.to_lowercase()
            }) {
                return false;
            }
        }
        if let Some(previous) = previous {
            let Some(index) = folders.iter().position(|folder| folder == previous) else {
                return false;
            };
            if let Some(name) = &name {
                self.bookmark_folders[index].clone_from(name);
            } else {
                self.bookmark_folders.remove(index);
            }
            for bookmark in &mut self.bookmarks {
                if bookmark.folder.as_deref() == Some(previous) {
                    bookmark.folder.clone_from(&name);
                }
            }
        } else if let Some(name) = name.filter(|_| folders.len() < MAX_BOOKMARK_FOLDERS) {
            self.bookmark_folders.push(name);
        } else {
            return false;
        }
        true
    }

    /// Clear the shared visit log and all saved navigation stacks in this profile.
    /// Keep open tabs, their current addresses, bookmarks, downloads and site data.
    pub fn clear_history(&mut self) {
        self.history.clear();
        self.history_tree.clear();
        self.workspaces.clear_navigation_history();
        self.clear_window_history();
    }

    /// Window-local part, also applied to other live windows sharing the profile.
    pub fn clear_window_history(&mut self) {
        clear_tab_history(&mut self.tabs);
        self.workspace.clear_navigation_history();
        for session in &mut self.additional_windows {
            session.clear_navigation_history();
        }
    }

    pub fn update_history_title(&mut self, url: &str, title: &str) {
        if self.browser_settings.history_enabled {
            if let Some(entry) = self.history.iter_mut().rev().find(|h| h.url == url) {
                entry.title = compact_title(title);
            }
        }
    }
    /// Caller owns native-document/callback correlation; do not infer edges
    /// from the neighboring flat history entries or from matching URLs.
    pub fn record_tree_visit(
        &mut self,
        private_mode: bool,
        parent: Option<u64>,
        url: &str,
        title: &str,
    ) -> Option<u64> {
        if private_mode || !self.browser_settings.history_enabled {
            return None;
        }
        self.history_tree.record(parent, url, title, now())
    }

    pub fn update_tree_title(&mut self, private_mode: bool, id: u64, title: &str) -> bool {
        if private_mode || !self.browser_settings.history_enabled {
            return false;
        }
        self.history_tree.update_title(id, title)
    }

    pub fn record_visit(&mut self, url: &str, title: &str) {
        if !self.browser_settings.history_enabled {
            return;
        }
        if !valid_web_url(url) {
            return;
        }
        let current = now();
        if let Some(last) = self.history.last_mut() {
            if last.url == url && current.saturating_sub(last.visited_at) < 5 {
                last.visited_at = current;
                last.title = compact_title(title);
                return;
            }
        }
        self.history.push(HistoryEntry {
            url: url.into(),
            title: compact_title(title),
            visited_at: current,
        });
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
    }

    pub fn record_download_start(&mut self, id: u64, url: String, file: String) {
        self.downloads.push(DownloadEntry {
            id,
            url: download_source(&url),
            file,
            status: DownloadStatus::Running.label().into(),
            started_at: now(),
            received: 0,
            total: None,
        });
    }

    pub fn record_download_state(
        &mut self,
        id: u64,
        file: &Path,
        status: DownloadStatus,
        progress: DownloadProgress,
    ) {
        // The URL is not an operation identifier. Callbacks can arrive in any order.
        if let Some(entry) = self.downloads.iter_mut().rev().find(|d| d.id == id) {
            entry.status = status.label().into();
            if !file.as_os_str().is_empty() {
                entry.file = file.to_string_lossy().into_owned();
            }
            entry.received = progress.received;
            entry.total = progress.total;
        }
    }
}

pub(crate) fn clear_tab_history(tabs: &mut [Tab]) {
    for tab in tabs {
        tab.back.clear();
        tab.forward.clear();
    }
}

/// Download records show source addresses without query/fragment or credentials.
/// Apply this to live records and older persisted data through the same path.
fn download_source(input: &str) -> String {
    const MAX_SOURCE_LEN: usize = 4096;
    if input.len() > MAX_SOURCE_LEN || !valid_web_url(input) {
        return String::new();
    }
    let Ok(mut url) = Url::parse(input) else {
        return String::new();
    };
    url.set_query(None);
    url.set_fragment(None);
    if url.as_str().len() > MAX_SOURCE_LEN {
        return String::new();
    }
    url.to_string()
}

fn bookmark_folder_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && name.chars().count() <= 60 && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

pub fn compact_title(input: &str) -> String {
    input
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect()
}

pub fn escape_html(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' => result.push_str("&quot;"),
            '\'' => result.push_str("&#39;"),
            _ => result.push(ch),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn office_is_a_local_standalone_service_tab() {
        let url = "literust://office";
        assert_eq!(service_panel(url), Some("office"));
        assert!(valid_tab_url(url));
        assert!(!valid_web_url(url));
        let mut tab = Tab::web("https://example.invalid/");
        tab.navigate(url);
        assert_eq!(tab.url, url);
        assert_eq!(tab.title, "Офисный центр");
        assert!(!crate::split_view::SplitView::supports_tab(&tab));
        assert!(tab.go_back());
        assert_eq!(tab.url, "https://example.invalid/");
        assert!(tab.go_forward());
        assert_eq!(tab.title, "Офисный центр");
    }
    #[test]
    fn legacy_colors_remain_overrides_above_the_selected_palette() {
        let mut slots = [None; 32];
        slots[8] = Some(0x123456ff_u32);
        let legacy = serde_json::json!({
            "appearance":{"design":2,"theme":12},
            "customization":{"accent":0xabcdef,"palette":slots,"font_size":16}
        });
        let mut data: BrowserData = serde_json::from_value(legacy).unwrap();
        assert!(data.base_palette.is_none());
        let mut palette = [None; 32];
        palette[8] = Some(0x112233ff);
        palette[9] = Some(0x998877ff);
        data.base_palette = Some(Palette {
            accent: Some(0),
            background_color: Some(0xfafafa),
            palette,
        });
        let mut restored: BrowserData =
            serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
        let effective = restored.display_customization();
        assert_eq!(effective.accent, Some(0xabcdef));
        assert_eq!(effective.background_color, Some(0xfafafa));
        assert_eq!(effective.palette[8], slots[8]);
        assert_eq!(effective.palette[9], palette[9]);
        restored.customization.accent = None;
        restored.customization.palette = [None; 32];
        assert_eq!(restored.display_customization().accent, Some(0));
        assert_eq!(restored.display_customization().palette, palette);
        assert_eq!(restored.customization.font_size, 16);
        assert_eq!(restored.appearance.theme, 12);
    }
    #[test]
    fn reset_removes_the_base_and_overrides_even_after_reopening() {
        let mut data = BrowserData::default();
        let palette = Palette {
            background_color: Some(0x223344),
            accent: Some(0),
            palette: [Some(0xabcdef80); 32],
        };
        data.saved_palettes.insert("Night".into(), palette.clone());
        data.base_palette = Some(palette);
        data.appearance.theme = 42;
        data.customization.accent = Some(0x459923);
        data.customization.background_color = Some(0xffffff);
        data.customization.palette[2] = Some(0x101010ff);
        data.customization.font_size = 16;
        data.reset_colors();
        let reopened: BrowserData =
            serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
        let colors = reopened.display_customization();
        assert_eq!(colors.background_color, None);
        assert_eq!(colors.accent, None);
        assert_eq!(colors.palette, [None; 32]);
        assert_eq!(colors.font_size, 16);
        assert_eq!(reopened.appearance.theme, 42);
        assert!(reopened.base_palette.is_none());
        assert_eq!(reopened.saved_palettes["Night"].accent, Some(0));
    }

    use super::*;
    #[test]
    fn unrecoverable_profile_is_not_silently_reset() {
        let root = std::env::temp_dir().join(format!("literust-corrupt-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let file = root.join("browser-data.json");
        fs::write(&file, b"{bad").unwrap();
        fs::write(file.with_extension("json.bak"), b"bad too").unwrap();
        assert!(BrowserData::load(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{bad");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn download_callbacks_are_correlated_and_do_not_undo_clear() {
        let mut data = BrowserData::default();
        data.record_download_start(1, "https://example.org/file".into(), "one".into());
        data.record_download_start(2, "https://example.org/file".into(), "two".into());
        data.record_download_state(
            1,
            Path::new("chosen-one"),
            DownloadStatus::Completed,
            DownloadProgress::default(),
        );
        assert_eq!(data.downloads[0].status, "Готово");
        assert_eq!(data.downloads[1].status, "Загрузка");
        data.downloads.clear();
        data.record_download_state(
            2,
            Path::new("two"),
            DownloadStatus::Completed,
            DownloadProgress::default(),
        );
        assert!(data.downloads.is_empty());
    }
    #[test]
    fn legacy_bookmark_folder_aliases_keep_membership() {
        let data: BrowserData = serde_json::from_value(serde_json::json!({
            "bookmark_folders": [" Projects ", "PROJECTS", "Other"],
            "bookmarks": [
                {"url":"https://first.example.test/", "title":"Keep", "added_at":2, "folder":" Projects "},
                {"url":"https://second.example.test/", "title":"Also keep", "added_at":3, "folder":"PROJECTS"},
                {"url":"https://root.example.test/", "title":"Root", "added_at":4, "folder":"Unknown"}
            ]
        })).unwrap();
        let data = data.clean();
        assert_eq!(data.bookmark_folders, ["Projects", "Other"]);
        assert_eq!(data.bookmarks[0].folder.as_deref(), Some("Projects"));
        assert_eq!(data.bookmarks[1].folder.as_deref(), Some("Projects"));
        assert_eq!(data.bookmarks[2].folder, None);
    }

    #[test]
    fn legacy_bookmark_normalization_is_stable_and_keeps_folder_membership() {
        let too_long = format!("https://example.test/{}", "あ".repeat(1000));
        assert!(valid_web_url(&too_long));
        assert!(!valid_web_url(Url::parse(&too_long).unwrap().as_str()));
        let data: BrowserData = serde_json::from_value(serde_json::json!({
            "bookmark_folders": [" Projects ", "PROJECTS", "Other"],
            "bookmarks": [
                {"url": too_long, "title":"Cannot navigate", "added_at":1, "folder":"Projects"},
                {"url":"https://EXAMPLE.test", "title":"Keep", "added_at":2, "folder":" Projects "},
                {"url":"https://other.example.test/", "title":"Also keep", "added_at":3, "folder":"PROJECTS"},
                {"url":"https://root.example.test/", "title":"Root", "added_at":4, "folder":"Unknown"}
            ]
        })).unwrap();
        let first = data.clean();
        assert_eq!(first.bookmark_folders, ["Projects", "Other"]);
        assert_eq!(first.bookmarks.len(), 3);
        assert_eq!(first.bookmarks[0].url, "https://example.test/");
        assert_eq!(first.bookmarks[0].folder.as_deref(), Some("Projects"));
        assert_eq!(first.bookmarks[1].folder.as_deref(), Some("Projects"));
        assert_eq!(first.bookmarks[2].folder, None);
        let second = first.clone().clean();
        assert_eq!(first.bookmarks_as_html(), second.bookmarks_as_html());
        assert_eq!(first.bookmarks.len(), second.bookmarks.len());
    }

    #[test]
    fn legacy_download_source_never_displays_query_fragment_or_credentials() {
        let data: BrowserData = serde_json::from_value(serde_json::json!({"downloads":[
            {"url":"https://example.test/a?token=synthetic#private","file":"a","status":"Готово","started_at":1},
            {"url":"https://user:synthetic@example.test/b","file":"b","status":"Отменено","started_at":2}
        ]})).unwrap();
        let restored = data.clean();
        assert_eq!(restored.downloads[0].url, "https://example.test/a");
        assert_eq!(restored.downloads[1].url, "");
        assert_eq!(restored.downloads[0].file, "a");
        assert_eq!(restored.downloads[0].state(), DownloadStatus::Completed);
        assert_eq!(restored.downloads[1].file, "b");
        assert_eq!(restored.downloads[1].state(), DownloadStatus::Cancelled);
    }

    #[test]
    fn download_sources_are_sanitized_at_recording_and_migration() {
        let mut data = BrowserData::default();
        let cases = [
            (
                "https://EXAMPLE.test/file?token=synthetic#private",
                "https://example.test/file",
            ),
            ("https://user:synthetic@example.test/file", ""),
            ("file:///C:/synthetic", ""),
            ("https://example.test/é", "https://example.test/%C3%A9"),
        ];
        for (i, (source, _)) in cases.iter().enumerate() {
            data.record_download_start(i as u64 + 1, source.to_string(), format!("file-{i}"));
        }
        let oversized = format!("https://example.test/{}", "あ".repeat(500));
        assert!(oversized.len() <= 4096);
        assert!(Url::parse(&oversized).unwrap().as_str().len() > 4096);
        data.record_download_start(5, oversized.clone(), "file-4".into());
        for (item, expected) in data
            .downloads
            .iter()
            .zip(cases.iter().map(|(_, expected)| *expected).chain([""]))
        {
            assert_eq!(item.url, expected);
        }
        for (item, source) in data.downloads.iter_mut().zip(
            cases
                .iter()
                .map(|(source, _)| *source)
                .chain([oversized.as_str()]),
        ) {
            item.url = source.into(); // simulate historical profile format
            item.status = DownloadStatus::Completed.label().into();
            item.received = 128;
            item.total = Some(128);
        }
        let migrated = data.clean();
        for (i, (item, expected)) in migrated
            .downloads
            .iter()
            .zip(cases.iter().map(|(_, expected)| *expected).chain([""]))
            .enumerate()
        {
            assert_eq!(item.url, expected);
            assert_eq!(item.file, format!("file-{i}"));
            assert_eq!(item.state(), DownloadStatus::Completed);
            assert_eq!(item.received, 128);
            assert_eq!(item.total, Some(128));
        }
    }

    #[test]
    fn canonical_bookmarks_and_capacity_never_drop_existing() {
        let mut data = BrowserData::default();
        data.toggle_bookmark("https://EXAMPLE.org", "one");
        assert!(data.bookmarked("https://example.org/"));
        data.toggle_bookmark("https://example.org/", "one");
        assert!(data.bookmarks.is_empty());
        for n in 0..MAX_BOOKMARKS {
            data.toggle_bookmark(&format!("https://example.org/{n}"), "x");
        }
        data.toggle_bookmark("https://new.example/", "new");
        assert_eq!(data.bookmarks.len(), MAX_BOOKMARKS);
        assert!(data.bookmarked("https://example.org/0"));
        assert!(!data.bookmarked("https://new.example/"));
    }
    #[test]
    fn hostile_ids_and_old_settings_are_safe() {
        let mut data: BrowserData = serde_json::from_str(r#"{"tabs":[{"id":18446744073709551615,"url":"literust://newtab","title":"x"},{"id":18446744073709551615,"url":"literust://newtab","title":"x"}]}"#).unwrap();
        data = data.clean();
        assert_eq!(data.tabs[0].id, 1);
        assert_eq!(data.tabs[1].id, 2);
        assert!(!data.auto_discard);
    }
    #[test]
    fn restricts_restored_tabs() {
        let d = BrowserData {
            tabs: vec![Tab {
                goal_mark: None,
                group: None,
                id: 0,
                url: "javascript:alert(1)".into(),
                title: "BAD".into(),
                back: vec![],
                forward: vec![],
                scroll_position: None,
            }],
            ..BrowserData::default()
        };
        assert_eq!(d.clean().tabs[0].url, NEW_TAB);
    }
    #[test]
    fn old_bookmarks_gain_folders_without_losing_titles_or_addresses() {
        let mut data: BrowserData = serde_json::from_str(
            r#"{"bookmarks":[{"url":"https://example.com/","title":"Original","added_at":1}]}"#,
        )
        .unwrap();
        assert!(data.bookmark_folders.is_empty());
        assert_eq!(data.bookmarks[0].folder, None);
        assert!(data.update_bookmark_folder(None, Some("Work & Study")));
        assert!(!data.update_bookmark_folder(None, Some("Work & study")));
        let invalid_name = format!("line{}break", char::from(10));
        assert!(!data.update_bookmark_folder(None, Some(&invalid_name)));
        assert!(data.update_bookmark(
            serde_json::from_value(serde_json::json!({
                "url":"https://example.com/","title":"Edited","folder":"Work & Study"
            }))
            .unwrap()
        ));
        let html = data.bookmarks_as_html();
        assert!(html.contains("<H3>Work &amp; Study</H3>"));
        let mut data = serde_json::from_value::<BrowserData>(serde_json::to_value(data).unwrap())
            .unwrap()
            .clean();
        assert!(data.update_bookmark_folder(Some("Work & Study"), Some("Personal")));
        assert_eq!(data.bookmarks[0].folder.as_deref(), Some("Personal"));
        assert!(data.update_bookmark_folder(Some("Personal"), None));
        assert_eq!(data.bookmarks[0].folder, None);
        assert_eq!(data.bookmarks[0].title, "Edited");
    }

    #[test]
    fn queued_bookmark_saves_preserve_independent_edits_in_either_order() {
        const URL: &str = "https://bookmark.test/";
        let rename =
            serde_json::json!({"url":URL,"title":"Renamed","folder":"Work","fields":["title"]});
        let moved = serde_json::json!({"url":URL,"title":"Original","folder":"Archive","fields":["folder"]});
        for order in [[&rename, &moved], [&moved, &rename]] {
            let mut data = BrowserData::default();
            assert!(data.update_bookmark_folder(None, Some("Work")));
            assert!(data.update_bookmark_folder(None, Some("Archive")));
            data.toggle_bookmark(URL, "Original");
            data.bookmarks[0].folder = Some("Work".into());
            for edit in order {
                assert!(data.update_bookmark(serde_json::from_value(edit.clone()).unwrap()));
            }
            assert_eq!(data.bookmarks[0].title, "Renamed");
            assert_eq!(data.bookmarks[0].folder.as_deref(), Some("Archive"));
        }
    }

    #[test]
    fn bookmark_field_edits_validate_atomically_and_last_explicit_edit_wins() {
        let mut data = BrowserData::default();
        let url = "https://bookmark.test/";
        data.toggle_bookmark(url, "Original");
        let apply = |data: &mut BrowserData, fields, title: &str, folder: Option<&str>| {
            data.update_bookmark(
                serde_json::from_value(serde_json::json!({
                    "url":url, "fields":fields, "title":title, "folder":folder
                }))
                .unwrap(),
            )
        };
        // Missing destination was visible in an older editor. Only an explicit
        // move there is invalid; a rename/no-op must not change its current folder.
        data.update_bookmark_folder(None, Some("New"));
        data.bookmarks[0].folder = Some("New".into());
        assert!(!apply(
            &mut data,
            vec!["title", "folder"],
            "Invalid",
            Some("Gone")
        ));
        assert_eq!(data.bookmarks[0].title, "Original");
        assert!(apply(&mut data, vec!["title"], "First", Some("Gone")));
        assert!(apply(&mut data, vec!["title"], "Second", Some("Gone")));
        assert!(apply(&mut data, vec![], "Stale", None));
        assert_eq!(data.bookmarks[0].title, "Second");
        assert_eq!(data.bookmarks[0].folder.as_deref(), Some("New"));
        assert!(apply(&mut data, vec!["folder"], "Stale", None));
        assert_eq!(data.bookmarks[0].title, "Second");
        assert!(data.bookmarks[0].folder.is_none());
        data.remove_bookmark(url);
        assert!(!apply(&mut data, vec!["title"], "Late", None));
        assert!(data.bookmarks.is_empty());
    }

    #[test]
    fn old_download_history_is_actionable_without_duplicate_ids() {
        let data: BrowserData = serde_json::from_str(r#"{"downloads":[
            {"id":1,"url":"https://example.com/a","file":"a","status":"Готово","started_at":1},
            {"id":1,"url":"https://example.com/b","file":"b","status":"Приостановлено","started_at":2}
        ]}"#).unwrap();
        let data = data.clean();
        assert_eq!(data.downloads[0].id, 1);
        assert_eq!(data.downloads[0].state(), DownloadStatus::Completed);
        assert_eq!(data.downloads[1].id, 2);
        assert_eq!(data.downloads[1].state(), DownloadStatus::Interrupted);
    }

    #[test]
    fn bookmark_export_escapes_html_and_omits_unsafe_urls() {
        let mut data = BrowserData::default();
        data.bookmarks.push(Bookmark {
            url: "https://example.org/?q=\"<x>".into(),
            title: "A <tag> & B".into(),
            added_at: 123,
            folder: None,
        });
        data.bookmarks.push(Bookmark {
            url: "javascript:alert(1)".into(),
            title: "Bad".into(),
            added_at: 0,
            folder: None,
        });
        let html = data.bookmarks_as_html();
        assert!(html.contains("&lt;tag&gt; &amp; B"));
        assert!(html.contains("?q=&quot;&lt;x&gt;"));
        assert!(html.contains("ADD_DATE=\"123\""));
        assert!(!html.contains("javascript:"));
    }
    #[cfg(windows)]
    #[test]
    fn startup_seals_legacy_state_once_and_keeps_a_current_snapshot() {
        let root =
            std::env::temp_dir().join(format!("literust-startup-{}-{}", std::process::id(), now()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("browser-data.json");
        fs::write(
            &path,
            br#"{"tabs":[{"id":7,"url":"https://example.org/","title":"Fixture"}]}"#,
        )
        .unwrap();
        let migrated = BrowserData::load_for_startup(&path, false).unwrap();
        assert_eq!(migrated.tabs[0].id, 7);
        let sealed = fs::read(&path).unwrap();
        assert!(crate::protected_data::is_current_format(&sealed));
        let current = BrowserData::load_for_startup(&path, false).unwrap();
        assert_eq!(current.tabs[0].url, "https://example.org/");
        assert_eq!(fs::read(&path).unwrap(), sealed);
        fs::remove_file(path.with_extension("json.bak")).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn startup_does_not_replace_session_directory_with_an_older_backup() {
        let base = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir(&base).unwrap();
        let primary = base.join("browser-data.json");
        let backup = primary.with_extension("json.bak");
        let previous = BrowserData::default().protected_snapshot().unwrap();
        fs::write(&backup, &previous).unwrap();
        fs::create_dir(&primary).unwrap();
        fs::write(primary.join("keep"), b"synthetic").unwrap();
        // An existing archive permits activation to reach the normal session loader.
        fs::write(base.join("browser-data.pre-v09.json"), &previous).unwrap();
        let (_, lock) = crate::local_profiles::Catalog::activate(&base, "main").unwrap();

        assert!(BrowserData::load_for_startup(&primary, true).is_err());
        assert_eq!(fs::read(primary.join("keep")).unwrap(), b"synthetic");
        assert_eq!(fs::read(backup).unwrap(), previous);
        drop(lock);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn automatic_backup_keeps_the_validated_previous_document() {
        // Ordinary save must retain the exact old document, not just the
        // fields representable by this version (including numeric precision).
        let plain = br#"{ "tabs":[{"url":"https://saved.example/","title":"Saved"}], "future":{"n":1.2345678901234567890123456789} }"#;
        for sealed in [false, true] {
            let root = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
            fs::create_dir(&root).unwrap();
            let primary = root.join("browser-data.json");
            let backup = primary.with_extension("json.bak");
            let original = if sealed {
                crate::protected_data::seal(plain).unwrap()
            } else {
                plain.to_vec()
            };
            fs::write(&primary, &original).unwrap();
            let (_catalog, lock) = crate::local_profiles::Catalog::activate(&root, "main").unwrap();
            let mut data = BrowserData::load_for_startup(&primary, true).unwrap();
            data.toggle_bookmark("https://new.example/", "New");
            PendingHistoryClear::default()
                .save_fitted(&mut data, &primary)
                .unwrap();
            assert!(BrowserData::load(&primary)
                .unwrap()
                .bookmarked("https://new.example/"));
            let previous = fs::read(&backup).unwrap();
            assert!(crate::protected_data::is_current_format(&previous));
            assert_eq!(crate::protected_data::open(&previous).unwrap(), plain);
            if sealed {
                assert_eq!(previous, original);
            }
            // Even when a refresh is due, a torn primary must not overwrite
            // a known-good backup. Recover the same old tab after another tear.
            fs::File::options()
                .write(true)
                .open(&backup)
                .unwrap()
                .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(300))
                .unwrap();
            fs::write(&primary, b"torn before save").unwrap();
            PendingHistoryClear::default()
                .save_fitted(&mut data, &primary)
                .unwrap();
            assert_eq!(fs::read(&backup).unwrap(), previous);
            // Automatic recovery still opens the old tab without the new edit.
            fs::write(&primary, b"incomplete fixture").unwrap();
            let recovered = BrowserData::recover(&primary).unwrap();
            assert_eq!(recovered.tabs[0].url, "https://saved.example/");
            assert!(!recovered.bookmarked("https://new.example/"));
            assert_eq!(fs::read(&backup).unwrap(), previous);
            drop(lock);
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn automatic_backup_of_compact_session_does_not_block_a_smaller_save() {
        let root = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir(&root).unwrap();
        let primary = root.join("browser-data.json");
        let backup = primary.with_extension("json.bak");
        // Existing profiles may omit default fields. Keep the old document
        // just below the stored-byte limit, including any real DPAPI envelope.
        let limit = MAX_BROWSER_DATA_BYTES as usize;
        let make_plain = |n: usize| {
            format!(
                r#"{{"background":"{}","browser_settings":{{"startup":"new_tab"}},"tabs":[{{"url":"https://saved.example/","title":"Saved"}}]}}"#,
                "x".repeat(n)
            )
        };
        let mut n = limit - make_plain(0).len();
        let original = loop {
            match crate::protected_data::seal_with_size(make_plain(n).as_bytes()).unwrap() {
                Ok(bytes) => break bytes,
                Err(size) => n -= size - limit,
            }
        };
        fs::write(&primary, &original).unwrap();
        let (_catalog, lock) = crate::local_profiles::Catalog::activate(&root, "main").unwrap();
        let mut data = BrowserData::load_for_startup(&primary, true).unwrap();
        assert_eq!(data.background.len(), n);
        assert!(data.protected_snapshot().is_err());
        data.background = "small fixture".into();
        PendingHistoryClear::default()
            .save_fitted(&mut data, &primary)
            .unwrap();
        assert_eq!(
            BrowserData::load(&primary).unwrap().background,
            "small fixture"
        );
        assert!(fs::read(&backup).unwrap() == original);
        let damaged = b"damaged fixture after smaller save";
        fs::write(&primary, damaged).unwrap();
        // New-tab startup explicitly replaces the saved URL. If the adjusted
        // snapshot will not fit, fail closed; copying raw would revive the tab.
        assert!(BrowserData::load_for_startup(&primary, false).is_err());
        assert_eq!(fs::read(&primary).unwrap(), damaged);
        let recovered = BrowserData::load_for_startup(&primary, true).unwrap();
        assert_eq!(recovered.background.len(), n);
        assert_eq!(recovered.tabs[0].url, "https://saved.example/");
        assert_ne!(recovered.tabs[0].id, 0);
        assert!(fs::read(&primary).unwrap() == original);
        assert!(fs::read(&backup).unwrap() == original);
        drop(lock);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn automatic_backup_seals_a_fitting_snapshot_when_exact_legacy_envelope_is_too_large() {
        let root = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir(&root).unwrap();
        let primary = root.join("browser-data.json");
        let backup = primary.with_extension("json.bak");
        let mut plain = br#"{"tabs":[{"url":"https://old.example/","title":"Old"}]}"#.to_vec();
        plain.resize(MAX_BROWSER_DATA_BYTES as usize, b' ');
        fs::write(&primary, &plain).unwrap();
        // This already-migrated profile has its original historical archive.
        let archive = root.join("browser-data.pre-v09.json");
        let historical = crate::protected_data::seal(b"preserved historical fixture").unwrap();
        fs::write(&archive, &historical).unwrap();
        let (_catalog, lock) = crate::local_profiles::Catalog::activate(&root, "main").unwrap();
        let current = BrowserData::load_for_startup(&primary, true).unwrap();
        assert_eq!(current.tabs[0].url, "https://old.example/");
        let bytes = fs::read(&backup).unwrap();
        assert!(crate::protected_data::is_current_format(&bytes));
        assert!(bytes.len() as u64 <= MAX_BROWSER_DATA_BYTES);
        assert_eq!(
            BrowserData::load(&backup).unwrap().tabs[0].url,
            current.tabs[0].url
        );
        assert_eq!(fs::read(&archive).unwrap(), historical);
        drop(lock);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_repairs_recent_damaged_backup_before_next_throttled_save() {
        let root = std::env::temp_dir().join(format!(
            "literust-backup-retry-{}",
            crate::profile::unique_id().unwrap()
        ));
        fs::create_dir_all(&root).unwrap();
        let primary = root.join("browser-data.json");
        let backup = primary.with_extension("json.bak");
        let mut data = BrowserData::default();
        data.toggle_bookmark("https://previous.example/", "Previous state");
        data.save(&primary).unwrap();
        let original = fs::read(&primary).unwrap();
        let damaged = crate::protected_data::seal(b"{torn backup").unwrap();
        fs::write(&backup, &damaged).unwrap();
        let lock = crate::profile::ProfileLock::acquire(&root).unwrap();
        let mut running = BrowserData::load_for_startup(&primary, false).unwrap();
        assert_eq!(fs::read(&primary).unwrap(), original);
        assert_eq!(fs::read(&backup).unwrap(), original);
        running.toggle_bookmark("https://recent.example/", "Latest state");
        running.save(&primary).unwrap();
        assert!(BrowserData::load(&primary)
            .unwrap()
            .bookmarked("https://recent.example/"));
        let damaged_primary = b"{torn primary";
        fs::write(&primary, damaged_primary).unwrap();
        let recovered = BrowserData::recover(&primary).unwrap();
        assert!(recovered.bookmarked("https://previous.example/"));
        assert!(!recovered.bookmarked("https://recent.example/"));
        assert!(fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("browser-data.json.corrupt-")
                    && fs::read(entry.path()).unwrap() == damaged
            }));
        assert!(fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("browser-data.corrupt-")
                    && fs::read(entry.path()).unwrap() == damaged_primary
            }));
        // A healthy recent backup must not be rewritten merely by restarting
        // even when the current snapshot differs from the backup.
        let good = fs::read(&backup).unwrap();
        let mut newer = recovered;
        newer.toggle_bookmark("https://after-recovery.example/", "New state");
        newer.save(&primary).unwrap();
        let current = fs::read(&primary).unwrap();
        assert_ne!(current, good);
        assert!(BrowserData::load_for_startup(&primary, false)
            .unwrap()
            .bookmarked("https://after-recovery.example/"));
        assert_eq!(fs::read(&backup).unwrap(), good);
        assert_eq!(fs::read(&primary).unwrap(), current);
        drop(lock);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn browser_state_recovers_from_corrupted_json() {
        let tmpdir = std::env::temp_dir().join(format!(
            "literust-v08-test-{}-{}",
            std::process::id(),
            now()
        ));
        fs::create_dir_all(&tmpdir).unwrap();
        let primary = tmpdir.join("browser-data.json");
        let mut data = BrowserData::default();
        data.toggle_bookmark("https://example.org/", "ok");
        data.save(&primary).unwrap();
        data.save(&primary).unwrap(); // creates last-good backup
        fs::write(&primary, b"{broken").unwrap();
        let recovered = BrowserData::load(&primary).unwrap();
        assert_eq!(recovered.bookmarks.len(), 1);
        let _ = fs::remove_dir_all(&tmpdir);
    }
    #[test]
    fn interrupted_download_is_marked_on_recovery() {
        let mut data = BrowserData::default();
        data.record_download_start(1, "https://example.org/test.zip".into(), "test.zip".into());
        assert_eq!(data.clean().downloads[0].status, "Прервано");
    }
    #[test]
    fn escape_protects_local_pages() {
        assert_eq!(
            escape_html("<a href=\"x\">&'"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
    }
    #[test]
    fn bookmark_toggle_does_not_store_untrusted_scheme() {
        let mut d = BrowserData::default();
        d.toggle_bookmark("file:///etc/passwd", "x");
        assert_eq!(d.bookmarks.len(), 0);
        d.toggle_bookmark("https://example.com/", "Example");
        assert!(d.bookmarked("https://example.com/"));
        d.toggle_bookmark("https://example.com/", "Example");
        assert!(!d.bookmarked("https://example.com/"));
    }
    #[test]
    fn tab_navigation_isolated_and_persistent() {
        let mut a = Tab::new();
        let mut b = Tab::web("https://other.example/");
        a.navigate("https://example.org/one");
        a.navigate("https://example.org/two");
        assert!(a.go_back());
        assert_eq!(a.url, "https://example.org/one");
        assert!(a.go_forward());
        assert_eq!(a.url, "https://example.org/two");
        assert!(!b.go_back());
        let serialized = serde_json::to_string(&a).unwrap();
        let restored: Tab = serde_json::from_str(&serialized).unwrap();
        assert_eq!(restored.back, a.back);
    }
    #[test]
    fn legacy_unopenable_history_does_not_block_valid_back_and_forward() {
        let older = "https://example.test/older";
        let current = "https://example.test/current";
        // Legacy snapshots retained raw Unicode URLs under the raw-byte cap.
        // The native navigation gate rejects the expanded canonical form.
        let legacy = format!("https://example.test/{}", "界".repeat(1000));
        assert!(valid_web_url(&legacy));
        assert!(!crate::security::safe_top_level_navigation(&legacy));
        let mut tab = Tab::web(current);
        tab.back = vec![older.into(), legacy.clone()];
        let data = BrowserData {
            tabs: vec![tab],
            ..BrowserData::default()
        };
        let saved = serde_json::to_vec(&data).unwrap();
        let mut restored = serde_json::from_slice::<BrowserData>(&saved)
            .unwrap()
            .clean();
        let tab = &mut restored.tabs[0];
        assert_eq!(tab.back, [older, &legacy]);
        assert!(tab.can_go_back());
        assert!(tab.go_back());
        assert_eq!(tab.url, older);
        assert_eq!(tab.forward, [current, &legacy]);
        assert!(tab.can_go_forward());
        assert!(tab.go_forward());
        assert_eq!(tab.url, current);
        assert_eq!(tab.back, [older, &legacy]);
        // If no valid target is available, leave the original state unchanged.
        tab.back = vec![legacy.clone()];
        assert!(!tab.can_go_back());
        assert!(!tab.go_back());
        assert_eq!(tab.url, current);
        assert_eq!(tab.back.as_slice(), std::slice::from_ref(&legacy));
        tab.forward = vec![legacy.clone()];
        assert!(!tab.can_go_forward());
        assert!(!tab.go_forward());
        assert_eq!(tab.url, current);
        assert_eq!(tab.forward, [legacy]);
    }

    #[test]
    fn history_traversal_retains_internal_targets_and_total_entry_bound() {
        let url = "https://example.test/now";
        let invalid = format!("https://example.test/{}", "界".repeat(1000));
        for internal in [
            NEW_TAB, BOOKMARKS, HISTORY, DOWNLOADS, SETTINGS, APPEARANCE, PASSWORDS, ABOUT,
            ACCOUNTS, OFFICE,
        ] {
            let mut tab = Tab::web(url);
            // Both restored stacks may have 40 entries; traversing past an
            // unusable target must never allocate additional history records.
            tab.back = vec![internal.into(); 38];
            tab.back.push(format!("{invalid}?one"));
            tab.back.push(format!("{invalid}?two"));
            tab.forward = vec![url.into(); 40];
            let snapshot_back = tab.back.clone();
            let snapshot_forward = tab.forward.clone();
            tab.scroll_position = Some([3, 5]);
            assert!(tab.can_go_back() && tab.go_back());
            assert_eq!(tab.url, internal);
            assert_eq!(tab.title, Tab::internal(internal).title);
            assert_eq!(tab.scroll_position, None);
            assert_eq!(tab.back.len() + tab.forward.len(), 80);
            assert!(tab.can_go_forward() && tab.go_forward());
            assert_eq!(tab.url, url);
            assert_eq!(tab.back, snapshot_back);
            assert_eq!(tab.forward, snapshot_forward);
            assert_eq!(tab.back.len() + tab.forward.len(), 80);
            tab.back = vec![invalid.clone()];
            tab.forward = vec![invalid.clone()];
            tab.title = "Original title".into();
            tab.scroll_position = Some([4, 9]);
            let before = serde_json::to_value(&tab).unwrap();
            assert!(!tab.can_go_back() && !tab.can_go_forward());
            assert!(!tab.go_back() && !tab.go_forward());
            assert_eq!(serde_json::to_value(&tab).unwrap(), before);
        }
    }

    #[test]
    fn canonical_home_load_is_not_a_second_history_step() {
        // Home passes the accepted setting verbatim. Page callbacks supply a URL string.
        let settings = BrowserSettings {
            home_url: "http://LOCALHOST:80".into(),
            ..BrowserSettings::default()
        }
        .validated();
        assert_eq!(settings.home(), "http://LOCALHOST:80");
        let previous = "http://localhost/before";
        let loaded = "http://localhost/";
        let mut tab = Tab::web(previous);
        tab.navigate(settings.home());
        assert_eq!(tab.url, settings.home());
        tab.navigate(loaded);
        assert!(tab.go_back());
        assert_eq!(tab.url, previous, "one Back should leave the home page");
        assert!(tab.go_forward());
        assert_eq!(tab.url, loaded);
        tab.navigate(settings.home());
        tab.navigate(loaded);
        assert_eq!(
            tab.back,
            [previous],
            "repeated Home should not add a duplicate"
        );
        for distinct in [
            "http://localhost/#one",
            "http://localhost/?x=1",
            "http://localhost/?v=%2F&v=%2f&x=a+b#keep",
            "http://localhost/?v=%2f&v=%2F&x=a+b#keep",
            "http://localhost/?v=%2f&v=%2F&x=a+b#other",
        ] {
            let before = tab.url.clone();
            tab.navigate(distinct);
            assert_eq!(tab.back.last(), Some(&before));
            assert_eq!(tab.url, distinct);
        }
    }

    #[test]
    fn restored_tab_canonical_callback_keeps_forward_and_scroll() {
        let mut tab = Tab::web("http://LOCALHOST:80/reads");
        tab.back.push("http://localhost/before".into());
        tab.forward.push("http://localhost/after".into());
        tab.scroll_position = Some([0, 240]);
        tab.title = "Saved title".into();
        let mut tab: Tab = serde_json::from_slice(&serde_json::to_vec(&tab).unwrap()).unwrap();

        tab.navigate("http://localhost/reads");
        assert_eq!(tab.url, "http://localhost/reads");
        assert_eq!(tab.scroll_position, Some([0, 240]));
        assert_eq!(tab.title, "Saved title");
        assert_eq!(tab.back, ["http://localhost/before"]);
        assert!(tab.go_forward());
        assert_eq!(tab.url, "http://localhost/after");
    }

    #[test]
    fn upgrades_old_tabs_with_distinct_ids() {
        let mut data = BrowserData {
            tabs: vec![Tab::new(), Tab::web("https://example.org/")],
            ..BrowserData::default()
        };
        data.tabs[1].id = data.tabs[0].id;
        let restored = data.clean();
        assert_ne!(restored.tabs[0].id, restored.tabs[1].id);
        assert_ne!(restored.tabs[0].id, 0);
    }
    #[test]
    fn old_tab_json_is_compatible() {
        let old = r#"{"url":"https://example.org/","title":"Old"}"#;
        let tab: Tab = serde_json::from_str(old).unwrap();
        assert!(tab.back.is_empty() && tab.forward.is_empty());
    }
    #[test]
    fn adblock_exceptions_match_exact_hosts_and_ignore_paths() {
        let mut d = BrowserData::default();
        assert_eq!(
            d.toggle_adblock_exception("https://example.org/some/path?x=1"),
            Some(true)
        );
        assert!(d.adblock_exception_for("https://example.org/another"));
        assert!(!d.adblock_exception_for("https://sub.example.org/"));
        assert!(!d.adblock_exception_for("https://notexample.org/"));
        assert_eq!(
            d.toggle_adblock_exception("https://example.org/"),
            Some(false)
        );
        assert!(!d.adblock_exception_for("https://example.org/"));
        assert_eq!(d.toggle_adblock_exception("literust://newtab"), None);
        assert_eq!(
            d.toggle_adblock_exception("https://google.com@evil.example/"),
            None
        );
    }
    #[test]
    fn ipv6_site_exception_survives_reopen_and_backup_recovery() {
        let root = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        let lock = crate::profile::ProfileLock::acquire(&root).unwrap();
        let path = root.join("browser-data.json");
        let mut data = BrowserData::default();
        let page = "https://[2001:db8::1]/first";
        let same_host = "http://[2001:0db8:0:0:0:0:0:1]:8080/second";
        assert_eq!(data.toggle_adblock_exception(page), Some(true));
        assert!(data.adblock_exception_for(same_host));
        data.save(&path).unwrap();
        data.save(&path).unwrap(); // create the normal previous-state backup

        let reopened = BrowserData::load_for_startup(&path, true).unwrap();
        assert!(reopened.adblock_exception_for(same_host));
        assert!(!reopened.adblock_exception_for("https://[2001:db8::2]/"));

        fs::remove_file(&path).unwrap();
        let mut recovered = BrowserData::load_for_startup(&path, true).unwrap();
        assert!(recovered.adblock_exception_for(page));
        assert_eq!(recovered.toggle_adblock_exception(same_host), Some(false));
        recovered.save(&path).unwrap();
        assert!(!BrowserData::load_for_startup(&path, true)
            .unwrap()
            .adblock_exception_for(page));

        drop(lock);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn old_settings_and_host_validation() {
        let mut d: BrowserData = serde_json::from_str(r#"{"network_blocking":true}"#).unwrap();
        assert!(d.adblock_exceptions.is_empty());
        d.adblock_exceptions = vec![
            "Example.org".into(),
            "example.org".into(),
            "google.com@evil.example".into(),
            "example.org/path".into(),
            "*.other.org".into(),
            "example.org:443".into(),
            "[2001:db8::1]:443".into(),
            "2001:db8::1".into(),
        ];
        let clean = d.clean();
        assert_eq!(clean.adblock_exceptions, vec!["example.org"]);
    }
    #[test]
    fn live_tab_budget_defaults_and_cycles() {
        let mut d: BrowserData = serde_json::from_str(r#"{"network_blocking":false}"#).unwrap();
        assert_eq!(d.live_tab_budget, 3);
        assert_eq!(d.cycle_live_tab_budget(), 5);
        assert_eq!(d.cycle_live_tab_budget(), 1);
        assert_eq!(d.cycle_live_tab_budget(), 3);
        d.live_tab_budget = 255;
        assert_eq!(d.clean().live_tab_budget, 3);
    }
    #[test]
    fn persisted_data_roundtrip() {
        let tmp =
            std::env::temp_dir().join(format!("literust-{}-{}.json", std::process::id(), now()));
        let mut d = BrowserData::default();
        d.toggle_bookmark("https://example.com/", "Example");
        d.save(&tmp).unwrap();
        let read = BrowserData::load(&tmp).unwrap();
        assert!(read.bookmarked("https://example.com/"));
        let _ = fs::remove_file(tmp);
    }
}

#[cfg(test)]
mod appearance_tests {
    use super::*;
    #[test]
    fn migrates_and_validates_appearance() {
        let old: BrowserData = serde_json::from_str("{}").unwrap();
        assert_eq!(old.appearance, Appearance::default());
        let invalid: BrowserData =
            serde_json::from_str(r#"{"appearance":{"design":30,"theme":330}}"#).unwrap();
        assert_eq!(invalid.clean().appearance, Appearance::default());
        for design in 0..30 {
            for theme in 0..330 {
                let data = BrowserData {
                    profile: std::rc::Rc::new(ProfileData {
                        appearance: Appearance { design, theme },
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                let recovered: BrowserData =
                    serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
                assert_eq!(recovered.clean().appearance, data.appearance);
            }
        }
    }
}

#[cfg(test)]
mod expanded_settings_tests {
    use super::*;
    #[test]
    fn settings_saves_sent_before_peer_refresh_preserve_both_edits_in_either_order() {
        let initial = BrowserSettings {
            home_url: "https://old.test/".into(),
            home_in_new_tabs: true, // Stored preference not present in the form.
            ..BrowserSettings::default()
        };
        let first = serde_json::json!({"value":{"home_url":"  https://new.test/  ","history_enabled":true},"fields":["home_url"]});
        let second = serde_json::json!({"value":{"home_url":"https://old.test/","history_enabled":false},"fields":["history_enabled"]});
        for commands in [[&first, &second], [&second, &first]] {
            let mut latest = initial.clone();
            for command in commands {
                let edit: BrowserSettingsEdit = serde_json::from_value(command.clone()).unwrap();
                latest = edit.resolve(&latest).unwrap();
            }
            assert_eq!(latest.home_url, "https://new.test/");
            assert!(!latest.history_enabled);
            assert!(latest.home_in_new_tabs);
        }
    }

    #[test]
    fn all_visible_preferences_support_last_explicit_write_and_unknown_fields_are_rejected() {
        let fields = serde_json::json!([
            "language",
            "home_url",
            "startup",
            "background_links",
            "history_enabled",
            "zoom_percent"
        ]);
        let value = BrowserSettings {
            language: Language::En,
            home_url: "https://first.test/".into(),
            startup: Startup::Home,
            background_links: true,
            history_enabled: false,
            zoom_percent: 133,
            ..BrowserSettings::default()
        };
        let edit: BrowserSettingsEdit =
            serde_json::from_value(serde_json::json!({"value":value,"fields":fields})).unwrap();
        let latest = edit.resolve(&BrowserSettings::default()).unwrap();
        assert_eq!(latest, value);
        let command =
            serde_json::json!({"value":{"home_url":"https://second.test/"},"fields":["home_url"]});
        let edit: BrowserSettingsEdit = serde_json::from_value(command).unwrap();
        assert_eq!(
            edit.resolve(&latest).unwrap(),
            BrowserSettings {
                home_url: "https://second.test/".into(),
                ..value
            }
        );
        assert!(serde_json::from_value::<BrowserSettingsEdit>(
            serde_json::json!({"value":{},"fields":["typo"]})
        )
        .is_err());
    }

    #[test]
    fn settings_edits_validate_atomically_and_reset_stays_a_full_replacement() {
        let initial = BrowserSettings {
            home_url: "https://kept.test/".into(),
            home_in_new_tabs: true,
            history_enabled: false,
            ..BrowserSettings::default()
        };
        let edit = |json| {
            serde_json::from_value::<BrowserSettingsEdit>(json)
                .unwrap()
                .resolve(&initial)
        };
        let bad = serde_json::json!({"home_url":"file:///invalid", "zoom_percent":900});
        assert!(
            edit(serde_json::json!({"value":bad,"fields":["zoom_percent","home_url"]})).is_none()
        );
        let unrelated = edit(serde_json::json!({"value":bad,"fields":["zoom_percent"]})).unwrap();
        assert_eq!(unrelated.zoom_percent, 200);
        assert_eq!(unrelated.home_url, initial.home_url);
        let untouched = edit(serde_json::json!({"value":{},"fields":[]})).unwrap();
        assert_eq!(untouched, initial);
        let reset = edit(serde_json::json!({"value":{}})).unwrap();
        assert_eq!(reset, BrowserSettings::default());
    }

    #[test]
    fn startup_preserves_restart_and_accepts_only_safe_home() {
        let mut data = BrowserData {
            tabs: vec![Tab::web("https://old.example")],
            ..BrowserData::default()
        };
        data.browser_settings.home_url = "https://home.example".into();
        data.browser_settings.startup = Startup::Home;
        data.apply_startup(true);
        assert_eq!(data.tabs[0].url, "https://old.example");
        data.apply_startup(false);
        assert_eq!(data.tabs[0].url, "https://home.example");
        for url in [
            "javascript:alert(1)",
            "file:///C:/secret",
            "https://user:password@example.org",
        ] {
            data.browser_settings.home_url = url.into();
            assert!(!data.browser_settings.valid_home());
            assert_eq!(data.browser_settings.clone().validated().home(), NEW_TAB);
        }
    }
    #[test]
    fn cached_library_lookup_uses_the_owning_workspace_not_the_active_tab_id() {
        use crate::workspaces::TabSession;
        let mut data = BrowserData::default();
        let current = data.create_workspace("Active").unwrap();
        let parked = data.create_workspace("Parked").unwrap();
        data.workspace.current = Some(current);
        let mut web = Tab::web("https://example.test/");
        web.id = 7;
        let mut history = Tab::internal(HISTORY);
        history.id = 7;
        data.tabs = vec![web.clone()];
        data.workspace.ordinary = Some(TabSession {
            tabs: vec![history.clone()],
            ..Default::default()
        });
        data.workspaces.get_mut(parked).unwrap().session = Some(std::rc::Rc::new(TabSession {
            tabs: vec![history],
            ..Default::default()
        }));
        assert_eq!(data.tab_in_workspace(current, 7).unwrap().url, web.url);
        assert_eq!(data.tab_in_workspace(0, 7).unwrap().url, HISTORY);
        assert_eq!(data.tab_in_workspace(parked, 7).unwrap().url, HISTORY);
        assert!(data.tab_in_workspace(99, 7).is_none());
        assert!(data.tab_in_workspace(parked, 99).is_none());
    }

    #[test]
    fn clearing_history_removes_navigation_stacks_in_every_session_without_closing_tabs() {
        use crate::{window_session::WindowSession, workspaces::TabSession};
        fn visited(id: u64) -> Tab {
            let mut tab = Tab::web("https://current.example.test/");
            tab.id = id;
            tab.title = format!("Tab {id}");
            tab.back.push("https://past.example.test/".into());
            tab.forward.push("https://future.example.test/".into());
            tab
        }
        let mut data = BrowserData {
            tabs: vec![visited(1)],
            ..Default::default()
        };
        data.workspace.ordinary = Some(TabSession {
            tabs: vec![visited(2)],
            ..Default::default()
        });
        data.additional_windows.push(WindowSession {
            tabs: vec![visited(3)],
            workspace: crate::workspaces::WindowWorkspaces {
                current: None,
                ordinary: Some(TabSession {
                    tabs: vec![visited(4)],
                    ..Default::default()
                }),
            },
            ..Default::default()
        });
        let id = data.create_workspace("Parked").unwrap();
        data.workspaces.get_mut(id).unwrap().session = Some(std::rc::Rc::new(TabSession {
            tabs: vec![visited(5)],
            ..Default::default()
        }));
        data.record_visit("https://past.example.test/", "Past");
        data.toggle_bookmark("https://saved.example.test/", "Saved");
        let shared_before = data.profile.clone();
        data.clear_history();
        let tabs = [
            &data.tabs[0],
            &data.workspace.ordinary.as_ref().unwrap().tabs[0],
            &data.additional_windows[0].tabs[0],
            &data.additional_windows[0]
                .workspace
                .ordinary
                .as_ref()
                .unwrap()
                .tabs[0],
            &data
                .workspaces
                .get(id)
                .unwrap()
                .session
                .as_ref()
                .unwrap()
                .tabs[0],
        ];
        for (i, tab) in tabs.into_iter().enumerate() {
            let tab_id = i as u64 + 1;
            assert_eq!(tab.id, tab_id);
            assert_eq!(tab.url, "https://current.example.test/");
            assert_eq!(tab.title, format!("Tab {tab_id}"));
            assert!(
                tab.back.is_empty() && tab.forward.is_empty(),
                "History remains in tab {tab_id}"
            );
        }
        assert!(data.history.is_empty());
        assert_eq!(data.bookmarks.len(), 1);
        // Independent snapshot/COW data is not changed implicitly.
        assert_eq!(shared_before.history.len(), 1);
        data.record_visit("https://new.example.test/", "New");
        assert_eq!(data.history.len(), 1);
    }

    #[test]
    fn clearing_download_results_survives_recovery_and_keeps_files_and_active_entries() {
        for recent_backup in [false, true] {
            let root = std::env::temp_dir().join(format!(
                "literust-download-clear-{}",
                crate::profile::unique_id().unwrap()
            ));
            fs::create_dir_all(&root).unwrap();
            let path = root.join("browser-data.json");
            let completed = root.join("finished.txt");
            fs::write(&completed, b"local fixture").unwrap();
            let mut data = BrowserData::default();
            data.record_visit("https://retained.example/", "Unrelated visit");
            data.record_download_start(
                10,
                "https://fixture.example/finished".into(),
                completed.display().to_string(),
            );
            data.record_download_state(
                10,
                &completed,
                DownloadStatus::Completed,
                DownloadProgress::default(),
            );
            data.record_download_start(
                11,
                "https://fixture.example/live".into(),
                "live.txt".into(),
            );
            data.save(&path).unwrap();
            if recent_backup {
                data.save(&path).unwrap();
            }
            data.downloads.retain(|d| d.id == 11);
            let mut clear = PendingHistoryClear {
                downloads: true,
                ..Default::default()
            };
            let acknowledged = clear.save(&data, &path).unwrap();
            fs::write(&path, b"damaged synthetic snapshot").unwrap();
            let recovered = BrowserData::recover(&path).unwrap();
            let kept_file = fs::read(&completed).unwrap();
            fs::remove_dir_all(&root).unwrap();
            assert!(acknowledged.downloads && !acknowledged.visits);
            assert!(!clear.downloads);
            assert_eq!(kept_file, b"local fixture");
            assert_eq!(recovered.history.len(), 1);
            assert_eq!(
                recovered.downloads.len(),
                1,
                "completed download record returned"
            );
            assert_eq!(recovered.downloads[0].file, "live.txt");
        }
    }

    #[test]
    fn download_clear_stays_pending_on_failure_without_acknowledging_success() {
        let root = std::env::temp_dir().join(format!(
            "literust-download-clear-retry-{}",
            crate::profile::unique_id().unwrap()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("browser-data.json");
        let backup = path.with_extension("json.bak");
        let data = BrowserData::default();
        data.save(&path).unwrap();
        fs::create_dir(&backup).unwrap();
        let mut clear = PendingHistoryClear {
            downloads: true,
            ..Default::default()
        };
        assert!(clear.save(&data, &path).is_err());
        assert!(clear.downloads);
        fs::remove_dir(&backup).unwrap();
        assert!(clear.save(&data, &path).unwrap().downloads);
        assert!(!clear.downloads);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn clear_retries_primary_failure_after_recovery_snapshot_commits() {
        let root = std::env::temp_dir().join(format!(
            "literust-clear-primary-retry-{}",
            crate::profile::unique_id().unwrap()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("browser-data.json");
        let backup = path.with_extension("json.bak");
        let mut data = BrowserData::default();
        data.record_visit("https://retained.example/", "Retained visit");
        data.record_download_start(7, "https://fixture.example/old".into(), "old.txt".into());
        data.save(&path).unwrap();
        data.save(&path).unwrap();
        let explicit = root.join("explicit-backup.json");
        data.backup_metadata(&explicit).unwrap();
        let original_export = fs::read(&explicit).unwrap();
        data.downloads.clear();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let mut clear = PendingHistoryClear {
            downloads: true,
            ..Default::default()
        };
        assert!(clear.save(&data, &path).is_err());
        assert!(clear.downloads && !clear.visits);
        let (recovery, _) = BrowserData::read_data(&backup).unwrap();
        assert!(recovery.downloads.is_empty());
        assert_eq!(recovery.history.len(), 1);
        assert_eq!(fs::read(&explicit).unwrap(), original_export);
        fs::remove_dir(&path).unwrap();
        assert!(clear.save(&data, &path).unwrap().downloads);
        assert!(!clear.downloads);
        assert!(BrowserData::load(&path).unwrap().downloads.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn history_clear_never_resurrects_deleted_visits_from_automatic_recovery() {
        for recent_backup in [false, true] {
            let root = std::env::temp_dir().join(format!(
                "literust-history-clear-{}",
                crate::profile::unique_id().unwrap()
            ));
            fs::create_dir_all(&root).unwrap();
            let path = root.join("browser-data.json");
            let manual_backup = root.join("explicit-backup.json");
            let migration_archive = root.join("browser-data.pre-v09.json");
            let mut data = BrowserData::default();
            data.tabs[0].navigate("https://deleted.example.test/");
            data.tabs[0].navigate("https://current.example.test/");
            data.record_visit("https://deleted.example.test/", "Deleted visit");
            data.toggle_bookmark("https://kept.example.test/", "Keep this bookmark");
            data.save(&path).unwrap();
            if recent_backup {
                data.save(&path).unwrap();
            }
            assert_eq!(path.with_extension("json.bak").exists(), recent_backup);
            data.backup_metadata(&manual_backup).unwrap();
            fs::copy(&path, &migration_archive).unwrap();
            let explicit_bytes = fs::read(&manual_backup).unwrap();
            let migration_bytes = fs::read(&migration_archive).unwrap();
            data.clear_history();
            data.save_after_history_clear(&path).unwrap();
            fs::write(&path, b"corrupt primary fixture").unwrap();
            let recovered = BrowserData::recover(&path).unwrap();
            // Deliberate user exports and the historical migration archive are
            // not automatic recovery targets and must remain byte-exact.
            let explicit_unchanged = fs::read(&manual_backup).unwrap() == explicit_bytes;
            let archive_unchanged = fs::read(&migration_archive).unwrap() == migration_bytes;
            fs::remove_dir_all(&root).unwrap();
            assert!(recovered.history.is_empty(), "deleted history resurrected from automatic recovery with recent_backup={recent_backup}");
            assert!(recovered.tabs[0].back.is_empty());
            assert!(recovered.tabs[0].forward.is_empty());
            assert_eq!(recovered.tabs[0].url, "https://current.example.test/");
            assert_eq!(recovered.bookmarks.len(), 1);
            assert!(explicit_unchanged && archive_unchanged);
        }
    }

    #[test]
    fn history_clear_reports_automatic_backup_write_failure_before_primary_replacement() {
        let root = std::env::temp_dir().join(format!(
            "literust-history-clear-failure-{}",
            crate::profile::unique_id().unwrap()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("browser-data.json");
        let mut data = BrowserData::default();
        data.record_visit("https://deleted.example.test/", "Deleted visit");
        data.save(&path).unwrap();
        let original = fs::read(&path).unwrap();
        // Directory in place of recovery file makes atomic replacement fail.
        let backup = path.with_extension("json.bak");
        fs::create_dir(&backup).unwrap();
        data.clear_history();
        assert!(data.save_after_history_clear(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_dir(&backup).unwrap();
        data.record_visit("https://new.example.test/", "New visit");
        data.save_after_history_clear(&path).unwrap();
        assert_eq!(BrowserData::read_data(&backup).unwrap().0.history.len(), 1);
        assert_eq!(
            BrowserData::read_data(&backup).unwrap().0.history[0].url,
            "https://new.example.test/"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn disabling_history_keeps_existing_records_without_recording_new_ones() {
        let mut data = BrowserData::default();
        data.record_visit("https://old.example", "old");
        data.browser_settings.history_enabled = false;
        data.record_visit("https://new.example", "new");
        data.update_history_title("https://old.example", "changed while disabled");
        assert_eq!(data.history.len(), 1);
        assert_eq!(data.history[0].title, "old");
    }
    #[test]
    fn settings_roundtrip_and_untrusted_values_are_bounded() {
        let mut data = BrowserData::default();
        data.browser_settings.zoom_percent = 125;
        data.browser_settings.background_links = true;
        data.customization.accent = Some(0x22aaff);
        let copy: BrowserData =
            serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(copy.customization.accent, Some(0x22aaff));
        assert_eq!(copy.browser_settings.zoom_percent, 125);
        assert!(copy.browser_settings.background_links);
        let root = std::env::temp_dir().join(format!("literust-settings-{}", std::process::id()));
        let file = root.join("browser-data.json");
        data.browser_settings.home_url = "https://home.example/".into();
        data.browser_settings.startup = Startup::Home;
        data.save(&file).unwrap();
        let loaded = BrowserData::load(&file).unwrap();
        assert_eq!(loaded.customization.accent, Some(0x22aaff));
        assert_eq!(loaded.browser_settings.zoom_percent, 125);
        assert_eq!(loaded.browser_settings.startup, Startup::Home);
        assert_eq!(loaded.browser_settings.home_url, "https://home.example/");
        assert!(loaded.browser_settings.background_links);
        fs::remove_dir_all(root).unwrap();
        data.customization.accent = Some(u32::MAX);
        data.customization.wallpaper_blur = u8::MAX;
        data.browser_settings.zoom_percent = u16::MAX;
        let clean = data.clean();
        assert_eq!(clean.customization.accent, None);
        assert_eq!(clean.customization.wallpaper_blur, 20);
        assert_eq!(clean.browser_settings.zoom_percent, 200);
    }
}

#[cfg(test)]
mod new_preferences_tests {
    use super::*;
    #[test]
    fn new_preferences_roundtrip_and_bounds() {
        let mut data = BrowserData {
            profile: std::rc::Rc::new(ProfileData {
                account_prompt_seen: true,
                account_prompt_always: true,
                notes: "я".repeat(20_001),
                background_style: BackgroundStyle {
                    mode: 255,
                    color_a: u32::MAX,
                    color_b: 0,
                    angle: u16::MAX,
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        data = data.clean();
        assert_eq!(data.notebook.entries()[0].body.chars().count(), 20_000);
        assert_eq!(
            data.background_style.css(),
            "background:radial-gradient(ellipse at top left,#ffffff,#000000)!important"
        );
        assert_eq!(data.background_style.angle, 360);
        let copy: BrowserData =
            serde_json::from_str(&serde_json::to_string(&data).unwrap()).unwrap();
        assert!(copy.account_prompt_seen && copy.account_prompt_always);
        assert_eq!(copy.notebook, data.notebook);
    }
}

#[cfg(test)]
mod history_tree_in_profile {
    use super::*;
    use serde_json::{json, Value};

    fn rows() -> Value {
        json!({
            "high_water":23,
            "nodes":[
                {"id":18,"parent_id":null,"url":"https://branch.example/a","title":"First","visited_at":51},
                {"id":23,"parent_id":18,"url":"https://branch.example/b","title":"Second","visited_at":52}
            ]
        })
    }

    fn graph(data: &BrowserData) -> Value {
        serde_json::to_value(data).unwrap()["history_tree"].clone()
    }

    fn marker_profile(tree: Option<Value>) -> BrowserData {
        let mut fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/profile-v0.19.0.json")).unwrap();
        fixture["history"] = json!([
            {"url":"https://list.example/1","title":"Chronology 1","visited_at":11},
            {"url":"https://list.example/2","title":"Chronology 2","visited_at":12}
        ]);
        if let Some(tree) = tree {
            fixture["history_tree"] = tree;
        }
        serde_json::from_value(fixture).unwrap()
    }

    #[test]
    fn legacy_chronology_is_independent_and_roundtrips_without_inventing_edges() {
        let old = marker_profile(None).clean();
        let before = serde_json::to_value(&old).unwrap();
        assert_eq!(before["history"].as_array().unwrap().len(), 2);
        assert_eq!(before["history"][0]["title"], "Chronology 1");
        assert_eq!(before["history"][1]["visited_at"], 12);
        assert!(
            before.get("history_tree").is_none(),
            "leave untouched legacy profiles uninflated"
        );
        assert_eq!(old.browser_settings.zoom_percent, 125);
        assert_eq!(old.bookmarks[0].title, "0.19.0 fixture");
        let parsed = marker_profile(Some(rows())).clean();
        let saved = serde_json::to_value(&parsed).unwrap();
        assert_eq!(saved["history"], before["history"]);
        assert_eq!(
            saved["history_tree"],
            rows(),
            "keep known edges, not a reconstruction of chronology"
        );
        let restored: BrowserData = serde_json::from_value(saved).unwrap();
        assert_eq!(graph(&restored), rows());
    }

    #[test]
    fn clearing_shared_profile_and_recovery_keeps_high_water_not_old_nodes() {
        let dir = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("browser-data.json");
        let backup = path.with_extension("json.bak");
        let mut data = marker_profile(Some(rows())).clean();
        let old_peer = data.clone();
        data.save(&path).unwrap();
        data.save(&path).unwrap();
        data.clear_history();
        let mut pending = PendingHistoryClear {
            visits: true,
            ..Default::default()
        };
        assert!(pending.save(&data, &path).unwrap().visits);
        assert!(!pending.visits);
        // Snapshot of another window before replacing its old Rc.
        assert_eq!(graph(&old_peer), rows());
        let mut peer = old_peer;
        peer.profile = data.profile.clone();
        peer.clear_window_history();
        assert!(std::rc::Rc::ptr_eq(&peer.profile, &data.profile));
        for file in [&path, &backup] {
            let saved = BrowserData::read_data(file).unwrap().0;
            assert!(saved.history.is_empty());
            assert_eq!(graph(&saved), json!({"high_water":23,"nodes":[]}));
            assert_eq!(saved.bookmarks[0].title, "0.19.0 fixture");
        }
        fs::write(&path, b"damaged fixture").unwrap();
        let recovered = BrowserData::recover(&path).unwrap();
        assert_eq!(graph(&recovered), graph(&peer));
        assert!(recovered.history.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn malformed_optional_graph_never_rolls_back_current_profile_to_older_backup() {
        let dir = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("browser-data.json");
        let backup = path.with_extension("json.bak");
        let current = marker_profile(None).clean();
        // Simulate the actual sealed wire input, *before* typed deserialization.
        let mut obsolete = current.clone();
        obsolete.bookmarks[0].title = "obsolete backup sentinel".into();
        fs::write(&backup, obsolete.protected_snapshot().unwrap()).unwrap();
        for damaged in [
            Value::Null,
            json!("bad shape"),
            json!({
                "high_water":23, "nodes":[rows()["nodes"][0].clone(), {"id":23,"url":false}]
            }),
        ] {
            let partially_readable = damaged.is_object();
            let mut object = serde_json::to_value(&current).unwrap();
            object["history_tree"] = damaged;
            fs::write(
                &path,
                crate::protected_data::seal(&serde_json::to_vec(&object).unwrap()).unwrap(),
            )
            .unwrap();
            let saved = BrowserData::load(&path).unwrap();
            assert_eq!(saved.bookmarks[0].title, "0.19.0 fixture");
            assert_eq!(saved.browser_settings.zoom_percent, 125);
            assert_eq!(saved.history[1].visited_at, 12);
            let surviving = graph(&saved);
            assert_eq!(
                surviving["nodes"].as_array().unwrap().len(),
                usize::from(partially_readable)
            );
            if partially_readable {
                assert_eq!(surviving["nodes"][0]["id"], 18);
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disabled_or_private_callbacks_cannot_mutate_history_tree() {
        let mut data = marker_profile(None).clean();
        let chronology = serde_json::to_value(&data.history).unwrap();
        let first = data
            .record_tree_visit(false, None, "https://branch.example/a", "first")
            .unwrap();
        let live = data
            .record_tree_visit(false, Some(first), "https://branch.example/b", "second")
            .unwrap();
        assert!(data.update_tree_title(false, first, "updated"));
        let original = graph(&data);
        for (history_enabled, private) in [(true, true), (false, false), (false, true)] {
            data.browser_settings.history_enabled = history_enabled;
            assert!(data
                .record_tree_visit(private, Some(live), "https://unrecorded.example/", "no")
                .is_none());
            assert!(!data.update_tree_title(private, first, "no"));
            assert_eq!(graph(&data), original);
        }
        assert_eq!(serde_json::to_value(&data.history).unwrap(), chronology);
        data.clear_history();
        let mut reopened: BrowserData =
            serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
        reopened.browser_settings.history_enabled = true;
        let new = reopened
            .record_tree_visit(false, None, "https://fresh.example/", "new")
            .unwrap();
        assert!(new > live);
        assert!(!reopened.update_tree_title(false, first, "stale"));
        assert_eq!(reopened.history_tree.nodes()[0].parent_id, None);
    }

    #[test]
    fn outer_limit_prunes_oldest_history_only_to_fit_exact_snapshot() {
        let dir = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("browser-data.json");
        let backup = path.with_extension("json.bak");
        let mut old = marker_profile(None).clean();
        let base_size = serde_json::to_vec(&old).unwrap().len();
        let limit = MAX_BROWSER_DATA_BYTES as usize;
        old.background = "x".repeat(limit - base_size - 8192);
        assert_eq!(serde_json::to_vec(&old).unwrap().len(), limit - 8192);
        old.save(&path).unwrap();
        old.save(&path).unwrap();
        let original_primary = fs::read(&path).unwrap();
        let original_backup = fs::read(&backup).unwrap();
        assert!(original_primary.len() <= limit && original_backup.len() <= limit);
        let mut object = serde_json::to_value(&old).unwrap();
        let url = format!("https://branch.example/{}", "x".repeat(6200));
        let mut tree = rows();
        for n in tree["nodes"].as_array_mut().unwrap() {
            n["url"] = Value::String(url.clone());
        }
        assert!(serde_json::to_vec(&tree).unwrap().len() < 512 * 1024);
        object["history_tree"] = tree;
        let mut candidate: BrowserData = serde_json::from_value(object).unwrap();
        candidate.toggle_bookmark("https://new-bookmark.example/", "new bookmark");
        candidate.record_visit("https://new-history.example/", "new visit");
        let unchanged = serde_json::to_value(&candidate).unwrap();
        let old_peer = candidate.profile.clone();
        let mut pending = PendingHistoryClear::default();
        pending
            .save_fitted(&mut candidate, &path)
            .expect("prune only the oldest graph node and save unrelated edits");
        assert!(!std::rc::Rc::ptr_eq(&candidate.profile, &old_peer));
        assert_eq!(old_peer.history_tree.nodes().len(), 2);
        let fitted = BrowserData::load(&path).unwrap();
        assert_eq!(graph(&candidate), graph(&fitted));
        let fitted_profile = candidate.profile.clone();
        pending.save_fitted(&mut candidate, &path).unwrap();
        assert!(std::rc::Rc::ptr_eq(&candidate.profile, &fitted_profile));
        let stored = serde_json::to_value(&fitted).unwrap();
        assert_eq!(stored["history_tree"]["high_water"], 23);
        assert_eq!(stored["history_tree"]["nodes"][0]["id"], 23);
        assert_eq!(stored["history_tree"]["nodes"][0]["parent_id"], Value::Null);
        assert_eq!(stored["history_tree"]["nodes"].as_array().unwrap().len(), 1);
        assert_eq!(stored["history"], unchanged["history"]);
        assert_eq!(stored["bookmarks"], unchanged["bookmarks"]);
        assert_eq!(stored["background"], unchanged["background"]);
        assert_eq!(fs::read(&backup).unwrap(), original_backup);
        assert!(fs::read(&path).unwrap().len() <= limit);
        candidate.background.push_str(&"x".repeat(16_384));
        let primary_after_success = fs::read(&path).unwrap();
        assert_eq!(
            candidate.save(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(fs::read(&path).unwrap(), primary_after_success);
        assert_eq!(fs::read(&backup).unwrap(), original_backup);
        candidate.background.truncate(old.background.len());
        candidate.clear_history();
        candidate.save_after_history_clear(&path).unwrap();
        let roundtrip = BrowserData::load(&path).unwrap();
        assert_eq!(roundtrip.background, old.background);
        assert_eq!(roundtrip.bookmarks[0].title, "0.19.0 fixture");
        assert_eq!(graph(&roundtrip), json!({"high_water":23,"nodes":[]}));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn fitted_clear_preserves_pending_and_live_graph_on_both_write_failures() {
        let dir = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("browser-data.json");
        let backup = path.with_extension("json.bak");
        let mut candidate = marker_profile(Some(rows())).clean();
        candidate.save(&path).unwrap();
        let primary_before = fs::read(&path).unwrap();
        let old_rc = candidate.profile.clone();
        candidate.background = "x".repeat(
            MAX_BROWSER_DATA_BYTES as usize - serde_json::to_vec(&candidate).unwrap().len() + 8,
        );
        let live = candidate.profile.clone();
        // A standalone graph is small enough. Its two long URLs alone cause
        // the complete snapshot to overflow; reclaim at least one on commit.
        let mut object = serde_json::to_value(&candidate).unwrap();
        for item in object["history_tree"]["nodes"].as_array_mut().unwrap() {
            item["url"] = Value::String(format!("https://branch.example/{}", "z".repeat(6200)));
        }
        // Leave enough room for exactly one node + sealed overhead, not two.
        object["background"] = Value::String("x".repeat(candidate.background.len() - 8192));
        candidate = serde_json::from_value(object).unwrap();
        let proposed = candidate.profile.clone();
        let mut pending = PendingHistoryClear {
            downloads: true,
            ..Default::default()
        };
        fs::create_dir(&backup).unwrap();
        assert!(pending.save_fitted(&mut candidate, &path).is_err());
        assert!(pending.downloads);
        assert!(std::rc::Rc::ptr_eq(&candidate.profile, &proposed));
        assert_eq!(fs::read(&path).unwrap(), primary_before);
        fs::remove_dir(&backup).unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(pending.save_fitted(&mut candidate, &path).is_err());
        assert!(pending.downloads);
        assert!(std::rc::Rc::ptr_eq(&candidate.profile, &proposed));
        assert_eq!(
            BrowserData::read_data(&backup)
                .unwrap()
                .0
                .history_tree
                .nodes()
                .len(),
            1
        );
        fs::remove_dir(&path).unwrap();
        assert!(
            pending
                .save_fitted(&mut candidate, &path)
                .unwrap()
                .downloads
        );
        assert!(!pending.downloads);
        assert!(!std::rc::Rc::ptr_eq(&candidate.profile, &proposed));
        assert_eq!(candidate.history_tree.nodes().len(), 1);
        assert_eq!(old_rc.history_tree.nodes().len(), 2);
        assert_eq!(live.history_tree.nodes().len(), 2);
        for file in [&path, &backup] {
            let restored = BrowserData::read_data(file).unwrap().0;
            assert_eq!(graph(&restored), graph(&candidate));
            assert_eq!(restored.background, candidate.background);
            assert_eq!(restored.history.len(), 2);
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(all(test, windows))]
#[test]
fn history_tree_profile_windows_sealed_overhead_prunes_graph_and_refuses_oversized_base() {
    let root = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
    fs::create_dir_all(&root).unwrap();
    let path = root.join("browser-data.json");
    let backup = path.with_extension("json.bak");
    let mut candidate = BrowserData::default();
    candidate.toggle_bookmark("https://keep.example/", "unchanged");
    candidate.save(&path).unwrap();
    candidate.save(&path).unwrap();
    let backup_bytes = fs::read(&backup).unwrap();
    let id = candidate
        .record_tree_visit(
            false,
            None,
            &format!("https://tree.example/{}", "x".repeat(6200)),
            "branch",
        )
        .unwrap();
    let size = serde_json::to_vec(&candidate).unwrap().len();
    candidate.background = "x".repeat(MAX_BROWSER_DATA_BYTES as usize - size);
    // Plain JSON is admissible; only the actual Windows envelope overflows.
    assert_eq!(
        serde_json::to_vec(&candidate).unwrap().len() as u64,
        MAX_BROWSER_DATA_BYTES
    );
    let mut pending = PendingHistoryClear::default();
    pending.save_fitted(&mut candidate, &path).unwrap();
    assert!(candidate.history_tree.nodes().is_empty());
    assert_eq!(
        serde_json::to_value(&candidate).unwrap()["history_tree"],
        serde_json::json!({"high_water":id,"nodes":[]})
    );
    let primary_bytes = fs::read(&path).unwrap();
    assert!(primary_bytes.len() as u64 <= MAX_BROWSER_DATA_BYTES);
    assert_eq!(
        BrowserData::load(&path).unwrap().background,
        candidate.background
    );
    // The full mandatory base (including the preserved allocator) now exceeds
    // the encrypted cap. There are no remaining graph nodes to reclaim.
    let size = serde_json::to_vec(&candidate).unwrap().len();
    candidate
        .background
        .push_str(&"x".repeat(MAX_BROWSER_DATA_BYTES as usize - size));
    let error = pending
        .save_fitted(&mut candidate, &path)
        .err()
        .expect("account-bound envelope over whole-file cap");
    assert_eq!(
        error.to_string(),
        "Encrypted metadata exceeds profile size limit"
    );
    assert_eq!(fs::read(&path).unwrap(), primary_bytes);
    assert_eq!(fs::read(&backup).unwrap(), backup_bytes);
    assert_eq!(
        BrowserData::load(&path).unwrap().bookmarks[0].title,
        "unchanged"
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
mod explicit_work_persistence_tests {
    use super::*;
    use crate::work_items::WorkData;
    #[test]
    fn explicit_work_update_refuses_total_overflow_without_pruning_history_or_changing_files() {
        let dir = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("work-profile.json");
        let backup = path.with_extension("json.bak");
        let mut original = BrowserData::default();
        original
            .history_tree
            .record(None, "https://fixture.example/a", "A", 1)
            .unwrap();
        let limit = MAX_BROWSER_DATA_BYTES as usize;
        let size = serde_json::to_vec(&original).unwrap().len();
        original.background = "x".repeat(limit - size - 8192);
        original.save(&path).unwrap();
        original.save(&path).unwrap();
        let primary_before = fs::read(&path).unwrap();
        let backup_before = fs::read(&backup).unwrap();
        let live = original.profile.clone();
        let mut candidate = original.clone();
        for i in 0..32 {
            candidate
                .work_items
                .create(WorkData::Task {
                    title: format!("{i} {}", "x".repeat(480)),
                    checklist: vec![],
                })
                .unwrap();
        }
        assert!(serde_json::to_vec(&candidate).unwrap().len() > limit);
        assert!(PendingHistoryClear::default()
            .save_explicit(&candidate, &path)
            .is_err());
        assert_eq!(fs::read(&path).unwrap(), primary_before);
        assert_eq!(fs::read(&backup).unwrap(), backup_before);
        assert_eq!(live.history_tree.nodes().len(), 1);
        assert!(live.work_items.entries().is_empty());
        assert_eq!(candidate.history_tree.nodes().len(), 1);
        // A small independent edit should commit without modifying the graph.
        let mut small = original.clone();
        small
            .work_items
            .create(WorkData::Task {
                title: "one explicit task".into(),
                checklist: vec![],
            })
            .unwrap();
        PendingHistoryClear::default()
            .save_explicit(&small, &path)
            .unwrap();
        let restored = BrowserData::read_data(&path).unwrap().0;
        assert_eq!(restored.work_items, small.work_items);
        assert_eq!(
            serde_json::to_value(&restored.history_tree).unwrap(),
            serde_json::to_value(&original.history_tree).unwrap()
        );
        // A pending history clear needs its own successful backup-first save.
        let pending = PendingHistoryClear {
            visits: true,
            downloads: false,
        };
        let bytes = fs::read(&path).unwrap();
        assert_eq!(
            pending.save_explicit(&small, &path).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_work_identity_cannot_be_reissued_after_profile_save_and_reopen() {
        use crate::work_items::WorkError;
        use serde_json::json;

        let dir = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        fs::create_dir_all(&dir).unwrap();
        let lock = crate::profile::ProfileLock::acquire(&dir).unwrap();
        let path = dir.join("browser-data.json");
        let mut original = BrowserData::default();
        original.record_visit("https://fixture.example/retained", "Retained");
        let task = || WorkData::Task {
            title: "New task".into(),
            checklist: vec![],
        };
        let legacy = serde_json::to_value(&original).unwrap();
        for damaged in [
            json!({"high_water":0}),
            json!({"high_water":0,"entries":null}),
            json!({"high_water":0,"entries":"unreadable"}),
            json!({"high_water":0,"entries":[{"id":u64::MAX}]}),
        ] {
            let mut wire = legacy.clone();
            wire["work_items"] = damaged;
            fs::write(&path, serde_json::to_vec(&wire).unwrap()).unwrap();
            let mut state = BrowserData::load(&path).unwrap();
            assert!(state.work_items.entries().is_empty());
            assert_eq!(state.history[0].title, "Retained");
            assert_eq!(state.work_items.create(task()), Err(WorkError::Exhausted));
            PendingHistoryClear::default()
                .save_explicit(&state, &path)
                .unwrap();
            let mut reopened = BrowserData::load(&path).unwrap();
            assert_eq!(reopened.history[0].title, "Retained");
            assert_eq!(
                reopened.work_items.create(task()),
                Err(WorkError::Exhausted)
            );
        }

        // A missing whole field in a genuinely old profile is still pristine.
        fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let mut state = BrowserData::load(&path).unwrap();
        assert_eq!(state.work_items.create(task()), Ok(1));

        drop(lock);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn optional_work_model_roundtrips_without_displacing_legacy_fields() {
        let old = BrowserData::default();
        let json = serde_json::to_value(&old).unwrap();
        assert!(json.get("work_items").is_none());
        assert!(json.get("task_checkpoints").is_none());
        assert!(json.get("page_evidence").is_none());
        let mut damaged = json.clone();
        damaged["work_items"] = serde_json::json!(["bad optional value"]);
        damaged["task_checkpoints"] = serde_json::json!(["bad optional value"]);
        damaged["page_evidence"] = serde_json::json!(["bad optional value"]);
        let clean: BrowserData = serde_json::from_value(damaged).unwrap();
        assert_eq!(clean.tabs.len(), old.tabs.len());
        assert_eq!(clean.history.len(), old.history.len());
        assert!(clean.work_items.entries().is_empty());
    }
}

#[cfg(test)]
mod history_view_preference_tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn explicit_tree_in_profile_roundtrips_alone_and_legacy_list_stays_compact() {
        let mut data = BrowserData::default();
        data.record_visit("https://fixture.example/legacy", "Old list");
        data.history_tree
            .record(None, "https://fixture.example/a", "A", 1);
        let legacy = to_value(&data).unwrap();
        assert!(legacy.get("history_view_mode").is_none());
        for input in [
            json!("tree"),
            json!("list"),
            json!(null),
            json!(3),
            json!({"unsupported":true}),
        ] {
            let mut wire = legacy.clone();
            wire["history_view_mode"] = input.clone();
            let read: BrowserData = serde_json::from_value(wire).unwrap();
            let mut roundtrip = to_value(&read).unwrap();
            if input == "tree" {
                assert_eq!(
                    roundtrip
                        .as_object_mut()
                        .unwrap()
                        .remove("history_view_mode"),
                    Some(json!("tree"))
                );
            }
            assert_eq!(roundtrip, legacy);
        }
    }

    #[test]
    fn selecting_tree_then_list_survives_reopen_and_private_choices_are_memory_only() {
        let root = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        let path = root.join("browser-data.json");
        let clear = PendingHistoryClear::default();
        let mut normal = BrowserData::default();
        normal.record_visit("https://fixture.example/legacy", "Old list");
        let parent = normal
            .history_tree
            .record(None, "https://fixture.example/a", "A", 1);
        normal
            .history_tree
            .record(parent, "https://fixture.example/b", "B", 2);
        let graph = to_value(&normal.history_tree).unwrap();
        let list = to_value(&normal.history).unwrap();
        normal.save(&path).unwrap();
        for mode in [HistoryViewMode::Tree, HistoryViewMode::List] {
            let mut opened = BrowserData::load(&path).unwrap();
            assert_ne!(opened.history_view_mode, mode);
            opened
                .commit_history_view(
                    mode,
                    HistoryViewStore::Profile {
                        clear: &clear,
                        path: &path,
                    },
                )
                .unwrap();
            let reopened = BrowserData::load(&path).unwrap();
            assert_eq!(reopened.history_view_mode, mode);
            assert_eq!(to_value(&reopened.history_tree).unwrap(), graph);
            assert_eq!(to_value(&reopened.history).unwrap(), list);
            let bytes = fs::read(&path).unwrap();
            let mut private = BrowserData::default();
            assert_eq!(private.history_view_mode, HistoryViewMode::List);
            private
                .commit_history_view(HistoryViewMode::Tree, HistoryViewStore::PrivateSession)
                .unwrap();
            assert_eq!(private.history_view_mode, HistoryViewMode::Tree);
            assert!(private.history.is_empty() && private.history_tree.nodes().is_empty());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refused_mode_writes_preserve_both_live_and_durable_profile_and_graph() {
        let root = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        let path = root.join("browser-data.json");
        let clear = PendingHistoryClear::default();
        let mut data = BrowserData::default();
        data.history_tree
            .record(None, "https://fixture.example/a", "A", 1);
        data.save(&path).unwrap();
        data.save(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        let backup = path.with_extension("json.bak");
        let backup_bytes = fs::read(&backup).unwrap();
        let blocked = path.join("not-a-directory");
        let pending = PendingHistoryClear {
            visits: true,
            downloads: false,
        };
        for (clear, path) in [(&pending, &path), (&clear, &blocked)] {
            let original = data.profile.clone();
            assert!(data
                .commit_history_view(
                    HistoryViewMode::Tree,
                    HistoryViewStore::Profile { clear, path }
                )
                .is_err());
            assert!(std::rc::Rc::ptr_eq(&data.profile, &original));
        }
        let n = serde_json::to_vec(&data).unwrap().len();
        data.background = "x".repeat(MAX_BROWSER_DATA_BYTES as usize - n);
        let original = data.profile.clone();
        assert!(data
            .commit_history_view(
                HistoryViewMode::Tree,
                HistoryViewStore::Profile {
                    clear: &clear,
                    path: &path
                }
            )
            .is_err());
        assert!(std::rc::Rc::ptr_eq(&data.profile, &original));
        assert_eq!(data.history_tree.nodes().len(), 1);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(fs::read(&backup).unwrap(), backup_bytes);
        fs::remove_dir_all(root).unwrap();
    }
}
