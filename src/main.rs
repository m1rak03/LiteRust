//! LiteRust desktop browser shell. Web rendering is handled by Edge WebView2.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use literust_browser::{
    diagnostics, google_passwords, import, layout,
    local_profiles::{self, Catalog, ProfileDetails},
    network_block, notes, omnibox, page_tools, security, split_view, storage, tab_groups,
    tab_resources, vpn, window_session, workspaces,
};
mod browser_diagnostics;
mod browser_resources;
mod browser_suggestions;
#[cfg(windows)]
mod history_observer;
#[cfg(windows)]
mod history_runtime;
use literust_browser::{history_cursor::Intent as NavigationIntent, history_page};
#[cfg(windows)]
mod checkpoint_copy_focus;
#[cfg(windows)]
mod checkpoint_copy_focus_windows;
mod checkpoint_copy_host;
mod checkpoint_return_host;
mod history_mode_host;
#[cfg(windows)]
mod link_menu_probe;
#[cfg(windows)]
mod link_origin_native;
mod navigation_work_ui;
mod office_ui;
mod page_evidence_host;
#[cfg(windows)]
mod pencil_browser_host;
mod smart_close_host;
#[cfg(windows)]
mod split_heading_ui;
mod startup_trace;
#[cfg(windows)]
mod vpn_startup_dialog;
mod window_close_host;
mod work_reminder_host;
use startup_trace::Phase as StartupPhase;
#[cfg(windows)]
mod history_cross_window_self_test;
#[cfg(windows)]
mod history_tree_self_test;
#[cfg(windows)]
mod navigation_workflow_test;
#[cfg(windows)]
mod office_browser_self_test;
#[cfg(windows)]
mod office_dialog_self_test;
#[cfg(windows)]
mod office_pdf_reader;
#[cfg(windows)]
mod office_pdf_reader_self_test;
#[cfg(windows)]
mod office_self_test;
#[cfg(windows)]
mod session_self_test;
#[cfg(windows)]
mod tab_load_benchmark;
#[cfg(windows)]
mod vpn_switch_self_test;
#[cfg(windows)]
mod webview_resources;
#[cfg(windows)]
mod windows_platform;

#[cfg(test)]
use literust_browser::navigation::destination;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use storage::{
    escape_html, valid_web_url, BrowserData, Tab, BOOKMARKS, DOWNLOADS, HISTORY, MAX_TABS, NEW_TAB,
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::{Window, WindowBuilder, WindowId},
};
use wry::{
    dpi::{LogicalPosition, LogicalSize as WebLogicalSize},
    NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, Rect, WebContext,
    WebView, WebViewBuilder,
};
#[cfg(windows)]
use wry::{WebViewBuilderExtWindows, WebViewExtWindows};

