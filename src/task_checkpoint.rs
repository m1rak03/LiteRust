//! Explicit local task checkpoints, independent of automatic browsing history.
//! Capture only the supplied ordinary window/workspace. Capture, lookup, and
//! observation are pure in-memory operations and never read or open a page.
use crate::{
    split_view::{Axis, Pane, SplitView},
    storage::Tab,
    tab_groups::{Color, TabGroups},
    window_session::WindowSession,
    workspaces::TabSession,
};
use serde::{Deserialize, Serialize};

const MAX_ID: u64 = (1u64 << 53) - 1;
const MAX_BYTES: usize = 256 * 1024;
const MAX_ENTRIES: usize = 32;
const MAX_NOTES: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum CheckpointError {
    InvalidText,
    InvalidLayout,
    UnsafeAddress,
    InvalidTime,
    Limit,
    NotFound,
    Mismatch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointTab {
    pub url: String,
    pub title: String,
    pub address_shortened: bool,
    pub scroll_position: Option<[i32; 2]>,
    pub group: Option<usize>,
    pub observed_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointGroup {
    pub title: String,
    pub color: Color,
    pub pinned: bool,
    pub collapsed: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointSplit {
    pub panes: [usize; 2],
    pub axis: Axis,
    pub percent: u8,
    pub focus: Pane,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<u32>,
    pub id: u64,
    pub why: String,
    pub notes: String,
    pub saved_at: u64,
    pub tabs: Vec<CheckpointTab>,
    pub groups: Vec<CheckpointGroup>,
    pub active: usize,
    pub split: Option<CheckpointSplit>,
}

#[derive(Clone, Copy)]
pub struct CheckpointSource<'a> {
    workspace: Option<u32>,
    tabs: &'a [Tab],
    groups: &'a TabGroups,
    split: Option<SplitView>,
    active: usize,
}

impl<'a> CheckpointSource<'a> {
    pub fn in_workspace(mut self, workspace: u32) -> Self {
        self.workspace = Some(workspace);
        self
    }
    pub fn new(
        tabs: &'a [Tab],
        groups: &'a TabGroups,
        split: Option<SplitView>,
        active: usize,
    ) -> Self {
        Self {
            workspace: None,
            tabs,
            groups,
            split,
            active,
        }
    }
}

impl<'a> From<&'a TabSession> for CheckpointSource<'a> {
    fn from(s: &'a TabSession) -> Self {
        Self::new(&s.tabs, &s.tab_groups, s.split, s.active)
    }
}

impl<'a> From<&'a WindowSession> for CheckpointSource<'a> {
    fn from(s: &'a WindowSession) -> Self {
        Self::new(&s.tabs, &s.tab_groups, s.split, s.active)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct TaskCheckpoints {
    high_water: u64,
    entries: Vec<Checkpoint>,
    // A process-local mutation identity only. No change to the profile wire
    // schema, size budget or ID allocator. Clones retain their identity;
    // successful mutations and recovered/deserialized stores get new tokens.
    #[serde(skip)]
    copy_revision: u64,
}
fn next_copy_revision() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut previous = NEXT.load(Ordering::Relaxed);
    loop {
        let Some(next) = previous.checked_add(1) else {
            return 0;
        };
        match NEXT.compare_exchange_weak(previous, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(actual) => previous = actual,
        }
    }
}
impl Default for TaskCheckpoints {
    fn default() -> Self {
        Self {
            high_water: 0,
            entries: Vec::new(),
            copy_revision: next_copy_revision(),
        }
    }
}

fn timestamp(t: u64) -> bool {
    (1..=MAX_ID).contains(&t)
}

fn bidi(c: char) -> bool {
    matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}

fn plain(s: &str) -> bool {
    !s.chars().any(|c| c.is_control() || bidi(c))
}

fn valid_text(why: &str, notes: &str) -> bool {
    why.len() <= 512
        && !why.trim().is_empty()
        && plain(why)
        && notes.len() <= MAX_NOTES
        && !notes
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
}

fn title(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !bidi(*c))
        .take(100)
        .collect()
}

fn group_title(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 40 && plain(s)
}

fn internal(url: &str) -> bool {
    use crate::storage::{BOOKMARKS, DOWNLOADS, HISTORY, NEW_TAB};
    matches!(url, NEW_TAB | HISTORY | BOOKMARKS | DOWNLOADS)
}

/// Safe display/restoration address; never accepts system handlers, local files,
/// credential-bearing HTTP(S) or arbitrary internal pages. Query/fragment are
/// omitted instead of trying to guess token names. Path and host remain visible.
fn address(url: &str) -> Result<(String, bool, String), CheckpointError> {
    if internal(url) {
        return Ok((url.into(), false, String::new()));
    }
    if url.trim() != url
        || url.contains('\\')
        || !plain(url)
        || !crate::storage::valid_web_url(url)
        || !crate::security::safe_top_level_navigation(url)
    {
        return Err(CheckpointError::UnsafeAddress);
    }
    let mut parsed = url::Url::parse(url).map_err(|_| CheckpointError::UnsafeAddress)?;
    let shortened = parsed.query().is_some() || parsed.fragment().is_some();
    parsed.set_query(None);
    parsed.set_fragment(None);
    let fallback = title(parsed.host_str().ok_or(CheckpointError::UnsafeAddress)?);
    Ok((parsed.into(), shortened, fallback))
}

