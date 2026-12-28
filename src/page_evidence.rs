//! Explicit local page evidence. There is no DOM, network, timer, HTML renderer,
//! price parser, or clipboard access in this module. The trusted host must
//! supply only the visible, non-editable text of the eligible top-level page,
//! on user request. Hidden content, frames, forms and editable descendants are
//! outside that representation. Unknown visibility or truncation is not empty
//! text. Stored snapshots describe this text only, not HTML or page appearance.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// Per-window, in-memory read budget. A decision (including throttling) uses
/// that document's attempt. Never poll/retry after a cooldown expires.
#[derive(Default)]
pub struct RevisitBudget {
    seen: BTreeMap<(u64, u64), u64>,
    last: Option<std::time::Instant>,
}
impl RevisitBudget {
    pub fn claim(
        &mut self,
        tab: u64,
        controller: u64,
        navigation: u64,
        now: std::time::Instant,
        alive: impl Fn(u64, u64) -> bool,
    ) -> bool {
        self.seen.retain(|(tab, view), _| alive(*tab, *view));
        if navigation == 0
            || !alive(tab, controller)
            || self
                .seen
                .get(&(tab, controller))
                .is_some_and(|n| *n >= navigation)
        {
            return false;
        }
        self.seen.insert((tab, controller), navigation);
        if self
            .last
            .is_some_and(|t| now.saturating_duration_since(t) < std::time::Duration::from_secs(8))
        {
            return false;
        }
        self.last = Some(now);
        true
    }
}
pub const MAX_ENTRIES: usize = 128;
pub const MAX_SELECTION_BYTES: usize = 8 * 1024;
pub const MAX_VISIBLE_BYTES: usize = 32 * 1024;
pub const MAX_STORE_BYTES: usize = 256 * 1024;
pub const MAX_NOTE_BYTES: usize = 4 * 1024;
const MAX_ID: u64 = (1 << 53) - 1;
const MAX_TIMESTAMP: u64 = 253_402_300_799;