const TOOLBAR: &str = include_str!("../ui/toolbar.html");
const LIBRARY: &str = include_str!("../ui/library.html");
const PAGE_ACTIVITY: &str = include_str!("../ui/page-activity.js");
const COSMETIC_FILTER: &str = include_str!("../ui/cosmetic-filter.js");
const APPEARANCE_SCRIPT: &str = include_str!("../ui/appearance.js");
const DOCK: &str = include_str!("../ui/dock.html");
const TOOLBAR_HEIGHT: f64 = 108.0;
const SPLIT_TOOLBAR_HEIGHT: f64 = 64.0;
// All views sharing a WebView2 environment must use identical proxy options,
// including private toolbar/dock views (whose default context is shared).
fn routed_builder(builder: WebViewBuilder<'_>, port: Option<u16>) -> WebViewBuilder<'_> {
    #[cfg(windows)]
    {
        let mut args = String::from("--disable-gpu --site-per-process");
        if let Some(port) = port {
            args.push(' ');
            args.push_str(&vpn::browser_args(port));
        }
        if let Some(fixture) = navigation_workflow_test::live_fixture_browser_args() {
            // Only the validated, empty-profile native acceptance process sets this.
            // Its exact synthetic hostname maps to its owned ephemeral listener.
            assert!(port.is_none(), "Fixture must not use an external proxy");
            args.push(' ');
            args.push_str(fixture);
        }
        builder
            .with_devtools(false)
            .with_additional_browser_args(args)
    }
    #[cfg(not(windows))]
    {
        let _ = port;
        builder
    }
}
#[derive(Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
enum Paper {
    #[default]
    Letter,
    A4,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(default)]
struct PdfLayout {
    paper: Paper,
    landscape: bool,
    scale_percent: u16,
    margin_mm: u8,
}

impl Default for PdfLayout {
    fn default() -> Self {
        Self {
            paper: Paper::Letter,
            landscape: false,
            scale_percent: 100,
            margin_mm: 10,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum UiCommand {
    SaveHome {
        value: literust_browser::home::Dashboard,
    },
    SetSidebar {
        value: layout::Sidebar,
    },
    DockExpanded {
        open: bool,
        #[serde(default)]
        animate: bool,
        #[serde(default)]
        peek: bool,
    },
    ProfileCreate {
        name: String,
    },
    ProfileSwitch {
        id: String,
    },
    ProfileUpdate {
        id: String,
        name: String,
        avatar: String,
    },
    ProfileDelete {
        id: String,
    },
    ProfileRestore {
        id: String,
    },
    ProfilePurge {
        id: String,
    },
    ProfileDetails,
    ProfileBackup,
    WorkspaceCreate {
        name: String,
    },
    WorkspaceSwitch {
        id: workspaces::Id,
    },
    WorkspaceUpdate {
        id: workspaces::Id,
        name: String,
        display: workspaces::Display,
    },
    Shortcut {
        name: String,
    },
    SetShortcuts {
        value: literust_browser::shortcuts::Shortcuts,
    },
    ShortcutRecording {
        active: bool,
    },
    VpnScope {
        system: bool,
    },
    SetCustomIcon {
        target: String,
        value: String,
        #[serde(default)]
        rgba: String,
    },
    SetCustomization {
        value: storage::Customization,
    },
    SetBrowserSettings(storage::BrowserSettingsEdit),
    SetBackground {
        value: String,
    },
    SetSearchEngine {
        engine: literust_browser::navigation::SearchEngine,
    },
    Ready,
    WindowMinimize,
    WindowMaximize,
    WindowClose,
    WindowDrag,
    DockReady,
    ShowTools,
    PageEvidence {
        command: page_evidence_host::Command,
    },
    WorkItemsMutate {
        request: u64,
        mutation: literust_browser::work_center::WorkMutation,
    },
    WorkRemindersDismiss {
        ticket: u64,
    },
    WorkRemindersQuiet {
        ticket: u64,
        quiet: bool,
    },
    GoalEdit {
        request: u64,
        context_key: String,
        edit: literust_browser::goal_session::Edit,
    },
    WorkItemsOpen {
        id: u64,
        revision: u64,
        source_index: Option<usize>,
    },
    CheckpointMutate {
        request: u64,
        mutation: literust_browser::work_center::CheckpointMutation,
        context_key: String,
        preview_key: Option<String>,
    },
    CheckpointReturnTab {
        id: u64,
        tab_index: usize,
        context_key: String,
    },
    TabObservationRefresh {
        key: String,
    },
    CheckpointRefresh {
        key: String,
    },
    CheckpointObserve {
        id: u64,
        tab_index: usize,
        context_key: String,
    },
    CheckpointRestore {
        id: u64,
        context_key: String,
    },
    ShowOffice,
    OfficeCaptureSelection,
    OfficeLoad {
        request: u32,
    },
    OfficeDirty {
        session: String,
        dirty: bool,
    },
    OfficeSheetDirty {
        session: String,
        dirty: bool,
    },
    OfficeAck {
        request: u32,
        session: Option<String>,
        dirty: bool,
        sheet_dirty: bool,
    },
    OfficeDialogClosed {
        expected: literust_browser::office_document::OfficeRevision,
    },
    OfficeNew {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        discard: bool,
    },
    OfficeOpen {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        discard: bool,
    },
    OfficeSave {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        document: literust_browser::office_document::OfficeDocument,
        #[serde(default)]
        save_as: bool,
    },
    OfficePdfOpen {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
    },
    OfficePdfClose,
    OfficeImportDocument {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        document: literust_browser::office_document::OfficeDocument,
        discard: bool,
    },
    OfficeCleanPreview {
        session: String,
        open: bool,
    },
    OfficeCleanExport {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        text: String,
    },
    OfficeExportBegin {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        kind: literust_browser::office_export::ExportKind,
        total_bytes: usize,
    },
    OfficeExportChunk {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        id: String,
        index: u32,
        encoded: String,
    },
    OfficeExportFinish {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        id: String,
    },
    OfficeExportCancel {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
    },
    OfficeSheetSave {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        sheet: literust_browser::office_sheet::Sheet,
    },
    OfficePrepare {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        document: literust_browser::office_document::OfficeDocument,
        layout: literust_browser::office_print::PrintLayout,
    },
    OfficeOutput {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        preview_request: u32,
        pdf: bool,
    },
    DuplicateTab,
    ShowAccounts,
    SetAccountPrompt {
        always: bool,
    },
    OpenAccount {
        provider: String,
    },
    SetBackgroundStyle {
        value: storage::BackgroundStyle,
    },
    NoteCreate,
    NoteEdit {
        id: u64,
        edit: notes::Edit,
    },
    NoteLink {
        id: u64,
        attach: bool,
    },
    NoteRemove {
        id: u64,
    },
    SetHiddenTools {
        tools: Vec<String>,
    },
    TranslateSelection,
    TranslateOpen {
        language: storage::Language,
    },
    SavePage,
    PrintPage,
    PrintNative {
        source: String,
    },
    OpenCertificates,
    PrintPdf {
        source: String,
        header: String,
        footer: String,
        captions: bool,
        backgrounds: bool,
        #[serde(default)]
        layout: PdfLayout,
    },
    HomeSuggest {
        query: String,
        request: u32,
    },
    HomeSearch {
        query: String,
    },
    CancelHomeSuggest {
        request: u32,
    },
    SetOnlineSuggestions {
        enabled: bool,
    },
    Suggest {
        query: String,
        request: u32,
        workspace: workspaces::Id,
    },
    CancelSuggest {
        request: u32,
        workspace: workspaces::Id,
    },
    OmniboxPick {
        target: omnibox::Action,
        workspace: workspaces::Id,
        pane: Option<split_view::Pane>,
    },
    SuggestionPanel {
        rows: u8,
    },
    ShowSettings,
    DefaultBrowserSettings,
    ShowPasswords,
    ShowAbout,
    SavePalette {
        name: String,
        value: Option<storage::Palette>,
    },
    PasswordAutosave {
        enabled: bool,
    },
    ShowSecurity,
    ShowAppearance,
    ShowVpn,
    VpnProbe,
    SetDock {
        position: layout::DockPosition,
    },
    VpnImport {
        value: String,
        #[serde(default)]
        kind: vpn::ImportKind,
        #[serde(default)]
        active_server: Option<usize>,
    },
    VpnApply {
        #[serde(default)]
        system: bool,
        enabled: bool,
        selected: usize,
    },
    GoogleAccountExternal,
    Navigate {
        value: String,
    },
    Back,
    Forward,
    Reload,
    Home,
    NewTab,
    NewWindow,
    NextWindow,
    Split {
        operation: split_view::Operation,
    },
    TabGroup {
        operation: tab_groups::Operation,
    },
    MoveTab {
        source: u64,
        target: u64,
        after: bool,
    },
    SelectTab {
        index: usize,
        tab_id: Option<u64>,
    },
    CloseTab {
        index: usize,
        tab_id: Option<u64>,
    },
    WindowCloseDecision {
        window: String,
        serial: String,
        close: bool,
    },
    SmartCloseDecision {
        window: String,
        serial: String,
        close: bool,
    },
    ToggleBookmark,
    ShowBookmarks,
    ShowHistory,
    ShowDownloads,
    DownloadControl {
        id: u64,
        operation: storage::DownloadAction,
    },
    DownloadFolder {
        id: u64,
    },
    BookmarkUpdate(storage::BookmarkEdit),
    BookmarkRemove {
        url: String,
    },
    BookmarkFolder {
        previous: Option<String>,
        name: Option<String>,
    },
    ClearHistory,
    ExportBookmarks,
    ClearDownloadHistory,
    ImportBookmarks {
        html_base64: String,
    },
    ClearSiteData,
    OpenGooglePasswords,
    OpenYandexSecurity,
    OpenGoogleAccount,
    SetAppearance {
        design: u8,
        theme: u16,
        base_palette: Option<Box<storage::Palette>>,
        #[serde(default)]
        clear_base: bool,
        #[serde(default)]
        reset_colors: bool,
    },
    AppearancePanel {
        open: bool,
        #[serde(default)]
        name: Option<String>,
    },
    DiscardBackground,
    NewPrivateWindow,
    ToggleCosmeticFilter,
    ToggleNetworkBlocking,
    ToggleSiteAdblock,
    CycleMemoryMode,
    ToggleAutoDiscard,
    SetResourceMode {
        mode: tab_resources::Mode,
    },
    SampleResources,
    ReadDiagnostics {
        preview: bool,
    },
    ExportDiagnostics,
    SetBackgroundPolicy {
        policy: tab_resources::BackgroundPolicy,
    },
}

impl std::fmt::Debug for UiCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UiCommand(<redacted>)")
    }
}
#[derive(Debug)]
enum AppEvent {
    CheckpointCopy(literust_browser::checkpoint_copy_protocol::Command),
    #[cfg(windows)]
    ExternalUrl(String),
    InitializePages,
    SuggestionsReady(Vec<String>),
    InternalCommand {
        tab_id: u64,
        generation: u64,
        navigation_serial: u64,
        command: UiCommand,
    },
    HistoryMode(history_mode_host::Request),
    HistoryVisit {
        tab_id: u64,
        generation: u64,
        workspace: workspaces::Id,
        navigation_serial: u64,
        token: u64,
        id: u64,
    },
    #[cfg(windows)]
    NativeHistoryStarted {
        tab_id: u64,
        generation: u64,
        serial: u64,
    },
    #[cfg(windows)]
    NativeHistoryGap {
        tab_id: u64,
        generation: u64,
        serial: u64,
    },
    #[cfg(windows)]
    ObservationInvalidated {
        tab_id: u64,
        generation: u64,
    },
    #[cfg(windows)]
    NativeHistoryTitle {
        tab_id: u64,
        generation: u64,
        update: history_runtime::TitleUpdate,
    },
    #[cfg(windows)]
    NativeHistoryFinished {
        tab_id: u64,
        generation: u64,
        event: history_runtime::Finished,
    },
    Ui(UiCommand),
    #[cfg(windows)]
    PencilCommand(literust_browser::pencil_adapter_state::Command),
    #[cfg(windows)]
    PencilEvent(literust_browser::pencil_adapter::Event),
    #[cfg(windows)]
    NativeLinkSelected(link_origin_native::Selected),
    #[cfg(windows)]
    ConfirmLinkGroup {
        preview: link_origin_native::Preview,
        title: String,
        color: tab_groups::Color,
    },
    #[cfg(windows)]
    HeadingCommand(literust_browser::split_heading_host::Command),
    #[cfg(windows)]
    HeadingReply(split_heading_ui::Reply),
    #[cfg(windows)]
    OfficePdfReaderStatus {
        id: u64,
        status: office_pdf_reader::ReaderStatus,
    },
    #[cfg(windows)]
    OfficePdfReaderTimeout {
        id: u64,
    },
    OfficeCloseChecked {
        window_review: Option<u64>,
        session: String,
        tab: Option<u64>,
        allowed: bool,
    },
    VpnImported(Result<Vec<vpn::Node>, &'static str>),
    VpnProbed(Result<u128, &'static str>),
    ProfilesScanned {
        revision: u64,
        result: std::io::Result<(Catalog, ProfileDetails)>,
    },
    #[cfg(windows)]
    LiveRevisitCdp(page_evidence_host::live_revisit::Reply),
    PageEvidenceCdp {
        nonce: u64,
        stage: page_evidence_host::Stage,
        response: page_evidence_host::Response,
    },
    OfficeSelectionCaptured {
        request: u64,
        document: TranslationDocument,
        evidence: Option<literust_browser::office_capture::Evidence>,
    },
    TranslationSelected {
        document: TranslationDocument,
        request: u64,
        text: Option<String>,
    },
    WindowCloseReading {
        serial: u64,
        site: literust_browser::window_close::Site,
        reading: literust_browser::window_close::Reading,
    },
    SmartCloseAssessed {
        ticket: literust_browser::smart_close::Ticket,
        form: literust_browser::smart_close::Form,
    },
    CheckpointRefreshAssessed {
        request: u64,
        clean: bool,
    },
    CheckpointScroll {
        ticket: literust_browser::checkpoint_scroll::Ticket,
        position: Option<[i32; 2]>,
    },
    ReleaseAssessed {
        request: u64,
        position: Option<[i32; 2]>,
    },
    #[cfg(windows)]
    PageAudioChanged {
        tab_id: u64,
        generation: u64,
    },
    #[cfg(windows)]
    ResourcesMeasured(webview_resources::Sample),
    #[cfg(windows)]
    SavePageFinished {
        saved: bool,
        cancelled: bool,
    },
    #[cfg(windows)]
    OfficePreviewReady {
        request: u32,
        revision: literust_browser::office_document::OfficeRevision,
    },
    #[cfg(windows)]
    OfficePreviewVerified {
        request: u32,
        revision: literust_browser::office_document::OfficeRevision,
    },
    #[cfg(windows)]
    OfficePreviewTimeout {
        request: u32,
        revision: literust_browser::office_document::OfficeRevision,
    },
    #[cfg(windows)]
    OfficePdfFinished {
        request: u32,
        success: bool,
    },
    #[cfg(windows)]
    PdfFinished {
        path: PathBuf,
        success: bool,
    },
    #[cfg(windows)]
    PageFocused {
        tab_id: u64,
        generation: u64,
    },
    Page {
        tab_id: u64,
        generation: u64,
        url: String,
        loading: bool,
    },
    Title {
        tab_id: u64,
        generation: u64,
        title: String,
    },
    Popup {
        tab_id: u64,
        generation: u64,
        url: String,
    },
    DownloadStarted {
        id: u64,
        url: String,
        file: String,
    },
    DownloadState {
        id: u64,
        file: PathBuf,
        status: storage::DownloadStatus,
        progress: storage::DownloadProgress,
    },
    #[cfg(windows)]
    DownloadBytesChanged,
    #[cfg(windows)]
    DownloadLimit,
}

#[derive(Debug)]
enum WindowMessage {
    Browser { window: WindowId, event: AppEvent },
}

#[derive(Clone)]
struct BrowserProxy {
    window: WindowId,
    event_loop: EventLoopProxy<WindowMessage>,
}

impl BrowserProxy {
    fn send_event(&self, event: AppEvent) -> bool {
        self.event_loop
            .send_event(WindowMessage::Browser {
                window: self.window,
                event,
            })
            .is_ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
struct TranslationDocument {
    tab: u64,
    view: u64,
    navigation: u64,
}

#[derive(Serialize)]
struct ToolbarState<'a> {
    #[cfg(windows)]
    pencil_toolbar: Option<literust_browser::pencil_adapter_state::Model>,
    goal_summary: Option<literust_browser::goal_session::Summary<'a>>,
    #[cfg(windows)]
    heading_sync: literust_browser::split_heading_host::ToolbarState,
    settings_tab: bool,
    password_autosave: bool,
    base_palette: &'a Option<storage::Palette>,
    saved_palettes: &'a std::collections::BTreeMap<String, storage::Palette>,
    service_panel: Option<&'static str>,
    print_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkpoint_return: Option<checkpoint_return_host::Card<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkpoint_copied_context: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tab_observation: Option<checkpoint_return_host::TabObservation>,
    sidebar: &'a layout::Sidebar,
    local_profiles: Catalog,
    profile_details: Option<&'a ProfileDetails>,
    profile_scan_pending: bool,
    current_profile: &'a str,
    workspaces: Vec<WorkspaceSummary<'a>>,
    current_workspace: workspaces::Id,
    maximized: bool,
    shortcuts: &'a literust_browser::shortcuts::Shortcuts,
    shortcut_catalog: &'a [(&'static str, String, &'static str)],
    background_style: storage::BackgroundStyle,
    account_prompt_always: bool,
    hidden_tools: &'a [String],
    customization: storage::Customization,
    browser_settings: storage::BrowserSettings,
    search_engine: literust_browser::navigation::SearchEngine,
    online_suggestions: bool,
    tabs: Vec<TabSummary<'a>>,
    tab_groups: &'a [tab_groups::TabGroup],
    split: Option<SplitSummary<'a>>,
    appearance: storage::Appearance,
    dock_position: layout::DockPosition,
    vpn_enabled: bool,
    vpn_system_scope: bool,
    vpn_system_running: bool,
    vpn_running: bool,
    vpn_nodes: Vec<&'a str>,
    vpn_details: Vec<String>,
    vpn_probe: &'a str,
    vpn_probing: bool,
    vpn_selected: usize,
    vpn_importing: bool,
    active: usize,
    url: &'a str,
    loading: bool,
    translation_document: Option<TranslationDocument>,
    bookmarked: bool,
    bookmarks: usize,
    history: usize,
    downloads: usize,
    can_back: bool,
    can_forward: bool,
    live_ids: Vec<u64>,
    private_mode: bool,
    cosmetic_filter: bool,
    network_blocking: bool,
    site_host: Option<String>,
    site_adblock_exception: bool,
    live_tab_budget: u8,
    resource_mode: tab_resources::Mode,
    background_policy: tab_resources::BackgroundPolicy,
    url_warning: Option<String>,
    auto_discard: bool,
}

#[derive(Serialize)]
struct WorkspaceSummary<'a> {
    id: workspaces::Id,
    name: &'a str,
    display: &'a workspaces::Display,
}

#[derive(Serialize)]
struct TabSummary<'a> {
    goal_marked: bool,
    #[cfg(windows)]
    #[serde(skip_serializing_if = "Option::is_none")]
    link_group: Option<link_origin_native::Preview>,
    id: u64,
    group: Option<u32>,
    title: &'a str,
    icon: &'static str,
    split_eligible: bool,
}

#[derive(Serialize)]
struct SplitSummary<'a> {
    #[serde(flatten)]
    layout: split_view::SplitView,
    urls: [&'a str; 2],
    warnings: [Option<String>; 2],
}

struct LivePage {
    #[cfg(windows)]
    pencil_owner: literust_browser::pencil_adapter::PageRevocation,
    workspace: workspaces::Id,
    allow_internal_navigation: std::rc::Rc<std::cell::Cell<bool>>,
    pending_html_navigation: std::rc::Rc<std::cell::Cell<bool>>,
    downloads: std::rc::Rc<std::cell::Cell<usize>>,
    #[cfg(windows)]
    printing: std::rc::Rc<std::cell::Cell<bool>>,
    #[cfg(windows)]
    _link_menu: Option<link_origin_native::Guard>,
    // Both observers detach before the owning WebView is closed.
    #[cfg(windows)]
    _history_source: Option<history_runtime::SourceGuard>,
    #[cfg(windows)]
    _history_observer: Option<history_observer::Observer>,
    #[cfg(windows)]
    history: std::rc::Rc<std::cell::RefCell<history_runtime::Runtime>>,
    history_shell: std::rc::Rc<std::cell::Cell<Option<u64>>>,
    history_shell_delivered: std::rc::Rc<std::cell::Cell<Option<u64>>>,
    view: WebView,
    last_used: u64,
    last_visible: std::time::Instant,
    generation: u64,
    navigation_serial: std::rc::Rc<std::cell::Cell<u64>>,
    #[cfg(windows)]
    idle_hint_approved: Option<bool>,
    #[cfg(windows)]
    memory_hint_low: bool,
    loading: bool,
    foreground: bool,
}

impl LivePage {
    fn busy(&self) -> bool {
        self.downloads.get() > 0 || self.printing()
    }

    fn printing(&self) -> bool {
        #[cfg(windows)]
        {
            self.printing.get()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

struct DrawerAnimation {
    from: f64,
    started: std::time::Instant,
}

// Native window handles can be reused after closure. A process-local instance
// prevents a delayed print IPC from matching another window with the same tabs.
fn next_print_window_instance() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

struct Browser {
    #[cfg(windows)]
    pencil_window: std::cell::RefCell<pencil_browser_host::State>,
    #[cfg(windows)]
    link_origin: link_origin_native::State,
    print_window_instance: u64,
    #[cfg(windows)]
    heading_sync: split_heading_ui::State,
    smart_close: smart_close_host::State,
    window_close: window_close_host::State,
    dock_animation: Option<DrawerAnimation>,
    dock_width: std::cell::Cell<f64>,
    dock_expanded: bool,
    dock_peek: bool,
    suggestion_rows: u8,
    suggestions: browser_suggestions::Requests,
    panel: Option<String>,
    history_mode_request: Option<history_mode_host::Request>,
    navigation_work: navigation_work_ui::State,
    checkpoint_return: checkpoint_return_host::State,
    work_reminders: work_reminder_host::State,
    page_evidence_host: page_evidence_host::State,
    dock_state_cache: std::cell::RefCell<String>,
    toolbar_state_cache: std::cell::RefCell<String>,
    local_profiles: Catalog,
    profile_details: Option<ProfileDetails>,
    profile_revision: u64,
    profile_scan_pending: bool,
    shortcuts: std::rc::Rc<std::cell::RefCell<literust_browser::shortcuts::Runtime>>,
    closed_tabs: HashMap<workspaces::Id, Vec<String>>,
    attached_workspaces: HashSet<workspaces::Id>,
    workspace_request: Option<workspaces::Id>,
    system_vpn_active: bool,
    app_icon_applied: bool,
    // Drop child controllers before the context and native parent window.
    office: office_ui::State,
    pages: HashMap<u64, LivePage>,
    toolbar: WebView,
    dock: WebView,
    #[cfg(windows)]
    page_environment:
        Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment>,
    context: Option<WebContext>,
    window: Window,
    vpn_vault: std::rc::Rc<vpn::Vault>,
    vpn_port: Option<u16>,
    vpn_running: bool,
    vpn_importing: bool,
    vpn_probe: String,
    vpn_probing: bool,
    restart_requested: bool,
    #[cfg(windows)]
    vpn_hot_request: Option<vpn::Vault>,
    data: BrowserData,
    ui_language: storage::Language,
    shortcut_catalog: Vec<(&'static str, String, &'static str)>,
    dirty: std::cell::Cell<bool>,
    resources: browser_resources::Controller,
    note_cache: std::cell::RefCell<Option<notes::Notebook>>,
    note_save_at: Option<std::time::Instant>,
    translation_request: u64,
    translation_selection: Option<(TranslationDocument, String)>,
    backup_requested: bool,
    shared_home_changed: bool,
    new_window_requested: bool,
    next_window_requested: bool,
    proxy: BrowserProxy,
    private_mode: bool,
    #[cfg(windows)]
    downloads: windows_platform::Downloads,
    next_tab_id: u64,
    next_generation: u64,
    fresh_history_tabs: HashSet<u64>,
    usage_clock: u64,
    close_requested: bool,
    #[cfg(windows)]
    vpn_clipped: std::cell::Cell<bool>,
    appearance_open: bool,
    account_prompt_checked: bool,
    initial_page_pending: bool,
    first_document: Option<(u64, u64)>,
    diagnostic_preview: Option<String>,
    ready: bool,
}

impl Browser {
    #[allow(clippy::too_many_arguments)]
    fn new(
        window: Window,
        toolbar: WebView,
        dock: WebView,
        context: Option<WebContext>,
        data: BrowserData,
        proxy: BrowserProxy,
        private_mode: bool,
        local_profiles: Catalog,
        #[cfg(windows)] downloads: windows_platform::Downloads,
    ) -> Self {
        let next_tab_id = data
            .tabs
            .iter()
            .map(|tab| tab.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .max(1);
        Self {
            #[cfg(windows)]
            link_origin: Default::default(),
            office: Default::default(),
            print_window_instance: next_print_window_instance(),
            #[cfg(windows)]
            heading_sync: Default::default(),
            smart_close: Default::default(),
            window_close: Default::default(),
            dock_animation: None,
            dock_width: std::cell::Cell::new(54.0),
            dock_expanded: false,
            dock_peek: false,
            suggestion_rows: 0,
            suggestions: Default::default(),
            panel: None,
            history_mode_request: None,
            navigation_work: Default::default(),
            checkpoint_return: Default::default(),
            work_reminders: Default::default(),
            page_evidence_host: Default::default(),
            #[cfg(windows)]
            pencil_window: Default::default(),
            dock_state_cache: std::cell::RefCell::new(String::new()),
            toolbar_state_cache: Default::default(),
            local_profiles,
            profile_details: None,
            profile_revision: 0,
            profile_scan_pending: false,
            shortcuts: std::rc::Rc::new(std::cell::RefCell::new(
                literust_browser::shortcuts::Runtime {
                    bindings: data.shortcuts.clone(),
                    recording: false,
                },
            )),
            closed_tabs: HashMap::new(),
            attached_workspaces: HashSet::from([data.workspace.current.unwrap_or(0)]),
            workspace_request: None,
            app_icon_applied: false,
            system_vpn_active: false,
            window,
            toolbar,
            dock,
            vpn_vault: Default::default(),
            vpn_port: None,
            vpn_running: false,
            vpn_importing: false,
            vpn_probe: String::new(),
            vpn_probing: false,
            restart_requested: false,
            #[cfg(windows)]
            vpn_hot_request: None,
            context,
            #[cfg(windows)]
            page_environment: None,
            pages: HashMap::new(),
            ui_language: data.browser_settings.language,
            shortcut_catalog: literust_browser::shortcuts::ACTIONS
                .iter()
                .map(|&(id, label, keys)| {
                    (
                        id,
                        literust_browser::i18n::template(label, data.browser_settings.language),
                        keys,
                    )
                })
                .collect(),
            data,
            dirty: std::cell::Cell::new(false),
            resources: Default::default(),
            note_cache: Default::default(),
            note_save_at: None,
            translation_request: 0,
            translation_selection: None,
            backup_requested: false,
            shared_home_changed: false,
            new_window_requested: false,
            next_window_requested: false,
            proxy,
            private_mode,
            #[cfg(windows)]
            downloads,
            next_tab_id,
            next_generation: 1,
            fresh_history_tabs: HashSet::new(),
            usage_clock: 0,
            close_requested: false,
            #[cfg(windows)]
            vpn_clipped: Default::default(),
            appearance_open: false,
            account_prompt_checked: false,
            initial_page_pending: true,
            first_document: None,
            diagnostic_preview: None,
            ready: false,
        }
    }

    fn run_shortcut(&mut self, name: &str) {
        if !literust_browser::shortcuts::ACTIONS
            .iter()
            .any(|(id, _, _)| *id == name)
        {
            return;
        }
        startup_log(&format!("Shortcut dispatched: {name}"));
        let command = match name {
            "new_tab" => UiCommand::NewTab,
            "new_window" => UiCommand::NewWindow,
            "close_tab" => UiCommand::CloseTab {
                index: self.data.active,
                tab_id: None,
            },
            "next_tab" => UiCommand::SelectTab {
                index: (self.data.active + 1) % self.data.tabs.len(),
                tab_id: None,
            },
            "previous_tab" => UiCommand::SelectTab {
                index: (self.data.active + self.data.tabs.len() - 1) % self.data.tabs.len(),
                tab_id: None,
            },
            "reload" => UiCommand::Reload,
            "back" => UiCommand::Back,
            "forward" => UiCommand::Forward,
            "home" => UiCommand::Home,
            "private_window" => UiCommand::NewPrivateWindow,
            "bookmark" => UiCommand::ToggleBookmark,
            "bookmarks" => UiCommand::ShowBookmarks,
            "history" => UiCommand::ShowHistory,
            "downloads" => UiCommand::ShowDownloads,
            "print" => UiCommand::PrintPage,
            "settings" => UiCommand::ShowSettings,
            "vpn" => UiCommand::ShowVpn,
            "tools" => UiCommand::ShowTools,
            "accounts" => UiCommand::ShowAccounts,
            "duplicate" => UiCommand::DuplicateTab,
            "address" => {
                let _ = self.toolbar.focus();
                let _ = self
                    .toolbar
                    .evaluate_script("window.openPanel?.(null);window.focusAddress?.();");
                return;
            }
            "reopen_tab" => {
                let workspace = self.workspace_id();
                if let Some(url) = self
                    .closed_tabs
                    .get(&workspace)
                    .and_then(|stack| stack.last())
                    .cloned()
                {
                    let before = self.data.tabs.len();
                    self.new_tab(Some(&url));
                    if self.data.tabs.len() > before {
                        // A full window or a rejected URL must not consume the undo entry.
                        if let Some(stack) = self.closed_tabs.get_mut(&workspace) {
                            stack.pop();
                        }
                        self.handle(UiCommand::SelectTab {
                            index: self.data.tabs.len() - 1,
                            tab_id: None,
                        });
                    }
                }
                return;
            }
            "zoom_in" | "zoom_out" | "zoom_reset" => {
                let current = self.data.browser_settings.zoom_percent;
                let value = match name {
                    "zoom_in" => current.saturating_add(10).min(200),
                    "zoom_out" => current.saturating_sub(10).max(50),
                    _ => 100,
                };
                self.data.browser_settings.zoom_percent = value;
                self.apply_page_zoom();
                self.persist();
                self.sync_toolbar();
                return;
            }
            "find" => {
                #[cfg(windows)]
                if let Some(page) = self.pages.get(&self.active_id()) {
                    if windows_platform::find(&page.view).is_err() {
                        self.notice_localized(
                            "Поиск требует обновления Microsoft WebView2 Runtime.",
                        );
                    }
                }
                return;
            }
            _ => {
                if let Some(number) = name
                    .strip_prefix("tab_")
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| (1..=9).contains(n))
                {
                    let index = if number == 9 {
                        self.data.tabs.len() - 1
                    } else {
                        number - 1
                    };
                    self.handle(UiCommand::SelectTab {
                        index,
                        tab_id: None,
                    });
                }
                return;
            }
        };
        self.handle(command);
    }

    fn update_profiles(&mut self, result: std::io::Result<Catalog>) {
        match result {
            Ok(catalog) => {
                self.local_profiles = catalog;
                self.invalidate_profile_details();
            }
            Err(error) => self.notice_localized(&error.to_string()),
        }
    }

    fn invalidate_profile_details(&mut self) {
        self.profile_revision = self.profile_revision.wrapping_add(1);
        self.profile_details = None;
        self.scan_profiles();
        self.sync_toolbar();
    }

    fn scan_profiles(&mut self) {
        if self.private_mode || self.profile_scan_pending {
            return;
        }
        let revision = self.profile_revision;
        let proxy = self.proxy.clone();
        self.profile_scan_pending = true;
        self.sync_toolbar();
        std::thread::spawn(move || {
            let base = app_root();
            let result = Catalog::load(&base).and_then(|catalog| {
                let details = catalog.details(&base)?;
                Ok((catalog, details))
            });
            let _ = proxy.send_event(AppEvent::ProfilesScanned { revision, result });
        });
    }

    fn on_profiles_scanned(
        &mut self,
        revision: u64,
        result: std::io::Result<(Catalog, ProfileDetails)>,
    ) {
        self.profile_scan_pending = false;
        if revision != self.profile_revision {
            self.scan_profiles();
            return;
        }
        match result {
            Ok((catalog, details)) => {
                self.local_profiles = catalog;
                self.profile_details = Some(details);
            }
            Err(error) => self.notice_localized(&error.to_string()),
        }
        self.sync_toolbar();
    }

    fn write_profile_backup(&self, snapshot: &BrowserData) {
        if self.private_mode {
            return;
        }
        let path = profile_root().join("Backups");
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path = path.join(format!("browser-data-{timestamp}.json"));
        match fs::create_dir_all(path.parent().expect("backup directory"))
            .and_then(|()| snapshot.backup_metadata(&path))
        {
            Ok(()) => self.notice(&format!(
                "{}: {}",
                self.ui_language
                    .pick("Резервная копия сохранена", "Backup saved"),
                path.display()
            )),
            Err(error) => self.notice(&format!(
                "{}: {error}",
                self.ui_language.pick(
                    "Не удалось создать резервную копию",
                    "Unable to create backup"
                )
            )),
        }
    }

    fn system_vpn_running(&self) -> bool {
        self.system_vpn_active
    }

    fn refresh_newtabs(&mut self) {
        // Presentation updates are non-destructive; a Home editor can be open
        // in either Split pane, in another tab, or parked in a workspace.
        let script = literust_browser::newtab::presentation_script(&self.data, self.ui_language);
        for &id in self.pages.keys() {
            self.sync_home_presentation_page(id, &script);
        }
        self.sync_workspace_style();
        // Icons/profile avatar and other full-template changes are refreshed
        // through a guarded release of hidden clean Home documents only.
        self.schedule_home_refresh();
    }
    fn sync_home_presentation_page(&self, id: u64, script: &str) {
        if let Some(page) = self.pages.get(&id).filter(|page| {
            page.allow_internal_navigation.get()
                && self
                    .data
                    .tab_in_workspace(page.workspace, id)
                    .is_some_and(|tab| tab.url == NEW_TAB)
        }) {
            let _ = page.view.evaluate_script(script);
        }
    }
    fn sync_icons(&self) {
        if let Ok(json) = serde_json::to_string(&self.data.custom_icons) {
            let script = format!("window.setCustomIcons?.({json});");
            let _ = self.toolbar.evaluate_script(&script);
            let _ = self.dock.evaluate_script(&script);
        }
    }
    fn update_app_icon(&self) {
        use base64::Engine;
        let rgba = base64::engine::general_purpose::STANDARD
            .decode(&self.data.app_icon_rgba)
            .ok();
        self.window.set_window_icon(
            rgba.and_then(|bytes| tao::window::Icon::from_rgba(bytes, 64, 64).ok())
                .or_else(|| {
                    tao::window::Icon::from_rgba(
                        include_bytes!("../packaging/default-icon.rgba").to_vec(),
                        64,
                        64,
                    )
                    .ok()
                }),
        );
        #[cfg(windows)]
        if !self.private_mode {
            let root = profile_root();
            let icon = root.join("custom.ico");
            let icon_path = if let Some(bytes) = self
                .data
                .custom_icons
                .get("app")
                .and_then(|value| literust_browser::icons::ico(value))
            {
                if fs::write(&icon, bytes).is_err() {
                    return;
                }
                icon
            } else {
                let _ = fs::remove_file(&icon);
                match std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|p| p.join("literust.ico")))
                {
                    Some(p) => p,
                    None => return,
                }
            };
            // Fixed script; user-supplied image bytes never become shell code.
            let script = r#"$s=New-Object -ComObject WScript.Shell;foreach($p in @((Join-Path ([Environment]::GetFolderPath('Desktop')) 'LiteRust.lnk'),(Join-Path ([Environment]::GetFolderPath('Programs')) 'LiteRust/LiteRust.lnk'))){if(Test-Path $p){$l=$s.CreateShortcut($p);if($l.TargetPath -eq $env:LITERUST_EXE){$l.IconLocation=$env:LITERUST_ICON;$l.Save()}}}"#;
            use std::os::windows::process::CommandExt;
            let Ok(powershell) =
                security::windows_system_binary("WindowsPowerShell/v1.0/powershell.exe")
            else {
                return;
            };
            let _ = Command::new(powershell)
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .env("LITERUST_ICON", icon_path)
                .env("LITERUST_EXE", std::env::current_exe().unwrap_or_default())
                .creation_flags(0x08000000)
                .spawn();
        }
    }

    fn persist(&self) {
        if !self.private_mode {
            self.dirty.set(true);
        }
    }

    fn session(&self) -> window_session::WindowSession {
        let size = self.window.inner_size();
        let placement = self
            .window
            .outer_position()
            .ok()
            .filter(|_| !self.window.is_minimized())
            .and_then(|p| {
                let current = window_session::Placement {
                    x: p.x,
                    y: p.y,
                    width: size.width,
                    height: size.height,
                    maximized: self.window.is_maximized(),
                };
                current.valid().then_some(current)
            });
        window_session::WindowSession {
            tabs: self.data.tabs.clone(),
            tab_groups: self.data.tab_groups.clone(),
            split: self.data.split,
            active: self.data.active,
            placement: placement.or(self.data.placement),
            workspace: self.data.workspace.clone(),
        }
    }

    fn apply_page_zoom(&self) {
        #[cfg(windows)]
        self.pencil_boundary();
        let zoom = f64::from(self.data.browser_settings.zoom_percent) / 100.0;
        for page in self.pages.values() {
            let _ = page.view.zoom(zoom);
        }
    }

    fn use_shared_profile(&mut self, profile: std::rc::Rc<storage::ProfileData>) {
        #[cfg(windows)]
        self.pencil_boundary();
        // Record a real shared checkpoint revision boundary, including any
        // later return to a previous cloned store. The copied destination
        // card is independent; only pending review/restore is revoked.
        if self.data.task_checkpoints.copy_revision() != profile.task_checkpoints.copy_revision() {
            self.copy_panel_boundary();
        }
        let zoom_changed =
            profile.browser_settings.zoom_percent != self.data.browser_settings.zoom_percent;
        let rules_changed = profile.network_blocking != self.data.network_blocking
            || profile.adblock_exceptions != self.data.adblock_exceptions;
        let icon_changed = profile.custom_icons != self.data.custom_icons;
        let next_customization = profile.customization;
        let old_customization = self.data.customization;
        let home_markup_changed = icon_changed
            || profile.background != self.data.background
            || profile.background_style != self.data.background_style
            || profile.search_engine != self.data.search_engine
            || storage::Customization {
                accent: next_customization.accent,
                background_color: next_customization.background_color,
                palette: next_customization.palette,
                ..old_customization
            } != next_customization;
        let sidebar_changed = profile.dock_position != self.data.dock_position
            || profile.sidebar.width != self.data.sidebar.width
            || profile.sidebar.mode != self.data.sidebar.mode;
        let theme_changed = profile.appearance != self.data.appearance;
        let old_customization = self.data.display_customization();
        if profile.shortcuts.0 != self.data.shortcuts.0 {
            self.shortcuts.borrow_mut().bindings = profile.shortcuts.clone();
        }
        let policy_changed = self.data.background_policy != profile.background_policy;
        let suggestions_changed = profile.search_engine != self.data.search_engine
            || profile.online_suggestions != self.data.online_suggestions;
        let old_mode = self.resource_mode();
        let history_changed =
            self.data.browser_settings.history_enabled != profile.browser_settings.history_enabled;
        self.data.profile = profile;
        if history_changed {
            self.invalidate_history_runtime();
        }
        if suggestions_changed {
            self.cancel_all_suggestions();
        }
        if policy_changed || old_mode != self.resource_mode() {
            self.background_policy_changed();
        }
        if zoom_changed {
            self.apply_page_zoom();
        }
        if theme_changed {
            let appearance = serde_json::to_string(&self.data.appearance).unwrap_or_default();
            for tab in self
                .data
                .tabs
                .iter()
                .filter(|tab| tab.url.starts_with("literust://"))
            {
                if let Some(page) = self.pages.get(&tab.id) {
                    let _ = page
                        .view
                        .evaluate_script(&format!("window.applyAppearance?.({appearance});"));
                }
            }
        }
        let new_customization = self.data.display_customization();
        if old_customization != new_customization {
            self.sync_workspace_style();
        }
        if rules_changed {
            self.update_filter_for_live_pages();
        }
        if icon_changed {
            self.sync_icons();
        }
        if home_markup_changed {
            self.refresh_newtabs();
        }
        if sidebar_changed {
            self.dock_animation = None;
            self.dock_expanded = false;
            self.dock_peek = false;
            self.resize();
        }
        self.enforce_page_budget();
    }

    fn sync_home(&self, persisted: bool) {
        let Some(value) = self.data.active_home() else {
            return;
        };
        let json = literust_browser::home::script_json(value);
        for tab in self.data.tabs.iter().filter(|tab| tab.url == NEW_TAB) {
            if let Some(page) = self.pages.get(&tab.id).filter(|page| {
                page.workspace == self.workspace_id() && page.allow_internal_navigation.get()
            }) {
                let _ = page
                    .view
                    .evaluate_script(&format!("if(location.href==='about:blank'||location.href.startsWith('data:text/html'))window.homeSync?.({json},{persisted});"));
            }
        }
    }

    fn tab_selection_matches(&self, index: usize, id: Option<u64>) -> bool {
        self.data
            .tabs
            .get(index)
            .is_some_and(|tab| id.is_none_or(|id| id == tab.id))
    }

    fn workspace_id(&self) -> workspaces::Id {
        self.data.workspace.current.unwrap_or(0)
    }

    fn retained_workspace_mut(
        &mut self,
        id: workspaces::Id,
    ) -> Option<&mut workspaces::TabSession> {
        if !self.attached_workspaces.contains(&id) || id == self.workspace_id() {
            return None;
        }
        if id == 0 {
            return self.data.workspace.ordinary.as_mut();
        }
        self.data
            .workspaces
            .get_mut(id)?
            .session
            .as_mut()
            .map(std::rc::Rc::make_mut)
    }

    fn select_workspace(&mut self, id: workspaces::Id) {
        #[cfg(windows)]
        self.pencil_boundary();
        #[cfg(windows)]
        if id != self.workspace_id() {
            self.cancel_live_revisit();
            self.heading_boundary();
        }
        let previous = self.workspace_id();
        if id == previous {
            return;
        }
        if self.office.blocked() {
            self.notice(self.ui_language.pick(
                "Сохраните или отмените правки в офисном центре перед сменой пространства.",
                "Save or discard Office edits before switching workspaces.",
            ));
            return;
        }
        let mut session = if id == 0 {
            self.data.workspace.ordinary.take().unwrap_or_default()
        } else {
            let Some(space) = self.data.workspaces.get_mut(id) else {
                return;
            };
            space
                .session
                .take()
                .map(std::rc::Rc::unwrap_or_clone)
                .unwrap_or_default()
        };
        if self.attached_workspaces.insert(id) || session.tabs.is_empty() {
            session.clean();
            session.assign_ids(&mut self.next_tab_id);
        }
        self.office_reset();
        #[cfg(windows)]
        self.link_origin.boundary();
        let outgoing = self.data.exchange_tab_session(session);
        if previous == 0 {
            self.data.workspace.ordinary = Some(outgoing);
        } else if let Some(space) = self.data.workspaces.get_mut(previous) {
            space.session = Some(std::rc::Rc::new(outgoing));
        }
        self.data.workspace.current = (id != 0).then_some(id);
        self.appearance_open = false;
        self.panel = None;
        self.suggestion_rows = 0;
        // A workspace change replaces the tab strip and omnibox context.
        let _ = self.toolbar.evaluate_script("window.workspaceChanged?.();");
        self.show_active();
        self.sync_workspace_style();
        self.sync_home(false);
        self.enforce_page_budget();
        self.sync_toolbar();
        self.persist();
    }

    fn sync_workspace_style(&self) {
        let settings =
            serde_json::to_string(&self.data.display_customization()).unwrap_or_default();
        for tab in self
            .data
            .tabs
            .iter()
            .filter(|tab| tab.url.starts_with("literust://"))
        {
            if let Some(page) = self
                .pages
                .get(&tab.id)
                .filter(|page| page.allow_internal_navigation.get())
            {
                let _ = page
                    .view
                    .evaluate_script(&format!("window.applyCustomization?.({settings});"));
            }
        }
    }

    fn tab_for_page_mut(&mut self, tab_id: u64) -> Option<&mut Tab> {
        let id = self.pages.get(&tab_id)?.workspace;
        let tabs = if id == self.workspace_id() {
            &mut self.data.tabs
        } else {
            &mut self.retained_workspace_mut(id)?.tabs
        };
        tabs.iter_mut().find(|tab| tab.id == tab_id)
    }

    fn page_popup(&mut self, tab_id: u64, generation: u64, url: &str) {
        let Some(page) = self
            .pages
            .get(&tab_id)
            .filter(|page| page.generation == generation)
        else {
            return;
        };
        if page.workspace == self.workspace_id() {
            self.new_tab(Some(url));
            return;
        }
        let id = page.workspace;
        let tab_id = self.next_tab_id;
        if !valid_web_url(url) {
            return;
        }
        if let Some(session) = self
            .retained_workspace_mut(id)
            .filter(|session| session.tabs.len() < MAX_TABS)
        {
            let mut tab = Tab::web(url);
            tab.id = tab_id;
            session.tabs.push(tab);
            self.next_tab_id += 1;
            self.persist();
        }
    }

    fn active_id(&self) -> u64 {
        self.data.tabs[self.data.active].id
    }
    fn current_url(&self) -> &str {
        &self.data.tabs[self.data.active].url
    }

    fn sync_toolbar(&self) {
        #[cfg(windows)]
        self.sync_lineage();
        let url = self.current_url();
        let goal_mark = literust_browser::goal_session::active_mark(&self.data, self.private_mode);
        let state = ToolbarState {
            #[cfg(windows)]
            pencil_toolbar: self.pencil_toolbar_model(),
            goal_summary: literust_browser::goal_session::summary(&self.data, self.private_mode),
            #[cfg(windows)]
            heading_sync: self.heading_state(),
            settings_tab: url == storage::SETTINGS,
            service_panel: storage::service_panel(url),
            print_source: self.print_source(),
            checkpoint_return: self.checkpoint_return_card(),
            checkpoint_copied_context: self.copied_context_payload(),
            tab_observation: self.tab_observation(),
            base_palette: &self.data.base_palette,
            saved_palettes: &self.data.saved_palettes,
            password_autosave: self.data.password_autosave && !self.private_mode,
            sidebar: &self.data.sidebar,
            local_profiles: self.local_profiles.for_ui(if self.private_mode {
                ""
            } else {
                current_profile_id()
            }),
            profile_details: self.profile_details.as_ref(),
            profile_scan_pending: self.profile_scan_pending,
            current_profile: current_profile_id(),
            workspaces: self
                .data
                .workspaces
                .items()
                .iter()
                .map(|space| WorkspaceSummary {
                    id: space.id,
                    name: &space.name,
                    display: &space.display,
                })
                .collect(),
            current_workspace: self.workspace_id(),
            maximized: self.window.is_maximized(),
            background_style: self.data.background_style,
            account_prompt_always: self.data.account_prompt_always,
            hidden_tools: &self.data.hidden_tools,
            tabs: self
                .data
                .tabs
                .iter()
                .map(|t| {
                    let (icon, title) = match t.url.as_str() {
                        NEW_TAB => ("home", self.ui_language.pick("Новая вкладка", "New tab")),
                        storage::OFFICE => (
                            "print",
                            self.ui_language.pick("Офисный центр", "Office Center"),
                        ),
                        storage::SETTINGS => {
                            ("settings", self.ui_language.pick("Настройки", "Settings"))
                        }
                        storage::APPEARANCE => (
                            "appearance",
                            self.ui_language.pick("Оформление", "Appearance"),
                        ),
                        storage::PASSWORDS => ("key", self.ui_language.pick("Пароли", "Passwords")),
                        storage::ABOUT => (
                            "info",
                            self.ui_language.pick("О браузере", "About LiteRust"),
                        ),
                        storage::ACCOUNTS => {
                            ("user", self.ui_language.pick("Аккаунты", "Accounts"))
                        }
                        BOOKMARKS => ("bookmarks", self.ui_language.pick("Закладки", "Bookmarks")),
                        HISTORY => ("history", self.ui_language.pick("История", "History")),
                        DOWNLOADS => ("downloads", self.ui_language.pick("Загрузки", "Downloads")),
                        _ => ("globe", t.title.as_str()),
                    };
                    TabSummary {
                        goal_marked: goal_mark.is_some() && t.goal_mark == goal_mark,
                        #[cfg(windows)]
                        link_group: self.link_preview(t.id),
                        id: t.id,
                        group: t.group,
                        title,
                        icon,
                        split_eligible: split_view::SplitView::supports_tab(t),
                    }
                })
                .collect(),
            tab_groups: self.data.tab_groups.entries(),
            split: self.data.split.map(|layout| SplitSummary {
                layout,
                urls: layout.panes.map(|id| {
                    self.data
                        .tabs
                        .iter()
                        .find(|tab| tab.id == id && !tab.url.starts_with("literust://"))
                        .map_or("", |tab| tab.url.as_str())
                }),
                warnings: layout.panes.map(|id| {
                    self.data
                        .tabs
                        .iter()
                        .find(|tab| tab.id == id)
                        .and_then(|tab| security::hostname_warning(&tab.url))
                        .map(|warning| literust_browser::i18n::template(warning, self.ui_language))
                }),
            }),
            customization: self.data.customization,
            shortcuts: &self.data.shortcuts,
            shortcut_catalog: &self.shortcut_catalog,
            browser_settings: self.data.browser_settings.clone(),
            appearance: self.data.appearance,
            search_engine: self.data.search_engine,
            online_suggestions: self.data.online_suggestions && !self.private_mode,
            dock_position: self.data.dock_position,
            vpn_enabled: self.vpn_vault.enabled,
            vpn_system_scope: self.vpn_vault.system_scope,
            vpn_system_running: self.system_vpn_running(),
            vpn_running: self.vpn_running,
            vpn_nodes: self
                .vpn_vault
                .nodes
                .iter()
                .map(|n| n.name.as_str())
                .collect(),
            vpn_details: self.vpn_vault.nodes.iter().map(vpn::description).collect(),
            vpn_probe: &self.vpn_probe,
            vpn_probing: self.vpn_probing,
            vpn_selected: self.vpn_vault.selected,
            vpn_importing: self.vpn_importing,
            active: self.data.active,
            url: if url == NEW_TAB { "" } else { url },
            loading: self
                .pages
                .get(&self.active_id())
                .is_some_and(|page| page.loading),
            translation_document: self.translation_document(),
            bookmarked: self.data.bookmarked(url),
            bookmarks: self.data.bookmarks.len(),
            history: self.data.history.len(),
            downloads: self.data.downloads.len(),
            can_back: self.data.tabs[self.data.active].can_go_back(),
            can_forward: self.data.tabs[self.data.active].can_go_forward(),
            live_ids: self
                .pages
                .iter()
                .filter_map(|(id, page)| (page.workspace == self.workspace_id()).then_some(*id))
                .collect(),
            private_mode: self.private_mode,
            cosmetic_filter: self.data.cosmetic_filter,
            network_blocking: self.data.network_blocking,
            site_host: storage::site_host(url),
            site_adblock_exception: self.data.adblock_exception_for(url),
            live_tab_budget: self.data.live_tab_budget,
            resource_mode: self.resource_mode(),
            background_policy: self.data.background_policy,
            url_warning: security::hostname_warning(url)
                .map(|warning| literust_browser::i18n::template(warning, self.ui_language)),
            auto_discard: self.data.auto_discard,
        };
        if let Ok(payload) = serde_json::to_string(&state) {
            let dock_state = serde_json::json!({"sidebar":self.data.sidebar,"peek":self.dock_peek,"manual":self.dock_expanded,"expanded":self.dock_peek||self.dock_expanded||self.data.sidebar.mode=="pinned","appearance":self.data.appearance,"position":self.data.dock_position,"customization":self.data.display_customization(),"animations":self.data.customization.animations,"vpn_enabled":self.vpn_vault.enabled,"vpn_running":self.vpn_running && (!self.vpn_vault.system_scope || self.system_vpn_running())});
            let dock_state = dock_state.to_string();
            let mut previous = self.dock_state_cache.borrow_mut();
            if *previous != dock_state
                && self
                    .dock
                    .evaluate_script(&format!("window.dockUpdate?.({dock_state});"))
                    .is_ok()
            {
                *previous = dock_state;
            }
            let mut previous = self.toolbar_state_cache.borrow_mut();
            if !self.ready || *previous != payload {
                match self
                    .toolbar
                    .evaluate_script(&format!("window.browserUpdate?.({payload});"))
                {
                    Ok(()) if self.ready => *previous = payload,
                    Ok(()) => {}
                    Err(error) => eprintln!("Cannot update toolbar: {error}"),
                }
            }
        }
        self.sync_manager();
        self.sync_work_reminders();
        self.sync_work_center();
        self.sync_page_evidence();
    }

    fn sync_manager(&self) {
        match self.panel.as_deref() {
            Some("tools") => self.sync_notes(None),
            Some("bookmarks-manager") => {
                let bookmarks = serde_json::json!({
                    "items": self.data.bookmarks, "folders": self.data.bookmark_folders
                });
                let _ = self
                    .toolbar
                    .evaluate_script(&format!("window.bookmarkManagerUpdate?.({bookmarks});"));
            }
            Some("downloads-manager") => {
                let entries: Vec<_> = self.data.downloads.iter().rev().map(|entry| {
                    #[cfg(windows)]
                    let live = self.downloads.progress(entry.id);
                    #[cfg(not(windows))]
                    let live: Option<storage::DownloadProgress> = None;
                    let name = page_tools::download_label(&entry.file);
                    serde_json::json!({
                        "id": entry.id, "name": name, "search_name": page_tools::download_search_name(&entry.file),
                        "source": entry.url, "status": entry.state(),
                        "started_at": entry.started_at, "has_folder": Path::new(&entry.file).is_absolute(),
                        "progress": live.unwrap_or(storage::DownloadProgress {
                            received: entry.received, total: entry.total, ..Default::default()
                        })
                    })
                }).collect();
                if let Ok(json) = serde_json::to_string(&entries) {
                    let _ = self
                        .toolbar
                        .evaluate_script(&format!("window.downloadManagerUpdate?.({json});"));
                }
            }
            _ => {}
        }
    }

    fn sync_notes(&self, select: Option<u64>) {
        if self.panel.as_deref() != Some("tools") {
            return;
        }
        let mut cache = self.note_cache.borrow_mut();
        let current = &self.data.notebook;
        if select.is_none() && cache.as_ref() == Some(current) {
            return;
        }
        let changes: Vec<_> = current
            .entries()
            .iter()
            .filter(|note| cache.as_ref().and_then(|old| old.get(note.id)) != Some(note.as_ref()))
            .collect();
        let removed: Vec<_> = cache
            .as_ref()
            .into_iter()
            .flat_map(notes::Notebook::entries)
            .filter(|note| current.get(note.id).is_none())
            .map(|note| note.id)
            .collect();
        let update = literust_browser::home::script_json(&serde_json::json!({
            "changes":changes,"removed":removed,"select":select,"reset":cache.is_none(),
        }));
        if self
            .toolbar
            .evaluate_script(&format!("window.notesUpdate?.({update});"))
            .is_ok()
        {
            *cache = Some(current.clone());
        }
    }

    fn note_status(&self, message: &'static str) {
        let message = literust_browser::home::script_json(&literust_browser::i18n::template(
            message,
            self.ui_language,
        ));
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.noteStatus?.({message});"));
    }

    fn note_changed(&mut self, select: Option<u64>) {
        self.sync_notes(select);
        if self.private_mode {
            self.note_status("Заметка сохранена в этом приватном окне.");
        } else {
            self.note_save_at =
                Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
            self.note_status("Сохранение заметки…");
        }
    }

    fn translation_document(&self) -> Option<TranslationDocument> {
        let tab = self.active_id();
        let page = self.pages.get(&tab)?;
        (valid_web_url(self.current_url())
            && !page.loading
            && !page.allow_internal_navigation.get())
        .then_some(TranslationDocument {
            tab,
            view: page.generation,
            navigation: page.navigation_serial.get(),
        })
    }

    fn take_current_translation(&mut self) -> Option<String> {
        let (document, text) = self.translation_selection.take()?;
        (self.panel.as_deref() == Some("tools") && self.translation_document() == Some(document))
            .then_some(text)
    }

    fn request_translation(&mut self) {
        self.translation_selection = None;
        self.translation_request = self.translation_request.wrapping_add(1);
        let Some(document) = self.translation_document() else {
            self.translation_preview(None, None);
            return;
        };
        let page = &self.pages[&document.tab];
        let request = self.translation_request;
        let proxy = self.proxy.clone();
        if page
            .view
            .evaluate_script_with_callback(
                r"(() => {
              let snippet = '';
              for (const char of window.getSelection()?.toString() || '') {
                if (snippet.length >= 1000) break;
                snippet += char;
              }
              return snippet;
            })()",
                move |json| {
                    let _ = proxy.send_event(AppEvent::TranslationSelected {
                        document,
                        request,
                        text: page_tools::selected_text(&json),
                    });
                },
            )
            .is_err()
        {
            self.translation_preview(None, Some(document));
        }
    }

    fn translation_preview(&self, text: Option<&str>, document: Option<TranslationDocument>) {
        let payload = literust_browser::home::script_json(&text);
        let origin = literust_browser::home::script_json(&document);
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.translationPreview?.({payload},{origin});"));
    }

    fn save_page(&self) {
        let Some(page) = self
            .pages
            .get(&self.active_id())
            .filter(|_| valid_web_url(self.current_url()))
        else {
            self.notice_localized("Откройте сайт, чтобы сохранить страницу.");
            return;
        };
        if page.printing() {
            self.notice_localized("Дождитесь окончания печати или сохранения.");
            return;
        }
        #[cfg(windows)]
        if windows_platform::save_page(&page.view, page.printing.clone(), self.proxy.clone())
            .is_ok()
        {
            return;
        }
        self.notice_localized("Для сохранения страницы обновите Microsoft WebView2 Runtime.");
    }

    fn open_service(&mut self, url: &str) {
        if self.current_url() == url {
            if let Some(panel) = storage::service_panel(url) {
                let _ = self
                    .toolbar
                    .evaluate_script(&format!("window.openPanel?.('{panel}');"));
            }
            return;
        }
        if let Some(index) = self.data.tabs.iter().position(|tab| tab.url == url) {
            self.data.split = None;
            self.data.active = index;
            self.show_active();
            self.persist();
        } else if self.data.tabs.len() < MAX_TABS {
            self.data.split = None;
            self.new_tab(Some(url));
        } else {
            self.notice_localized("Достигнут лимит 24 вкладок.");
        }
    }

    fn notice_localized(&self, message: &str) {
        self.notice(&literust_browser::i18n::template(message, self.ui_language));
    }

    fn notice(&self, message: &str) {
        if let Ok(text) = serde_json::to_string(message) {
            let _ = self
                .toolbar
                .evaluate_script(&format!("window.browserNotice?.({text});"));
        }
    }

    fn filter_enabled_for(&self, url: &str) -> bool {
        self.data.network_blocking && !self.data.adblock_exception_for(url)
    }

    fn update_filter_for_live_pages(&self) {
        #[cfg(windows)]
        for (tab_id, page) in &self.pages {
            if let Ok(url) = page.view.url() {
                if let Err(err) = network_block::apply(&page.view, self.filter_enabled_for(&url)) {
                    eprintln!("Cannot update network filtering for tab {tab_id}: {err}");
                }
            }
        }
    }

    fn frame_inset(&self) -> f64 {
        if self.window.is_maximized() {
            0.0
        } else {
            6.0
        }
    }

    fn content_top(&self) -> f64 {
        TOOLBAR_HEIGHT
            + if self.data.split.is_some() {
                SPLIT_TOOLBAR_HEIGHT
            } else {
                0.0
            }
    }

    fn toolbar_height(&self) -> f64 {
        let height = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor())
            .height;
        if self.appearance_open {
            (height - 2.0 * self.frame_inset()).max(self.content_top())
        } else {
            (self.content_top()
                + f64::from(self.suggestion_rows) * 34.0
                + if self.suggestion_rows > 0 { 8.0 } else { 0.0 })
            .min((height - 2.0 * self.frame_inset()).max(self.content_top()))
        }
    }

    fn themed_html(&self, html: String) -> String {
        let settings = serde_json::to_string(&self.data.appearance).unwrap_or_default();
        let customization =
            serde_json::to_string(&self.data.display_customization()).unwrap_or_default();
        html.replace(
            "</head>",
            &format!(
                "<script>{APPEARANCE_SCRIPT}\nwindow.applyAppearance({settings});window.applyCustomization({customization});</script></head>"
            ),
        )
    }

    fn layout_bounds(&self) -> (Rect, Rect) {
        let scale = self.window.scale_factor();
        let inset = self.frame_inset();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        let (mut dock, page) = layout::arrange_sidebar(
            size.width - 2.0 * inset,
            size.height - 2.0 * inset,
            self.content_top(),
            self.data.dock_position,
            &self.data.sidebar,
            self.dock_expanded,
        );
        if self.dock_peek
            && !self.dock_expanded
            && self.data.dock_position == layout::DockPosition::Left
        {
            dock = layout::peek_sidebar(dock, size.width - 2.0 * inset);
        }
        (
            physical_rect(
                dock.x + inset,
                dock.y + inset,
                dock.width,
                dock.height,
                scale,
            ),
            physical_rect(
                page.x + inset,
                page.y + inset,
                page.width,
                page.height,
                scale,
            ),
        )
    }

    fn make_view(&mut self, tab_id: u64) -> wry::Result<LivePage> {
        let generation = self.next_generation;
        let workspace = self.workspace_id();
        self.next_generation = self.next_generation.saturating_add(1);
        let load_proxy = self.proxy.clone();
        let title_proxy = self.proxy.clone();
        let popup_proxy = self.proxy.clone();
        let internal_proxy = self.proxy.clone();
        let bounds = self.page_bounds(self.layout_bounds().1, tab_id);
        let builder = if self.private_mode {
            // WebContext must not be supplied to an incognito view.
            WebViewBuilder::new().with_incognito(true)
        } else {
            WebViewBuilder::new_with_web_context(self.context.as_mut().expect("normal WebContext"))
        };
        let builder =
            routed_builder(builder, self.vpn_port).with_background_color((16, 20, 33, 255));
        #[cfg(windows)]
        let builder = if let Some(environment) = &self.page_environment {
            builder.with_environment(environment.clone())
        } else {
            builder
        };
        let allow_internal_navigation = std::rc::Rc::new(std::cell::Cell::new(true));
        let navigation_mode = allow_internal_navigation.clone();
        let pending_html_navigation = std::rc::Rc::new(std::cell::Cell::new(false));
        let pending_html = pending_html_navigation.clone();
        let navigation_serial = std::rc::Rc::new(std::cell::Cell::new(0));
        let internal_navigation_serial = navigation_serial.clone();
        let history_shell = std::rc::Rc::new(std::cell::Cell::new(None));
        let history_shell_delivered = std::rc::Rc::new(std::cell::Cell::new(None));
        let click_shell = history_shell.clone();
        let click_delivered = history_shell_delivered.clone();
        #[cfg(windows)]
        let pencil_owner = literust_browser::pencil_adapter::PageRevocation::default();
        #[cfg(windows)]
        let pencil_nav = pencil_owner.weak();
        #[cfg(windows)]
        let pencil_load = pencil_owner.weak();
        let mut builder = builder
            .with_visible(false)
            .with_bounds(bounds)
            .with_initialization_script(PAGE_ACTIVITY)
            .with_navigation_handler(move |url| {
                #[cfg(windows)]
                pencil_nav.revoke();
                // NavigateToString uses a runtime-specific navigation URI. Only the
                // next application-requested HTML load receives this allowance.
                if pending_html.replace(false)
                    && (url.is_empty() || url == "about:blank" || url.starts_with("data:text/html"))
                {
                    return true;
                }
                if let Some((token, mode)) = history_page::mode_request(&url) {
                    if navigation_mode.get()
                        && click_shell.get() == Some(token)
                        && click_delivered.get() == Some(token)
                    {
                        let _ = internal_proxy.send_event(AppEvent::HistoryMode(
                            history_mode_host::Request {
                                tab_id,
                                generation,
                                workspace,
                                navigation_serial: internal_navigation_serial.get(),
                                token,
                                mode,
                            },
                        ));
                    }
                    return false;
                }
                if let Some(id) = history_page::visit_id(&url) {
                    if navigation_mode.get() {
                        if let Some(token) = click_shell
                            .get()
                            .filter(|t| click_delivered.get() == Some(*t))
                        {
                            let _ = internal_proxy.send_event(AppEvent::HistoryVisit {
                                tab_id,
                                generation,
                                workspace,
                                navigation_serial: internal_navigation_serial.get(),
                                token,
                                id,
                            });
                        }
                    }
                    return false;
                }
                if navigation_mode.get()
                    && url.starts_with("literust://home/?")
                    && url.len() <= 100_000
                {
                    if let Ok(parsed) = url::Url::parse(&url) {
                        if let Some((_, payload)) =
                            parsed.query_pairs().find(|(key, _)| key == "data")
                        {
                            if let Ok(command) = serde_json::from_str::<UiCommand>(&payload) {
                                if matches!(
                                    command,
                                    UiCommand::SaveHome { .. }
                                        | UiCommand::Navigate { .. }
                                        | UiCommand::HomeSuggest { .. }
                                        | UiCommand::HomeSearch { .. }
                                        | UiCommand::CancelHomeSuggest { .. }
                                ) {
                                    let _ = internal_proxy.send_event(AppEvent::InternalCommand {
                                        tab_id,
                                        generation,
                                        navigation_serial: internal_navigation_serial.get(),
                                        command,
                                    });
                                }
                            }
                        }
                    }
                    return false;
                }
                if navigation_mode.get()
                    && matches!(
                        url.as_str(),
                        "literust://appearance" | "literust://accounts"
                    )
                {
                    let _ = internal_proxy.send_event(AppEvent::InternalCommand {
                        tab_id,
                        generation,
                        navigation_serial: internal_navigation_serial.get(),
                        command: if url == storage::ACCOUNTS {
                            UiCommand::ShowAccounts
                        } else {
                            UiCommand::ShowAppearance
                        },
                    });
                    return false;
                }
                let allowed = permitted_page_navigation(&url)
                    && (url != "about:blank" || navigation_mode.get());
                if allowed && valid_web_url(&url) {
                    navigation_mode.set(false);
                    click_shell.set(None);
                    click_delivered.set(None);
                }
                if !allowed {
                    note_diagnostic(diagnostics::Event::NavigationRejected);
                }
                allowed
            })
            .with_permission_handler(site_permission_policy)
            .with_new_window_req_handler(move |url, _| {
                if valid_web_url(&url) {
                    let _ = popup_proxy.send_event(AppEvent::Popup {
                        tab_id,
                        generation,
                        url,
                    });
                }
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |event, url| {
                #[cfg(windows)]
                if matches!(event, PageLoadEvent::Started) {
                    pencil_load.revoke();
                }
                let _ = load_proxy.send_event(AppEvent::Page {
                    tab_id,
                    generation,
                    url,
                    loading: matches!(event, PageLoadEvent::Started),
                });
            })
            .with_document_title_changed_handler(move |title| {
                if matches!(title.as_str(), "Новая вкладка" | "New tab") {
                    startup_log("New tab document ready");
                }
                let _ = title_proxy.send_event(AppEvent::Title {
                    tab_id,
                    generation,
                    title,
                });
            });
        if self.data.cosmetic_filter {
            builder = builder.with_initialization_script(COSMETIC_FILTER);
        }
        let view = builder.build_as_child(&self.window)?;
        #[cfg(windows)]
        if self.private_mode {
            windows_platform::verify_private(&view)
                .map_err(|error| wry::Error::Io(std::io::Error::other(error)))?;
        }
        #[cfg(windows)]
        if self.page_environment.is_none() {
            let _ = windows_platform::color_scheme(&view, self.dark_theme());
            self.page_environment = Some(view.environment());
        }
        view.zoom(f64::from(self.data.browser_settings.zoom_percent) / 100.0)?;
        #[cfg(windows)]
        if let Some(tab) = self.data.tabs.iter().find(|tab| tab.id == tab_id) {
            if self.filter_enabled_for(&tab.url) {
                if let Err(err) = network_block::apply(&view, true) {
                    eprintln!("Network block rules failed to install: {err}");
                }
            }
        }
        #[cfg(windows)]
        let downloads = windows_platform::configure(
            &view,
            self.proxy.clone(),
            self.shortcuts.clone(),
            &self.downloads,
            self.data.password_autosave && !self.private_mode,
        )
        .map_err(|error| wry::Error::Io(std::io::Error::other(error.to_string())))?;
        #[cfg(not(windows))]
        let downloads = std::rc::Rc::new(std::cell::Cell::new(0));
        #[cfg(windows)]
        windows_platform::page_focus(&view, self.proxy.clone(), tab_id, generation)
            .map_err(|error| wry::Error::Io(std::io::Error::other(error.to_string())))?;
        #[cfg(windows)]
        let _ = webview_resources::watch_audio(&view, self.proxy.clone(), tab_id, generation);
        #[cfg(windows)]
        let history = std::rc::Rc::new(std::cell::RefCell::new(history_runtime::Runtime::new(
            generation,
            !self.private_mode && self.data.browser_settings.history_enabled,
        )));
        #[cfg(windows)]
        let (history_source, history_observer) = {
            let start_state = std::rc::Rc::downgrade(&history);
            let pencil_start = pencil_owner.weak();
            let pencil_finish = pencil_owner.weak();
            let finish_state = std::rc::Rc::downgrade(&history);
            let start_serial = navigation_serial.clone();
            let start_proxy = self.proxy.clone();
            let finish_proxy = self.proxy.clone();
            let observer = history_observer::install(
                &view,
                move |start| {
                    pencil_start.revoke();
                    let Some(state) = start_state.upgrade() else {
                        return;
                    };
                    if let Some(start) = start {
                        let kind = match start.kind {
                            history_observer::Kind::NewDocument => history_runtime::Kind::New,
                            history_observer::Kind::BackOrForward => {
                                history_runtime::Kind::BackForward
                            }
                            history_observer::Kind::Reload => history_runtime::Kind::Reload,
                            history_observer::Kind::Unknown => history_runtime::Kind::Unknown,
                        };
                        if state.borrow_mut().start(
                            start.id,
                            &start.requested,
                            start.redirected,
                            kind,
                        ) {
                            let serial = start_serial.get().wrapping_add(1);
                            start_serial.set(serial);
                            let _ = start_proxy.send_event(AppEvent::NativeHistoryStarted {
                                tab_id,
                                generation,
                                serial,
                            });
                        }
                    } else {
                        state.borrow_mut().missing_metadata();
                        let _ = start_proxy
                            .send_event(AppEvent::ObservationInvalidated { tab_id, generation });
                    }
                },
                move |complete| {
                    if complete.is_none() {
                        pencil_finish.revoke();
                    }
                    let Some(state) = finish_state.upgrade() else {
                        return;
                    };
                    if let Some(complete) = complete {
                        let event = state.borrow_mut().finish(
                            complete.id,
                            complete.success,
                            complete.source,
                            complete.title,
                        );
                        if let Some(event) = event {
                            let _ = finish_proxy.send_event(AppEvent::NativeHistoryFinished {
                                tab_id,
                                generation,
                                event,
                            });
                        }
                    } else {
                        state.borrow_mut().missing_metadata();
                        let _ = finish_proxy
                            .send_event(AppEvent::ObservationInvalidated { tab_id, generation });
                    }
                },
            )
            .ok();
            let gap_state = std::rc::Rc::downgrade(&history);
            let pencil_gap = pencil_owner.weak();
            let gap_serial = navigation_serial.clone();
            let gap_internal = allow_internal_navigation.clone();
            let gap_proxy = self.proxy.clone();
            let title_state = std::rc::Rc::downgrade(&history);
            let title_proxy = self.proxy.clone();
            let source = history_runtime::SourceGuard::install(
                &view,
                move |source| {
                    pencil_gap.revoke();
                    // Internal app-owned HTML has no web-history lineage. Same-document
                    // site movements invalidate the graph and queued document identity.
                    if !gap_internal.get() {
                        if let Some(state) = gap_state.upgrade() {
                            let idle = {
                                let mut state = state.borrow_mut();
                                state.same_document(source.as_deref());
                                state.can_end_loading_hint()
                            };
                            let serial = gap_serial.get().wrapping_add(1);
                            gap_serial.set(serial);
                            if idle {
                                let _ = gap_proxy.send_event(AppEvent::NativeHistoryGap {
                                    tab_id,
                                    generation,
                                    serial,
                                });
                            }
                        }
                    }
                },
                move |source, title| {
                    let Some(state) = title_state.upgrade() else {
                        return;
                    };
                    let update = state.borrow().capture_title(&source, title);
                    if let Some(update) = update {
                        let _ = title_proxy.send_event(AppEvent::NativeHistoryTitle {
                            tab_id,
                            generation,
                            update,
                        });
                    }
                },
            )
            .ok();
            // A missing gap guard cannot safely preserve web-document lineage.
            if observer.is_some() && source.is_some() {
                (source, observer)
            } else {
                (None, None)
            }
        };
        #[cfg(windows)]
        // The stable release does not install experimental native link
        // origin handlers except in an explicitly owned diagnostic process.
        let link_menu = if link_menu_probe::fixture_enabled()
            && !self.private_mode
            && history_source.is_some()
            && history_observer.is_some()
        {
            link_origin_native::Guard::install(
                &view,
                &self.link_origin,
                &history,
                &navigation_serial,
                tab_id,
                generation,
                self.proxy.clone(),
            )
            .ok()
        } else {
            None
        };
        Ok(LivePage {
            #[cfg(windows)]
            pencil_owner,
            #[cfg(windows)]
            _link_menu: link_menu,
            #[cfg(windows)]
            _history_source: history_source,
            #[cfg(windows)]
            _history_observer: history_observer,
            #[cfg(windows)]
            history,
            history_shell,
            history_shell_delivered,
            workspace: self.workspace_id(),
            allow_internal_navigation,
            pending_html_navigation,
            downloads,
            #[cfg(windows)]
            printing: Default::default(),
            view,
            last_used: self.usage_clock,
            last_visible: std::time::Instant::now(),
            generation,
            navigation_serial,
            #[cfg(windows)]
            idle_hint_approved: None,
            #[cfg(windows)]
            memory_hint_low: false,
            loading: false,
            foreground: false,
        })
    }

    fn page_bounds(&self, base: Rect, id: u64) -> Rect {
        let Some(split) = self.data.split else {
            return base;
        };
        let Some(pane) = split.pane(id) else {
            return base;
        };
        let scale = self.window.scale_factor();
        let position = base.position.to_logical::<f64>(scale);
        let size = base.size.to_logical::<f64>(scale);
        let pane = split.bounds(
            layout::Bounds {
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
            },
            pane,
        );
        physical_rect(pane.x, pane.y, pane.width, pane.height, scale)
    }

    fn is_visible_tab(&self, id: u64) -> bool {
        self.data
            .split
            .map_or_else(|| id == self.active_id(), |split| split.pane(id).is_some())
    }

    fn ensure_page(&mut self, id: u64) -> bool {
        let intent = if self.fresh_history_tabs.remove(&id) {
            NavigationIntent::New
        } else {
            NavigationIntent::Restore
        };
        self.ensure_page_as(id, intent)
    }

    fn ensure_page_as(&mut self, id: u64, intent: NavigationIntent) -> bool {
        if self
            .data
            .tabs
            .iter()
            .any(|t| t.id == id && storage::service_panel(&t.url).is_some())
        {
            return true;
        }
        if self.pages.contains_key(&id) {
            return true;
        }
        match self.make_view(id) {
            Ok(page) => {
                self.copy_controller_created(id, page.generation, intent);
                self.pages.insert(id, page);
                self.load_page(id, intent);
                true
            }
            Err(err) => {
                eprintln!("WebView2 controller creation: {err}");
                note_diagnostic(diagnostics::Event::ControllerFailed);
                self.notice_localized(
                    "Не удалось открыть страницу. Попробуйте снова открыть вкладку.",
                );
                false
            }
        }
    }

    // Both panes stay active. Cached background tabs keep DOM and scroll
    // position until evicted and reloaded through the same creation path.
    fn show_active(&mut self) {
        #[cfg(windows)]
        self.pencil_boundary();
        self.cancel_checkpoint_refresh();
        self.smart_close_dismiss();
        let mut active = self.active_id();
        if let Some(split) = self.data.split {
            self.data.split = split.with_selection(&self.data.tabs, active);
        }
        self.usage_clock = self.usage_clock.saturating_add(1);
        let current_ready = self.ensure_page(active);
        if let Some(split) = self.data.split {
            let peer = split.tab(split.focus.other());
            let peer_ready = self.ensure_page(peer);
            if !current_ready || !peer_ready {
                self.data.split = None;
                if !current_ready && peer_ready {
                    self.data.active = self
                        .data
                        .tabs
                        .iter()
                        .position(|tab| tab.id == peer)
                        .unwrap_or(self.data.active);
                    active = peer;
                }
                self.persist();
            }
        }
        self.cancel_obsolete_suggestions();
        let split = self.data.split;
        let now = std::time::Instant::now();
        for (id, page) in &mut self.pages {
            let shown = *id == active || split.is_some_and(|split| split.pane(*id).is_some());
            if shown {
                page.last_used = self.usage_clock;
                page.last_visible = now;
            }
            if shown != page.foreground {
                if !shown {
                    page.last_visible = now;
                }
                page.foreground = shown;
                let _ = page.view.set_visible(
                    shown && (!self.appearance_open || self.panel.as_deref() == Some("vpn")),
                );
                #[cfg(windows)]
                {
                    page.idle_hint_approved = None;
                }
            }
        }
        self.resize();
        #[cfg(windows)]
        let foreground = windows_platform::is_foreground_window(&self.window);
        #[cfg(not(windows))]
        let foreground = self.window.is_focused();
        if self.ready && !self.appearance_open && foreground {
            let target = self
                .pages
                .get(&active)
                .map_or(&self.toolbar, |page| &page.view);
            let _ = target.focus();
        }
        self.refresh_release_candidates();
        self.enforce_page_budget();
        self.update_background_hints(now);
        self.sync_toolbar();
    }

    fn load_active(&mut self) {
        self.load_active_as(NavigationIntent::Restore);
    }

    fn load_active_as(&mut self, intent: NavigationIntent) {
        #[cfg(windows)]
        self.pencil_boundary();
        self.smart_close_dismiss();
        let id = self.active_id();
        #[cfg(windows)]
        if intent != NavigationIntent::Restore
            && valid_web_url(self.current_url())
            && !self.private_mode
            && self.data.browser_settings.history_enabled
        {
            let ambiguous = self
                .pages
                .get(&id)
                .is_some_and(|p| p.history.borrow().needs_rebind());
            if ambiguous {
                let safe_readonly = self.pages.get(&id).is_some_and(|page| {
                    !page.busy()
                        && page.allow_internal_navigation.get()
                        && page.history_shell_delivered.get().is_some()
                });
                if safe_readonly {
                    // This is a read-only History viewer being explicitly left.
                    self.pages.remove(&id);
                } else {
                    let notify = self
                        .pages
                        .get(&id)
                        .is_some_and(|page| page.history.borrow_mut().take_rebind_notice());
                    if notify {
                        // A web document can have unsaved input or beforeunload
                        // handlers. Never bypass its normal navigation.
                        self.notice(self.ui_language.pick(
                            "Часть посещений нельзя подтвердить. Навигация продолжится; откройте новую вкладку для возобновления записи дерева.",
                            "Some visits cannot be confirmed. Browsing continues; open a new tab to resume recording the tree.",
                        ));
                    }
                }
            }
        }

        if storage::service_panel(self.current_url()).is_some() {
            self.pages.remove(&id);
            if self.data.split.take().is_some() {
                // Back/forward or navigation can convert the visible tab into
                // a toolbar-only service. Return to standalone layout.
                self.show_active();
                return;
            }
        } else if self.pages.contains_key(&id) {
            self.load_page(id, intent);
        } else {
            self.ensure_page_as(id, intent);
            self.show_active();
        }
        self.sync_toolbar();
    }

    fn load_page(&mut self, id: u64, intent: NavigationIntent) {
        let Some(url) = self
            .data
            .tabs
            .iter()
            .find(|tab| tab.id == id)
            .map(|tab| tab.url.clone())
        else {
            return;
        };
        self.load_page_url_as(id, &url, intent);
    }

    fn load_page_url(&mut self, id: u64, url: &str) {
        self.load_page_url_as(id, url, NavigationIntent::Restore);
    }

    fn load_page_url_as(&mut self, id: u64, url: &str, intent: NavigationIntent) {
        #[cfg(windows)]
        self.pencil_boundary();
        let Some(page) = self.pages.get(&id) else {
            return;
        };
        let token = page.navigation_serial.get().wrapping_add(1);
        #[cfg(windows)]
        page.history.borrow_mut().issue(intent, url);
        #[cfg(not(windows))]
        let _ = intent;
        page.history_shell.set((url == HISTORY).then_some(token));
        page.history_shell_delivered.set(None);
        page.navigation_serial.set(token);
        #[cfg(windows)]
        self.bind_explicit_revisit(id, url, token);
        // Explicit navigation/reload always uses the latest full Home template.
        self.forget_home_refresh(id);
        let html = match url {
            NEW_TAB => Some(literust_browser::newtab::render_with_profile_localized(
                &self.data,
                self.private_mode,
                self.local_profiles
                    .profiles
                    .iter()
                    .find(|p| p.id == current_profile_id()),
                self.ui_language,
            )),
            BOOKMARKS | HISTORY | DOWNLOADS => {
                Some(render_library(url, &self.data, self.ui_language, token))
            }
            _ => None,
        };
        #[cfg(windows)]
        let html = if url == HISTORY
            && self
                .pages
                .get(&id)
                .is_some_and(|page| page._history_observer.is_none())
        {
            html.map(|html| {
                html.replace(
                    "</body>",
                    &format!(
                        "<script>{}</script></body>",
                        history_page::batch_failed_script(token)
                    ),
                )
            })
        } else {
            html
        };
        let html = html.map(|html| self.themed_html(html));
        let block_for_url = self.filter_enabled_for(url);
        self.cancel_home_document_requests(id);
        if let Some(page) = self.pages.get_mut(&id) {
            // Adjust the CDP rule list before starting a toolbar-initiated navigation.
            // CDP completion is async: this is best-effort and not a security boundary.
            #[cfg(windows)]
            if let Err(err) = network_block::apply(&page.view, block_for_url) {
                eprintln!("Cannot apply per-site network rules: {err}");
            }
            #[cfg(not(windows))]
            let _ = block_for_url;
            if html.is_some() {
                let _ = page.view.set_background_color((16, 20, 33, 255));
            }
            page.loading = valid_web_url(url);
            page.allow_internal_navigation.set(html.is_some());
            page.pending_html_navigation.set(html.is_some());
            let result = match html {
                Some(html) => page.view.load_html(&html),
                None => page.view.load_url(url),
            };
            if let Err(err) = result {
                page.loading = false;
                #[cfg(windows)]
                page.history.borrow_mut().missing_metadata();
                eprintln!("Navigation failed: {err}");
            }
        }
    }

    /// A History tab can be cached in a Split pane, hidden tab, or parked
    /// workspace. Its HTML is a snapshot, so merely syncing the toolbar
    /// would leave erased visits readable. Do not reload any external page.
    fn refresh_history_pages(&mut self) {
        let ids = self
            .pages
            .iter()
            .filter_map(|(&id, page)| {
                // This flag is cleared synchronously by the native navigation
                // handler when a page leaves internal HTML for an external site.
                if !page.allow_internal_navigation.get() {
                    return None;
                }
                self.data
                    .tab_in_workspace(page.workspace, id)
                    .is_some_and(|tab| tab.url == HISTORY)
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        for id in ids {
            self.load_page_url(id, HISTORY);
        }
    }

    fn chrome_background(data: &BrowserData) -> (u8, u8, u8, u8) {
        let prefs = data.display_customization();
        let theme = usize::from(data.appearance.theme);
        let palette = theme / 5;
        let hue = [
            155., 205., 265., 335., 35., 175., 235., 12., 85., 295., 215.,
        ]
        .get(palette)
        .copied()
        .unwrap_or_else(|| (palette.saturating_sub(11) as f64 * 360. / 55. + 0.7) % 360.);
        let saturation = match palette {
            10 => 0.06,
            0..=9 => 0.24,
            _ => (18 + (palette - 11) % 5 * 6) as f64 / 100.,
        };
        let light = [0.07_f64, 0.13, 0.97, 0.94, 0.][theme % 5];
        let channel = |n: f64| {
            let k = (n + hue / 30.) % 12.;
            ((light - saturation * light.min(1. - light) * (k - 3.).min(9. - k).clamp(-1., 1.))
                * 255.)
                .round() as u8
        };
        let base = prefs
            .background_color
            .map(|rgb| [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8])
            .unwrap_or_else(|| [channel(0.), channel(8.), channel(4.)]);
        let rgb = prefs.palette[6].map_or(base, |rgba| {
            let alpha = rgba & 255;
            std::array::from_fn(|i| {
                let fg = (rgba >> [24, 16, 8][i]) & 255;
                ((fg * alpha + u32::from(base[i]) * (255 - alpha) + 127) / 255) as u8
            })
        });
        (rgb[0], rgb[1], rgb[2], 255)
    }

    fn dark_theme(&self) -> bool {
        !matches!(self.data.appearance.theme % 5, 2 | 3)
    }

    /// Opaque document identity for a print-panel session. A tab ID alone does
    /// not distinguish reloads, redirects or a recreated page WebView.
    fn print_source(&self) -> Option<String> {
        let id = self.active_id();
        let page = self.pages.get(&id)?;
        if page.workspace != self.workspace_id() || page.loading || page.printing() {
            return None;
        }
        Some(format!(
            "{}:{}:{id}:{}:{}",
            self.print_window_instance,
            page.workspace,
            page.generation,
            page.navigation_serial.get()
        ))
    }

    fn confirm_print_source(&self, expected: &str) -> bool {
        if self.print_source().as_deref() == Some(expected) {
            return true;
        }
        self.notice_localized(
            "Источник печати изменился. Заново откройте печать на нужной странице.",
        );
        false
    }

    fn print_page(&self) {
        let Some(page) = self.pages.get(&self.active_id()) else {
            self.notice_localized(
                "Откройте нужную страницу, дождитесь загрузки и заново откройте печать.",
            );
            return;
        };
        if page.loading || page.printing() {
            self.notice_localized("Дождитесь завершения текущей операции.");
            return;
        }
        #[cfg(windows)]
        if windows_platform::print_preview(&page.view).is_ok() {
            return;
        }
        if page.view.print().is_err() {
            self.notice_localized("Не удалось открыть окно печати.");
        }
    }

    #[cfg(windows)]
    fn print_pdf(
        &self,
        header: &str,
        footer: &str,
        captions: bool,
        backgrounds: bool,
        layout: PdfLayout,
    ) {
        let Some(page) = self.pages.get(&self.active_id()) else {
            return;
        };
        if page.loading || page.printing.get() {
            self.notice_localized("Дождитесь завершения текущей операции.");
            return;
        }
        if !(25..=200).contains(&layout.scale_percent) || layout.margin_mm > 40 {
            self.notice(self.ui_language.pick(
                "Недопустимый масштаб или поля PDF.",
                "Invalid PDF scale or margins.",
            ));
            return;
        }
        if header.contains('\0')
            || footer.contains('\0')
            || header.len() > 1024
            || footer.len() > 1024
        {
            self.notice_localized("Сократите текст колонтитулов.");
            return;
        }
        let result = windows_platform::choose_pdf(&page.view).and_then(|path| {
            if let Some(path) = path {
                windows_platform::print_pdf(
                    &page.view,
                    path,
                    windows_platform::PdfOptions {
                        header,
                        footer,
                        captions,
                        backgrounds,
                        layout,
                    },
                    page.printing.clone(),
                    self.proxy.clone(),
                )?;
            }
            Ok(())
        });
        if page.printing() {
            self.sync_toolbar();
        }
        if let Err(err) = result {
            self.notice(&format!(
                "{}: {err}",
                self.ui_language
                    .pick("Не удалось сохранить PDF", "Unable to save PDF")
            ));
        }
    }

    #[cfg(not(windows))]
    fn print_pdf(
        &self,
        _header: &str,
        _footer: &str,
        _captions: bool,
        _backgrounds: bool,
        _layout: PdfLayout,
    ) {
        self.print_page();
    }

    fn navigate(&mut self, input: &str) {
        self.cancel_all_suggestions();
        let Some(url) = literust_browser::navigation::checked_destination_with_theme(
            input,
            self.data.search_engine,
            self.dark_theme(),
        ) else {
            self.notice_localized(
                "Адрес отклонён: опасная схема, встроенные учётные данные или превышение длины.",
            );
            return;
        };
        self.navigate_internal(&url);
    }

    fn pick_omnibox(&mut self, target: omnibox::Action, pane: Option<split_view::Pane>) {
        self.cancel_all_suggestions();
        if let Some(pane) = pane {
            if self.data.split.is_none() {
                return;
            }
            self.focus_split_pane(pane);
        }
        match target {
            omnibox::Action::Visit { url } => {
                if valid_web_url(&url) {
                    self.navigate_internal(&url);
                }
            }
            omnibox::Action::Search { query } => {
                let query = query.trim();
                if !query.is_empty() && query.len() <= 512 && !security::reject_address_input(query)
                {
                    let url = self
                        .data
                        .search_engine
                        .search(query, Some(self.dark_theme()));
                    self.navigate_internal(&url);
                }
            }
            omnibox::Action::Tab { id } => {
                if let Some(index) = self.data.tabs.iter().position(|tab| tab.id == id) {
                    self.handle(UiCommand::SelectTab {
                        index,
                        tab_id: Some(id),
                    });
                }
            }
            omnibox::Action::Command { command } => {
                let command = match command {
                    omnibox::Command::Settings => UiCommand::ShowSettings,
                    omnibox::Command::Downloads => UiCommand::ShowDownloads,
                    omnibox::Command::Bookmarks => UiCommand::ShowBookmarks,
                    omnibox::Command::History => UiCommand::ShowHistory,
                    omnibox::Command::NewTab => UiCommand::NewTab,
                    omnibox::Command::Profiles => UiCommand::ShowAccounts,
                };
                self.handle(command);
            }
        }
    }

    fn navigate_internal(&mut self, url: &str) {
        self.navigate_internal_as(url, NavigationIntent::New);
    }

    fn navigate_internal_as(&mut self, url: &str, intent: NavigationIntent) {
        #[cfg(windows)]
        self.pencil_boundary();
        if !storage::valid_tab_url(url) {
            return;
        }
        if valid_web_url(url) && !security::safe_top_level_navigation(url) {
            self.notice_localized(
                "Опасный адрес: логин или пароль встроен прямо в URL. Переход отменён.",
            );
            return;
        }
        if let Some(warning) = security::hostname_warning(url) {
            self.notice_localized(warning);
        }
        self.data.tabs[self.data.active].navigate(url);
        self.load_active_as(intent);
        self.persist();
    }

    fn run_split(&mut self, operation: split_view::Operation) {
        self.smart_close_dismiss();
        use split_view::{Operation, SplitView};
        match operation {
            Operation::Open { tab } => {
                let active = self.active_id();
                if !SplitView::supports_tab(&self.data.tabs[self.data.active])
                    || tab == active
                    || !self
                        .data
                        .tabs
                        .iter()
                        .any(|item| item.id == tab && SplitView::supports_tab(item))
                {
                    return;
                }
                if let Some(split) = &mut self.data.split {
                    if split.pane(tab).is_some() {
                        return;
                    }
                    split.panes[split.focus.other().index()] = tab;
                } else {
                    self.data.split = Some(SplitView::new(active, tab));
                }
                self.show_active();
                self.persist();
            }
            Operation::Focus { pane } => self.focus_split_pane(pane),
            Operation::Choose { pane, tab } => {
                let Some(split) = &mut self.data.split else {
                    return;
                };
                let Some(index) = split.choose(&self.data.tabs, pane, tab) else {
                    self.sync_toolbar();
                    return;
                };
                self.data.active = index;
                self.show_active();
                self.persist();
            }
            Operation::Navigate { pane, value } => {
                if self.data.split.is_some() {
                    self.focus_split_pane(pane);
                    self.navigate(&value);
                    if let Some(page) = self.pages.get(&self.active_id()) {
                        let _ = page.view.focus();
                    }
                }
            }
            Operation::Axis { axis } => {
                if let Some(split) = &mut self.data.split {
                    split.axis = axis;
                    self.resize();
                    self.sync_toolbar();
                    self.persist();
                }
            }
            Operation::Resize { percent } => {
                if let Some(split) = &mut self.data.split {
                    split.resize(percent);
                    self.resize();
                    self.sync_toolbar();
                    self.persist();
                }
            }
            Operation::Swap => {
                if let Some(split) = &mut self.data.split {
                    split.swap();
                    self.resize();
                    self.sync_toolbar();
                    self.persist();
                }
            }
            Operation::Close { pane } => {
                let Some(split) = self.data.split else { return };
                if self.pages.get(&split.tab(pane)).is_some_and(LivePage::busy) {
                    self.notice_localized("Завершите печать или загрузку перед закрытием области.");
                    return;
                }
                self.focus_split_pane(pane.other());
                self.data.split = None;
                self.pages.remove(&split.tab(pane));
                self.show_active();
                self.persist();
            }
            Operation::Exit => {
                self.data.split = None;
                self.show_active();
                if self.enforce_page_budget() {
                    self.sync_toolbar();
                }
                self.persist();
            }
        }
    }

    fn focus_split_pane(&mut self, pane: split_view::Pane) {
        #[cfg(windows)]
        self.pencil_boundary();
        let Some(split) = &mut self.data.split else {
            return;
        };
        if split.focus == pane {
            return;
        }
        if let Some(index) = self
            .data
            .tabs
            .iter()
            .position(|tab| tab.id == split.tab(pane))
        {
            split.focus = pane;
            self.data.active = index;
            self.smart_close_dismiss();
            self.cancel_obsolete_suggestions();
            self.persist();
            self.sync_toolbar();
        }
    }

    fn open_library(&mut self, url: &str) {
        if let Some(index) = self.data.tabs.iter().position(|tab| tab.url == url) {
            self.data.active = index;
            let cached = self.pages.contains_key(&self.active_id());
            self.show_active();
            if cached {
                self.load_active(); // Internal library pages are snapshots.
            }
        } else if self.data.tabs.len() < MAX_TABS {
            self.new_tab(Some(url));
        } else {
            self.navigate_internal(url);
        }
        self.persist();
    }

    fn new_tab(&mut self, url: Option<&str>) {
        #[cfg(windows)]
        self.pencil_boundary();
        let _ = self.create_tab(url);
    }

    // The returned id is the tab actually inserted, not a prediction based on the counter.
    fn create_tab(&mut self, url: Option<&str>) -> Option<u64> {
        let background =
            url.is_some_and(valid_web_url) && self.data.browser_settings.background_links;
        self.create_tab_with_placement(url, background)
    }

    fn create_tab_with_placement(&mut self, url: Option<&str>, background: bool) -> Option<u64> {
        let id = self.next_tab_id;
        let next = id.checked_add(1)?;
        if id == 0 || self.data.tabs.iter().any(|t| t.id == id) {
            return None;
        }
        if self.data.tabs.len() >= MAX_TABS {
            self.notice_localized("Достигнут лимит 24 вкладок.");
            return None;
        }
        if let Some(url) = url {
            if valid_web_url(url) && !security::safe_top_level_navigation(url) {
                self.notice_localized(
                    "Новая вкладка заблокирована: подозрительные данные пользователя в URL.",
                );
                return None;
            }
        }
        let mut tab = match url {
            Some(url) if valid_web_url(url) => Tab::web(url),
            Some(url) if storage::valid_tab_url(url) => Tab::internal(url),
            _ => Tab::new(),
        };
        tab.id = id;
        self.next_tab_id = next;
        self.fresh_history_tabs.insert(tab.id);
        self.data.tabs.push(tab);
        if !background {
            self.data.active = self.data.tabs.len() - 1;
        }
        if background {
            self.sync_toolbar();
        } else {
            note_diagnostic(diagnostics::Event::TabOpened);
            self.show_active();
        }
        self.persist();
        Some(id)
    }

    fn handle(&mut self, command: UiCommand) {
        #[cfg(windows)]
        self.pencil_boundary();
        if self.appearance_open
            && self.panel.as_deref() != Some("settings")
            && matches!(
                &command,
                UiCommand::NewTab
                    | UiCommand::DuplicateTab
                    | UiCommand::SelectTab { .. }
                    | UiCommand::Home
                    | UiCommand::ShowBookmarks
                    | UiCommand::ShowHistory
                    | UiCommand::ShowDownloads
            )
        {
            self.copy_panel_boundary();
            self.appearance_open = false;
            self.panel = None;
            self.resize();
            let _ = self.toolbar.evaluate_script("window.openPanel?.(null);");
        }
        match command {
            UiCommand::ShowSecurity => {
                self.handle(UiCommand::ShowSettings);
                let _ = self
                    .toolbar
                    .evaluate_script("window.selectSettingsCategory?.('privacy');");
            }
            UiCommand::SaveHome { value } => {
                if !value.valid() {
                    self.notice_localized(
                        "Некорректная компоновка или ссылка. Изменения не сохранены.",
                    );
                    return;
                }
                if let Some(space) = self
                    .data
                    .workspace
                    .current
                    .and_then(|id| self.data.workspaces.get_mut(id))
                {
                    space.home = Some(std::rc::Rc::new(value));
                } else {
                    self.data.home = Some(value);
                }
                self.shared_home_changed = true;
                self.persist();
            }
            UiCommand::WorkspaceCreate { name } => match self.data.create_workspace(&name) {
                Ok(id) => {
                    self.workspace_request = Some(id);
                    self.persist();
                }
                Err(workspaces::CreateError::InvalidName) => {
                    self.notice_localized("Введите уникальное имя пространства.")
                }
                Err(workspaces::CreateError::NoFreeSlot) => self.notice_localized(
                    "Все 12 мест заняты пространствами или зарезервированы снимками задач.",
                ),
            },
            UiCommand::WorkspaceSwitch { id } => {
                if id == 0 || self.data.workspaces.get(id).is_some() {
                    self.workspace_request = Some(id);
                }
            }
            UiCommand::WorkspaceUpdate { id, name, display } => {
                if id == self.workspace_id() && self.data.workspaces.update(id, &name, display) {
                    self.persist();
                    self.sync_workspace_style();
                    self.sync_toolbar();
                } else {
                    self.notice_localized("Не удалось изменить пространство. Проверьте имя.");
                }
            }
            UiCommand::SetSidebar { value } => {
                self.dock_animation = None;
                self.data.sidebar = value.validated();
                self.dock_expanded = false;
                self.dock_peek = false;
                self.persist();
                self.resize();
                self.sync_toolbar();
            }
            UiCommand::DockExpanded {
                open,
                animate,
                peek,
            } => {
                if peek {
                    if self.data.dock_position != layout::DockPosition::Left
                        || self.data.sidebar.mode != "click"
                        || self.dock_expanded
                    {
                        return;
                    }
                    self.dock_peek = open;
                } else {
                    self.dock_peek = false;
                    self.dock_expanded = open;
                }
                let (bounds, _) = self.layout_bounds();
                let target = bounds
                    .size
                    .to_logical::<f64>(self.window.scale_factor())
                    .width;
                if animate
                    && self.data.customization.animations
                    && matches!(
                        self.data.dock_position,
                        layout::DockPosition::Left | layout::DockPosition::Right
                    )
                {
                    self.dock_animation = Some(DrawerAnimation {
                        from: self.dock_width.get(),
                        started: std::time::Instant::now(),
                    });
                } else {
                    self.dock_animation = None;
                    self.dock_width.set(target);
                    let _ = self.dock.set_bounds(bounds);
                }
                #[cfg(windows)]
                {
                    let _ = windows_platform::raise(if self.appearance_open {
                        &self.toolbar
                    } else {
                        &self.dock
                    });
                }
                self.sync_toolbar();
            }
            UiCommand::ProfileCreate { name } => {
                if !self.private_mode {
                    self.update_profiles(Catalog::create_profile(&app_root(), &name));
                }
            }
            UiCommand::ProfileUpdate { id, name, avatar } => {
                if !self.private_mode {
                    self.update_profiles(Catalog::edit(&app_root(), |catalog| {
                        catalog.update(&id, &name, &avatar)
                    }));
                    self.refresh_newtabs();
                }
            }
            UiCommand::ProfileDelete { id } => {
                if !self.private_mode {
                    self.update_profiles(Catalog::delete(&app_root(), &id, current_profile_id()));
                }
            }
            UiCommand::ProfileRestore { id } => {
                if !self.private_mode {
                    self.update_profiles(Catalog::restore(&app_root(), &id));
                }
            }
            UiCommand::ProfilePurge { id } => {
                if !self.private_mode {
                    match Catalog::purge(&app_root(), &id) {
                        Ok(()) => self.invalidate_profile_details(),
                        Err(error) => {
                            self.invalidate_profile_details();
                            self.notice_localized(&error.to_string());
                        }
                    }
                }
            }
            UiCommand::ProfileDetails => {
                self.scan_profiles();
            }
            UiCommand::ProfileBackup => {
                self.backup_requested = !self.private_mode;
            }
            UiCommand::ProfileSwitch { id } => {
                if self.private_mode || id == current_profile_id() {
                    return;
                }
                match Catalog::load(&app_root()) {
                    Ok(catalog) if catalog.profiles.iter().any(|p| p.id == id) => {
                        #[cfg(windows)]
                        if local_profiles::root(&app_root(), &id)
                            .is_ok_and(|root| windows_platform::activate_profile_window(&root))
                        {
                            return;
                        }
                        self.persist();
                        if let Err(error) = std::env::current_exe()
                            .and_then(|exe| Command::new(exe).arg("--profile").arg(&id).spawn())
                        {
                            self.notice(&format!(
                                "{}: {error}",
                                self.ui_language
                                    .pick("Не удалось открыть профиль", "Unable to open profile")
                            ));
                        }
                    }
                    _ => self.notice_localized("Профиль не найден"),
                }
            }
            UiCommand::Shortcut { name } => self.run_shortcut(&name),
            UiCommand::ShortcutRecording { active } => {
                self.shortcuts.borrow_mut().recording = active;
            }
            UiCommand::SetShortcuts { value } => {
                if !value.validate() {
                    self.notice_localized(
                        "Сочетание занято или недопустимо. Изменения не сохранены.",
                    );
                    return;
                }
                self.shortcuts.borrow_mut().bindings = value.clone();
                self.data.shortcuts = value;
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::PasswordAutosave { enabled } => {
                if self.private_mode {
                    return;
                }
                #[cfg(windows)]
                if let Some(page) = self.pages.values().next() {
                    if windows_platform::password_autosave(&page.view, enabled).is_err() {
                        self.notice_localized("WebView2 не смог изменить настройки паролей.");
                        self.sync_toolbar();
                        return;
                    }
                }
                self.data.password_autosave = enabled;
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::ShowPasswords => self.open_service(storage::PASSWORDS),
            UiCommand::ShowAbout => self.open_service(storage::ABOUT),
            UiCommand::SavePalette { name, value } => {
                let name = name.trim();
                if self.private_mode
                    || name.is_empty()
                    || name.len() > 96
                    || name.chars().any(char::is_control)
                {
                    return;
                }
                if let Some(palette) = value {
                    if palette.background_color.is_some_and(|v| v > 0xffffff)
                        || palette.accent.is_some_and(|v| v > 0xffffff)
                        || (self.data.saved_palettes.len() >= 64
                            && !self.data.saved_palettes.contains_key(name))
                    {
                        return;
                    }
                    self.data.saved_palettes.insert(name.into(), palette);
                } else {
                    self.data.saved_palettes.remove(name);
                }
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::DefaultBrowserSettings => {
                #[cfg(windows)]
                if Command::new("explorer.exe")
                    .arg("ms-settings:defaultapps")
                    .spawn()
                    .is_err()
                {
                    self.notice_localized("Откройте приложения по умолчанию в параметрах Windows.");
                }
            }
            UiCommand::ShowSettings => self.open_service(storage::SETTINGS),
            UiCommand::ShowOffice => {
                if !self.private_mode {
                    self.open_service(storage::OFFICE);
                }
            }
            UiCommand::OfficeLoad { request } => self.office_load(request),
            UiCommand::OfficeDirty { session, dirty } => self.office_dirty(session, dirty),
            UiCommand::OfficeSheetDirty { session, dirty } => {
                self.office_sheet_dirty(session, dirty)
            }
            UiCommand::OfficeAck {
                request,
                session,
                dirty,
                sheet_dirty,
            } => self.office_ack(request, session, dirty, sheet_dirty),
            UiCommand::OfficeDialogClosed { expected } => self.office_dialog_closed(expected),
            UiCommand::OfficeNew {
                request,
                expected,
                discard,
            } => self.office_change(request, expected, discard, false),
            UiCommand::OfficeOpen {
                request,
                expected,
                discard,
            } => self.office_change(request, expected, discard, true),
            UiCommand::OfficeSave {
                request,
                expected,
                document,
                save_as,
            } => self.office_save(request, expected, document, save_as),
            UiCommand::OfficeCaptureSelection => self.office_capture_selection(),
            UiCommand::OfficePdfOpen { request, expected } => {
                self.office_pdf_open(request, expected)
            }
            UiCommand::OfficePdfClose => self.office_pdf_close(),
            UiCommand::OfficeImportDocument {
                request,
                expected,
                document,
                discard,
            } => self.office_import_document(request, expected, document, discard),
            UiCommand::OfficeCleanPreview { session, open } => {
                self.office_clean_preview(session, open)
            }
            UiCommand::OfficeCleanExport {
                request,
                expected,
                text,
            } => self.office_clean_export(request, expected, text),
            UiCommand::OfficeExportBegin {
                request,
                expected,
                kind,
                total_bytes,
            } => self.office_export_begin(request, expected, kind, total_bytes),
            UiCommand::OfficeExportChunk {
                request,
                expected,
                id,
                index,
                encoded,
            } => self.office_export_chunk(request, expected, id, index, encoded),
            UiCommand::OfficeExportFinish {
                request,
                expected,
                id,
            } => self.office_export_finish(request, expected, id),
            UiCommand::OfficeExportCancel { request, expected } => {
                self.office_export_cancel(request, expected)
            }
            UiCommand::OfficeSheetSave {
                request,
                expected,
                sheet,
            } => self.office_sheet_save(request, expected, sheet),
            UiCommand::OfficePrepare {
                request,
                expected,
                document,
                layout,
            } => self.office_prepare(request, expected, document, layout),
            UiCommand::OfficeOutput {
                request,
                expected,
                preview_request,
                pdf,
            } => self.office_output(request, expected, preview_request, pdf),
            UiCommand::PageEvidence { command } => self.page_evidence_command(command),
            UiCommand::WorkItemsMutate { request, mutation } => {
                self.queue_work_mutation(request, mutation)
            }
            UiCommand::WorkRemindersDismiss { ticket } => self.edit_work_reminders(ticket, None),
            UiCommand::WorkRemindersQuiet { ticket, quiet } => {
                self.edit_work_reminders(ticket, Some(quiet))
            }
            UiCommand::GoalEdit {
                request,
                context_key,
                edit,
            } => self.queue_goal_edit(request, context_key, edit),
            UiCommand::WorkItemsOpen {
                id,
                revision,
                source_index,
            } => self.work_items_open(id, revision, source_index),
            UiCommand::CheckpointMutate {
                request,
                mutation,
                context_key,
                preview_key,
            } => self.queue_checkpoint_mutation(request, mutation, context_key, preview_key),
            UiCommand::CheckpointReturnTab {
                id,
                tab_index,
                context_key,
            } => self.open_checkpoint_tab(id, tab_index, &context_key),
            UiCommand::CheckpointRefresh { key } => self.refresh_checkpoint_tab(&key),
            UiCommand::TabObservationRefresh { key } => self.refresh_observed_tab(&key),
            UiCommand::CheckpointObserve {
                id,
                tab_index,
                context_key,
            } => self.queue_checkpoint_observe(id, tab_index, context_key),
            UiCommand::CheckpointRestore { id, context_key } => {
                self.queue_checkpoint_restore(id, context_key)
            }
            UiCommand::ShowTools => {
                let _ = self.toolbar.evaluate_script("window.openPanel?.('tools');");
            }
            UiCommand::ShowAccounts => self.open_service(storage::ACCOUNTS),
            UiCommand::ShowAppearance => self.open_service(storage::APPEARANCE),
            UiCommand::ShowVpn => {
                let _ = self.toolbar.evaluate_script("window.openPanel?.('vpn');");
            }
            UiCommand::SetCustomIcon {
                target,
                value,
                rgba,
            } => {
                if self.private_mode {
                    self.notice_localized("Меняйте значки в обычном окне.");
                    return;
                }
                if !literust_browser::icons::valid_target(&target)
                    || (!value.is_empty() && literust_browser::icons::png_bytes(&value).is_none())
                {
                    self.notice_localized("Некорректный значок");
                    return;
                }
                if !value.is_empty()
                    && !self.data.custom_icons.contains_key(&target)
                    && self.data.custom_icons.len() >= 32
                {
                    self.notice_localized("Можно сохранить до 32 своих значков.");
                    return;
                }
                if target == "app" {
                    use base64::Engine;
                    if !value.is_empty()
                        && !base64::engine::general_purpose::STANDARD
                            .decode(&rgba)
                            .is_ok_and(|v| v.len() == 64 * 64 * 4)
                    {
                        self.notice_localized("Некорректный значок приложения");
                        return;
                    }
                    self.data.app_icon_rgba = rgba;
                }
                if value.is_empty() {
                    self.data.custom_icons.remove(&target);
                } else {
                    self.data.custom_icons.insert(target.clone(), value);
                }
                self.persist();
                self.sync_icons();
                if target == "app" {
                    self.update_app_icon();
                }
                self.refresh_newtabs();
                self.notice_localized("Значок сохранён");
            }
            UiCommand::SetBrowserSettings(edit) => {
                let Some(mut value) = edit.resolve(&self.data.browser_settings) else {
                    self.notice_localized(
                        "Для домашней страницы нужен HTTP(S)-адрес без логина и пароля.",
                    );
                    return;
                };
                if self.private_mode {
                    apply_private_settings(&mut value, self.ui_language);
                }
                let language_changed = self.ui_language != value.language;
                if value != self.data.browser_settings {
                    let zoom_changed =
                        value.zoom_percent != self.data.browser_settings.zoom_percent;
                    let history_changed =
                        value.history_enabled != self.data.browser_settings.history_enabled;
                    self.data.browser_settings = value;
                    if history_changed {
                        self.invalidate_history_runtime();
                    }
                    if zoom_changed {
                        self.apply_page_zoom();
                    }
                    self.persist();
                }
                self.sync_toolbar();
                self.notice(if self.private_mode {
                    self.ui_language.pick("Настройки применены только в этом приватном окне.", "Settings applied to this private window only.")
                } else if language_changed {
                    "Язык интерфейса изменится после перезапуска LiteRust. / Restart LiteRust to change the interface language."
                } else {
                    self.ui_language.pick("Настройки браузера сохранены. Режим запуска применяется при следующем обычном запуске.", "Browser settings saved. Startup settings apply the next time LiteRust opens.")
                });
            }
            UiCommand::SetCustomization { value } => {
                let previous = self.data.customization;
                let next = value.validated();
                if previous == next {
                    return;
                }
                self.data.customization = next;
                self.persist();
                let colors_only = storage::Customization {
                    accent: next.accent,
                    background_color: next.background_color,
                    palette: next.palette,
                    ..previous
                } == next;
                if colors_only {
                    self.sync_workspace_style();
                } else {
                    self.refresh_newtabs();
                }
                self.sync_toolbar();
            }
            UiCommand::SetBackground { value } => {
                if !literust_browser::newtab::valid_background(&value) {
                    self.notice_localized("Выберите JPEG или HTTPS-ссылку на изображение.");
                    return;
                }
                self.data.background = value;
                self.persist();
                self.refresh_newtabs();
                self.notice_localized("Фон сохранён. Он появится на новой вкладке.");
            }
            UiCommand::SetSearchEngine { engine } => {
                if self.data.search_engine != engine {
                    self.cancel_all_suggestions();
                }
                self.data.search_engine = engine;
                self.persist();
                self.refresh_newtabs();
                self.sync_toolbar();
            }
            UiCommand::SetDock { position } => {
                self.data.dock_position = position;
                self.dock_peek = false;
                self.dock_animation = None;
                self.resize();
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::VpnProbe => {
                if !self.vpn_running || self.vpn_probing {
                    return;
                }
                if let Some(port) = self.vpn_port {
                    self.vpn_probing = true;
                    self.vpn_probe = "Проверяем HTTPS через VPN…".into();
                    self.sync_toolbar();
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let result = vpn::probe(port);
                        let _ = proxy.send_event(AppEvent::VpnProbed(result));
                    });
                }
            }
            UiCommand::VpnScope { system } => {
                if self.private_mode
                    || self.vpn_vault.enabled
                    || self.vpn_vault.system_scope == system
                {
                    return;
                }
                #[cfg(windows)]
                {
                    let mut next = self.vpn_vault.as_ref().clone();
                    next.system_scope = system;
                    if literust_browser::vpn_platform::save(&profile_root(), &next).is_err() {
                        self.notice_localized("Не удалось сохранить область VPN");
                        return;
                    }
                    self.vpn_vault = std::rc::Rc::new(next);
                    self.sync_toolbar();
                }
                #[cfg(not(windows))]
                self.notice_localized("VPN-хаб поддерживается в Windows-сборке");
            }
            UiCommand::VpnImport {
                value,
                kind,
                active_server,
            } => {
                if active_server != self.vpn_vault.enabled.then_some(self.vpn_vault.selected)
                    || self.private_mode
                    || self.vpn_importing
                    || (self.vpn_vault.enabled
                        && (self.vpn_vault.system_scope
                            || !self.vpn_running
                            || self.vpn_port.is_none()))
                {
                    self.notice_localized("Импорт недоступен в этом режиме VPN");
                    return;
                }
                if value.len() > vpn::MAX_IMPORT {
                    self.notice_localized("Размер ключей превышает 1 MiB");
                    return;
                }
                self.vpn_importing = true;
                self.sync_toolbar();
                let proxy = self.proxy.clone();
                let port = self.vpn_port;
                std::thread::spawn(move || {
                    let result = vpn::import_with_kind(&value, port, kind);
                    let _ = proxy.send_event(AppEvent::VpnImported(result));
                });
            }
            UiCommand::VpnApply {
                enabled,
                selected,
                system,
            } => {
                if self.private_mode || self.vpn_importing {
                    self.notice_localized(
                        "Изменение VPN доступно в обычном окне после завершения импорта",
                    );
                    return;
                }
                if enabled && selected >= self.vpn_vault.nodes.len() {
                    self.notice_localized("Сначала импортируйте и выберите сервер");
                    return;
                }
                if self.pages.values().any(LivePage::busy) {
                    self.notice_localized("Дождитесь завершения скачиваний перед изменением VPN.");
                    return;
                }
                #[cfg(windows)]
                if self.vpn_vault.enabled && enabled && !self.vpn_vault.system_scope && !system {
                    if self.vpn_vault.selected == selected && self.vpn_running {
                        return;
                    }
                    if self.vpn_probing {
                        self.notice_localized("Дождитесь окончания проверки VPN.");
                        return;
                    }
                    let mut candidate = (*self.vpn_vault).clone();
                    candidate.selected = selected;
                    self.vpn_hot_request = Some(candidate);
                    return;
                }
                #[cfg(windows)]
                {
                    let mut next = self.vpn_vault.as_ref().clone();
                    next.system_scope = system;
                    next.enabled = enabled;
                    next.selected = selected;
                    if literust_browser::vpn_platform::save(&profile_root(), &next).is_err() {
                        self.notice_localized("Не удалось сохранить защищённые настройки VPN");
                        return;
                    }
                    self.vpn_vault = std::rc::Rc::new(next);
                    self.restart_requested = true;
                }
                #[cfg(not(windows))]
                {
                    let _ = system;
                    self.notice_localized("VPN-хаб поддерживается в Windows-сборке");
                }
            }
            UiCommand::GoogleAccountExternal => {
                if !self.private_mode && google_passwords::open_official_account().is_err() {
                    self.notice_localized("Не удалось открыть системный браузер");
                }
            }
            UiCommand::WindowMinimize => self.window.set_minimized(true),
            UiCommand::WindowMaximize => {
                self.window.set_maximized(!self.window.is_maximized());
                self.sync_toolbar();
            }
            UiCommand::WindowClose => self.window_close_request(),
            UiCommand::WindowDrag => {
                let _ = self.window.drag_window();
            }
            UiCommand::DockReady => {
                self.dock_state_cache.get_mut().clear();
                self.sync_toolbar();
            }
            UiCommand::DuplicateTab => {
                if self.current_url() == storage::OFFICE {
                    return;
                }
                let url = self.data.tabs[self.data.active].url.clone();
                let before = self.data.tabs.len();
                self.new_tab(Some(&url));
                if self.data.tabs.len() > before {
                    self.data.active = self.data.tabs.len() - 1;
                    self.show_active();
                    self.persist();
                }
            }
            UiCommand::SetAccountPrompt { always } => {
                self.data.account_prompt_seen = true;
                self.data.account_prompt_always = always;
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::OpenAccount { provider } => {
                if let Some(url) = literust_browser::accounts::url(&provider) {
                    self.navigate_internal(url);
                    self.persist();
                }
            }
            UiCommand::SetBackgroundStyle { value } => {
                self.data.background_style = value.validated();
                self.persist();
                self.refresh_newtabs();
                self.sync_toolbar();
            }
            UiCommand::NoteCreate => {
                if let Some(id) = self.data.notebook.create(unix_seconds()) {
                    self.note_changed(Some(id));
                } else {
                    self.note_status("Достигнут предел заметок.");
                }
            }
            UiCommand::NoteEdit { id, edit } => {
                if self.data.notebook.edit(id, edit, unix_seconds()) {
                    self.note_changed(None);
                } else {
                    self.note_status("Не удалось обновить заметку.");
                }
            }
            UiCommand::NoteLink { id, attach } => {
                let url = self.current_url().to_owned();
                if self
                    .data
                    .notebook
                    .set_link(id, attach.then_some(url.as_str()), unix_seconds())
                {
                    self.note_changed(None);
                } else {
                    self.note_status("Не удалось связать заметку с текущей страницей.");
                }
            }
            UiCommand::NoteRemove { id } => {
                if self.data.notebook.remove(id) {
                    self.note_changed(None);
                }
            }
            UiCommand::SetHiddenTools { tools } => {
                self.data.hidden_tools = page_tools::hidden_tools(tools);
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::TranslateSelection => self.request_translation(),
            UiCommand::TranslateOpen { language } => {
                if let Some(url) = self
                    .take_current_translation()
                    .and_then(|text| page_tools::translation_address(&text, language))
                {
                    self.new_tab(Some(&url));
                }
            }
            UiCommand::SavePage => self.save_page(),
            UiCommand::PrintPage => {
                if self.current_url() == storage::OFFICE {
                    if self.office.pdf_reader_open() {
                        self.notice(self.ui_language.pick(
                            "Закройте просмотр PDF перед печатью документа редактора.",
                            "Close the PDF reader before printing the editor document.",
                        ));
                    } else {
                        let _ = self
                            .toolbar
                            .evaluate_script("window.officeRequestPreview?.();");
                    }
                } else {
                    self.print_page();
                }
            }
            UiCommand::PrintNative { source } => {
                if self.confirm_print_source(&source) {
                    self.print_page();
                }
            }
            UiCommand::OpenCertificates =>
            {
                #[cfg(windows)]
                if let Err(err) = windows_platform::open_certificates() {
                    self.notice(&format!(
                        "{}: {err}",
                        self.ui_language.pick(
                            "Не удалось открыть сертификаты Windows",
                            "Unable to open Windows certificates"
                        )
                    ));
                }
            }
            UiCommand::PrintPdf {
                source,
                header,
                footer,
                captions,
                backgrounds,
                layout,
            } => {
                if self.confirm_print_source(&source) {
                    self.print_pdf(&header, &footer, captions, backgrounds, layout);
                }
            }
            UiCommand::SetOnlineSuggestions { enabled } => {
                if !self.private_mode {
                    if self.data.online_suggestions != enabled {
                        self.cancel_all_suggestions();
                    }
                    self.data.online_suggestions = enabled;
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::HomeSuggest { query, request } => self.suggest(query, request, true),
            // CancelHomeSuggest is handled only with its trusted InternalCommand document identity.
            UiCommand::CancelHomeSuggest { .. } => {}
            UiCommand::HomeSearch { query } => {
                if self.current_url() == NEW_TAB {
                    self.pick_omnibox(omnibox::Action::Search { query }, None);
                }
            }
            UiCommand::Suggest {
                query,
                request,
                workspace,
            } => {
                if workspace == self.workspace_id() {
                    self.suggest(query, request, false);
                }
            }
            UiCommand::CancelSuggest { request, workspace } => {
                self.cancel_toolbar_suggestions(request, workspace);
            }
            UiCommand::OmniboxPick {
                target,
                workspace,
                pane,
            } => {
                if workspace == self.workspace_id() {
                    self.pick_omnibox(target, pane);
                }
            }
            UiCommand::SuggestionPanel { rows } => {
                let rows = if self.appearance_open { 0 } else { rows.min(6) };
                if self.suggestion_rows != rows {
                    self.suggestion_rows = rows;
                    self.resize();
                }
            }
            UiCommand::Ready => {
                if self.ready {
                    return;
                }
                self.sync_icons();
                if !self.app_icon_applied && self.data.custom_icons.contains_key("app") {
                    self.app_icon_applied = true;
                    self.update_app_icon();
                }
                if self.vpn_vault.enabled
                    && self.vpn_vault.system_scope
                    && !self.system_vpn_running()
                    && !self.private_mode
                {
                    self.notice_localized("VPN всего компьютера не запущен. Защищены только вкладки браузера. Откройте VPN-хаб и подтвердите запрос Windows.");
                }
                if !self.account_prompt_checked {
                    self.account_prompt_checked = true;
                    if !self.private_mode
                        && !std::env::args().any(|a| a == "--resume-after-restart")
                        && (!self.data.account_prompt_seen || self.data.account_prompt_always)
                    {
                        let _ = self
                            .toolbar
                            .evaluate_script("window.openPanel?.('accounts');");
                    }
                }
                self.ready = true;
                startup_log("Toolbar JavaScript ready");
                self.window.set_visible(true);
                let _ = self.toolbar.set_visible(true);
                let _ = self.dock.set_visible(true);
                self.resize();
                let _ = self.toolbar.focus();
                self.window.request_redraw();
                self.sync_toolbar();
                startup_trace::phase(StartupPhase::InterfaceVisible);
                let _ = self.proxy.send_event(AppEvent::InitializePages);
            }
            UiCommand::Navigate { value } => self.navigate(&value),
            UiCommand::Back => {
                if self.data.tabs[self.data.active].go_back() {
                    self.cancel_all_suggestions();
                    self.load_active_as(NavigationIntent::Back);
                    self.persist();
                }
            }
            UiCommand::Forward => {
                if self.data.tabs[self.data.active].go_forward() {
                    self.cancel_all_suggestions();
                    self.load_active_as(NavigationIntent::Forward);
                    self.persist();
                }
            }
            UiCommand::Reload => {
                if !valid_web_url(self.current_url()) {
                    self.load_active();
                } else if let Some(page) = self.pages.get(&self.active_id()) {
                    self.reload_native_page(page, "Reload");
                }
            }
            UiCommand::Home => {
                let home = self.data.browser_settings.home().to_owned();
                self.navigate_internal(&home);
            }
            UiCommand::NewTab => self.new_tab(Some(NEW_TAB)),
            UiCommand::NewWindow => {
                if self.private_mode {
                    if let Err(error) = std::env::current_exe().and_then(|executable| {
                        Command::new(executable)
                            .arg("--profile")
                            .arg(current_profile_id())
                            .arg("--new-window")
                            .spawn()
                    }) {
                        self.notice(&error.to_string());
                    }
                } else {
                    self.new_window_requested = true;
                }
            }
            UiCommand::NextWindow => self.next_window_requested = true,
            UiCommand::Split { operation } => self.run_split(operation),
            UiCommand::TabGroup { operation } => {
                self.smart_close_dismiss();
                let formerly_pinned = self.pinned_page_ids();
                if self
                    .data
                    .tab_groups
                    .apply(&mut self.data.tabs, &mut self.data.active, operation)
                {
                    self.tab_group_resources_changed(formerly_pinned);
                    self.persist();
                    self.sync_toolbar();
                } else {
                    self.notice_localized("Проверьте имя группы и выбранные вкладки.");
                }
            }
            UiCommand::MoveTab {
                source,
                target,
                after,
            } => {
                self.smart_close_dismiss();
                let formerly_pinned = self.pinned_page_ids();
                if self.data.tab_groups.move_tab(
                    &mut self.data.tabs,
                    &mut self.data.active,
                    source,
                    target,
                    after,
                ) {
                    self.tab_group_resources_changed(formerly_pinned);
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::SelectTab { index, tab_id } => {
                if self.tab_selection_matches(index, tab_id) && index != self.data.active {
                    self.data.active = index;
                    self.show_active();
                    self.persist();
                }
            }
            UiCommand::CloseTab { index, tab_id } => {
                self.smart_close_request(index, tab_id);
            }
            UiCommand::WindowCloseDecision {
                window,
                serial,
                close,
            } => self.window_close_decision(&window, &serial, close),
            UiCommand::SmartCloseDecision {
                window,
                serial,
                close,
            } => {
                self.smart_close_decision(&window, &serial, close);
            }
            UiCommand::ToggleBookmark => {
                if self.private_mode {
                    self.notice_localized("В приватном окне закладки не записываются на диск.");
                    return;
                }
                let tab = &self.data.tabs[self.data.active];
                let (url, title) = (tab.url.clone(), tab.title.clone());
                if !self.data.bookmarked(&url)
                    && self.data.bookmarks.len() >= storage::MAX_BOOKMARKS
                {
                    self.notice_localized(
                        "Достигнут лимит закладок. Удалите ненужную закладку перед добавлением.",
                    );
                    return;
                }
                self.data.toggle_bookmark(&url, &title);
                self.persist();
                if self.current_url() == BOOKMARKS {
                    self.load_active();
                } else {
                    self.sync_toolbar();
                }
            }
            UiCommand::ShowBookmarks => self.open_service(BOOKMARKS),
            UiCommand::ShowHistory => self.open_library(HISTORY),
            UiCommand::ShowDownloads => self.open_service(DOWNLOADS),
            UiCommand::DownloadControl { id, operation } => {
                #[cfg(windows)]
                if !self.downloads.control(id, operation) {
                    self.notice_localized("Действие для этой загрузки недоступно.");
                    self.sync_manager();
                }
                #[cfg(not(windows))]
                let _ = (id, operation);
            }
            UiCommand::DownloadFolder { id } => {
                #[cfg(windows)]
                {
                    use tao::platform::windows::WindowExtWindows;
                    let opened = self
                        .data
                        .downloads
                        .iter()
                        .find(|entry| entry.id == id)
                        .is_some_and(|entry| {
                            windows_platform::open_download_folder(
                                windows::Win32::Foundation::HWND(self.window.hwnd() as _),
                                Path::new(&entry.file),
                            )
                        });
                    if !opened {
                        self.notice_localized("Папка загрузки недоступна.");
                    }
                }
                #[cfg(not(windows))]
                let _ = id;
            }
            UiCommand::BookmarkUpdate(edit) => {
                if !self.private_mode {
                    if !self.data.update_bookmark(edit) {
                        self.notice_localized("Закладка или папка недоступна.");
                    }
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::BookmarkRemove { url } => {
                if !self.private_mode {
                    self.data.remove_bookmark(&url);
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::BookmarkFolder { previous, name } => {
                if !self.private_mode {
                    if !self
                        .data
                        .update_bookmark_folder(previous.as_deref(), name.as_deref())
                    {
                        self.notice_localized(
                            "Проверьте имя папки. Имена папок должны быть уникальными.",
                        );
                    }
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::ExportBookmarks => {
                if self.private_mode {
                    self.notice_localized("Экспорт закладок недоступен в приватном окне.");
                } else if self.data.bookmarks.is_empty() {
                    self.notice_localized("Нет закладок для экспорта.");
                } else {
                    match export_bookmarks(&self.data) {
                        Ok(path) => self.notice(&format!(
                            "Экспортировано {} закладок: {}",
                            self.data.bookmarks.len(),
                            path.display()
                        )),
                        Err(err) => {
                            self.notice(&format!("Не удалось экспортировать закладки: {err}"))
                        }
                    }
                }
            }
            UiCommand::ClearDownloadHistory => {
                #[cfg(windows)]
                self.data
                    .downloads
                    .retain(|entry| self.downloads.contains(entry.id));
                #[cfg(not(windows))]
                self.data.downloads.clear();
                self.persist();
                if self.current_url() == DOWNLOADS {
                    self.load_active();
                } else {
                    self.sync_toolbar();
                }
                if self.private_mode {
                    self.notice_localized("История завершённых загрузок очищена.");
                }
            }
            UiCommand::ClearHistory => {
                self.invalidate_history_runtime();
                self.data.clear_history();
                self.closed_tabs.clear();
                self.refresh_history_pages();
                self.persist();
                self.sync_toolbar();
                if self.private_mode {
                    self.notice_localized("История LiteRust удалена. Cookies и кэш не затронуты.");
                }
            }
            UiCommand::ImportBookmarks { html_base64 } => {
                if self.private_mode {
                    self.notice_localized("Импорт закладок недоступен в приватном окне.");
                    return;
                }
                match import::import_wire_bookmarks(&mut self.data, &html_base64) {
                    Ok(stats) => {
                        self.persist();
                        if self.current_url() == BOOKMARKS {
                            self.load_active();
                        } else {
                            self.sync_toolbar();
                        }
                        self.notice(&format!(
                            "Импорт завершён: +{} закладок, {} повторов, {} неподдерживаемых, {} сверх лимита.",
                            stats.added, stats.duplicates, stats.rejected, stats.skipped_capacity,
                        ));
                    }
                    Err(err) => self.notice_localized(err),
                }
            }
            UiCommand::AppearancePanel { open, name } => {
                let had_tools = self.panel.as_deref() == Some("tools");
                if open != self.appearance_open
                    || (open && name.as_deref() != self.panel.as_deref())
                {
                    self.copy_panel_boundary();
                    self.cancel_checkpoint_refresh();
                    self.smart_close_dismiss();
                }
                if name.as_deref() == Some("vpn") {
                    let _ = self
                        .toolbar
                        .set_background_color(Self::chrome_background(&self.data));
                }
                self.appearance_open = open;
                self.panel = if open { name } else { None };
                self.diagnostic_preview = None;
                if self.panel.as_deref() != Some("tools") {
                    self.translation_selection = None;
                    self.translation_request = self.translation_request.wrapping_add(1);
                }
                self.suggestion_rows = 0;
                if !open {
                    self.shortcuts.borrow_mut().recording = false;
                }
                if open {
                    let _ = self.toolbar.focus();
                }
                for (id, page) in &self.pages {
                    let _ = page.view.set_visible(
                        (!open || self.panel.as_deref() == Some("vpn")) && self.is_visible_tab(*id),
                    );
                }
                self.resize();
                if had_tools != (self.panel.as_deref() == Some("tools")) {
                    self.sync_toolbar();
                    return;
                }
                self.sync_manager();
                self.sync_work_center();
                self.sync_page_evidence();
            }
            UiCommand::SetAppearance {
                design,
                theme,
                base_palette,
                clear_base,
                reset_colors,
            } => {
                if design >= 30 || theme >= 330 {
                    return;
                }
                if base_palette.as_ref().is_some_and(|base| {
                    base.background_color.is_some_and(|v| v > 0xffffff)
                        || base.accent.is_some_and(|v| v > 0xffffff)
                }) {
                    return;
                }
                if reset_colors {
                    self.data.reset_colors();
                } else if clear_base {
                    self.data.base_palette = None;
                }
                // A newly selected palette replaces the old base after a reset.
                if let Some(base) = base_palette {
                    self.data.base_palette = Some(*base);
                }
                self.data.appearance = storage::Appearance { design, theme };
                self.sync_workspace_style();
                self.persist();
                self.sync_toolbar();
                #[cfg(windows)]
                if let Some(page) = self.pages.get(&self.active_id()) {
                    let _ = windows_platform::color_scheme(&page.view, self.dark_theme());
                }
                let settings = serde_json::to_string(&self.data.appearance).unwrap_or_default();
                for (id, page) in &self.pages {
                    if self
                        .data
                        .tabs
                        .iter()
                        .any(|t| t.id == *id && t.url.starts_with("literust://"))
                    {
                        let _ = page
                            .view
                            .evaluate_script(&format!("window.applyAppearance?.({settings});"));
                    }
                }
            }
            UiCommand::DiscardBackground => self.start_manual_release(),
            UiCommand::SetResourceMode { mode } => self.set_resource_mode(mode),
            UiCommand::SampleResources => self.sample_resources(),
            UiCommand::ReadDiagnostics { preview } => self.show_diagnostics(preview),
            UiCommand::ExportDiagnostics => self.export_diagnostics(),
            UiCommand::SetBackgroundPolicy { policy } => self.set_background_policy(policy),
            UiCommand::OpenGoogleAccount => {
                if self.private_mode {
                    self.notice_localized(
                        "Для постоянного входа откройте Google в обычном окне LiteRust.",
                    );
                    return;
                }
                if let Some(index) = self.data.tabs.iter().position(|t| {
                    url::Url::parse(&t.url).ok().is_some_and(|u| {
                        matches!(
                            u.host_str(),
                            Some("myaccount.google.com" | "accounts.google.com")
                        )
                    })
                }) {
                    self.data.active = index;
                    self.show_active();
                } else if self.data.tabs.len() < MAX_TABS {
                    self.new_tab(Some(google_passwords::OFFICIAL_ACCOUNT_URL));
                } else {
                    self.navigate_internal(google_passwords::OFFICIAL_ACCOUNT_URL);
                }
                self.persist();
            }
            UiCommand::OpenYandexSecurity => self.new_tab(Some("https://id.yandex.ru/security")),
            UiCommand::OpenGooglePasswords => {
                self.new_tab(Some(google_passwords::OFFICIAL_MANAGER_URL));
            }
            UiCommand::ClearSiteData => {
                if let Some(page) = self.pages.get(&self.active_id()) {
                    match page.view.clear_all_browsing_data() {
                        Ok(()) => self.notice_localized(
                            "Запрошена очистка всех данных сайтов WebView2, включая cookies и кэш.",
                        ),
                        Err(err) => {
                            self.notice(&format!("Не удалось очистить данные сайтов: {err}"))
                        }
                    }
                }
            }
            UiCommand::NewPrivateWindow => {
                match std::env::current_exe().and_then(|exe| Command::new(exe).arg("--profile").arg(current_profile_id()).arg("--private").arg(self.ui_language.pick("--ui-ru", "--ui-en")).spawn()) {
                    Ok(_) => self.notice_localized("Открыто отдельное приватное окно. Файлы загрузок всё равно сохраняются на диск."),
                    Err(err) => self.notice(&format!("Не удалось открыть приватное окно: {err}")),
                }
            }
            UiCommand::ToggleNetworkBlocking => {
                self.data.network_blocking = !self.data.network_blocking;
                self.update_filter_for_live_pages();
                self.persist();
                self.sync_toolbar();
                if valid_web_url(self.current_url()) {
                    if let Some(page) = self.pages.get(&self.active_id()) {
                        self.reload_native_page(page, "Filter reload");
                    }
                }
                self.notice(if self.data.network_blocking {
                    "Экспериментальный сетевой фильтр включён. Блокирует ограниченный список рекламных хостов, некоторые сайты могут работать неправильно."
                } else {
                    "Сетевой фильтр выключен. Правила отменены, активная страница обновлена."
                });
            }
            UiCommand::ToggleAutoDiscard => {
                self.set_resource_mode(if self.data.auto_discard {
                    tab_resources::Mode::Manual
                } else {
                    tab_resources::Mode::Automatic
                });
            }
            UiCommand::CycleMemoryMode => {
                let mode = self.resource_mode();
                self.data.cycle_live_tab_budget();
                self.set_resource_mode(mode);
            }
            UiCommand::ToggleSiteAdblock => {
                let url = self.current_url().to_owned();
                if !self.data.network_blocking {
                    self.notice_localized(
                        "Включите сетевой AdBlock, чтобы управлять исключениями для сайтов.",
                    );
                    return;
                }
                let Some(host) = storage::site_host(&url) else {
                    self.notice_localized(
                        "Исключение доступно только для открытого HTTP(S)-сайта.",
                    );
                    return;
                };
                match self.data.toggle_adblock_exception(&url) {
                    Some(is_excepted) => {
                        self.update_filter_for_live_pages();
                        self.persist();
                        self.sync_toolbar();
                        if let Some(page) = self.pages.get(&self.active_id()) {
                            self.reload_native_page(page, "Filter reload");
                        }
                        self.notice(&format!(
                            "Сетевой AdBlock для {host}: {}. Активная страница обновлена.",
                            if is_excepted {
                                "выключен"
                            } else {
                                "включён"
                            },
                        ));
                    }
                    None => self.notice_localized(
                        "Не удалось изменить исключение (возможно, достигнут лимит 256 сайтов).",
                    ),
                }
            }
            UiCommand::ToggleCosmeticFilter => {
                if self.pages.values().any(LivePage::busy) {
                    self.notice_localized(
                        "Дождитесь завершения загрузок перед пересозданием вкладок.",
                    );
                    return;
                }
                self.data.cosmetic_filter = !self.data.cosmetic_filter;
                // Initialization scripts are fixed at WebView construction time.
                // Rebuild all live WebViews for reliable toggle semantics.
                self.pages.clear();
                self.show_active();
                self.persist();
                self.notice_localized("Косметический фильтр переключён. Вкладки перезагрузятся. Он скрывает часть баннеров, но НЕ блокирует рекламные запросы.");
            }
        }
    }

    fn invalidate_history_runtime(&mut self) {
        #[cfg(windows)]
        self.pencil_boundary();
        #[cfg(windows)]
        self.cancel_live_revisit();
        #[cfg(windows)]
        self.link_origin.boundary();
        #[cfg(windows)]
        self.heading_boundary();
        #[cfg(windows)]
        for page in self.pages.values() {
            page.history
                .borrow_mut()
                .boundary(!self.private_mode && self.data.browser_settings.history_enabled);
        }
    }

    fn reload_native_page(&self, page: &LivePage, label: &str) {
        #[cfg(windows)]
        self.pencil_boundary();
        #[cfg(windows)]
        {
            page.history
                .borrow_mut()
                .issue(NavigationIntent::Reload, self.current_url());
            page.navigation_serial
                .set(page.navigation_serial.get().wrapping_add(1));
        }
        if let Err(err) = page.view.reload() {
            #[cfg(windows)]
            page.history.borrow_mut().missing_metadata();
            eprintln!("{label}: {err}");
        }
    }

    fn visit_history_node(
        &mut self,
        tab_id: u64,
        generation: u64,
        workspace: workspaces::Id,
        navigation_serial: u64,
        token: u64,
        id: u64,
    ) {
        if self.private_mode
            || self.workspace_id() != workspace
            || self.active_id() != tab_id
            || self.current_url() != HISTORY
            || !self.pages.get(&tab_id).is_some_and(|page| {
                page.generation == generation
                    && page.workspace == workspace
                    && page.allow_internal_navigation.get()
                    && page.navigation_serial.get() == navigation_serial
                    && page.history_shell.get() == Some(token)
                    && page.history_shell_delivered.get() == Some(token)
            })
        {
            return;
        }
        // Never trust a URL supplied by document script. Resolve only the opaque
        // ID from the latest shared profile and repeat normal navigation policy.
        let Some(url) = self
            .data
            .history_tree
            .nodes()
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.url.clone())
        else {
            return;
        };
        self.navigate_internal_as(&url, NavigationIntent::Revisit(id));
    }

    #[cfg(windows)]
    fn fail_history_shell(&self, tab_id: u64, generation: u64) {
        if let Some(page) = self
            .pages
            .get(&tab_id)
            .filter(|p| p.generation == generation && p.allow_internal_navigation.get())
        {
            if let Some(token) = page
                .history_shell
                .get()
                .filter(|t| page.history_shell_delivered.get() != Some(*t))
            {
                let _ = page
                    .view
                    .evaluate_script(&history_page::batch_failed_script(token));
            }
        }
    }

    fn deliver_history_shell(&self, tab_id: u64, generation: u64) {
        let Some(page) = self.pages.get(&tab_id) else {
            return;
        };
        let Some(token) = page.history_shell.get() else {
            return;
        };
        if page.generation != generation
            || !page.allow_internal_navigation.get()
            || page.history_shell_delivered.get() == Some(token)
            || self
                .data
                .tab_in_workspace(page.workspace, tab_id)
                .is_none_or(|tab| tab.url != HISTORY)
        {
            return;
        }
        // The native successful HTML completion may have an empty Source on
        // some runtimes. Never dispatch profile batches into an unidentified
        // live document; verify its current app-owned top-level source first.
        #[cfg(windows)]
        if !page
            .view
            .url()
            .is_ok_and(|url| history_runtime::html_url(&url))
        {
            self.fail_history_shell(tab_id, generation);
            return;
        }
        for script in
            history_page::batch_scripts(&self.data.history, self.data.history_tree.nodes(), token)
        {
            // This identity check is repeated after every native call; the
            // receiving HTML separately rejects a stale/foreign token.
            if page.history_shell.get() != Some(token) || !page.allow_internal_navigation.get() {
                return;
            }
            if page.view.evaluate_script(&script).is_err() {
                let _ = page
                    .view
                    .evaluate_script(&history_page::batch_failed_script(token));
                return;
            }
        }
        if page.history_shell.get() == Some(token) && page.allow_internal_navigation.get() {
            page.history_shell_delivered.set(Some(token));
        }
    }

    #[cfg(windows)]
    fn native_history_started(&mut self, tab_id: u64, generation: u64, serial: u64) {
        if let Some(page) = self
            .pages
            .get_mut(&tab_id)
            .filter(|p| p.generation == generation && p.navigation_serial.get() == serial)
        {
            page.loading = true;
            page.idle_hint_approved = None;
            self.cancel_home_document_requests(tab_id);
            self.update_background_hints(std::time::Instant::now());
            if self.is_visible_tab(tab_id) {
                self.sync_toolbar();
            }
        }
    }

    #[cfg(windows)]
    fn native_history_title(
        &mut self,
        tab_id: u64,
        generation: u64,
        update: history_runtime::TitleUpdate,
    ) {
        let Some(page) = self
            .pages
            .get(&tab_id)
            .filter(|p| p.generation == generation)
        else {
            return;
        };
        let runtime = page.history.clone();
        let Some((url, visit)) = runtime.borrow().title_identity(&update) else {
            return;
        };
        let title = storage::compact_title(update.title.trim());
        if title.is_empty() {
            return;
        }
        let Some(tab) = self.tab_for_page_mut(tab_id).filter(|tab| tab.url == url) else {
            return;
        };
        tab.title = title.clone();
        if let Some(id) = visit {
            if self
                .data
                .history_tree
                .nodes()
                .iter()
                .any(|node| node.id == id && node.url == url)
            {
                self.data.update_tree_title(self.private_mode, id, &title);
            }
        }
        // The flat list has no occurrence ID; updating its newest equal URL
        // could modify a different tab's record. Keep its completion-time title.
        self.persist();
        if self.active_id() == tab_id {
            self.sync_toolbar();
        }
    }

    #[cfg(windows)]
    fn native_history_finished(
        &mut self,
        tab_id: u64,
        generation: u64,
        event: history_runtime::Finished,
    ) {
        let Some(page) = self
            .pages
            .get(&tab_id)
            .filter(|p| p.generation == generation)
        else {
            return;
        };
        let runtime = page.history.clone();
        let consumed = runtime.borrow_mut().consume(&event, |commit| {
            if !event.recordable || self.private_mode || !self.data.browser_settings.history_enabled
            {
                return None;
            }
            use literust_browser::history_cursor::Commit;
            match commit {
                Commit::Create { parent, url } => {
                    self.data
                        .record_tree_visit(self.private_mode, parent, url, &event.title)
                }
                Commit::Reuse { id, url } => {
                    let matches = self
                        .data
                        .history_tree
                        .nodes()
                        .iter()
                        .any(|node| node.id == id && node.url == url);
                    if matches {
                        self.data
                            .update_tree_title(self.private_mode, id, &event.title);
                        Some(id)
                    } else {
                        None
                    }
                }
            }
        });
        if !consumed {
            return;
        }
        if !event.success {
            if let Some(page) = self.pages.get_mut(&tab_id) {
                page.loading = false;
            }
            self.update_background_hints(std::time::Instant::now());
            if self.is_visible_tab(tab_id) {
                self.sync_toolbar();
            }
            return;
        }
        if event.html {
            if event.html_ready {
                self.deliver_history_shell(tab_id, generation);
            } else {
                self.fail_history_shell(tab_id, generation);
            }
        } else {
            let title = storage::compact_title(event.title.trim());
            let title = self.tab_for_page_mut(tab_id).map(|tab| {
                if event.barrier_invalidated || event.host && valid_web_url(&tab.url) {
                    // Never rebuild cleared tab history from a late completion.
                    // A host redirect also replaces its tentative address.
                    if tab.url != event.url {
                        tab.url.clone_from(&event.url);
                    }
                } else {
                    tab.navigate(&event.url);
                }
                if !title.is_empty() {
                    tab.title = title;
                }
                tab.title.clone()
            });
            if event.recordable && !self.private_mode && self.data.browser_settings.history_enabled
            {
                if let Some(title) = title {
                    self.data.record_visit(&event.url, &title);
                }
            }
        }
        self.on_page_event(tab_id, generation, event.url, false);
        self.finish_revisit_navigation(tab_id, generation);
    }

    fn on_wry_page(&mut self, tab_id: u64, generation: u64, url: String, loading: bool) {
        #[cfg(windows)]
        let block = self.filter_enabled_for(&url);
        #[cfg(windows)]
        if let Some(page) = self
            .pages
            .get_mut(&tab_id)
            .filter(|p| p.generation == generation && p._history_observer.is_some())
        {
            // Wry's ContentLoading can update network rules, but its completion
            // reports only the sender's current URL and lacks an exact native ID.
            // It must not update a web address/title or record a visit.
            if loading && valid_web_url(&url) {
                let _ = network_block::apply(&page.view, block);
            } else if !loading && page.history.borrow().can_end_loading_hint() {
                // Metadata errors can leave no trustworthy visit. Wry may
                // release the loading spinner, never restore history identity.
                page.loading = false;
                if page.allow_internal_navigation.get() && !valid_web_url(&url) {
                    self.fail_history_shell(tab_id, generation);
                    self.on_page_event(tab_id, generation, url, false);
                } else if self.is_visible_tab(tab_id) {
                    self.sync_toolbar();
                }
            }
            return;
        }
        self.on_page_event(tab_id, generation, url.clone(), loading);
        #[cfg(not(windows))]
        if !loading && (url == "about:blank" || url.starts_with("data:text/html")) {
            self.deliver_history_shell(tab_id, generation);
        }
    }

    fn matching_view(&self, tab_id: u64, generation: u64) -> bool {
        self.pages
            .get(&tab_id)
            .is_some_and(|p| p.generation == generation)
    }

    fn on_page_event(&mut self, tab_id: u64, generation: u64, url: String, loading: bool) {
        if !self.matching_view(tab_id, generation) {
            return;
        }
        // Initial NavigateToString callbacks can arrive after load_url. They
        // must not mark the later network navigation as finished.
        if url == "about:blank"
            && self
                .pages
                .get(&tab_id)
                .is_some_and(|p| !p.allow_internal_navigation.get())
        {
            return;
        }
        let enabled_for_url = self.filter_enabled_for(&url);
        if loading {
            self.cancel_home_document_requests(tab_id);
        }
        if let Some(page) = self.pages.get_mut(&tab_id) {
            page.loading = loading;
            if loading {
                page.navigation_serial
                    .set(page.navigation_serial.get().wrapping_add(1));
                #[cfg(windows)]
                {
                    page.idle_hint_approved = None;
                }
            }
            if !loading && valid_web_url(&url) {
                // Preserve readable default HTML on sites that do not specify a background.
                let _ = page.view.set_background_color((255, 255, 255, 255));
            }
            // Handles in-page/cross-site navigation and redirects, possibly after
            // the first request. Do not present this as comprehensive blocking.
            #[cfg(windows)]
            if loading {
                if let Err(err) = network_block::apply(&page.view, enabled_for_url) {
                    eprintln!("Cannot adjust filter on page load: {err}");
                    note_diagnostic(diagnostics::Event::NetworkRulesFailed);
                }
            }
            #[cfg(not(windows))]
            let _ = enabled_for_url;
        }
        if valid_web_url(&url) {
            let _title = self.tab_for_page_mut(tab_id).map(|tab| {
                if tab.url != url {
                    tab.navigate(&url);
                }
                tab.title.clone()
            });
            #[cfg(not(windows))]
            if !loading && !self.private_mode {
                if let Some(title) = _title {
                    self.data.record_visit(&url, &title);
                }
            }
        }
        let mut discarded = false;
        if !loading {
            if self.first_document == Some((tab_id, generation)) && !url.is_empty() {
                startup_trace::phase(StartupPhase::FirstDocumentLoaded);
                note_diagnostic(diagnostics::Event::FirstDocumentLoaded);
                self.first_document = None;
            }
            if valid_web_url(&url) {
                let position = self
                    .tab_for_page_mut(tab_id)
                    .and_then(|tab| tab.scroll_position.take());
                if let (Some([x, y]), Some(page)) = (position, self.pages.get(&tab_id)) {
                    let _ = page.view.evaluate_script(&format!(
                        "requestAnimationFrame(() => {{ if (scrollX === 0 && scrollY === 0) scrollTo({x},{y}); }});"
                    ));
                }
            }
            if self.home_refresh_pending(tab_id) {
                let script =
                    literust_browser::newtab::presentation_script(&self.data, self.ui_language);
                self.sync_home_presentation_page(tab_id, &script);
            }
            discarded = self.enforce_page_budget();
            self.persist();
        }
        self.update_background_hints(std::time::Instant::now());
        if self.is_visible_tab(tab_id) || discarded {
            self.sync_toolbar();
        }
    }

    fn on_title(&mut self, tab_id: u64, generation: u64, title: String) {
        if !self.matching_view(tab_id, generation) {
            return;
        }
        let title = storage::compact_title(title.trim());
        if title.is_empty() {
            return;
        }
        if let Some(tab) = self
            .tab_for_page_mut(tab_id)
            .filter(|tab| valid_web_url(&tab.url))
        {
            tab.title = title.clone();
            let url = tab.url.clone();
            #[cfg(not(windows))]
            self.data.update_history_title(&url, &title);
            #[cfg(windows)]
            let _ = url;
            self.persist();
            if self.active_id() == tab_id {
                self.sync_toolbar();
            }
        }
    }

    fn on_download_start(&mut self, id: u64, url: String, file: String) {
        self.data.record_download_start(id, url, file);
        note_diagnostic(diagnostics::Event::DownloadStarted);
        self.update_background_hints(std::time::Instant::now());
        if self.data.downloads.len() > storage::MAX_DOWNLOADS {
            #[cfg(windows)]
            let evict = self
                .data
                .downloads
                .iter()
                .position(|entry| !self.downloads.contains(entry.id));
            #[cfg(not(windows))]
            let evict = Some(0);
            if let Some(index) = evict {
                self.data.downloads.remove(index);
            }
        }
        self.persist();
        self.sync_toolbar();
    }
    fn on_download_state(
        &mut self,
        id: u64,
        file: &Path,
        status: storage::DownloadStatus,
        progress: storage::DownloadProgress,
    ) {
        let terminal = !progress.can_cancel;
        if terminal {
            let event = match status {
                storage::DownloadStatus::Completed => diagnostics::Event::DownloadCompleted,
                storage::DownloadStatus::Cancelled => diagnostics::Event::DownloadCancelled,
                _ => diagnostics::Event::DownloadInterrupted,
            };
            note_diagnostic(event);
        }
        self.data.record_download_state(id, file, status, progress);
        self.update_background_hints(std::time::Instant::now());
        if terminal {
            self.enforce_page_budget();
        }
        self.persist();
        if self.current_url() == DOWNLOADS {
            self.load_active();
        } else {
            self.sync_toolbar();
        }
    }

    fn animate_drawer(&mut self) {
        let Some(animation) = self.dock_animation.as_ref() else {
            return;
        };
        let progress = animation.started.elapsed().as_secs_f64() / 0.2;
        let (bounds, _) = self.layout_bounds();
        let scale = self.window.scale_factor();
        let size = bounds.size.to_logical::<f64>(scale);
        // Snap to the same bounds as the page layout, including after resize or DPI changes.
        if progress >= 1.0 {
            let _ = self.dock.set_bounds(bounds);
            self.dock_width.set(size.width);
            self.dock_animation = None;
            return;
        }
        let width =
            animation.from + (size.width - animation.from) * (1.0 - (1.0 - progress).powi(3));
        let mut position = bounds.position.to_logical::<f64>(scale);
        if matches!(self.data.dock_position, layout::DockPosition::Right) {
            position.x += size.width - width;
        }
        if (width - self.dock_width.get()).abs() >= 0.5 {
            let _ = self.dock.set_bounds(physical_rect(
                position.x,
                position.y,
                width,
                size.height,
                scale,
            ));
            self.dock_width.set(width);
        }
    }

    fn resize(&self) {
        #[cfg(windows)]
        self.pencil_boundary();
        let _ = self.toolbar.evaluate_script(&format!(
            "window.updateWindowState?.({});",
            self.window.is_maximized()
        ));
        let scale = self.window.scale_factor();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        #[cfg(windows)]
        {
            if self.panel.as_deref() == Some("vpn")
                && storage::service_panel(self.current_url()).is_none()
            {
                let w = size.width - 2.0 * self.frame_inset();
                let px = |value: f64| (value.max(0.0) * scale).round() as i32;
                let clipped = windows_platform::popup_region(
                    &self.toolbar,
                    Some((
                        px(w),
                        px(self.content_top()),
                        px((w - 570.0).max(10.0)),
                        px(w - 10.0),
                        px((self.content_top() + 440.0).min(self.toolbar_height())),
                    )),
                );
                if clipped.is_ok() {
                    self.vpn_clipped.set(true);
                }
            } else if self.vpn_clipped.get()
                && windows_platform::popup_region(&self.toolbar, None).is_ok()
            {
                self.vpn_clipped.set(false);
            }
        }
        let _ = self.toolbar.set_bounds(physical_rect(
            self.frame_inset(),
            self.frame_inset(),
            size.width - 2.0 * self.frame_inset(),
            self.toolbar_height(),
            scale,
        ));
        let (dock_bounds, bounds) = self.layout_bounds();
        if self.dock_animation.is_none() {
            self.dock_width.set(
                dock_bounds
                    .size
                    .to_logical::<f64>(self.window.scale_factor())
                    .width,
            );
            let _ = self.dock.set_bounds(dock_bounds);
        }
        for (id, page) in &self.pages {
            let _ = page.view.set_bounds(self.page_bounds(bounds, *id));
        }
        #[cfg(windows)]
        {
            let _ = windows_platform::raise(if self.appearance_open || self.suggestion_rows > 0 {
                &self.toolbar
            } else {
                &self.dock
            });
            self.office_reader_resize();
        }
    }
}

fn permitted_page_navigation(url: &str) -> bool {
    security::safe_top_level_navigation(url) && (valid_web_url(url) || url == "about:blank")
}

/// Explicitly ask on sensitive permissions, deny silent high-risk API access.
/// The native WebView2 permission prompt is used; no fake permission UI.
fn site_permission_policy(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Camera
        | PermissionKind::Microphone
        | PermissionKind::Geolocation
        | PermissionKind::DisplayCapture => PermissionResponse::Default,
        PermissionKind::Notifications
        | PermissionKind::ClipboardRead
        | PermissionKind::Midi
        | PermissionKind::Sensors
        | PermissionKind::AutomaticDownloads
        | PermissionKind::FileSystemAccess => PermissionResponse::Deny,
        PermissionKind::Autoplay => PermissionResponse::Default,
        _ => PermissionResponse::Deny,
    }
}

fn library_row(href: &str, title: &str, subtitle: &str, badge: &str) -> String {
    let label = if title.is_empty() { href } else { title };
    format!(
        "<a class=\"entry\" href=\"{}\" title=\"{}\"><span class=\"entry-text\"><strong>{}</strong><small>{}</small></span><span class=\"tag\">{}</span></a>",
        escape_html(href), escape_html(href), escape_html(label),
        escape_html(subtitle), escape_html(badge)
    )
}

fn render_library(
    kind: &str,
    data: &BrowserData,
    language: storage::Language,
    token: u64,
) -> String {
    let (title, lead, entries): (&str, &str, Vec<String>) = match kind {
        BOOKMARKS => ("Закладки", "Избранные сайты. Звёздочка в адресной строке добавляет или удаляет закладку.",
            data.bookmarks.iter().rev().map(|b| library_row(&b.url, &b.title, &b.url, "★")).collect()),
        HISTORY => ("История", "Сохранённые посещения (до 1500). Историю можно очистить через меню ⋯ вверху.", vec![]),
        DOWNLOADS => ("Загрузки", "Список загрузок. Файлы сохраняет движок WebView2; здесь отображается их статус.",
            data.downloads.iter().rev().take(150).map(|d| {
                // This page must not expose local file:// links or paths as hrefs.
                format!("<div class=\"entry\"><span class=\"entry-text\"><strong class=\"download-name\">{}</strong><small>{}</small></span><span class=\"tag\">{}</span></div>",
                    escape_html(&page_tools::download_label(&d.file)),
                    escape_html(&d.url), escape_html(&literust_browser::i18n::template(&d.status, language)))
            }).collect()),
        _ => ("LiteRust", "", vec![]),
    };
    let content = if kind == HISTORY {
        String::new()
    } else if entries.is_empty() {
        literust_browser::i18n::template(
            "<div class=\"empty\">Здесь пока ничего нет</div>",
            language,
        )
    } else {
        entries.join("\n")
    };
    let template = literust_browser::i18n::template(LIBRARY, language);
    let template = if kind == HISTORY {
        history_page::enhance(&template, language, token, data.history_view_mode)
    } else {
        template
    };
    template
        .replace(
            "__TITLE__",
            &literust_browser::i18n::template(title, language),
        )
        .replace(
            "__LEAD__",
            &literust_browser::i18n::template(lead, language),
        )
        .replace("<!-- ENTRIES -->", &content)
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: WebLogicalSize::new(width.max(1.0), height.max(1.0)).into(),
    }
}

fn physical_rect(x: f64, y: f64, width: f64, height: f64, scale: f64) -> Rect {
    let (x, width) = layout::physical_axis(x, width, scale);
    let (y, height) = layout::physical_axis(y, height, scale);
    Rect {
        position: wry::dpi::PhysicalPosition::new(x, y).into(),
        size: wry::dpi::PhysicalSize::new(width, height).into(),
    }
}

/// Export a Chrome-compatible Netscape bookmarks HTML file. Only browser
/// metadata is exported; passwords and cookies are never touched.
fn export_bookmarks(data: &BrowserData) -> std::io::Result<PathBuf> {
    let downloads = std::env::var_os("USERPROFILE")
        .map(|home| PathBuf::from(home).join("Downloads"))
        .filter(|path| path.is_dir());
    let dir = downloads.unwrap_or_else(|| profile_root().join("Exports"));
    fs::create_dir_all(&dir)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let content = data.bookmarks_as_html();
    // create_new is intentional: exports never silently replace an older file.
    for suffix in 0..100u32 {
        let name = if suffix == 0 {
            format!("literust-bookmarks-{stamp}.html")
        } else {
            format!("literust-bookmarks-{stamp}-{suffix}.html")
        };
        let path = dir.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                if let Err(err) = file
                    .write_all(content.as_bytes())
                    .and_then(|_| file.sync_all())
                {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(err);
                }
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "слишком много файлов экспорта за секунду",
    ))
}

fn app_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|home| PathBuf::from(home).join("AppData").join("Local"))
        })
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .join("LiteRustBrowser")
}

static CURRENT_PROFILE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
fn current_profile_id() -> &'static str {
    CURRENT_PROFILE.get().map(String::as_str).unwrap_or("main")
}
fn profile_root() -> PathBuf {
    literust_browser::local_profiles::root(&app_root(), current_profile_id())
        .expect("validated local profile id")
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

static DIAGNOSTICS: std::sync::OnceLock<diagnostics::Journal> = std::sync::OnceLock::new();

fn note_diagnostic(event: diagnostics::Event) {
    if let Some(journal) = DIAGNOSTICS.get() {
        journal.record(event);
    }
}

fn startup_log(message: &str) {
    startup_trace::note(message);
}

fn main() {
    startup_trace::enter();
    #[cfg(windows)]
    {
        let args: Vec<String> = std::env::args().collect();
        link_menu_probe::arm(&args[1..]);
        if let Some(pair) = args.windows(2).find(|a| a[0] == "--session-self-test") {
            let result = match pair[1].as_str() {
                "extensions" => session_self_test::extensions(),
                "downloads" => session_self_test::downloads(),
                "vpn-switch" => vpn_switch_self_test::run(),
                "split" => session_self_test::split(false),
                "split-private" => session_self_test::split(true),
                "office" => office_self_test::run(),
                "history-tree" => history_tree_self_test::run(),
                "history-cross-window" => run(),
                "navigation-workflows" => navigation_workflow_test::run(),
                "office-browser" => office_browser_self_test::run(),
                "office-pdf-reader" => office_pdf_reader_self_test::run(),
                "office-dialog-files" => office_dialog_self_test::files(),
                "office-dialog-print" => office_dialog_self_test::print(),
                "tab-load" => tab_load_benchmark::run(),
                phase => session_self_test::run(phase),
            };
            if let Err(error) = result {
                eprintln!("Native self-test failed: {error}");
                std::process::exit(1);
            }
            return;
        }
    }

    // Do this before spawning threads or creating WebView2 environments.
    for key in [
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        "WEBVIEW2_USER_DATA_FOLDER",
        "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
    ] {
        std::env::remove_var(key);
    }
    #[cfg(windows)]
    if std::env::args().any(|arg| arg == "--tun-self-test") {
        let result = literust_browser::system_vpn::self_test();
        let log = std::env::current_exe()
            .unwrap()
            .with_file_name("tun-self-test.log");
        let _ = fs::write(
            log,
            match &result {
                Ok(_) => "PASS: Windows TUN to SOCKS fixture and owned cleanup".to_string(),
                Err(e) => format!("FAIL: {e}"),
            },
        );
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }

    #[cfg(windows)]
    if std::env::args().any(|arg| arg == "--check-runtime") {
        std::process::exit(
            if wry::webview_version().is_ok_and(|version| !version.trim().is_empty()) {
                0
            } else {
                1
            },
        );
    }

    if let Err(error) = run() {
        startup_log("Startup failed");
        note_diagnostic(diagnostics::Event::StartupFailed);
        #[cfg(windows)]
        unsafe {
            use windows::{
                core::HSTRING,
                Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK},
            };
            let message = HSTRING::from(format!("LiteRust не удалось запустить: {error}"));
            MessageBoxW(
                None,
                &message,
                &HSTRING::from("LiteRust — ошибка запуска"),
                MB_OK | MB_ICONERROR,
            );
        }
        #[cfg(not(windows))]
        eprintln!("LiteRust startup failed: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    run_browser(
        #[cfg(windows)]
        None,
    )
}

// Private sessions never restore saved tabs or record browsing history; their
// toolbar language is chosen at startup, not persisted for the next process.
fn apply_private_settings(settings: &mut storage::BrowserSettings, language: storage::Language) {
    settings.history_enabled = false;
    settings.startup = storage::Startup::NewTab;
    settings.language = language;
}

fn run_browser(
    #[cfg(windows)] mut workflow: Option<navigation_workflow_test::Driver>,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    let mut cross_test = history_cross_window_self_test::Fixture::from_args()?;
    let base = app_root();
    let known_profiles = Catalog::load(&base)?;
    let args: Vec<String> = std::env::args().collect();
    let private_mode = args.iter().any(|arg| arg == "--private");
    let restarting = args.iter().any(|arg| arg == "--resume-after-restart");
    let launch_url = args
        .windows(2)
        .find(|p| p[0] == "--open-url")
        .map(|p| p[1].as_str())
        .filter(|url| valid_web_url(url) && security::safe_top_level_navigation(url));
    let new_window = args.iter().any(|arg| arg == "--new-window");
    let selected = args
        .windows(2)
        .find(|pair| pair[0] == "--profile")
        .map(|pair| pair[1].clone())
        .unwrap_or_else(|| known_profiles.selected.clone());
    if !known_profiles
        .profiles
        .iter()
        .any(|profile| profile.id == selected)
    {
        return Err(std::io::Error::other("Локальный профиль не найден").into());
    }
    let _ = CURRENT_PROFILE.set(selected);
    let (catalog, _profile_lock) = if private_mode {
        (known_profiles, None)
    } else {
        let mut attempts = 0;
        loop {
            match Catalog::activate(&base, current_profile_id()) {
                Ok((catalog, lock)) => break (catalog, Some(lock)),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    #[cfg(windows)]
                    if !restarting {
                        let root = profile_root();
                        let accepted = if let Some(url) = launch_url {
                            windows_platform::forward_url(&root, url)
                        } else if new_window {
                            windows_platform::request_profile_window(&root)
                        } else {
                            windows_platform::activate_profile_window(&root)
                        };
                        if accepted {
                            return Ok(());
                        }
                    }
                    // The owner may still be creating its window, or closing for a restart.
                    if attempts >= if restarting { 40 } else { 8 } {
                        return Err(error.into());
                    }
                    attempts += 1;
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                Err(error) => return Err(error.into()),
            }
        }
    };

    let diagnostics = if private_mode {
        base.join("diagnostics")
    } else {
        profile_root().join("diagnostics")
    };
    if fs::create_dir_all(&diagnostics).is_ok() {
        let file = diagnostics.join(if private_mode {
            "private-startup.log"
        } else {
            "startup.log"
        });
        startup_trace::open(&file);
        #[cfg(windows)]
        link_menu_probe::note(link_menu_probe::Stage::Armed);
    }
    let journal = (!private_mode && diagnostics.is_dir()).then(|| diagnostics.join("events.jsonl"));
    let _ = DIAGNOSTICS.set(diagnostics::Journal::open(journal));
    note_diagnostic(diagnostics::Event::StartupBegun);
    startup_trace::phase(StartupPhase::ProfilesOpened);
    // Fail before creating any native window: an absent runtime must not leave
    // a blank window while WebView construction is attempted.
    #[cfg(windows)]
    {
        startup_log("Checking WebView2 Runtime");
        let version = wry::webview_version().map_err(|error| {
            note_diagnostic(diagnostics::Event::RuntimeUnavailable);
            std::io::Error::other(format!(
                "Microsoft Edge WebView2 Runtime не найден или недоступен.\n\nУстановите WebView2 Runtime с официального сайта Microsoft:\nhttps://go.microsoft.com/fwlink/p/?LinkId=2124703\n\nПосле установки снова запустите LiteRust. Сам браузер Edge устанавливать не обязательно.\n\nДиагностика: {error}"
            ))
        })?;
        if version.trim().is_empty() {
            return Err(std::io::Error::other("WebView2 вернул пустую версию. Установите Microsoft WebView2 Runtime: https://go.microsoft.com/fwlink/p/?LinkId=2124703").into());
        }
        startup_log(&format!("WebView2 Runtime available: {version}"));
        note_diagnostic(diagnostics::Event::RuntimeAvailable);
    }
    startup_trace::phase(StartupPhase::RuntimeChecked);
    startup_log("Creating event loop and window");
    let event_loop = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let (mut data, data_file) = if private_mode {
        // No normal profile opened and no browser-data.json read/written.
        let mut data = BrowserData::default().clean();
        let language = if args.iter().any(|arg| arg == "--ui-en") {
            storage::Language::En
        } else {
            storage::Language::Ru
        };
        apply_private_settings(&mut data.browser_settings, language);
        (data, None)
    } else {
        let root = profile_root();
        fs::create_dir_all(&root)?;
        let file = root.join("browser-data.json");
        (
            BrowserData::load_for_startup(&file, restarting)?,
            Some(file),
        )
    };
    startup_trace::phase(StartupPhase::SettingsLoaded);
    note_diagnostic(diagnostics::Event::ProfileOpened);
    #[cfg(windows)]
    let mut vpn_vault = literust_browser::vpn_platform::load(&profile_root())?;
    #[cfg(windows)]
    if private_mode {
        vpn_vault.system_scope = false;
    }
    #[cfg(not(windows))]
    let vpn_vault = vpn::Vault::default();
    #[cfg(windows)]
    if std::env::args().any(|a| a == "--vpn-off") {
        vpn_vault.enabled = false;
        if !private_mode {
            literust_browser::vpn_platform::save(&profile_root(), &vpn_vault)?;
        }
    }
    #[cfg(windows)]
    let mut vpn_tunnel = if vpn_vault.enabled {
        let Some(tunnel) =
            vpn_startup_dialog::start(&profile_root(), &mut vpn_vault, private_mode)?
        else {
            return Ok(());
        };
        Some(tunnel)
    } else {
        None
    };
    #[cfg(windows)]
    let mut vpn_relay = if !private_mode && !vpn_vault.system_scope {
        vpn_tunnel
            .as_ref()
            .map(|t| t.backend().and_then(literust_browser::vpn_hot::Relay::new))
            .transpose()?
    } else {
        None
    };
    #[cfg(windows)]
    let vpn_port = vpn_relay
        .as_ref()
        .map(|r| r.port())
        .or_else(|| vpn_tunnel.as_ref().map(|t| t.port));
    #[cfg(windows)]
    let mut system_vpn = if vpn_vault.enabled && vpn_vault.system_scope && !private_mode {
        let result = literust_browser::system_vpn::SystemTunnel::start(
            vpn_tunnel.as_ref().unwrap().socks_port,
        );
        if result.is_err() {
            startup_log("System VPN unavailable; browser remains proxied");
            note_diagnostic(diagnostics::Event::SystemTunnelUnavailable);
        }
        result.ok()
    } else {
        None
    };
    #[cfg(not(windows))]
    let vpn_port: Option<u16> = None;
    #[cfg(windows)]
    let system_vpn_active = system_vpn.is_some();
    #[cfg(not(windows))]
    let system_vpn_active = false;
    #[cfg(windows)]
    windows_platform::Downloads::reserve_ids(data.downloads.len());
    if vpn_port.is_some() {
        note_diagnostic(diagnostics::Event::ProxyStarted);
    }
    let options = WindowOptions {
        private_mode,
        #[cfg(windows)]
        downloads: windows_platform::Downloads::default(),
        local_profiles: catalog,
        vpn_vault: std::rc::Rc::new(vpn_vault),
        vpn_port,
        vpn_running: vpn_port.is_some(),
        system_vpn_active,
    };
    let mut pending_sessions =
        std::collections::VecDeque::from(std::mem::take(&mut data.additional_windows));
    let mut restore_failed = false;
    let proxy = event_loop.create_proxy();
    let mut windows = vec![create_browser_with_fixture_toolbar(
        &event_loop,
        &proxy,
        data,
        options.clone(),
        None,
        false,
        #[cfg(windows)]
        cross_test.as_mut(),
    )?];
    #[cfg(windows)]
    if let Some(source) = workflow
        .as_ref()
        .and_then(navigation_workflow_test::Driver::pencil_source)
    {
        windows[0].pencil_enable_fixture(
            _profile_lock
                .as_ref()
                .ok_or("pencil fixture needs isolated lock")?,
            source,
        )?;
    }
    if let Some(url) = launch_url {
        windows[0].new_tab(Some(url));
    }
    if new_window && !private_mode {
        windows[0].new_window_requested = true;
    }
    let mut focused = windows[0].window.id();
    let mut placement_save_at = None;
    // Keep an explicit history clear pending until both recovery and primary
    // snapshots are saved, even when a write fails and is retried later.
    let mut pending_clear = storage::PendingHistoryClear::default();
    let mut writeback = storage::ProfileWriteback::default();
    startup_log("Entering event loop");

    event_loop.run(move |event, target, control_flow| {
        let now = std::time::Instant::now();
        #[cfg(windows)]
        let workflow_tick = workflow.is_some() && matches!(&event, Event::MainEventsCleared);
        #[cfg(windows)]
        if let (Some(driver), Event::UserEvent(WindowMessage::Browser {window,event})) = (workflow.as_mut(), &event) {
            if *window == windows[0].window.id() { driver.observe(event); }
        }
        let mut handled = None;
        let mut refresh = false;
        let mut history_cleared = false;
        #[cfg(windows)]
        {
            if windows[0].vpn_running && vpn_tunnel.as_mut().is_some_and(|tunnel| !tunnel.alive()) {
                if let Some(relay) = &mut vpn_relay { relay.replace(None); }
                note_diagnostic(diagnostics::Event::ProxyStopped);
                for browser in &mut windows {
                    browser.vpn_running = false;
                    browser.notice_localized("VPN остановился. Прямое соединение не включается. Откройте VPN-хаб.");
                }
                refresh = true;
            }
            if system_vpn.as_ref().is_some_and(|tunnel| !tunnel.alive()) {
                system_vpn.take();
                for browser in &mut windows {
                    browser.system_vpn_active = false;
                    browser.notice_localized("VPN всего ПК остановлен. Windows может использовать обычную сеть. Браузер остаётся на своём прокси.");
                }
                refresh = true;
            }
        }
        #[cfg(windows)]
        let cross_tick = matches!(event, Event::MainEventsCleared);
        match event {
            #[cfg(windows)]
            Event::UserEvent(WindowMessage::Browser { event: AppEvent::DownloadBytesChanged, .. }) => {
                for browser in windows.iter().filter(|browser| browser.panel.as_deref() == Some("downloads-manager")) {
                    browser.sync_manager();
                }
            }
            Event::UserEvent(WindowMessage::Browser { window, event }) => {
                #[cfg(windows)]
                let event = if let Some(test) = cross_test.as_mut() {
                    match test.before_dispatch(&windows, window, event) {
                        Ok(Some(event)) => event,
                        Ok(None) => return, // only the genuine in-flight selection held by this fixture
                        Err(error) => test.fail(error),
                    }
                } else { event };
                #[cfg(windows)]
                let event = if let Some(driver) = workflow.as_mut().filter(|_| windows.first().is_some_and(|browser| browser.window.id() == window)) {
                    match driver.before_dispatch(event) {
                        Some(event) => event,
                        None => return, // only a real pending snapshot Verify held by this native fixture
                    }
                } else { event };
                if let Some(index) = windows.iter().position(|browser| browser.window.id() == window) {
                    history_cleared = matches!(&event, AppEvent::Ui(UiCommand::ClearHistory));
                    if !private_mode {
                        pending_clear.visits |= history_cleared;
                        pending_clear.downloads |= matches!(&event, AppEvent::Ui(UiCommand::ClearDownloadHistory));
                    }
                    let (before, tail) = windows.split_at_mut(index);
                    let (sender, after) = tail.split_first_mut().expect("event window");
                    dispatch_window_browser_event(sender, before.iter().chain(after.iter()), event);
                    handled = Some(index);
                }
            }
            Event::WindowEvent { window_id, event, .. } => {
                if let Some(browser) = windows.iter_mut().find(|browser| browser.window.id() == window_id) {
                    match event {
                        WindowEvent::Focused(true) => {
                            browser.copy_focus_gained();
                            browser.sync_work_reminders();
                            #[cfg(windows)]
                            browser.sync_lineage();
                            focused = window_id;
                            if browser.ready && browser.window.is_focused() {
                                if browser.appearance_open {
                                    let _ = browser.toolbar.focus();
                                } else if let Some(page) = browser.pages.get(&browser.active_id()) {
                                    let _ = page.view.focus();
                                }
                            }
                            placement_save_at = Some(now + std::time::Duration::from_millis(250));
                        }
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                            browser.resize();
                            #[cfg(windows)]
                            browser.sync_toolbar();
                            placement_save_at = Some(now + std::time::Duration::from_millis(250));
                        }
                        WindowEvent::Moved(_) => {
                            #[cfg(windows)]
                            browser.pencil_boundary();
                            placement_save_at=Some(now+std::time::Duration::from_millis(250));
                        },
                        WindowEvent::Focused(false) => {
                            #[cfg(windows)]
                            if !windows_platform::is_foreground_window(&browser.window){browser.pencil_boundary();}
                            browser.copy_focus_boundary();
                            browser.sync_work_reminders();
                            #[cfg(windows)]
                            if !windows_platform::is_foreground_window(&browser.window) {
                                browser.sync_lineage();
                                browser.cancel_live_revisit();
                                browser.heading_invalidate();
                            }
                            if !browser.smart_close_foreground() {
                                browser.cancel_checkpoint_refresh();
                                browser.smart_close_dismiss();
                            }
                        }
                        WindowEvent::CloseRequested => {
                            #[cfg(windows)]
                            browser.pencil_boundary();
                            browser.window_close_request();
                        },
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        if let Some(sender) = handled {
            if let Some(id) = windows[sender].workspace_request.take() {
                let owner = workspace_owner(&windows, sender, id);
                if id != 0 && pending_sessions.iter().any(|session| session.workspace.current == Some(id)) {
                    windows[sender].notice_localized("Окно этого пространства ещё восстанавливается.");
                } else {
                    windows[owner].select_workspace(id);
                    if owner != sender {
                        windows[owner].window.set_minimized(false);
                        windows[owner].window.set_focus();
                    }
                    focused = windows[owner].window.id();
                    handled = Some(owner);
                }
            }
        }
        #[cfg(windows)]
        if let Some(index) = handled {
            if let Some(next) = windows[index].vpn_hot_request.take() {
                let result = vpn_relay.as_mut().ok_or_else(|| std::io::Error::other("Не найден локальный маршрут VPN")).and_then(|relay|
                    literust_browser::vpn_platform::switch_browser_route(&profile_root(), &next, relay, &mut vpn_tunnel));
                if result.is_ok() {
                    windows[index].vpn_vault = std::rc::Rc::new(next);
                    for browser in &mut windows {
                        browser.vpn_running = true;
                        browser.vpn_probe.clear();
                        browser.cancel_all_suggestions();
                    }
                    windows[index].notice_localized("VPN-сервер изменён без перезапуска. Доступность можно проверить в VPN-хабе.");
                    refresh = true;
                } else {
                    windows[index].notice_localized("Не удалось применить новый VPN-сервер. Маршрут не изменён.");
                }
            }
        }
        let mut home_changed = false;
        if let Some(index) = handled {
            if history_cleared {
                // Pending restored windows have not been attached yet.
                for session in &mut pending_sessions {
                    session.clear_navigation_history();
                }
            }
            let profile = windows[index].data.profile.clone();
            let vpn_vault = windows[index].vpn_vault.clone();
            let vpn_importing = windows[index].vpn_importing;
            let vpn_probing = windows[index].vpn_probing;
            let vpn_probe = windows[index].vpn_probe.clone();
            home_changed = std::mem::take(&mut windows[index].shared_home_changed);
            for (peer, browser) in windows.iter_mut().enumerate() {
                if peer != index && !std::rc::Rc::ptr_eq(&browser.data.profile, &profile) {
                    browser.use_shared_profile(profile.clone());
                    browser.sync_toolbar();
                }
                if history_cleared && peer != index {
                    // The shared profile is already cleared; window-local
                    // navigation and cached history must follow it.
                    browser.invalidate_history_runtime();
                    browser.data.clear_window_history();
                    browser.closed_tabs.clear();
                    browser.refresh_history_pages();
                    browser.sync_toolbar();
                }
                if !std::rc::Rc::ptr_eq(&browser.vpn_vault, &vpn_vault)
                    || (browser.vpn_importing, browser.vpn_probing, &browser.vpn_probe) != (vpn_importing, vpn_probing, &vpn_probe)
                {
                    browser.vpn_vault = vpn_vault.clone();
                    browser.vpn_importing = vpn_importing;
                    browser.vpn_probing = vpn_probing;
                    browser.vpn_probe.clone_from(&vpn_probe);
                    browser.sync_toolbar();
                }
            }
        }
        if let Some(index) = handled {
            history_mode_host::process(&mut windows, index, focused, &pending_sessions, &pending_clear, data_file.as_deref());
        }
        for browser in windows.iter_mut() {
            #[cfg(windows)]
            browser.pencil_process(_profile_lock.as_ref());
            browser.expire_checkpoint_refresh();
            browser.invalidate_page_evidence();
        }
        let mut changed = false;
        for index in 0..windows.len() {
            page_evidence_host::process_pending(&mut windows, index, &pending_sessions, &pending_clear, data_file.as_deref());
            // An explicit checkpoint can be waiting on WebView callbacks;
            // poll all owners on native/session changes and on its deadline.
            navigation_work_ui::process_pending(&mut windows,index,&pending_sessions,&pending_clear,data_file.as_deref());
        }
        if let Some(index) = handled {
            if let Some((session,checkpoint_id,copy_plan))=navigation_work_ui::take_restore(&mut windows[index]) {
                if windows.len()+pending_sessions.len()<window_session::MAX_WINDOWS {
                    let source=&windows[index];
                    let data=next_window_data(source.data.profile.clone(),session);
                    let lens=window_options(source,&options);
                    match create_browser_with_fixture_toolbar(
                        target,&proxy,data,lens,Some(source),copy_plan.is_some(),
                        #[cfg(windows)]
                        None,
                    ) {
                        Ok(mut browser)=> {
                            browser.bind_restored_layout(checkpoint_id);
                            if let Some(plan)=copy_plan{checkpoint_copy_host::attached(&windows[index],&browser,plan);}
                            browser.account_prompt_checked=true;
                            focused=browser.window.id();
                            windows.push(browser);
                            changed=true;
                        }
                        Err(_)=>{
                            if copy_plan.is_some(){windows[index].cancel_copy_transfer();}
                            windows[index].notice(windows[index].ui_language.pick(
                                "Не удалось восстановить отдельное окно.","Could not restore a separate window."));
                        },
                    }
                } else {
                    if copy_plan.is_some(){windows[index].cancel_copy_transfer();}
                    windows[index].notice_localized("Достигнут предел открытых окон.");
                }
            }
        }
        checkpoint_copy_host::process(&windows);
        if refresh {
            windows.iter().for_each(Browser::sync_toolbar);
        }

        for browser in windows.iter_mut().filter(|browser| browser.close_requested) {
            // Recheck immediately before the original native preflight, including
            // when returning from an asynchronous Office editor freeze.
            if browser.window_close_admitted().is_none() {
                browser.close_requested=false;
                browser.window_close_dismiss();
                let _=browser.toolbar.evaluate_script("window.officeUnfreeze?.();");
                continue;
            }
            if browser.office.blocked() {
                browser.close_requested=false;
                browser.notice(browser.ui_language.pick("Сохраните или отмените правки в офисном центре перед закрытием.", "Save or discard Office edits before closing."));
                continue;
            }
            if browser.office.has_session()&&!browser.office.take_close_allow(None) {
                browser.close_requested=false;browser.office_probe_close(None);continue;
            }
            if browser.pages.values().any(LivePage::busy) {
                browser.close_requested = false;
                let _=browser.toolbar.evaluate_script("window.officeUnfreeze?.();");
                browser.notice_localized("Завершите печать или загрузку перед закрытием окна.");
                if browser.pages.values().any(|page| page.downloads.get() > 0) {
                    browser.open_service(DOWNLOADS);
                }
            }
        }
        if let Some(index) = windows.iter().position(|browser| browser.close_requested) {
            changed = true;
            if windows.len() > 1 {
                let closed = windows.remove(index);
                note_diagnostic(diagnostics::Event::WindowClosed);
                if let Some(id) = closed.data.workspace.current {
                    let mut profile = closed.data.profile.clone();
                    if let Some(space) = std::rc::Rc::make_mut(&mut profile).workspaces.get_mut(id) {
                        space.session = Some(std::rc::Rc::new(closed.data.tab_session()));
                    }
                    for browser in &mut windows {
                        browser.use_shared_profile(profile.clone());
                    }
                }
                // The worker events from a closed window are dropped with its controllers.
                if closed.vpn_importing || closed.vpn_probing {
                    for browser in &mut windows {
                        browser.vpn_importing = false;
                        browser.vpn_probing = false;
                        browser.sync_toolbar();
                    }
                }
                if focused == closed.window.id() {
                    let next = &windows[index.min(windows.len()-1)].window;
                    focused = next.id();
                    next.set_focus();
                }
            }
        }
        // Restore children after the preceding shell has processed its own Ready
        // event. WebView2 pumps native messages while creating a controller.
        if !restore_failed && !pending_sessions.is_empty()
            && windows.iter().all(|browser| browser.ready && !browser.initial_page_pending && !browser.close_requested)
        {
            let source = &windows[0];
            let session = pending_sessions.front().expect("pending session").clone();
            let data = next_window_data(source.data.profile.clone(), session);
            let options = window_options(source, &options);
            match create_browser(target, &proxy, data, options, Some(source)) {
                Ok(mut browser) => {
                    browser.account_prompt_checked = true;
                    pending_sessions.pop_front();
                    windows.push(browser);
                    changed = true;
                }
                Err(error) => {
                    restore_failed = true;
                    note_diagnostic(diagnostics::Event::WindowRestoreFailed);
                    source.notice(&error.to_string());
                }
            }
        }
        if let Some(index) = windows.iter().position(|browser| browser.new_window_requested && !browser.initial_page_pending) {
            windows[index].new_window_requested = false;
            if windows.len() + pending_sessions.len() < window_session::MAX_WINDOWS {
                let source = &windows[index];
                let data = next_window_data(source.data.profile.clone(), window_session::WindowSession {
                    tabs: vec![Tab::new()], ..Default::default()
                });
                let lens = window_options(source, &options);
                match create_browser(target, &proxy, data, lens, Some(source)) {
                    Ok(mut browser) => {
                        browser.account_prompt_checked = true;
                        focused = browser.window.id();
                        windows.push(browser);
                        changed = true;
                    }
                    Err(error) => windows[index].notice(&format!("{}: {error}", windows[index].ui_language.pick("Не удалось открыть окно", "Unable to open window"))),
                }
            } else {
                windows[index].notice_localized("Достигнут предел открытых окон.");
            }
        }
        if let Some(index) = windows.iter().position(|browser| browser.next_window_requested) {
            windows[index].next_window_requested = false;
            let next = &windows[(index+1)%windows.len()].window;
            next.set_minimized(false);
            next.set_focus();
        }

        let first = windows.iter().position(|browser| browser.window.id() == focused).unwrap_or(0);
        let restart = windows.iter_mut().any(|browser| std::mem::take(&mut browser.restart_requested));
        let dirty = windows.iter().fold(changed, |pending, browser| browser.dirty.replace(false) || pending);
        let placement_due = placement_save_at.is_some_and(|time| time <= now);
        if placement_due { placement_save_at = None; }
        let note_save_at = windows.iter().filter_map(|browser| browser.note_save_at).min();
        let notes_due = note_save_at.is_some_and(|deadline| deadline <= now);
        let last_window_close = windows.len() == 1 && windows[0].close_requested;
        let save = writeback.request(private_mode, dirty || placement_due || notes_due, restart || last_window_close);
        let backup = windows.iter().position(|browser| browser.backup_requested);
        let mut persisted = false;
        if save || backup.is_some() {
            let mut snapshot = window_snapshot(&windows, first, &pending_sessions);
            if save {
                if let Some(path) = &data_file {
                    match pending_clear.save_fitted(&mut snapshot, path) {
                        Ok(cleared) => {
                            // The exact committed snapshot may have shed only
                            // oldest tree nodes to fit the total profile budget.
                            // Do not leave any live window showing pruned visits.
                            if !std::rc::Rc::ptr_eq(&windows[first].data.profile, &snapshot.profile) {
                                for browser in &mut windows {
                                    browser.use_shared_profile(snapshot.profile.clone());
                                    browser.refresh_history_pages();
                                    browser.sync_toolbar();
                                }
                                windows[first].notice(windows[first].ui_language.pick(
                                    "Часть старых ветвей истории удалена из-за общего лимита размера профиля.",
                                    "Some oldest history branches were removed to fit the total profile size limit.",
                                ));
                            }
                            writeback.committed();
                            persisted = true;
                            placement_save_at = None;
                            if cleared.visits {
                                windows[first].notice_localized("История LiteRust удалена. Cookies и кэш не затронуты.");
                            }
                            if cleared.downloads {
                                windows[first].notice_localized("История завершённых загрузок очищена.");
                            }
                        }
                        Err(error) => {
                            eprintln!("Failed to persist browser state: {error}");
                            note_diagnostic(diagnostics::Event::ProfileSaveFailed);
                            windows[first].notice_localized("Не удалось сохранить профиль. Проверьте свободное место и права доступа.");
                        }
                    }
                }
            }
            if let Some(index) = backup {
                windows[index].backup_requested = false;
                windows[index].write_profile_backup(&snapshot);
            }
        }
        if save {
            for browser in &mut windows {
                if browser.note_save_at.take().is_some() {
                    browser.note_status(if persisted { "Заметки сохранены." } else { "Не удалось сохранить заметки на диске." });
                }
            }
        }
        if home_changed {
            windows.iter().for_each(|browser| browser.sync_home(persisted));
        }
        if (restart || last_window_close) && !writeback.permits_exit(private_mode, &pending_clear) {
            // A close approval is one-shot. Release its modal/input guards;
            // recovering storage alone must never replay the user's old click.
            if last_window_close {
                let browser = &mut windows[0];
                browser.window_close_dismiss();
                // Office preflight already consumed close_allow before this write.
                if browser.office.has_session() {
                    let _ = browser.toolbar.evaluate_script("window.officeUnfreeze?.();");
                }
            }
            windows[first].notice(windows[first].ui_language.pick(
                "Профиль не сохранён. Браузер остался открыт. Проверьте место на диске и права доступа, затем повторите закрытие или перезапуск.",
                "Profile not saved. The browser stayed open. Check disk space and permissions, then try closing or restarting again.",
            ));
        } else if restart {
            match std::env::current_exe().and_then(|exe| Command::new(exe).arg("--profile").arg(current_profile_id()).arg("--resume-after-restart").spawn()) {
                Ok(_) => {
                    #[cfg(windows)] { system_vpn.take(); vpn_tunnel.take(); }
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                Err(_) => windows[first].notice_localized("Настройки VPN сохранены. Закройте и заново запустите LiteRust для применения."),
            }
        } else if last_window_close {
            note_diagnostic(diagnostics::Event::WindowClosed);
            #[cfg(windows)] { system_vpn.take(); vpn_tunnel.take(); }
            *control_flow = ControlFlow::Exit;
            return;
        }
        for browser in &mut windows {
            browser.animate_drawer();
            browser.poll_release(now);
            browser.poll_smart_close(now);
            #[cfg(windows)] browser.heading_poll(now);
            if browser.reminder_deadline().is_some_and(|deadline| deadline <= now) {
                browser.sync_work_reminders();
                if browser.panel.as_deref()==Some("work-center") {browser.sync_work_center();}
            }
            browser.window_close_poll(now);
        }
        #[cfg(windows)]
        if let Some(test) = cross_test.as_mut() {
            if cross_tick {
                match test.advance(&windows) {
                    Ok(true) => { *control_flow = ControlFlow::Exit; return; }
                    Ok(false) => (),
                    Err(error) => test.fail(error),
                }
            }
            *control_flow = ControlFlow::WaitUntil(now + std::time::Duration::from_millis(25));
            return;
        }
        #[cfg(windows)]
        let section_at=windows.iter().filter_map(Browser::heading_deadline).min();
        #[cfg(not(windows))]
        let section_at=None;
        let work_due_at=windows.iter().filter_map(Browser::reminder_deadline).min();
        let animation_at = windows.iter().any(|browser| browser.dock_animation.is_some())
            .then(|| now + std::time::Duration::from_millis(16));
        let vpn_at = vpn_port.is_some().then(|| now + std::time::Duration::from_secs(2));
        let note_at = windows.iter().filter_map(|browser| browser.note_save_at).min();
        let release_at = windows.iter().filter_map(Browser::release_deadline).min();
        let smart_close_at = windows.iter().flat_map(|b|[b.smart_close_deadline(),b.window_close_deadline()]).flatten().min();
        let checkpoint_at=windows.iter().flat_map(|b|[b.checkpoint_capture_deadline(),b.checkpoint_refresh_deadline(),b.copy_deadline()]).flatten().min();
        let evidence_at = windows.iter().filter_map(Browser::evidence_deadline).min();
        #[cfg(windows)]
        let pencil_at=windows.iter().filter_map(Browser::pencil_deadline).min();
        #[cfg(not(windows))]
        let pencil_at=None;
        *control_flow = [animation_at, placement_save_at, vpn_at, note_at, release_at, smart_close_at, checkpoint_at, evidence_at, work_due_at, section_at,pencil_at].into_iter().flatten().min()
            .map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        // Self-test steps only exercise owned controls; normal dispatch, durable writes,
        // checkpoint window creation, focus checks and WebView callbacks above are unmodified.
        #[cfg(windows)]
        if let Some(driver) = workflow.as_mut() {
            if workflow_tick && driver.tick(&windows) {
                *control_flow=ControlFlow::Exit;
            } else {
                let next=now+std::time::Duration::from_millis(25);
                if matches!(*control_flow,ControlFlow::Wait) || matches!(*control_flow,ControlFlow::WaitUntil(old) if old>next) {
                    *control_flow=ControlFlow::WaitUntil(next);
                }
            }
        }
    });
}

#[derive(Clone)]
struct WindowOptions {
    private_mode: bool,
    #[cfg(windows)]
    downloads: windows_platform::Downloads,
    local_profiles: Catalog,
    vpn_vault: std::rc::Rc<vpn::Vault>,
    vpn_port: Option<u16>,
    vpn_running: bool,
    system_vpn_active: bool,
}

fn create_browser(
    target: &EventLoopWindowTarget<WindowMessage>,
    event_loop: &EventLoopProxy<WindowMessage>,
    data: BrowserData,
    options: WindowOptions,
    sibling: Option<&Browser>,
) -> Result<Browser, Box<dyn std::error::Error>> {
    create_browser_with_fixture_toolbar(
        target,
        event_loop,
        data,
        options,
        sibling,
        false,
        #[cfg(windows)]
        None,
    )
}

fn create_browser_with_fixture_toolbar(
    target: &EventLoopWindowTarget<WindowMessage>,
    event_loop: &EventLoopProxy<WindowMessage>,
    data: BrowserData,
    options: WindowOptions,
    sibling: Option<&Browser>,
    copy_restore: bool,
    #[cfg(windows)] fixture: Option<&mut history_cross_window_self_test::Fixture>,
) -> Result<Browser, Box<dyn std::error::Error>> {
    let private_mode = options.private_mode;
    let title = if private_mode {
        data.browser_settings
            .language
            .pick("LiteRust — приватное окно", "LiteRust — private window")
    } else {
        concat!("LiteRust ", env!("CARGO_PKG_VERSION"))
    };
    let chrome_background = Browser::chrome_background(&data);
    let mut builder = WindowBuilder::new()
        .with_maximized(true)
        .with_decorations(false)
        .with_visible(false)
        .with_background_color(chrome_background)
        .with_window_icon(
            tao::window::Icon::from_rgba(
                include_bytes!("../packaging/default-icon.rgba").to_vec(),
                64,
                64,
            )
            .ok(),
        )
        .with_title(title)
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(690.0, 400.0));
    if let Some(place) = data.placement.filter(|place| {
        target.available_monitors().any(|monitor| {
            let (pos, size) = (monitor.position(), monitor.size());
            place.overlaps(pos.x, pos.y, size.width, size.height)
        })
    }) {
        builder = builder
            .with_position(PhysicalPosition::new(place.x, place.y))
            .with_inner_size(PhysicalSize::new(place.width, place.height))
            .with_maximized(place.maximized);
    }
    let window = builder.build(target)?;
    startup_trace::phase(StartupPhase::WindowCreated);
    let proxy = BrowserProxy {
        window: window.id(),
        event_loop: event_loop.clone(),
    };
    #[cfg(windows)]
    let copy_focus = (!private_mode && checkpoint_copy_host::enabled())
        .then(|| std::rc::Rc::new(checkpoint_copy_host::focus_monitor()));
    #[cfg(windows)]
    if !private_mode {
        windows_platform::install_window_request(&window, proxy.clone(), copy_focus.clone())?;
        windows_platform::register_profile_window(&window, &profile_root())?;
    }
    let catalog = options.local_profiles;
    let vpn_port = options.vpn_port;
    let context = (!private_mode).then(|| WebContext::new(Some(profile_root().join("WebView2"))));
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let language = data.browser_settings.language;
    let toolbar_proxy = proxy.clone();
    startup_log("Creating toolbar WebView");
    let mut ui_context = WebContext::new(Some(profile_root().join("Interface-v2")));
    let toolbar_builder = if private_mode {
        WebViewBuilder::new()
    } else {
        WebViewBuilder::new_with_web_context(&mut ui_context)
    };
    #[cfg(windows)]
    let toolbar_builder = match sibling {
        Some(browser) => toolbar_builder.with_environment(browser.toolbar.environment()),
        None => toolbar_builder,
    };
    #[cfg(not(windows))]
    let _ = sibling;
    let toolbar_initial_document = std::cell::Cell::new(true);
    // Wry defaults to requesting MoveFocus during controller creation even
    // when invisible. A confirmed context-copy destination is not armed yet.
    // Let the unchanged Ready path show the frame and focus its toolbar.
    let toolbar_builder = routed_builder(toolbar_builder, vpn_port)
        .with_visible(false)
        .with_focused(!copy_restore)
        .with_background_color(chrome_background)
        .with_incognito(private_mode)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_bounds(rect(0.0, 0.0, size.width, TOOLBAR_HEIGHT))
        .with_navigation_handler(move |_url| {
            let allowed = toolbar_initial_document.replace(false);
            startup_log(if allowed {
                "Interface navigation allowed"
            } else {
                "Interface navigation rejected"
            });
            allowed
        })
        .with_on_page_load_handler(|event, _| {
            startup_log(if matches!(event, PageLoadEvent::Finished) {
                "Interface document finished"
            } else {
                "Interface document loading"
            })
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            if request.uri() == "about:blank" && request.body().len() <= 2_100_000 {
                if let Some(command) =
                    literust_browser::checkpoint_copy_protocol::Command::parse(request.body())
                {
                    let _ = toolbar_proxy.send_event(AppEvent::CheckpointCopy(command));
                    return;
                }
                #[cfg(windows)]
                {
                    if let Some(command) =
                        literust_browser::pencil_adapter_state::parse_toolbar(request.body())
                    {
                        let _ = toolbar_proxy.send_event(AppEvent::PencilCommand(command));
                        return;
                    }
                    if request.body().len() <= 2048 {
                        if let Ok(link_origin_native::ToolbarCommand::ConfirmLinkGroup {
                            preview,
                            title,
                            color,
                        }) = serde_json::from_str(request.body())
                        {
                            let _ = toolbar_proxy.send_event(AppEvent::ConfirmLinkGroup {
                                preview,
                                title,
                                color,
                            });
                            return;
                        }
                    }
                    #[derive(Deserialize)]
                    #[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
                    enum HeadingWire {
                        HeadingSync {
                            operation: literust_browser::split_heading_host::Command,
                        },
                    }
                    if request.body().len() <= 512 {
                        if let Ok(HeadingWire::HeadingSync { operation }) =
                            serde_json::from_str(request.body())
                        {
                            let _ = toolbar_proxy.send_event(AppEvent::HeadingCommand(operation));
                            return;
                        }
                    }
                }
                if let Ok(command) = serde_json::from_str::<UiCommand>(request.body()) {
                    if matches!(command, UiCommand::Ready) {
                        startup_log("Main toolbar IPC ready");
                    }
                    let _ = toolbar_proxy.send_event(AppEvent::Ui(command));
                }
            }
        });
    let toolbar_html = security::control_document(&literust_browser::i18n::template(
        &TOOLBAR
            .replace("/* APPEARANCE_SCRIPT */", APPEARANCE_SCRIPT)
            .replace(
                "/* PENCIL_TOOLBAR_CSS */",
                include_str!("../ui/pencil-toolbar.css"),
            )
            .replace(
                "/* PENCIL_TOOLBAR_SCRIPT */",
                include_str!("../ui/pencil-toolbar.js"),
            )
            .replace(
                "/* PAGE_EVIDENCE_CSS */",
                include_str!("../ui/page-evidence-panel.css"),
            )
            .replace(
                "/* PAGE_EVIDENCE_SCRIPT */",
                include_str!("../ui/page-evidence-panel.js"),
            )
            .replace(
                "/* HEADING_CONTROL_SCRIPT */ null",
                include_str!("../ui/split-heading-control.js"),
            )
            .replace(
                "/* SECTION_RAIL_SCRIPT */ null",
                include_str!("../ui/section-rail.js"),
            )
            .replace(
                "/* WORK_REMINDERS_SCRIPT */",
                include_str!("../ui/work-reminders.js"),
            )
            .replace("/* WORK_ITEMS_CSS */", include_str!("../ui/work-items.css"))
            .replace(
                "/* CHECKPOINT_CSS */",
                include_str!("../ui/task-checkpoint.css"),
            )
            .replace(
                "/* WORK_ITEMS_SCRIPT */",
                include_str!("../ui/work-items.js"),
            )
            .replace(
                "/* CHECKPOINT_SCRIPT */",
                include_str!("../ui/task-checkpoint.js"),
            )
            .replace(
                "/* OFFICE_EDITOR_CSS */",
                include_str!("../ui/office-editor.css"),
            )
            .replace(
                "/* OFFICE_SHEETS_CSS */",
                include_str!("../ui/office-sheets.css"),
            )
            .replace(
                "/* OFFICE_CLEAN_CSS */",
                include_str!("../ui/office-clean-export.css"),
            )
            .replace(
                "/* OFFICE_EDITOR_SCRIPT */",
                include_str!("../ui/office-editor.js"),
            )
            .replace(
                "/* OFFICE_PRINT_SCRIPT */",
                include_str!("../ui/office-print.js"),
            )
            .replace(
                "/* OFFICE_SHEETS_SCRIPT */",
                include_str!("../ui/office-sheets.js"),
            )
            .replace(
                "/* OFFICE_FORMATS_SCRIPT */",
                include_str!("../ui/office-formats.js"),
            )
            .replace(
                "/* OFFICE_CLEAN_SCRIPT */",
                include_str!("../ui/office-clean-export.js"),
            )
            .replace(
                "/* OFFICE_HOST_SCRIPT */",
                include_str!("../ui/office-host.js"),
            )
            .replace("{{LITERUST_VERSION}}", env!("CARGO_PKG_VERSION")),
        language,
    ))?;
    #[cfg(windows)]
    let toolbar = if let Some(fixture) = fixture {
        fixture.build_a_toolbar(toolbar_builder, &window, &toolbar_html)?
    } else {
        toolbar_builder
            .with_html(toolbar_html)
            .build_as_child(&window)?
    };
    #[cfg(not(windows))]
    let toolbar = toolbar_builder
        .with_html(toolbar_html)
        .build_as_child(&window)?;

    startup_trace::phase(StartupPhase::ToolbarCreated);
    let dock_proxy = proxy.clone();
    let dock_builder = if private_mode {
        WebViewBuilder::new()
    } else {
        WebViewBuilder::new_with_web_context(&mut ui_context)
    };
    #[cfg(windows)]
    let dock_builder = dock_builder.with_environment(toolbar.environment());
    let dock_initial_document = std::cell::Cell::new(true);
    let dock = routed_builder(dock_builder, vpn_port)
        .with_visible(false)
        .with_focused(!copy_restore)
        .with_background_color(chrome_background)
        .with_incognito(private_mode)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_html(security::control_document(
            &literust_browser::i18n::template(
                &DOCK.replace("/* APPEARANCE_SCRIPT */", APPEARANCE_SCRIPT),
                language,
            ),
        )?)
        .with_bounds(rect(
            0.0,
            TOOLBAR_HEIGHT,
            54.0,
            (size.height - TOOLBAR_HEIGHT).max(1.0),
        ))
        .with_navigation_handler(move |_url| {
            let allowed = dock_initial_document.replace(false);
            startup_log(if allowed {
                "Interface navigation allowed"
            } else {
                "Interface navigation rejected"
            });
            allowed
        })
        .with_on_page_load_handler(|event, _| {
            startup_log(if matches!(event, PageLoadEvent::Finished) {
                "Interface document finished"
            } else {
                "Interface document loading"
            })
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            if request.uri() == "about:blank" && request.body().len() < 4096 {
                if let Ok(command) = serde_json::from_str::<UiCommand>(request.body()) {
                    // The dock only needs fixed navigation/settings actions.
                    if matches!(
                        command,
                        UiCommand::DockReady
                            | UiCommand::DockExpanded { .. }
                            | UiCommand::SetSidebar { .. }
                            | UiCommand::ShowAccounts
                            | UiCommand::NewTab
                            | UiCommand::NewPrivateWindow
                            | UiCommand::DuplicateTab
                            | UiCommand::PrintPage
                            | UiCommand::ShowTools
                            | UiCommand::Home
                            | UiCommand::ShowSecurity
                            | UiCommand::ShowSettings
                            | UiCommand::ShowAppearance
                            | UiCommand::ShowVpn
                            | UiCommand::ShowBookmarks
                            | UiCommand::ShowHistory
                            | UiCommand::ShowDownloads
                            | UiCommand::DiscardBackground
                    ) {
                        let _ = dock_proxy.send_event(AppEvent::Ui(command));
                    }
                }
            }
        })
        .build_as_child(&window)?;
    let mut browser = Browser::new(
        window,
        toolbar,
        dock,
        context,
        data,
        proxy,
        private_mode,
        catalog,
        #[cfg(windows)]
        options.downloads,
    );
    #[cfg(windows)]
    {
        browser.navigation_work.copy.borrow_mut().focus = copy_focus;
    }
    if let Some(peer) = sibling {
        browser.work_reminders.session = peer.work_reminders.session.clone();
    }
    #[cfg(windows)]
    {
        windows_platform::install_shortcuts(
            &browser.toolbar,
            browser.proxy.clone(),
            browser.shortcuts.clone(),
        )?;
        windows_platform::install_shortcuts(
            &browser.dock,
            browser.proxy.clone(),
            browser.shortcuts.clone(),
        )?;
    }
    #[cfg(windows)]
    {
        browser.page_environment = sibling.and_then(|peer| peer.page_environment.clone());
    }
    browser.vpn_vault = options.vpn_vault;
    browser.vpn_port = options.vpn_port;
    browser.vpn_running = options.vpn_running;
    browser.system_vpn_active = options.system_vpn_active;
    browser.resize();
    startup_trace::phase(StartupPhase::InterfaceCreated);
    note_diagnostic(diagnostics::Event::WindowOpened);
    startup_log("Browser interface WebViews created");

    Ok(browser)
}

fn dispatch_window_browser_event<'a>(
    browser: &mut Browser,
    mut peers: impl Iterator<Item = &'a Browser>,
    event: AppEvent,
) {
    // A VPN change can interrupt active transfers or restart the process.
    // Refuse before mutation if a download or print is busy in ANY window.
    if matches!(&event, AppEvent::Ui(UiCommand::VpnApply { .. }))
        && (browser.office.blocked()
            || browser.pages.values().any(LivePage::busy)
            || peers.any(|peer| peer.office.blocked() || peer.pages.values().any(LivePage::busy)))
    {
        browser.notice(browser.ui_language.pick(
            "Завершите загрузки и печать во всех окнах перед изменением VPN.",
            "Finish downloads and printing in all windows before changing the VPN.",
        ));
        browser.sync_toolbar();
        return;
    }
    dispatch_browser_event(browser, event);
}

fn dispatch_browser_event(browser: &mut Browser, event: AppEvent) {
    match event {
        #[cfg(windows)]
        AppEvent::PencilCommand(command) => browser.pencil_command(command),
        #[cfg(windows)]
        AppEvent::PencilEvent(event) => browser.pencil_event(event),
        #[cfg(windows)]
        AppEvent::NativeLinkSelected(request) => browser.open_link_selected(request),
        #[cfg(windows)]
        AppEvent::ConfirmLinkGroup {
            preview,
            title,
            color,
        } => browser.confirm_link_group(preview, title, color),
        #[cfg(windows)]
        AppEvent::HeadingCommand(command) => browser.heading_command(command),
        #[cfg(windows)]
        AppEvent::HeadingReply(reply) => browser.heading_reply(reply),
        #[cfg(windows)]
        AppEvent::ExternalUrl(url) => browser.new_tab(Some(&url)),
        #[cfg(windows)]
        AppEvent::OfficePdfReaderStatus { id, status } => browser.office_reader_status(id, status),
        #[cfg(windows)]
        AppEvent::OfficePdfReaderTimeout { id } => browser.office_reader_timeout(id),
        AppEvent::OfficeCloseChecked {
            window_review,
            session,
            tab,
            allowed,
        } => browser.office_close_checked(session, tab, window_review, allowed),
        AppEvent::InitializePages => {
            if std::mem::take(&mut browser.initial_page_pending) {
                if browser.pages.is_empty() {
                    browser.show_active();
                }
                let id = browser.active_id();
                if let Some(page) = browser.pages.get(&id) {
                    startup_trace::phase(StartupPhase::PageControllerReady);
                    browser.first_document = Some((id, page.generation));
                }
            }
        }
        #[cfg(windows)]
        AppEvent::LiveRevisitCdp(reply) => browser.live_revisit_reply(reply),
        AppEvent::CheckpointCopy(command) => browser.copy_command(command),
        AppEvent::Ui(cmd) => {
            #[cfg(windows)]
            let selected = browser.prepare_explicit_revisit(&cmd);
            browser.handle(cmd);
            #[cfg(windows)]
            browser.finish_explicit_revisit(selected);
        }
        AppEvent::SuggestionsReady(results) => browser.suggestions_ready(results),
        AppEvent::ProfilesScanned { revision, result } => {
            browser.on_profiles_scanned(revision, result)
        }
        AppEvent::InternalCommand {
            tab_id,
            generation,
            navigation_serial,
            command,
        } => {
            if browser.matching_view(tab_id, generation) {
                match command {
                    UiCommand::CancelHomeSuggest { request } => {
                        // Cancellation may arrive after changing focus. Match the
                        // original trusted source, not a different current document.
                        browser.cancel_home_suggestions(
                            request,
                            tab_id,
                            generation,
                            navigation_serial,
                        );
                    }
                    command => {
                        // Every trusted home command is document-scoped, not
                        // just suggestions. A queued save/search must not act on
                        // a newer document in the same reused tab/controller.
                        if browser.active_id() == tab_id
                            && browser.home_document() == Some((generation, navigation_serial))
                        {
                            browser.handle(command);
                        }
                    }
                }
            }
        }
        AppEvent::PageEvidenceCdp {
            nonce,
            stage,
            response,
        } => browser.page_evidence_cdp(nonce, stage, response),
        AppEvent::OfficeSelectionCaptured {
            request,
            document,
            evidence,
        } => browser.office_selection_captured(request, document, evidence),
        AppEvent::TranslationSelected {
            document,
            request,
            text,
        } => {
            if request == browser.translation_request
                && browser.panel.as_deref() == Some("tools")
                && browser.translation_document() == Some(document)
            {
                browser.translation_preview(text.as_deref(), Some(document));
                browser.translation_selection = text.map(|text| (document, text));
            }
        }
        AppEvent::WindowCloseReading {
            serial,
            site,
            reading,
        } => browser.window_close_reading(serial, site, reading),
        AppEvent::SmartCloseAssessed { ticket, form } => browser.smart_close_assessed(ticket, form),
        AppEvent::CheckpointRefreshAssessed { request, clean } => {
            browser.finish_checkpoint_refresh(request, clean)
        }
        AppEvent::CheckpointScroll { ticket, position } => {
            browser.checkpoint_scroll_result(ticket, position)
        }
        AppEvent::ReleaseAssessed { request, position } => {
            browser.apply_release_result(request, position)
        }
        #[cfg(windows)]
        AppEvent::ResourcesMeasured(sample) => browser.display_resources(&sample),
        #[cfg(windows)]
        AppEvent::SavePageFinished { saved, cancelled } => {
            if saved {
                browser.notice_localized("Страница сохранена.");
            } else if !cancelled {
                browser.notice_localized("WebView2 не смог сохранить страницу.");
            }
            browser.enforce_page_budget();
            browser.sync_toolbar();
        }
        #[cfg(windows)]
        AppEvent::OfficePreviewReady { request, revision } => {
            browser.office_preview_ready(request, revision)
        }
        #[cfg(windows)]
        AppEvent::OfficePreviewVerified { request, revision } => {
            browser.office_preview_verified(request, revision)
        }
        #[cfg(windows)]
        AppEvent::OfficePreviewTimeout { request, revision } => {
            browser.office_preview_timeout(request, revision)
        }
        #[cfg(windows)]
        AppEvent::OfficePdfFinished { request, success } => {
            browser.office_pdf_finished(request, success)
        }
        #[cfg(windows)]
        AppEvent::PdfFinished { path, success } => {
            browser.enforce_page_budget();
            browser.sync_toolbar();
            if success {
                browser.notice(&format!(
                    "{}: {}",
                    browser.ui_language.pick("PDF сохранён", "PDF saved"),
                    path.display()
                ));
            } else {
                browser.notice_localized("WebView2 не смог сохранить PDF.");
            }
        }
        AppEvent::VpnProbed(result) => {
            browser.vpn_probing = false;
            browser.vpn_probe = if !browser.vpn_running {
                "VPN остановился".into()
            } else {
                match result {
                    Ok(ms) => format!("HTTPS через VPN: {ms} мс"),
                    Err(message) => message.into(),
                }
            };
            browser.sync_toolbar();
        }
        AppEvent::VpnImported(result) => {
            browser.vpn_importing = false;
            match result {
                Ok(nodes) => {
                    let active = browser.vpn_vault.enabled;
                    let next = if active {
                        if !browser.vpn_running || browser.private_mode {
                            browser.notice_localized("Импорт недоступен в этом режиме VPN");
                            browser.sync_toolbar();
                            return;
                        }
                        match literust_browser::vpn_hot::append_while_active(
                            &browser.vpn_vault,
                            nodes,
                        ) {
                            Ok(next) => next,
                            Err(message) => {
                                browser.notice_localized(message);
                                browser.sync_toolbar();
                                return;
                            }
                        }
                    } else {
                        vpn::Vault {
                            nodes,
                            enabled: false,
                            selected: 0,
                            system_scope: browser.vpn_vault.system_scope,
                        }
                    };
                    let previous =
                        std::mem::replace(&mut browser.vpn_vault, std::rc::Rc::new(next));
                    #[cfg(windows)]
                    if literust_browser::vpn_platform::save(&profile_root(), &browser.vpn_vault)
                        .is_err()
                    {
                        browser.vpn_vault = previous;
                        browser.notice_localized("Не удалось сохранить VPN-ключи");
                    } else if active {
                        browser.notice_localized("Список VPN обновлён. Выберите сервер для переключения без перезапуска.");
                    } else {
                        browser.notice_localized("Серверы импортированы и защищены учётной записью Windows. Выберите сервер и подключитесь.");
                    }
                    #[cfg(not(windows))]
                    {
                        browser.vpn_vault = previous;
                        browser.notice_localized("VPN-хаб доступен в Windows-сборке");
                    }
                }
                Err(message) => browser.notice_localized(message),
            }
            browser.sync_toolbar();
        }
        #[cfg(windows)]
        AppEvent::PageFocused { tab_id, generation } => {
            if browser.panel.as_deref() == Some("vpn")
                && browser.pages.get(&tab_id).is_some_and(|p| {
                    p.generation == generation && windows_platform::has_page_focus(&p.view)
                })
            {
                let _ = browser.toolbar.evaluate_script("window.openPanel?.(null);");
            }
            if browser.ready
                && !browser.appearance_open
                && browser.pages.get(&tab_id).is_some_and(|page| {
                    page.generation == generation && windows_platform::has_page_focus(&page.view)
                })
            {
                if let Some(pane) = browser.data.split.and_then(|split| split.pane(tab_id)) {
                    browser.focus_split_pane(pane);
                }
            }
        }
        AppEvent::HistoryMode(request) => browser.history_mode_request = Some(request),
        AppEvent::HistoryVisit {
            tab_id,
            generation,
            workspace,
            navigation_serial,
            token,
            id,
        } => {
            browser.visit_history_node(tab_id, generation, workspace, navigation_serial, token, id);
        }
        #[cfg(windows)]
        AppEvent::NativeHistoryStarted {
            tab_id,
            generation,
            serial,
        } => browser.native_history_started(tab_id, generation, serial),
        #[cfg(windows)]
        AppEvent::NativeHistoryGap {
            tab_id,
            generation,
            serial,
        } => {
            if let Some(page) = browser.pages.get_mut(&tab_id).filter(|p| {
                p.generation == generation
                    && p.navigation_serial.get() == serial
                    && p.history.borrow().can_end_loading_hint()
            }) {
                page.loading = false;
                browser.sync_toolbar();
            }
        }
        #[cfg(windows)]
        AppEvent::ObservationInvalidated { tab_id, generation } => {
            if browser.active_id() == tab_id
                && browser.matching_view(tab_id, generation)
                && browser.panel.as_deref() == Some("tools")
            {
                browser.sync_toolbar();
            }
        }
        #[cfg(windows)]
        AppEvent::NativeHistoryTitle {
            tab_id,
            generation,
            update,
        } => browser.native_history_title(tab_id, generation, update),
        #[cfg(windows)]
        AppEvent::NativeHistoryFinished {
            tab_id,
            generation,
            event,
        } => browser.native_history_finished(tab_id, generation, event),
        AppEvent::Page {
            tab_id,
            generation,
            url,
            loading,
        } => {
            browser.on_wry_page(tab_id, generation, url, loading);
        }
        AppEvent::Title {
            tab_id,
            generation,
            title,
        } => {
            #[cfg(windows)]
            if browser
                .pages
                .get(&tab_id)
                .is_some_and(|page| page._history_observer.is_some())
            {
                return;
            }
            browser.on_title(tab_id, generation, title);
        }
        AppEvent::Popup {
            tab_id,
            generation,
            url,
        } => browser.page_popup(tab_id, generation, &url),
        AppEvent::DownloadStarted { id, url, file } => browser.on_download_start(id, url, file),
        AppEvent::DownloadState {
            id,
            file,
            status,
            progress,
        } => browser.on_download_state(id, &file, status, progress),
        #[cfg(windows)]
        AppEvent::DownloadBytesChanged => {
            if browser.panel.as_deref() == Some("downloads-manager") {
                browser.sync_manager();
            }
        }
        #[cfg(windows)]
        AppEvent::PageAudioChanged { tab_id, generation } => {
            if browser.matching_view(tab_id, generation) {
                let now = std::time::Instant::now();
                browser.update_background_hints(now);
                browser.refresh_release_candidates();
                if browser.enforce_page_budget() {
                    browser.sync_toolbar();
                }
            }
        }
        #[cfg(windows)]
        AppEvent::DownloadLimit => {
            browser.notice_localized("Достигнут лимит одновременных загрузок.")
        }
    }
}

fn window_options(source: &Browser, initial: &WindowOptions) -> WindowOptions {
    WindowOptions {
        local_profiles: source.local_profiles.clone(),
        vpn_vault: source.vpn_vault.clone(),
        vpn_running: source.vpn_running,
        system_vpn_active: source.system_vpn_active,
        ..initial.clone()
    }
}

fn workspace_owner(windows: &[Browser], sender: usize, id: workspaces::Id) -> usize {
    if id == 0 {
        return sender;
    }
    windows
        .iter()
        .position(|browser| browser.attached_workspaces.contains(&id))
        .unwrap_or(sender)
}

fn window_snapshot(
    windows: &[Browser],
    first: usize,
    pending: &std::collections::VecDeque<window_session::WindowSession>,
) -> BrowserData {
    let initial = windows[first].session();
    BrowserData {
        tabs: initial.tabs,
        tab_groups: initial.tab_groups,
        split: initial.split,
        active: initial.active,
        placement: initial.placement,
        workspace: initial.workspace,
        additional_windows: windows
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != first)
            .map(|(_, browser)| browser.session())
            .chain(pending.iter().cloned())
            .collect(),
        profile: windows[first].data.profile.clone(),
    }
}

fn next_window_data(
    profile: std::rc::Rc<storage::ProfileData>,
    session: window_session::WindowSession,
) -> BrowserData {
    BrowserData {
        tabs: session.tabs,
        tab_groups: session.tab_groups,
        split: session.split,
        active: session.active,
        placement: session.placement,
        workspace: session.workspace,
        additional_windows: Vec::new(),
        profile,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_settings_keep_effective_mode_after_normal_profile_defaults_are_requested() {
        let mut value = storage::BrowserSettings {
            startup: storage::Startup::Home,
            language: storage::Language::Ru,
            history_enabled: true,
            zoom_percent: 125,
            ..Default::default()
        };
        apply_private_settings(&mut value, storage::Language::En);
        assert!(!value.history_enabled);
        assert_eq!(value.startup, storage::Startup::NewTab);
        assert_eq!(value.language, storage::Language::En);
        assert_eq!(value.zoom_percent, 125);
    }

    #[test]
    fn settings_commands_accept_both_legacy_and_field_scoped_saves() {
        let current = storage::BrowserSettings {
            history_enabled: false,
            ..Default::default()
        };
        for (command, history) in [
            (
                r#"{"action":"set_browser_settings","value":{"zoom_percent":133}}"#,
                true,
            ),
            (
                r#"{"action":"set_browser_settings","value":{"zoom_percent":133},"fields":["zoom_percent"]}"#,
                false,
            ),
        ] {
            let UiCommand::SetBrowserSettings(edit) = serde_json::from_str(command).unwrap() else {
                panic!("expected browser preferences");
            };
            let settings = edit.resolve(&current).unwrap();
            assert_eq!(settings.zoom_percent, 133);
            assert_eq!(settings.history_enabled, history);
        }
    }
    #[test]
    fn google_manager_command_is_explicitly_opt_in() {
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"open_google_passwords"}"#),
            Ok(UiCommand::OpenGooglePasswords)
        ));
    }
    #[test]
    fn memory_mode_command_is_supported() {
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"cycle_memory_mode"}"#),
            Ok(UiCommand::CycleMemoryMode)
        ));
    }
    #[test]
    fn bookmark_export_and_download_cleanup_commands_are_supported() {
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"export_bookmarks"}"#),
            Ok(UiCommand::ExportBookmarks)
        ));
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"clear_download_history"}"#),
            Ok(UiCommand::ClearDownloadHistory)
        ));
    }
    #[test]
    fn site_adblock_toggle_command_is_supported() {
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"toggle_site_adblock"}"#),
            Ok(UiCommand::ToggleSiteAdblock)
        ));
    }
    #[test]
    fn input_search_or_url() {
        assert_eq!(destination("   "), NEW_TAB);
        assert_eq!(
            destination("https://example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(destination("example.org"), "https://example.org/");
        assert_eq!(destination("localhost:8080"), "http://localhost:8080/");
        assert!(
            destination("mailto:test@example.com").starts_with("https://www.google.com/search?")
        );
        assert!(destination("javascript:alert(1)").starts_with("https://www.google.com/search?"));
        assert_eq!(destination("как работает Rust"), "https://www.google.com/search?q=%D0%BA%D0%B0%D0%BA+%D1%80%D0%B0%D0%B1%D0%BE%D1%82%D0%B0%D0%B5%D1%82+Rust");
    }
    #[test]
    fn block_untrusted_top_level_schemes() {
        assert!(!permitted_page_navigation("javascript:alert(1)"));
        assert!(!permitted_page_navigation("file:///C:/secret.txt"));
        assert!(!permitted_page_navigation("data:text/html,hi"));
        assert!(permitted_page_navigation("https://example.com/login"));
    }
    #[test]
    fn sensitive_permissions_are_not_silently_granted() {
        assert!(matches!(
            site_permission_policy(PermissionKind::Geolocation),
            PermissionResponse::Default
        ));
        assert!(matches!(
            site_permission_policy(PermissionKind::Microphone),
            PermissionResponse::Default
        ));
        assert!(matches!(
            site_permission_policy(PermissionKind::ClipboardRead),
            PermissionResponse::Deny
        ));
    }
    #[test]
    fn download_library_labels_preserve_suffix_without_exposing_path() {
        let mut data = BrowserData::default();
        let file = format!("C:\\private\\{}<name>.txt", "x".repeat(248));
        data.record_download_start(1, "https://fixture.example/file".into(), file.clone());
        let doc = render_library(DOWNLOADS, &data, storage::Language::Ru, 0);
        let label = escape_html(&page_tools::download_label(&file));
        assert!(doc.contains(&format!("<strong class=\"download-name\">{label}</strong>")));
        assert!(label.ends_with("&lt;name&gt;.txt"));
        assert!(!doc.contains("C:\\private"));
        assert_eq!(data.downloads[0].file, file);
    }
    #[test]
    fn bookmark_import_wire_fits_the_toolbar_ipc_limit() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let source = "<a href='https://fixture.example/'>Закладка</a>";
        let html = format!("{source}{}", "\n".repeat(1_500_000 - source.len()));
        let payload = serde_json::json!({
            "action": "import_bookmarks",
            "html_base64": STANDARD.encode(html.as_bytes())
        })
        .to_string();
        assert!(payload.len() <= 2_100_000);
        let UiCommand::ImportBookmarks { html_base64 } =
            serde_json::from_str::<UiCommand>(&payload).unwrap()
        else {
            panic!("wrong command");
        };
        let mut data = BrowserData::default();
        assert_eq!(
            import::import_wire_bookmarks(&mut data, &html_base64)
                .unwrap()
                .added,
            1
        );
        assert_eq!(data.bookmarks[0].title, "Закладка");
        assert!(
            serde_json::from_str::<UiCommand>(r#"{"action":"import_bookmarks","html":"old"}"#)
                .is_err()
        );
    }

    #[test]
    fn escaped_library_data() {
        let mut data = BrowserData::default();
        data.toggle_bookmark(
            "https://example.com/?q=<script>",
            "<script>alert('x')</script>",
        );
        let doc = render_library(BOOKMARKS, &data, storage::Language::Ru, 0);
        assert!(doc.contains("&lt;script&gt;"));
        assert!(!doc.contains("<script>alert('x')</script>"));
    }
}