fn split_valid(split: CheckpointSplit, active: usize, tabs: &[CheckpointTab]) -> bool {
    split.panes[0] != split.panes[1]
        && (25..=75).contains(&split.percent)
        && split.panes[split.focus.index()] == active
        && split.panes.iter().all(|i| {
            tabs.get(*i)
                .is_some_and(|t| crate::storage::service_panel(&t.url).is_none())
        })
}

// Match TabGroups::organize, including pinned groups first and ungrouped tabs
// last. If clean() would silently reorder a task, don't promise that layout.
fn group_layout_valid(tabs: &[CheckpointTab], groups: &[CheckpointGroup]) -> bool {
    tabs.iter()
        .map(|t| t.group.unwrap_or(usize::MAX))
        .is_sorted()
        && groups
            .windows(2)
            .all(|pair| pair[0].pinned || !pair[1].pinned)
        && groups
            .iter()
            .enumerate()
            .all(|(i, g)| g.title.trim() == g.title && tabs.iter().any(|t| t.group == Some(i)))
}

impl Checkpoint {
    /// Unscoped legacy cards remain available in the ordinary workspace only.
    /// They cannot be silently promoted to an explicitly scoped return context.
    pub fn visible_in(&self, workspace: u32) -> bool {
        self.workspace.unwrap_or(0) == workspace
    }
    pub fn return_page(&self, workspace: u32, index: usize) -> Option<&str> {
        let tab = self.tabs.get(index)?;
        (self.workspace == Some(workspace) && !tab.address_shortened && !internal(&tab.url))
            .then_some(tab.url.as_str())
    }