/// Host session identity, never accepted from page IPC or persisted. Request
/// IDs must distinguish repeated actions and be invalidated on context loss
/// (including leaving and returning to a tab). Zero workspace = ordinary space.
/// `eligible` means current, active, non-private, non-loading ordinary web page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Page<'a> {
    pub request: u64,
    pub window: u64,
    pub workspace: u32,
    pub tab: u64,
    pub view: u64,
    pub navigation: u64,
    pub url: &'a str,
    pub eligible: bool,
}
/// Supply the current stamp at the time a callback is consumed, not a second
/// copy retained from dispatch. None means there is no eligible active read.
#[derive(Clone, Copy)]
pub struct Read<'a> {
    pub requested: Page<'a>,
    pub current: Option<Page<'a>>,
}
impl<'a> Read<'a> {
    fn page(self) -> Result<Page<'a>, Error> {
        let p = self.requested;
        if !p.eligible || self.current != Some(p) {
            return Err(Error::Unavailable);
        }
        if !safe_url(p.url) {
            return Err(Error::Invalid);
        }
        Ok(p)
    }
}
/// An explicit selection. The host must verify its entire range is eligible.
pub enum Selection<'a> {
    Visible(&'a str),
    Ineligible,
}
impl<'a> Selection<'a> {
    fn text(self) -> Result<&'a str, Error> {
        match self {
            Self::Visible(t) => literal(t, MAX_SELECTION_BYTES, false),
            Self::Ineligible => Err(Error::Unavailable),
        }
    }
}
/// Complete means the ENTIRE eligible document representation is present in
/// document order. A clipped prefix, incomplete traversal or unknown frame
/// coverage MUST NOT be represented as Complete.
pub enum VisiblePage<'a> {
    Complete(&'a str),
    Incomplete,
}
impl<'a> VisiblePage<'a> {
    fn text(self) -> Result<&'a str, Error> {
        match self {
            Self::Complete(t) => literal(t, MAX_VISIBLE_BYTES, true),
            Self::Incomplete => Err(Error::Incomplete),
        }
    }
}
#[derive(Clone, Copy)]
pub enum SelectionKind {
    LiveBookmark,
    Quote,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    LiveBookmark,
    Quote,
    Snapshot,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Invalid,
    Limit,
    WrongKind,
    NotFound,
    WrongSource,
    Incomplete,
}
#[derive(PartialEq, Eq)]
pub enum Comparison<'a> {
    Same,
    Different { saved: &'a str, current: &'a str },
}
impl std::fmt::Debug for Comparison<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Same => "Same",
            Self::Different { .. } => "Different(<local texts>)",
        })
    }
}
pub enum Location<'a> {
    Missing,
    Ambiguous,
    Unique(QuoteRange<'a>),
}
/// No shareable external URL or DOM mutation. Offsets index the supplied
/// complete representation in UTF-16, not HTML or individual DOM text nodes.
/// The host must revalidate this representation in the action that scrolls.
/// The range is not serializable or retained in the profile.
pub struct QuoteRange<'a> {
    page: Page<'a>,
    read_text: &'a str,
    range: Range<usize>,
}
impl QuoteRange<'_> {
    pub fn utf16_range(
        &self,
        current: Option<Page<'_>>,
        visible: VisiblePage<'_>,
    ) -> Option<Range<usize>> {
        (Some(self.page) == current
            && matches!(visible,VisiblePage::Complete(t) if t==self.read_text))
        .then(|| self.range.clone())
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    id: u64,
    workspace: u32,
    kind: Kind,
    source: String,
    #[serde(
        default,
        alias = "address_shortened",
        skip_serializing_if = "std::ops::Not::not"
    )]
    source_shortened: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    revisit: bool,
    literal: String,
    saved_at: u64,
}
impl Entry {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn literal(&self) -> &str {
        &self.literal
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn exact_source(&self, url: &str) -> bool {
        !self.source_shortened && self.source == url
    }
    /// Passive records. Never reconstruct an omitted address or turn query
    /// and fragment parameters into a durable cross-page shortcut.
    pub fn reopenable(&self) -> bool {
        self.kind != Kind::Snapshot
            && !self.source_shortened
            && !self.source.contains(['?', '#'])
            && safe_url(&self.source)
    }
    /// Automatic checks use only ordinary explicit public-looking paths. This
    /// filter is conservative, not a detector of arbitrary secrets; enabling
    /// one requires reviewing the exact address as non-sensitive in the panel.
    pub fn revisit_allowed(&self) -> bool {
        if self.kind != Kind::LiveBookmark || !self.reopenable() {
            return false;
        }
        let Ok(u) = url::Url::parse(&self.source) else {
            return false;
        };
        let Some(url::Host::Domain(domain)) = u.host() else {
            return false;
        };
        if !domain.contains('.')
            || domain.ends_with(".local")
            || domain.ends_with(".localhost")
            || u.port().is_some()
        {
            return false;
        }
        let Some(parts) = u.path_segments() else {
            return false;
        };
        parts.into_iter().all(|s| {
            s.len() <= 48
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'-' || b.is_ascii_digit())
                && s.split('-').all(|word| {
                    word.len() <= 20
                        && ![
                            "auth",
                            "oauth",
                            "login",
                            "logout",
                            "session",
                            "token",
                            "key",
                            "password",
                            "passwd",
                            "reset",
                            "recovery",
                            "recover",
                            "invite",
                            "invitation",
                            "secret",
                            "private",
                            "account",
                            "settings",
                            "verify",
                            "verification",
                            "activate",
                            "magic",
                            "share",
                            "shared",
                            "signature",
                            "signed",
                            "admin",
                            "callback",
                            "sso",
                            "access",
                        ]
                        .contains(&word)
                })
                && !s
                    .as_bytes()
                    .windows(9)
                    .any(|w| w.iter().all(u8::is_ascii_hexdigit))
        })
    }
    pub fn revisit_enabled(&self) -> bool {
        self.revisit && self.revisit_allowed()
    }
    pub fn saved_at(&self) -> u64 {
        self.saved_at
    }
}
fn limit_for(kind: Kind) -> usize {
    if kind == Kind::Snapshot {
        MAX_VISIBLE_BYTES
    } else {
        MAX_SELECTION_BYTES
    }
}
// WebView supplies a serialized absolute HTTP(S) URL. Do not silently repair
// credentials, an empty username prefix, surrounding spaces or a malformed URL.
fn safe_url(u: &str) -> bool {
    if !crate::storage::valid_web_url(u) || !crate::security::safe_top_level_navigation(u) {
        return false;
    }
    let Ok(parsed) = url::Url::parse(u) else {
        return false;
    };
    if parsed.as_str() != u {
        return false;
    }
    // Reject recognizable credential carriers rather than silently stripping a
    // query/fragment and associating evidence with the wrong resource. This is
    // not a general secret detector: show the exact source on explicit save.
    fn credential_params(query: &str) -> bool {
        url::form_urlencoded::parse(query.as_bytes()).any(|(key, value)| {
            !value.is_empty()
                && [
                    "password",
                    "passwd",
                    "pwd",
                    "token",
                    "auth",
                    "authorization",
                    "access_token",
                    "refresh_token",
                    "id_token",
                    "code",
                    "api_key",
                    "apikey",
                    "client_secret",
                    "sessionid",
                    "session_id",
                    "cookie",
                    "x-amz-signature",
                    "x-goog-signature",
                    "signature",
                    "sig",
                ]
                .iter()
                .any(|k| key.eq_ignore_ascii_case(k))
        })
    }
    !parsed.query().is_some_and(credential_params)
        && !parsed.fragment().is_some_and(|fragment| {
            credential_params(fragment)
                || fragment
                    .split_once('?')
                    .is_some_and(|(_, query)| credential_params(query))
        })
}
/// Advisory only. Return the first three saved words iff they occur once in
/// this bounded explicit read but the full quotation is absent. Never produce
/// scroll offsets, read more text, or send the fragment to the toolbar.
pub fn manual_quote_fragment<'a>(saved: &'a str, current: &str) -> Option<&'a str> {
    if saved.len() > MAX_SELECTION_BYTES
        || current.len() > MAX_VISIBLE_BYTES
        || current.contains(saved)
    {
        return None;
    }
    let trimmed = saved.trim();
    let mut words = 0;
    let mut in_word = false;
    let stop = trimmed.char_indices().find_map(|(i, c)| {
        let word = !c.is_whitespace();
        if word && !in_word {
            words += 1;
        }
        in_word = word;
        (words == 4).then_some(i)
    })?;
    let phrase = trimmed[..stop].trim_end();
    if !(12..=96).contains(&phrase.len()) || phrase.chars().any(|c| c.is_whitespace() && c != ' ') {
        return None;
    }
    let start = current.find(phrase)?;
    let next = start + phrase.chars().next()?.len_utf8();
    (!current[next..].contains(phrase)).then_some(phrase)
}
fn literal(t: &str, max: usize, allow_blank: bool) -> Result<&str, Error> {
    if t.len() > max {
        return Err(Error::Limit);
    }
    if (!allow_blank && t.trim().is_empty())
        || t.chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    {
        return Err(Error::Invalid);
    }
    Ok(t)
}
fn compare<'a>(saved: &'a str, current: &'a str) -> Comparison<'a> {
    if saved == current {
        Comparison::Same
    } else {
        Comparison::Different { saved, current }
    }
}
/// One store per ordinary profile. The enclosing profile must enforce its own
/// aggregate size limit, transact changes durably before acknowledging saves,
/// and clean orphaned workspace slots before they can be reused.
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct EvidenceStore {
    high_water: u64,
    entries: Vec<Entry>,
    annotations: BTreeMap<u64, String>,
}
impl std::fmt::Debug for EvidenceStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EvidenceStore")
            .field("entries", &self.entries.len())
            .field("annotations", &self.annotations.len())
            .finish_non_exhaustive()
    }
}
impl EvidenceStore {
    pub fn entries(&self, space: u32) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.workspace == space)
    }
    pub fn revisit_targets<'a>(
        &'a self,
        space: u32,
        url: &'a str,
    ) -> impl Iterator<Item = &'a Entry> {
        self.entries(space)
            .filter(move |e| e.revisit && e.exact_source(url) && e.revisit_allowed())
    }
    pub fn set_revisit(
        &mut self,
        space: u32,
        id: u64,
        previous: bool,
        enabled: bool,
    ) -> Result<(), Error> {
        let e = self.get(space, id)?;
        if !e.revisit_allowed() || e.revisit != previous || previous == enabled {
            return Err(Error::Invalid);
        }
        if enabled && self.revisit_targets(space, e.source()).count() >= 4 {
            return Err(Error::Limit);
        }
        let i = self
            .entries
            .iter()
            .position(|e| e.id == id)
            .ok_or(Error::NotFound)?;
        self.entries[i].revisit = enabled;
        if !self.fits() {
            self.entries[i].revisit = previous;
            return Err(Error::Limit);
        }
        Ok(())
    }
    pub fn reopen_quote_source(&self, space: u32, id: u64) -> Option<&str> {
        self.get(space, id)
            .ok()
            .filter(|e| e.reopenable())
            .map(Entry::source)
    }
    pub fn is_pristine(&self) -> bool {
        self.high_water == 0 && self.entries.is_empty()
    }
    fn get(&self, space: u32, id: u64) -> Result<&Entry, Error> {
        self.entries(space)
            .find(|e| e.id == id)
            .ok_or(Error::NotFound)
    }
    fn source(&self, page: Page<'_>, id: u64) -> Result<&Entry, Error> {
        let row = self.get(page.workspace, id)?;
        if !row.exact_source(page.url) {
            return Err(Error::WrongSource);
        }
        Ok(row)
    }
    fn fits(&self) -> bool {
        serde_json::to_vec(self).is_ok_and(|wire| wire.len() <= MAX_STORE_BYTES)
    }
    // Under the small, explicit store cap, exact encoded length is cheaper and
    // more reliable than guessing JSON escaping. No eviction on save failure.
    fn insert(&mut self, p: Page<'_>, kind: Kind, text: &str, time: u64) -> Result<u64, Error> {
        if time > MAX_TIMESTAMP {
            return Err(Error::Invalid);
        }
        if self.high_water >= MAX_ID || self.entries.len() >= MAX_ENTRIES {
            return Err(Error::Limit);
        }
        let id = self.high_water + 1;
        self.entries.push(Entry {
            id,
            workspace: p.workspace,
            kind,
            source: p.url.into(),
            source_shortened: false,
            revisit: false,
            literal: text.into(),
            saved_at: time,
        });
        self.high_water = id;
        if !self.fits() {
            self.entries.pop();
            self.high_water -= 1;
            return Err(Error::Limit);
        }
        Ok(id)
    }
    pub fn save_selection(
        &mut self,
        r: Read<'_>,
        kind: SelectionKind,
        selected: Selection<'_>,
        time: u64,
    ) -> Result<u64, Error> {
        let p = r.page()?;
        let kind = match kind {
            SelectionKind::Quote => Kind::Quote,
            SelectionKind::LiveBookmark => Kind::LiveBookmark,
        };
        self.insert(p, kind, selected.text()?, time)
    }
    pub fn save_snapshot(
        &mut self,
        r: Read<'_>,
        visible: VisiblePage<'_>,
        time: u64,
    ) -> Result<u64, Error> {
        let p = r.page()?;
        self.insert(p, Kind::Snapshot, visible.text()?, time)
    }
    pub fn compare_snapshot<'a>(
        &'a self,
        r: Read<'_>,
        id: u64,
        visible: VisiblePage<'a>,
    ) -> Result<Comparison<'a>, Error> {
        let e = self.source(r.page()?, id)?;
        if e.kind != Kind::Snapshot {
            return Err(Error::WrongKind);
        }
        Ok(compare(&e.literal, visible.text()?))
    }
    /// The user explicitly selected the current literal on the same URL. This
    /// is NOT evidence of the same offer, DOM node, currency or price change.
    pub fn compare_selection<'a>(
        &'a self,
        r: Read<'_>,
        id: u64,
        selected: Selection<'a>,
    ) -> Result<Comparison<'a>, Error> {
        let e = self.source(r.page()?, id)?;
        if e.kind == Kind::Snapshot {
            return Err(Error::WrongKind);
        }
        Ok(compare(&e.literal, selected.text()?))
    }
    pub fn locate<'a>(
        &self,
        r: Read<'a>,
        id: u64,
        visible: VisiblePage<'a>,
    ) -> Result<Location<'a>, Error> {
        let p = r.page()?;
        let e = self.source(p, id)?;
        if e.kind == Kind::Snapshot {
            return Err(Error::WrongKind);
        }
        let text = visible.text()?;
        let Some(start) = text.find(&e.literal) else {
            return Ok(Location::Missing);
        };
        // match_indices skips overlaps, so restart one Unicode scalar later.
        let next = start + e.literal.chars().next().ok_or(Error::Invalid)?.len_utf8();
        if text[next..].contains(&e.literal) {
            return Ok(Location::Ambiguous);
        }
        let from = text[..start].encode_utf16().count();
        let to = from + e.literal.encode_utf16().count();
        Ok(Location::Unique(QuoteRange {
            page: p,
            read_text: text,
            range: from..to,
        }))
    }
    pub fn set_annotation(&mut self, space: u32, id: u64, note: Option<&str>) -> Result<(), Error> {
        self.get(space, id)?;
        match note {
            None => {
                self.annotations.remove(&id);
            }
            Some(t) => {
                let old = self
                    .annotations
                    .insert(id, literal(t, MAX_NOTE_BYTES, false)?.to_owned());
                if !self.fits() {
                    match old {
                        Some(previous) => {
                            self.annotations.insert(id, previous);
                        }
                        None => {
                            self.annotations.remove(&id);
                        }
                    }
                    return Err(Error::Limit);
                }
            }
        }
        Ok(())
    }
    pub fn annotation(&self, space: u32, id: u64) -> Option<&str> {
        self.get(space, id).ok()?;
        self.annotations.get(&id).map(String::as_str)
    }
    pub fn remove(&mut self, space: u32, id: u64) -> bool {
        let Some(i) = self
            .entries
            .iter()
            .position(|e| e.workspace == space && e.id == id)
        else {
            return false;
        };
        self.entries.remove(i);
        self.annotations.remove(&id);
        true
    }
    /// Call with the actual valid workspace inventory after recovery/cleanup,
    /// and on removal before a numeric workspace slot can be reassigned.
    pub fn retain_workspaces(&mut self, keep: impl Fn(u32) -> bool) {
        self.entries.retain(|e| keep(e.workspace));
        self.annotations
            .retain(|id, _| self.entries.iter().any(|e| e.id == *id));
    }
}
// Input already fits the enclosing sealed profile bound. Reserve identifiable
// IDs before rejecting bad rows; duplicates are ambiguous, never first-wins.
// A missing whole field uses Default via the outer profile. A present but
// unreadable allocator cannot safely reuse any ID, even if no rows survive.
impl From<serde_json::Value> for EvidenceStore {
    fn from(mut wire: serde_json::Value) -> Self {
        let mut s = Self {
            high_water: wire["high_water"].as_u64().unwrap_or(MAX_ID).min(MAX_ID),
            ..Self::default()
        };
        let Some(rows) = wire.get_mut("entries").and_then(|v| v.as_array_mut()) else {
            s.high_water = MAX_ID;
            return s;
        };
        if rows.len() > MAX_ENTRIES {
            s.high_water = MAX_ID;
            return s;
        }
        let mut seen = BTreeSet::new();
        let mut ambiguous = BTreeSet::new();
        for id in rows
            .iter()
            .filter_map(|r| r["id"].as_u64())
            .filter(|id| (1..=MAX_ID).contains(id))
        {
            s.high_water = s.high_water.max(id);
            if !seen.insert(id) {
                ambiguous.insert(id);
            }
        }
        for raw in rows.drain(..) {
            let Ok(mut e) = serde_json::from_value::<Entry>(raw) else {
                continue;
            };
            if !(1..=MAX_ID).contains(&e.id)
                || ambiguous.contains(&e.id)
                || !safe_url(&e.source)
                || e.saved_at > MAX_TIMESTAMP
                || literal(&e.literal, limit_for(e.kind), e.kind == Kind::Snapshot).is_err()
            {
                continue;
            }
            if e.revisit
                && (!e.revisit_allowed() || s.revisit_targets(e.workspace, &e.source).count() >= 4)
            {
                e.revisit = false
            }
            s.entries.push(e);
            if !s.fits() {
                s.entries.pop();
            }
        }
        if let Some(notes) = wire.get_mut("annotations").and_then(|v| v.as_object_mut()) {
            // Iterate valid entry IDs only, not arbitrary untrusted note keys.
            for i in 0..s.entries.len() {
                let e = &s.entries[i];
                if let Some(serde_json::Value::String(t)) = notes.remove(&e.id.to_string()) {
                    let _ = s.set_annotation(e.workspace, e.id, Some(&t));
                }
            }
        }
        s
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const U: &str = "https://shop.example.invalid/p/7";
    fn doc() -> Page<'static> {
        Page {
            request: 8,
            window: 11,
            workspace: 1,
            tab: 17,
            view: 3,
            navigation: 25,
            url: U,
            eligible: true,
        }
    }
    fn read(page: Page<'_>) -> Read<'_> {
        Read {
            requested: page,
            current: Some(page),
        }
    }
    fn save(store: &mut EvidenceStore, s: &str) -> u64 {
        store
            .save_selection(read(doc()), SelectionKind::Quote, Selection::Visible(s), 12)
            .unwrap()
    }
    fn json_of(store: &EvidenceStore) -> Value {
        serde_json::to_value(store).unwrap()
    }

    #[test]
    fn explicit_live_bookmark_preserves_literal_and_timestamp_without_interpreting_price() {
        let mut store = EvidenceStore::default();
        let text = " =39,95 CHF\n👛 ";
        let id = store
            .save_selection(
                read(doc()),
                SelectionKind::LiveBookmark,
                Selection::Visible(text),
                24,
            )
            .unwrap();
        let e = store.entries(1).next().unwrap();
        assert_eq!(
            (e.id(), e.literal(), e.source(), e.saved_at(), e.kind()),
            (id, text, U, 24, Kind::LiveBookmark)
        );
        let d = Page {
            navigation: 26,
            ..doc()
        };
        assert_eq!(
            store
                .compare_selection(read(d), id, Selection::Visible(text))
                .unwrap(),
            Comparison::Same
        );
        let changed = " =39,950 CHF\n👛 ";
        assert_eq!(
            store
                .compare_selection(read(d), id, Selection::Visible(changed))
                .unwrap(),
            Comparison::Different {
                saved: text,
                current: changed
            }
        );
        assert_eq!(store.entries(1).next().unwrap().literal(), text);
    }
    #[test]
    fn exact_quote_returns_utf16_only_if_still_the_same_open_document() {
        let mut store = EvidenceStore::default();
        let id = save(&mut store, "чек🧾");
        let source = "🍞 | чек🧾\n";
        let found = store
            .locate(read(doc()), id, VisiblePage::Complete(source))
            .unwrap();
        let Location::Unique(target) = found else {
            panic!("expected unique quote")
        };
        assert_eq!(
            target.utf16_range(Some(doc()), VisiblePage::Complete(source)),
            Some(5..10)
        );
        assert_eq!(
            target.utf16_range(
                Some(Page {
                    navigation: 26,
                    ..doc()
                }),
                VisiblePage::Complete(source)
            ),
            None
        );
        assert_eq!(
            target.utf16_range(None, VisiblePage::Complete(source)),
            None
        );
        assert_eq!(
            target.utf16_range(Some(doc()), VisiblePage::Complete("чек🧾  чек🧾")),
            None
        );
        assert_eq!(
            target.utf16_range(Some(doc()), VisiblePage::Incomplete),
            None
        );
    }
    #[test]
    fn overlapping_duplicates_and_missing_quotes_are_not_unique() {
        let mut store = EvidenceStore::default();
        let id = save(&mut store, "яя");
        for (text, exp) in [
            ("яя и яя", true),
            ("яяя", true),
            ("ЯЯ", false),
            ("я я", false),
        ] {
            let found = store
                .locate(read(doc()), id, VisiblePage::Complete(text))
                .unwrap();
            assert!(matches!(
                (found, exp),
                (Location::Ambiguous, true) | (Location::Missing, false)
            ));
        }
    }
    #[test]
    fn snapshots_require_complete_visible_page_and_do_not_claim_whole_page_for_selection() {
        let mut store = EvidenceStore::default();
        let snap = store
            .save_snapshot(read(doc()), VisiblePage::Complete("Первая\nвторая"), 12)
            .unwrap();
        let quoted = save(&mut store, "вторая");
        assert_eq!(
            store
                .compare_snapshot(read(doc()), snap, VisiblePage::Complete("Первая\nвторая"))
                .unwrap(),
            Comparison::Same
        );
        assert_eq!(
            store
                .compare_snapshot(read(doc()), snap, VisiblePage::Complete("вторая"))
                .unwrap(),
            Comparison::Different {
                saved: "Первая\nвторая",
                current: "вторая"
            }
        );
        assert_eq!(
            store
                .compare_snapshot(read(doc()), quoted, VisiblePage::Complete("вторая"))
                .unwrap_err(),
            Error::WrongKind
        );
        assert_eq!(
            store
                .compare_selection(read(doc()), snap, Selection::Visible("вторая"))
                .unwrap_err(),
            Error::WrongKind
        );
        assert!(matches!(
            store.locate(read(doc()), snap, VisiblePage::Complete("вторая")),
            Err(Error::WrongKind)
        ));
        assert_eq!(
            store.save_snapshot(read(doc()), VisiblePage::Incomplete, 12),
            Err(Error::Incomplete)
        );
        assert_eq!(
            store.compare_snapshot(read(doc()), snap, VisiblePage::Incomplete),
            Err(Error::Incomplete)
        );
        assert!(matches!(
            store.locate(read(doc()), quoted, VisiblePage::Incomplete),
            Err(Error::Incomplete)
        ));
        let too_large = "ы".repeat(MAX_VISIBLE_BYTES / 2 + 1);
        assert!(matches!(
            store.locate(read(doc()), quoted, VisiblePage::Complete(&too_large)),
            Err(Error::Limit)
        ));
    }
    #[test]
    fn changing_any_identity_field_in_pending_read_rejects_even_identical_text_and_url() {
        let mut store = EvidenceStore::default();
        let id = save(&mut store, "цитата");
        let snap = store
            .save_snapshot(read(doc()), VisiblePage::Complete("Страница"), 0)
            .unwrap();
        let d = doc();
        for current in [
            None,
            Some(Page { request: 9, ..d }),
            Some(Page { window: 12, ..d }),
            Some(Page { workspace: 2, ..d }),
            Some(Page { tab: 18, ..d }),
            Some(Page { view: 4, ..d }),
            Some(Page {
                navigation: 26,
                ..d
            }),
            Some(Page {
                url: "https://shop.example.invalid/p/7#x",
                ..d
            }),
            Some(Page {
                eligible: false,
                ..d
            }),
        ] {
            let r = Read {
                requested: d,
                current,
            };
            assert_eq!(
                store.save_selection(r, SelectionKind::Quote, Selection::Visible("цитата"), 1),
                Err(Error::Unavailable)
            );
            assert_eq!(
                store.save_snapshot(r, VisiblePage::Complete("Страница"), 1),
                Err(Error::Unavailable)
            );
            assert!(matches!(
                store.locate(r, id, VisiblePage::Complete("цитата")),
                Err(Error::Unavailable)
            ));
            assert_eq!(
                store.compare_snapshot(r, snap, VisiblePage::Complete("Страница")),
                Err(Error::Unavailable)
            );
            assert_eq!(
                store.compare_selection(r, id, Selection::Visible("цитата")),
                Err(Error::Unavailable)
            );
        }
        let other = Page {
            url: "https://shop.example.invalid/p/8",
            ..d
        };
        assert!(matches!(
            store.locate(read(other), id, VisiblePage::Complete("цитата")),
            Err(Error::WrongSource)
        ));
        assert_eq!(
            store.compare_snapshot(read(other), snap, VisiblePage::Complete("Страница")),
            Err(Error::WrongSource)
        );
        assert_eq!(store.entries(1).count(), 2);
    }
    #[test]
    fn disallowed_origins_ineligible_reads_and_overlimits_cannot_create_rows() {
        let mut store = EvidenceStore::default();
        assert!(store.is_pristine());
        for url in [
            "file:///notes",
            "javascript:doSomething()",
            "http://joe:pw@example.invalid/",
            "https://e.invalid/\t",
            "https://@e.invalid/",
            " https://e.invalid/",
        ] {
            assert!(
                store
                    .save_snapshot(read(Page { url, ..doc() }), VisiblePage::Complete("a"), 1)
                    .is_err(),
                "{url}"
            );
        }
        assert!(store
            .save_selection(
                read(Page {
                    eligible: false,
                    ..doc()
                }),
                SelectionKind::Quote,
                Selection::Visible("не читать"),
                1
            )
            .is_err());
        assert_eq!(
            store.save_selection(read(doc()), SelectionKind::Quote, Selection::Ineligible, 1),
            Err(Error::Unavailable)
        );
        for text in ["", " \n", "x\0y", &"я".repeat(MAX_SELECTION_BYTES / 2 + 1)] {
            assert!(store
                .save_selection(
                    read(doc()),
                    SelectionKind::Quote,
                    Selection::Visible(text),
                    1
                )
                .is_err());
        }
        assert!(store
            .save_snapshot(read(doc()), VisiblePage::Complete("a"), u64::MAX)
            .is_err());
        assert!(store.is_pristine());
    }
    #[test]
    fn annotations_are_literal_and_separate_local_records_scoped_to_the_same_workspace() {
        let mut store = EvidenceStore::default();
        let id = save(&mut store, "Книга");
        store
            .set_annotation(1, id, Some("<b>для меня</b>"))
            .unwrap();
        assert_eq!(store.annotation(1, id), Some("<b>для меня</b>"));
        assert_eq!(store.entries(1).next().unwrap().literal(), "Книга");
        assert!(json_of(&store)["entries"][0].get("annotation").is_none());
        assert_eq!(store.annotation(2, id), None);
        assert_eq!(store.entries(2).count(), 0);
        assert!(store.set_annotation(2, id, None).is_err());
        assert!(matches!(
            store.locate(
                read(Page {
                    workspace: 2,
                    ..doc()
                }),
                id,
                VisiblePage::Complete("Книга")
            ),
            Err(Error::NotFound)
        ));
        assert!(!store.remove(2, id));
        assert!(store.remove(1, id));
        assert_eq!(store.annotation(1, id), None);
        assert!(!serde_json::to_string(&store).unwrap().contains("для меня"));
        assert!(!store.is_pristine());
        let mut reopened: EvidenceStore = serde_json::from_value(json_of(&store)).unwrap();
        assert!(save(&mut reopened, "Новая") > id);
    }
    #[test]
    fn workspace_cleanup_removes_dangling_notes_before_slot_can_be_reused() {
        let mut store = EvidenceStore::default();
        let a = save(&mut store, "Приватная рабочая тема");
        let b = store
            .save_selection(
                read(Page {
                    workspace: 2,
                    ..doc()
                }),
                SelectionKind::Quote,
                Selection::Visible("Сосед"),
                1,
            )
            .unwrap();
        store
            .set_annotation(1, a, Some("отдельная запись"))
            .unwrap();
        store.retain_workspaces(|space| space != 1);
        assert_eq!(store.entries(1).count(), 0);
        assert_eq!(store.annotation(1, a), None);
        assert_eq!(store.entries(2).next().unwrap().id(), b);
        assert!(save(&mut store, "другая папка") > b);
    }
    #[test]
    fn old_profile_missing_optional_field_differs_from_malformed_metadata_with_unknown_ids() {
        #[derive(serde::Deserialize)]
        struct Profile {
            title: String,
            #[serde(default)]
            evidence: EvidenceStore,
        }
        let old: Profile = serde_json::from_value(json!({"title":"keep"})).unwrap();
        assert!(old.evidence.is_pristine());
        for malformed in [
            Value::Null,
            json!(["bad"]),
            json!({"entries":[],"high_water":"bad"}),
            json!({"high_water":0,"entries":null}),
        ] {
            let mut p: Profile =
                serde_json::from_value(json!({"title":"keep","evidence":malformed})).unwrap();
            assert_eq!(p.title, "keep");
            assert_eq!(
                p.evidence.save_selection(
                    read(doc()),
                    SelectionKind::Quote,
                    Selection::Visible("x"),
                    1
                ),
                Err(Error::Limit)
            );
        }
    }
    #[test]
    fn damaged_optional_annotation_and_duplicate_ids_do_not_poison_siblings_or_attach_to_other_quotes(
    ) {
        let mut store = EvidenceStore::default();
        let id1 = save(&mut store, "Раз");
        let id2 = save(&mut store, "Два");
        store.set_annotation(1, id1, Some("один")).unwrap();
        store.set_annotation(1, id2, Some("два")).unwrap();
        let mut wire = json_of(&store);
        let mut corrupt = wire["entries"][0].clone();
        corrupt["literal"] = json!([]);
        wire["entries"].as_array_mut().unwrap().push(corrupt);
        wire["annotations"][id2.to_string()] = json!({"bad":"note"});
        wire["entries"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":99,"literal":null}));
        let mut p: EvidenceStore = serde_json::from_value(wire).unwrap();
        assert_eq!(p.entries(1).map(|e| e.id()).collect::<Vec<_>>(), vec![id2]);
        assert_eq!(p.annotation(1, id1), None);
        assert_eq!(p.annotation(1, id2), None);
        assert!(save(&mut p, "Три") > 99);
    }
    #[test]
    fn clearly_credential_bearing_source_is_refused_not_sanitized_to_a_different_url() {
        let mut s = EvidenceStore::default();
        for url in [
            "https://e.invalid/?PaSSword=secret",
            "https://e.invalid/view?access%5Ftoken=secret",
            "https://e.invalid/#access_token=secret",
            "https://e.invalid/#/callback?code=secret",
            "https://e.invalid/?X-Amz-Signature=secret",
        ] {
            assert_eq!(
                s.save_selection(
                    read(Page { url, ..doc() }),
                    SelectionKind::Quote,
                    Selection::Visible("public"),
                    1
                ),
                Err(Error::Invalid)
            );
        }
        assert!(s.is_pristine());
        let ordinary = "https://e.invalid/p?sku=035#details";
        let id = s
            .save_selection(
                read(Page {
                    url: ordinary,
                    ..doc()
                }),
                SelectionKind::Quote,
                Selection::Visible("public"),
                1,
            )
            .unwrap();
        assert_eq!(s.get(1, id).unwrap().source(), ordinary);
    }
    #[test]
    fn oversized_note_replacement_preserves_previous_note_and_unrelated_evidence() {
        let mut s = EvidenceStore::default();
        let id = save(&mut s, "Оригинал");
        s.set_annotation(1, id, Some("Первый")).unwrap();
        let before = json_of(&s);
        assert_eq!(
            s.set_annotation(1, id, Some(&"ы".repeat(MAX_NOTE_BYTES / 2 + 1))),
            Err(Error::Limit)
        );
        assert_eq!(json_of(&s), before);
        s.set_annotation(1, id, None).unwrap();
        assert_eq!(s.annotation(1, id), None);
        assert_eq!(s.get(1, id).unwrap().literal(), "Оригинал");
    }
    #[test]
    fn row_count_and_actual_encoded_byte_budget_refuse_new_entries_without_eviction_or_id_allocation(
    ) {
        let mut s = EvidenceStore::default();
        for i in 1..=MAX_ENTRIES {
            assert_eq!(save(&mut s, "a"), i as u64);
        }
        let before = json_of(&s);
        assert_eq!(
            s.save_selection(
                read(doc()),
                SelectionKind::Quote,
                Selection::Visible("b"),
                1
            ),
            Err(Error::Limit)
        );
        assert_eq!(json_of(&s), before);
        let mut s = EvidenceStore::default();
        let page = "\"".repeat(MAX_VISIBLE_BYTES);
        while s
            .save_snapshot(read(doc()), VisiblePage::Complete(&page), 1)
            .is_ok()
        {}
        assert!((1..MAX_ENTRIES).contains(&s.entries(1).count()));
        let count = s.entries(1).count();
        assert!(serde_json::to_vec(&s).unwrap().len() <= MAX_STORE_BYTES);
        let p: EvidenceStore = serde_json::from_value(json_of(&s)).unwrap();
        assert_eq!(p.entries(1).count(), count);
        assert_eq!(json_of(&p), json_of(&s));
    }
}