    /// Construct detached metadata, not a WebView or an entry in the live catalog.
    /// Callers must preserve the current window, assign actual owner-local IDs,
    /// check the caller/context and revalidate before any explicit activation.
    pub fn restored_session(&self) -> Result<TabSession, CheckpointError> {
        let invalid = CheckpointError::InvalidLayout;
        if !self.valid_saved() {
            return Err(invalid);
        }
        let mut session = TabSession {
            tabs: self
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| Tab {
                    goal_mark: None,
                    id: i as u64 + 1,
                    url: t.url.clone(),
                    title: t.title.clone(),
                    scroll_position: t.scroll_position,
                    group: None,
                    back: vec![],
                    forward: vec![],
                })
                .collect(),
            active: self.active,
            ..Default::default()
        };
        for (i, g) in self.groups.iter().enumerate() {
            let members: Vec<u64> = self
                .tabs
                .iter()
                .enumerate()
                .filter_map(|(idx, t)| (t.group == Some(i)).then_some(idx as u64 + 1))
                .collect();
            if !session.tab_groups.create(
                &mut session.tabs,
                &mut session.active,
                &members,
                &g.title,
                g.color,
            ) {
                return Err(invalid);
            }
            let id = session
                .tabs
                .iter()
                .find(|t| t.id == members[0])
                .and_then(|t| t.group)
                .ok_or(CheckpointError::InvalidLayout)?;
            if g.pinned {
                session
                    .tab_groups
                    .toggle_pin(&mut session.tabs, &mut session.active, id)
            }
            if g.collapsed {
                session.tab_groups.toggle_collapse(id)
            }
        }
        let expected = self.split.map(|s| SplitView {
            panes: s.panes.map(|i| i as u64 + 1),
            axis: s.axis,
            percent: s.percent,
            focus: s.focus,
        });
        session.split = expected;
        session.clean();
        let groups = session.tab_groups.entries();
        if session.active != self.active
            || session.split != expected
            || session.tabs.len() != self.tabs.len()
            || groups.len() != self.groups.len()
            || !groups.iter().zip(&self.groups).all(|(g, s)| {
                g.title == s.title
                    && g.pinned == s.pinned
                    && g.collapsed == s.collapsed
                    && g.color == s.color
            })
            || !session
                .tabs
                .iter()
                .zip(&self.tabs)
                .enumerate()
                .all(|(i, (new, saved))| {
                    new.id == i as u64 + 1
                        && new.group == saved.group.map(|idx| groups[idx].id)
                        && new.url == saved.url
                        && new.title == saved.title
                        && new.scroll_position == saved.scroll_position
                })
        {
            return Err(invalid);
        }
        Ok(session)
    }

    fn capture(
        id: u64,
        s: CheckpointSource<'_>,
        why: &str,
        notes: &str,
        saved_at: u64,
    ) -> Result<Self, CheckpointError> {
        use CheckpointError::{InvalidLayout, InvalidText, InvalidTime};
        if !timestamp(saved_at) {
            return Err(InvalidTime);
        }
        if !valid_text(why, notes) {
            return Err(InvalidText);
        }
        if s.tabs.len() > crate::storage::MAX_TABS
            || s.active >= s.tabs.len()
            || s.groups.entries().len() > crate::storage::MAX_TABS
        {
            return Err(InvalidLayout);
        }
        let source_groups = s.groups.entries();
        let mut groups = Vec::with_capacity(source_groups.len());
        for (i, g) in source_groups.iter().enumerate() {
            if g.id == 0
                || source_groups[..i].iter().any(|old| old.id == g.id)
                || !group_title(&g.title)
            {
                return Err(InvalidLayout);
            }
            groups.push(CheckpointGroup {
                title: g.title.clone(),
                color: g.color,
                pinned: g.pinned,
                collapsed: g.collapsed,
            });
        }
        let mut tabs = Vec::with_capacity(s.tabs.len());
        for t in s.tabs {
            let (url, address_shortened, fallback) = address(&t.url)?;
            // Page titles for signed or parameterized URLs can themselves echo
            // the omitted data. Use the host instead, never the original title.
            let tab_title = if address_shortened {
                fallback
            } else {
                title(&t.title)
            };
            let group = t
                .group
                .map(|id| {
                    source_groups
                        .iter()
                        .position(|g| g.id == id)
                        .ok_or(InvalidLayout)
                })
                .transpose()?;
            tabs.push(CheckpointTab {
                url,
                title: tab_title,
                address_shortened,
                scroll_position: if address_shortened {
                    None
                } else {
                    t.scroll_position
                },
                group,
                observed_at: None,
            });
        }
        if !group_layout_valid(&tabs, &groups) {
            return Err(InvalidLayout);
        }
        // Incoming IDs are transient lookup keys only. A duplicate cannot be
        // repaired by guessing, even if one of the tabs would otherwise match.
        let split = s
            .split
            .map(|v| {
                let mut panes = [0; 2];
                for (out, id) in panes.iter_mut().zip(v.panes) {
                    let mut matches = s.tabs.iter().enumerate().filter(|(_, t)| t.id == id);
                    *out = matches.next().ok_or(InvalidLayout)?.0;
                    if id == 0 || id >= (1 << 52) || matches.next().is_some() {
                        return Err(InvalidLayout);
                    }
                }
                let layout = CheckpointSplit {
                    panes,
                    axis: v.axis,
                    percent: v.percent,
                    focus: v.focus,
                };
                split_valid(layout, s.active, &tabs)
                    .then_some(layout)
                    .ok_or(InvalidLayout)
            })
            .transpose()?;
        Ok(Self {
            workspace: s.workspace,
            id,
            why: why.to_owned(),
            notes: notes.to_owned(),
            saved_at,
            tabs,
            groups,
            active: s.active,
            split,
        })
    }

    fn valid_saved(&self) -> bool {
        timestamp(self.id)
            && timestamp(self.saved_at)
            && valid_text(&self.why, &self.notes)
            && self.tabs.len() <= crate::storage::MAX_TABS
            && self.active < self.tabs.len()
            && self.groups.len() <= crate::storage::MAX_TABS
            && self.groups.iter().all(|g| group_title(&g.title))
            && group_layout_valid(&self.tabs, &self.groups)
            && self.tabs.iter().all(|t| {
                let Ok((canonical, changed, fallback)) = address(&t.url) else {
                    return false;
                };
                canonical == t.url
                    && !changed
                    && t.title.chars().count() <= 100
                    && plain(&t.title)
                    && t.group.is_none_or(|i| i < self.groups.len())
                    && (!t.address_shortened
                        || (!internal(&t.url)
                            && t.scroll_position.is_none()
                            && t.observed_at.is_none()
                            && t.title == fallback))
                    && t.observed_at.is_none_or(|time| {
                        timestamp(time) && time >= self.saved_at && !internal(&t.url)
                    })
            })
            && self
                .split
                .is_none_or(|v| split_valid(v, self.active, &self.tabs))
    }
}

impl From<serde_json::Value> for TaskCheckpoints {
    fn from(mut raw: serde_json::Value) -> Self {
        // Missing whole field -> Default on ProfileData, not this path. A
        // malformed present allocator must never reissue a stale UI identity.
        let mut state = Self {
            high_water: raw
                .get("high_water")
                .and_then(|v| v.as_u64())
                .unwrap_or(MAX_ID)
                .min(MAX_ID),
            entries: vec![],
            copy_revision: next_copy_revision(),
        };
        let Some(rows) = raw.get_mut("entries").and_then(|v| v.as_array_mut()) else {
            state.high_water = MAX_ID;
            return state;
        };
        // Inspect every identifiable ID, including damaged/oversized rows, before
        // accepting any. In-place ordering avoids an extra unbounded ID set and
        // permits recovering valid siblings in a damaged, oversized array.
        let wire_id = |r: &serde_json::Value| r.get("id").and_then(|v| v.as_u64());
        rows.retain(|r| wire_id(r).is_some());
        rows.sort_unstable_by_key(wire_id);
        if let Some(last) = rows.last().and_then(wire_id) {
            state.high_water = state.high_water.max(last.min(MAX_ID))
        }
        let mut encoded_len = serde_json::to_vec(&state)
            .expect("JSON model has no fallible keys")
            .len();
        let bounded = |v: Option<&serde_json::Value>| {
            v.and_then(|v| v.as_array())
                .is_some_and(|a| a.len() <= crate::storage::MAX_TABS)
        };
        let mut rows = rows.drain(..).peekable();
        let mut previous = None;
        while let Some(raw) = rows.next() {
            let id = wire_id(&raw).expect("rows with unidentifiable IDs were removed");
            let ambiguous =
                previous.replace(id) == Some(id) || rows.peek().and_then(wire_id) == Some(id);
            if !timestamp(id)
                || ambiguous
                || state.entries.len() >= MAX_ENTRIES
                || !bounded(raw.get("tabs"))
                || !bounded(raw.get("groups"))
            {
                continue;
            }
            let Ok(row) = serde_json::from_value::<Checkpoint>(raw) else {
                continue;
            };
            if !row.valid_saved() {
                continue;
            }
            let cost = serde_json::to_vec(&row)
                .expect("JSON model has no fallible keys")
                .len()
                + usize::from(!state.entries.is_empty());
            if cost <= MAX_BYTES - encoded_len {
                state.entries.push(row);
                encoded_len += cost
            }
        }
        state
    }
}

impl TaskCheckpoints {
    /// Exact process-local revision; exhaustion disables context-copy.
    pub fn copy_revision(&self) -> Option<u64> {
        (self.copy_revision != 0).then_some(self.copy_revision)
    }
    /// Use for serde skip_serializing_if, not entries.is_empty(): even after
    /// deleting the last checkpoint, the allocator remains meaningful.
    pub fn is_pristine(&self) -> bool {
        self.high_water == 0 && self.entries.is_empty()
    }
    /// Oldest-created first, not ordered by the clock or by the current tab.
    pub fn entries(&self) -> &[Checkpoint] {
        &self.entries
    }
    pub fn get(&self, id: u64) -> Option<&Checkpoint> {
        self.entries.iter().find(|r| r.id == id)
    }
    fn fits(&self) -> bool {
        serde_json::to_vec(self).is_ok_and(|v| v.len() <= MAX_BYTES)
    }
    fn push_if_fits(&mut self, row: Checkpoint) -> bool {
        self.entries.push(row);
        if self.fits() {
            true
        } else {
            self.entries.pop();
            false
        }
    }
    /// Call only for an explicit ordinary-window save. The owner must validate
    /// window/session identity & private mode and commit a candidate strictly
    /// within the outer sealed-profile limit before updating the shared profile.
    pub fn save(
        &mut self,
        session: CheckpointSource<'_>,
        why: &str,
        notes: &str,
        saved_at: u64,
    ) -> Result<u64, CheckpointError> {
        if self.entries.len() >= MAX_ENTRIES || self.high_water >= MAX_ID {
            return Err(CheckpointError::Limit);
        }
        let previous = self.high_water;
        let id = previous + 1;
        let row = Checkpoint::capture(id, session, why, notes, saved_at)?;
        self.high_water = id;
        if !self.push_if_fits(row) {
            self.high_water = previous;
            return Err(CheckpointError::Limit);
        }
        self.copy_revision = next_copy_revision();
        Ok(id)
    }
    pub fn remove(&mut self, id: u64) -> bool {
        let Some(i) = self.entries.iter().position(|c| c.id == id) else {
            return false;
        };
        self.entries.remove(i);
        self.copy_revision = next_copy_revision();
        true
    }
    /// Records only a caller-confirmed, explicitly observed exact document. The
    /// caller owns current window/tab/document identity. Never initiates a load.
    pub fn observe(
        &mut self,
        id: u64,
        tab: usize,
        expected_url: &str,
        observed_at: u64,
    ) -> Result<(), CheckpointError> {
        let i = self
            .entries
            .iter()
            .position(|r| r.id == id)
            .ok_or(CheckpointError::NotFound)?;
        let row = &mut self.entries[i];
        let t = row.tabs.get_mut(tab).ok_or(CheckpointError::NotFound)?;
        if t.address_shortened || internal(&t.url) || t.url != expected_url {
            return Err(CheckpointError::Mismatch);
        }
        if !timestamp(observed_at)
            || observed_at < row.saved_at
            || t.observed_at.is_some_and(|last| last > observed_at)
        {
            return Err(CheckpointError::InvalidTime);
        }
        let previous = t.observed_at.replace(observed_at);
        if !self.fits() {
            self.entries[i].tabs[tab].observed_at = previous;
            return Err(CheckpointError::Limit);
        }
        self.copy_revision = next_copy_revision();
        Ok(())
    }
}

/// Seconds since a known observation (or save), not evidence of up-to-date
/// network content. Missing times and backwards clocks have unknown age.
pub fn age_at(known: Option<u64>, now: u64) -> Option<u64> {
    let then = known?;
    if !timestamp(then) || !timestamp(now) {
        return None;
    }
    now.checked_sub(then)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        storage::{BOOKMARKS, NEW_TAB, OFFICE},
        tab_groups::Color,
        workspaces::WindowWorkspaces,
    };
    use serde_json::{json, Value};
    fn session() -> TabSession {
        let mut tabs = vec![
            Tab::web("https://one.example/read"),
            Tab::web("https://two.example/view?ticket=PRIVATE#section"),
            Tab::new(),
        ];
        for (index, tab) in tabs.iter_mut().enumerate() {
            tab.id = 93451 + index as u64;
            tab.scroll_position = Some([-12, 567]);
            tab.back = vec!["https://secret.example/history".into()];
            tab.forward = vec!["https://secret.example/forward".into()]
        }
        tabs[0].title = "Документ".into();
        tabs[1].title = "Título ?ticket=PRIVATE".into();
        let mut out = TabSession {
            tabs,
            ..Default::default()
        };
        assert!(out.tab_groups.create(
            &mut out.tabs,
            &mut out.active,
            &[93451],
            "Чтение",
            Color::Teal
        ));
        let mut split = SplitView::new(93451, 93452);
        split.focus = Pane::Second;
        split.axis = Axis::Vertical;
        split.resize(64);
        out.active = 1;
        out.split = Some(split);
        out
    }
    fn value(s: &TaskCheckpoints) -> Value {
        serde_json::to_value(s).unwrap()
    }
    fn store(s: &mut TaskCheckpoints, session: &TabSession, t: u64) -> u64 {
        s.save(
            session.into(),
            "вернуться к выводу",
            "  Мои заметки\n\t\r\n",
            t,
        )
        .unwrap()
    }
    #[test]
    fn captures_only_visible_window_metadata_in_order_and_positional_layout() {
        let s = session();
        let win = WindowSession {
            tabs: s.tabs,
            tab_groups: s.tab_groups,
            split: s.split,
            active: s.active,
            workspace: WindowWorkspaces {
                current: Some(12),
                ordinary: Some(TabSession {
                    tabs: vec![Tab::web("https://parked.example/")],
                    ..Default::default()
                }),
            },
            ..Default::default()
        };
        let mut book = TaskCheckpoints::default();
        let id = book
            .save((&win).into(), "Сверить", "  мои\nзаметки ", 10)
            .unwrap();
        let row = book.get(id).unwrap();
        assert_eq!(row.active, 1);
        assert_eq!(row.groups[0].title, "Чтение");
        assert_eq!(row.tabs[0].group, Some(0));
        assert_eq!(
            row.tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(),
            vec![
                "https://one.example/read",
                "https://two.example/view",
                NEW_TAB
            ]
        );
        assert_eq!(row.split.unwrap().panes, [0, 1]);
        assert_eq!(row.split.unwrap().focus, Pane::Second);
        assert_eq!(row.split.unwrap().axis, Axis::Vertical);
        assert_eq!(row.split.unwrap().percent, 64);
        assert_eq!(row.tabs[0].scroll_position, Some([-12, 567]));
        assert!(!row.tabs[0].address_shortened);
        assert!(row.tabs[1].address_shortened);
        assert_eq!(row.tabs[1].scroll_position, None);
        assert_eq!(row.why, "Сверить");
        assert_eq!(row.notes, "  мои\nзаметки ");
        assert!(row.tabs.iter().all(|t| t.observed_at.is_none()));
        let wire = value(&book).to_string();
        for secret in [
            "PRIVATE",
            "secret.example",
            "parked.example",
            "93451",
            "93452",
            "93453",
            "tab_groups",
            "forward",
            "back",
            "workspace",
        ] {
            assert!(!wire.contains(secret), "{secret}");
        }
    }
    #[test]
    fn explicit_observation_is_distinct_from_saved_at_and_cannot_bind_to_shortened_page() {
        let mut b = TaskCheckpoints::default();
        let id = store(&mut b, &session(), 100);
        for (index, url, t) in [
            (0, "https://one.example/read", 99),
            (0, "https://other.example/", 101),
            (1, "https://two.example/view", 101),
            (1, "https://two.example/view?ticket=different", 101),
            (2, NEW_TAB, 101),
        ] {
            let before = value(&b);
            assert!(b.observe(id, index, url, t).is_err());
            assert_eq!(value(&b), before);
        }
        assert_eq!(age_at(None, 999), None);
        b.observe(id, 0, "https://one.example/read", 102).unwrap();
        assert_eq!(b.get(id).unwrap().saved_at, 100);
        let observed = b.get(id).unwrap().tabs[0].observed_at;
        assert_eq!(observed, Some(102));
        assert_eq!(age_at(observed, 130), Some(28));
        assert_eq!(age_at(observed, 99), None);
        let before = value(&b);
        assert!(b.observe(id, 0, "https://one.example/read", 101).is_err());
        assert_eq!(value(&b), before);
    }
    #[test]
    fn user_entered_multilingual_note_roundtrips_without_unicode_or_whitespace_normalization() {
        let notes = "  одна заметка\u{200f} עברית\u{200e}\t\r\ne\u{301} 👩🏾‍💻  ";
        let mut b = TaskCheckpoints::default();
        let id = b.save((&session()).into(), "Сравнить", notes, 77).unwrap();
        let restored: TaskCheckpoints =
            serde_json::from_slice(&serde_json::to_vec(&b).unwrap()).unwrap();
        assert_eq!(restored.get(id).unwrap().notes.as_bytes(), notes.as_bytes());
    }
    #[test]
    fn rejects_invalid_or_ambiguous_layout_unsafe_addresses_and_inputs_atomically() {
        let mut b = TaskCheckpoints::default();
        store(&mut b, &session(), 5);
        let before = value(&b);
        for url in [
            "https://user:password@x.example/",
            "file:///private",
            "javascript:0",
            "about:blank",
            OFFICE,
            "literust://passwords",
            "literust://accounts",
            "http://example.org/\n",
        ] {
            let mut src = session();
            src.tabs[1].url = url.into();
            assert_eq!(
                b.save((&src).into(), "why", "", 6),
                Err(CheckpointError::UnsafeAddress),
                "{url}"
            );
        }
        let src = session();
        for mut bad in [
            src.clone(),
            src.clone(),
            src.clone(),
            src.clone(),
            src.clone(),
            src.clone(),
        ]
        .into_iter()
        .enumerate()
        {
            match bad.0 {
                0 => bad.1.active = 0,
                1 => bad.1.split.as_mut().unwrap().panes = [93451, 93451],
                2 => bad.1.tabs[2].id = 93452,
                3 => bad.1.tabs[1].group = Some(999),
                4 => bad.1.split.as_mut().unwrap().percent = 2,
                _ => bad.1.tabs[1].url = BOOKMARKS.into(),
            };
            assert_eq!(
                b.save((&bad.1).into(), "why", "", 6),
                Err(CheckpointError::InvalidLayout)
            );
        }
        for (why, notes) in [
            ("  ", ""),
            ("reason\u{202e}", ""),
            ("x", "bad\0note"),
            ("x", &"x".repeat(MAX_NOTES + 1)),
        ] {
            assert_eq!(
                b.save((&src).into(), why, notes, 6),
                Err(CheckpointError::InvalidText)
            );
        }
        for t in [0, u64::MAX] {
            assert_eq!(
                b.save((&src).into(), "why", "", t),
                Err(CheckpointError::InvalidTime)
            );
        }
        assert_eq!(value(&b), before);
    }
    #[derive(Serialize, Deserialize)]
    struct Legacy {
        old: Value,
        #[serde(default, skip_serializing_if = "TaskCheckpoints::is_pristine")]
        task_checkpoints: TaskCheckpoints,
    }
    #[test]
    fn legacy_and_malformed_rows_isolated_and_ambiguous_ids_retired_including_bad_payload() {
        let original = json!({"old":{"tabs":["kept"],"bookmarks":["unchanged"]}});
        let mut p: Legacy = serde_json::from_value(original.clone()).unwrap();
        assert_eq!(serde_json::to_value(&p).unwrap(), original);
        let s = session();
        let one = store(&mut p.task_checkpoints, &s, 70);
        let two = store(&mut p.task_checkpoints, &s, 60);
        let three = store(&mut p.task_checkpoints, &s, 80);
        let mut data = serde_json::to_value(&p).unwrap();
        let entries = data["task_checkpoints"]["entries"].as_array_mut().unwrap();
        entries.push(json!({"id":two,"tabs":"broken"}));
        entries.push(json!({"id":89,"tabs":"broken"}));
        let mut restored: Legacy = serde_json::from_value(data).unwrap();
        assert_eq!(restored.old, original["old"]);
        assert_eq!(
            restored
                .task_checkpoints
                .entries()
                .iter()
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            [one, three]
        );
        assert_eq!(store(&mut restored.task_checkpoints, &s, 81), 90);
        for damaged in [
            Value::Null,
            json!({"high_water":"x","entries":[]}),
            json!({"high_water":0,"entries":"broken"}),
            json!({"high_water":0,"entries":[{"id":u64::MAX}]}),
        ] {
            let mut p: Legacy =
                serde_json::from_value(json!({"old":original["old"],"task_checkpoints":damaged}))
                    .unwrap();
            assert_eq!(p.old, original["old"]);
            assert!(p.task_checkpoints.save((&s).into(), "why", "", 6).is_err());
        }
    }
    #[test]
    fn restart_retains_ids_and_order_independent_of_clock_clear_history_or_deletion() {
        #[derive(Serialize, Deserialize)]
        struct Combined {
            history: crate::history_tree::HistoryTree,
            tasks: TaskCheckpoints,
        }
        let s = session();
        let mut combined = Combined {
            history: Default::default(),
            tasks: Default::default(),
        };
        let one = store(&mut combined.tasks, &s, 50);
        let two = store(&mut combined.tasks, &s, 40);
        combined
            .history
            .record(None, "https://past.example/", "visit", 99)
            .unwrap();
        let before = value(&combined.tasks);
        combined.history.clear();
        assert_eq!(value(&combined.tasks), before);
        let mut b: Combined =
            serde_json::from_slice(&serde_json::to_vec(&combined).unwrap()).unwrap();
        assert_eq!(
            b.tasks.entries().iter().map(|r| r.id).collect::<Vec<_>>(),
            [one, two]
        );
        assert_eq!(b.tasks.get(two).unwrap().notes, "  Мои заметки\n\t\r\n");
        assert!(b.tasks.remove(one));
        assert!(!b.tasks.remove(one));
        assert!(b.tasks.remove(two));
        assert!(!b.tasks.is_pristine());
        let mut b: Combined = serde_json::from_value(serde_json::to_value(b).unwrap()).unwrap();
        assert_eq!(store(&mut b.tasks, &s, 33), two + 1);
        assert!(b.tasks.get(one).is_none());
    }
    #[test]
    fn damaged_oversized_row_list_does_not_erase_valid_siblings_or_reuse_hidden_ids() {
        let mut b = TaskCheckpoints::default();
        let id = store(&mut b, &session(), 10);
        let mut raw = value(&b);
        let a = raw["entries"].as_array_mut().unwrap();
        a.extend((100..300).map(|id| json!({"id":id, "tabs":"not a task"})));
        let mut recovered: TaskCheckpoints = serde_json::from_value(raw).unwrap();
        assert_eq!(recovered.entries().len(), 1);
        assert_eq!(recovered.get(id).unwrap().why, "вернуться к выводу");
        assert_eq!(store(&mut recovered, &session(), 12), 300);
    }
    #[test]
    fn damaged_checkpoint_does_not_inject_hidden_fields_or_redirect_references() {
        let mut b = TaskCheckpoints::default();
        let one = store(&mut b, &session(), 10);
        let two = store(&mut b, &session(), 11);
        let original = value(&b);
        for (path, replacement) in [
            (
                "/entries/0/tabs/1/url",
                json!("https://one.example/?token=PRIVATE"),
            ),
            ("/entries/0/tabs/1/scroll_position", json!([3, 4])),
            ("/entries/0/tabs/0/url", json!("file:///private")),
            ("/entries/0/tabs/0/group", json!(99)),
            ("/entries/0/active", json!(2)),
            ("/entries/0/tabs/0/observed_at", json!(9)),
            (
                "/entries/0/tabs/0",
                json!({"title":"private","cookies":{"secret":"COOKIE"}}),
            ),
        ] {
            let mut raw = original.clone();
            *raw.pointer_mut(path).unwrap() = replacement;
            let got: TaskCheckpoints = serde_json::from_value(raw).unwrap();
            assert!(got.get(one).is_none());
            assert!(got.get(two).is_some());
            assert!(!value(&got).to_string().contains("COOKIE"));
        }
    }
    #[test]
    fn explicit_restore_plan_uses_only_fresh_ids_and_preserves_group_split_order_after_reattachment(
    ) {
        let mut src = session();
        assert!(src.tab_groups.create(
            &mut src.tabs,
            &mut src.active,
            &[93452],
            "Дела",
            Color::Violet
        ));
        let second = src
            .tabs
            .iter()
            .find(|t| t.id == 93452)
            .unwrap()
            .group
            .unwrap();
        src.tab_groups
            .toggle_pin(&mut src.tabs, &mut src.active, second);
        src.tab_groups.toggle_collapse(second);
        let mut b = TaskCheckpoints::default();
        let id = store(&mut b, &src, 10);
        let row = b.get(id).unwrap();
        let mut restored = row.restored_session().unwrap();
        assert_eq!(
            restored.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(
            restored
                .tabs
                .iter()
                .map(|t| t.url.as_str())
                .collect::<Vec<_>>(),
            [
                "https://two.example/view",
                "https://one.example/read",
                NEW_TAB
            ]
        );
        assert!(restored
            .tabs
            .iter()
            .all(|t| t.back.is_empty() && t.forward.is_empty()));
        assert_eq!(restored.tabs[0].scroll_position, None);
        assert_eq!(restored.tabs[1].scroll_position, Some([-12, 567]));
        let groups = restored.tab_groups.entries();
        assert_eq!(
            (
                &groups[0].title,
                groups[0].color,
                groups[0].pinned,
                groups[0].collapsed
            ),
            (&"Дела".to_owned(), Color::Violet, true, true)
        );
        assert_eq!(restored.tabs[0].group, Some(groups[0].id));
        assert_eq!(restored.tabs[1].group, Some(groups[1].id));
        assert_eq!(restored.active, 0);
        assert_eq!(restored.split.unwrap().panes, [2, 1]);
        restored.assign_ids(&mut 800);
        restored.clean();
        let split = restored.split.unwrap();
        assert_eq!(split.panes, [801, 800]);
        assert_eq!(split.percent, 64);
        assert_eq!(split.axis, Axis::Vertical);
        assert_eq!(split.focus, Pane::Second);
        assert_eq!(restored.tabs[restored.active].id, 800);
    }
    #[test]
    fn refuse_unrestorable_layout_without_changing_or_partializing_a_task() {
        let mut b = TaskCheckpoints::default();
        let src = session();
        let id = store(&mut b, &src, 10);
        let mut row = b.get(id).unwrap().clone();
        row.tabs.swap(0, 2);
        row.split = None;
        assert!(matches!(
            row.restored_session(),
            Err(CheckpointError::InvalidLayout)
        ));
        // The browser's workspace sanitizer would reorder these tabs. Never
        // create a checkpoint claiming this layout will restore unchanged.
        let mut inconsistent = src.clone();
        inconsistent.tabs.swap(0, 2);
        inconsistent.split = None;
        let old = value(&b);
        assert_eq!(
            b.save((&inconsistent).into(), "Why", "", 11),
            Err(CheckpointError::InvalidLayout)
        );
        assert_eq!(old, value(&b));
    }
    #[test]
    fn budgets_reject_without_eviction_and_charge_exact_encoded_escaping() {
        let s = session();
        let note = "\t".repeat(MAX_NOTES);
        let mut b = TaskCheckpoints::default();
        let mut refusal = false;
        for _ in 0..MAX_ENTRIES {
            let before = value(&b);
            match b.save((&s).into(), "why", &note, 7) {
                Ok(_) => assert!(serde_json::to_vec(&b).unwrap().len() <= MAX_BYTES),
                Err(CheckpointError::Limit) => {
                    assert_eq!(value(&b), before);
                    refusal = true;
                    break;
                }
                x => panic!("{x:?}"),
            }
        }
        assert!(refusal);
        let mut b = TaskCheckpoints::default();
        for _ in 0..MAX_ENTRIES {
            store(&mut b, &s, 10);
        }
        let before = value(&b);
        assert_eq!(
            b.save((&s).into(), "why", "", 7),
            Err(CheckpointError::Limit)
        );
        assert_eq!(value(&b), before);
    }
}

#[cfg(test)]
mod return_scope_tests {
    use super::*;
    #[test]
    fn explicit_origin_round_trip_isolated_and_old_provenance_never_inferred() {
        let session = TabSession {
            tabs: vec![Tab::web("https://paper.test/read")],
            ..Default::default()
        };
        let mut b = TaskCheckpoints::default();
        let scoped = b
            .save(
                CheckpointSource::from(&session).in_workspace(4),
                "Resume paper",
                "note",
                10,
            )
            .unwrap();
        let old = b.save((&session).into(), "Legacy", "", 12).unwrap();
        let round: TaskCheckpoints =
            serde_json::from_value(serde_json::to_value(b).unwrap()).unwrap();
        let c = round.get(scoped).unwrap();
        assert!(c.visible_in(4));
        assert!(!c.visible_in(0));
        assert!(!c.visible_in(5));
        assert_eq!(c.return_page(4, 0), Some("https://paper.test/read"));
        assert_eq!(c.return_page(5, 0), None);
        let legacy = round.get(old).unwrap();
        assert!(legacy.visible_in(0));
        assert!(!legacy.visible_in(4));
        assert_eq!(legacy.return_page(0, 0), None);
    }
    #[test]
    fn no_contextual_reload_from_shortened_or_internal_address() {
        for url in [
            "https://paper.test/read?token=secret",
            crate::storage::HISTORY,
        ] {
            let session = TabSession {
                tabs: vec![Tab {
                    url: url.into(),
                    ..Tab::new()
                }],
                ..Default::default()
            };
            let mut b = TaskCheckpoints::default();
            let id = b
                .save(
                    CheckpointSource::from(&session).in_workspace(0),
                    "Return",
                    "",
                    12,
                )
                .unwrap();
            assert_eq!(b.get(id).unwrap().return_page(0, 0), None);
            assert!(!serde_json::to_string(&b).unwrap().contains("secret"));
        }
    }
}
