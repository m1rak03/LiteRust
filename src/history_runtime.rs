//! Per-controller native-event correlation. Pure state is testable without COM.
//! The native owner captures events synchronously, before dispatching them.
use literust_browser::{
    history_cursor::{Commit, Cursor, Intent, Outcome, Scope},
    security,
};
use std::{collections::HashSet, fmt, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    New,
    BackForward,
    Reload,
    Unknown,
}

#[derive(PartialEq, Eq)]
enum Expected {
    Web(Intent, String),
    Html,
}

struct Flight {
    id: u64,
    sequence: u64,
    scope: Scope,
    url: String,
    html: bool,
    host: bool,
    graph: bool,
    observable: bool,
}

/// Completion owns its source and title read in the matching native callback.
/// A later issue/start/epoch invalidates a ticket, including delayed dispatch.
pub(super) struct Finished {
    pub sequence: u64,
    scope: Scope,
    pub url: String,
    pub title: String,
    pub success: bool,
    pub html: bool,
    pub html_ready: bool,
    pub host: bool,
    pub recordable: bool,
    pub barrier_invalidated: bool,
    observed_at: Option<Instant>,
    graph: bool,
}

impl fmt::Debug for Finished {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Finished(<redacted>)")
    }
}

#[derive(Clone)]
struct Document {
    observed_at: Option<Instant>,
    scope: Scope,
    sequence: u64,
    url: String,
}

pub(super) struct TitleUpdate {
    document: Document,
    pub title: String,
}

impl fmt::Debug for TitleUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TitleUpdate(<redacted>)")
    }
}

pub(super) struct Runtime {
    scope: Scope,
    cursor: Cursor,
    sequence: u64,
    expected: Option<Expected>,
    expected_scope: Scope,
    active: Option<Flight>,
    ready: Option<u64>,
    // An unmatched/overlapping request can still start later. Never restore
    // attribution merely because the latest observed request finished.
    unresolved: bool,
    recording: bool,
    direct_new: bool,
    direct_restore: bool,
    outstanding: HashSet<u64>,
    unknown_pending: bool,
    rebind_notice: bool,
    document: Option<Document>,
    // Categorical state only, for the disposable native acceptance fixture.
    // Never retain raw URLs, titles, or markup in this diagnostic state.
    last_start_kind: Option<Kind>,
    metadata_failures: u32,
    last_finish_graph: Option<bool>,
    last_event: &'static str,
}

fn canonical(url: &str) -> Option<String> {
    if !security::safe_top_level_navigation(url) {
        return None;
    }
    let url = url::Url::parse(url).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.into())
}

pub(super) fn html_url(url: &str) -> bool {
    url == "about:blank"
        || url
            .strip_prefix("data:text/html")
            .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with([';', ',']))
}

impl Runtime {
    pub(super) fn new(generation: u64, recording: bool) -> Self {
        let scope = Scope {
            generation,
            epoch: 0,
        };
        Self {
            scope,
            cursor: Cursor::new(scope),
            sequence: 0,
            expected: None,
            expected_scope: scope,
            active: None,
            ready: None,
            unresolved: false,
            recording,
            direct_new: false,
            direct_restore: false,
            outstanding: HashSet::new(),
            unknown_pending: false,
            rebind_notice: false,
            document: None,
            last_start_kind: None,
            metadata_failures: 0,
            last_finish_graph: None,
            last_event: "new",
        }
    }

    pub(super) fn fixture_state(&self) -> String {
        let expected = match &self.expected {
            None => "none",
            Some(Expected::Html) => "html",
            Some(Expected::Web(..)) => "web",
        };
        format!(
            "runtime seq={} epoch={} expected={} active={} active_html={} active_graph={} ready={} unresolved={} unknown={} outstanding={} recording={} document={} last_kind={:?} missing={} last_graph={:?} last_event={}",
            self.sequence, self.scope.epoch, expected, self.active.is_some(),
            self.active.as_ref().is_some_and(|f| f.html), self.active.as_ref().is_some_and(|f| f.graph),
            self.ready.is_some(), self.unresolved, self.unknown_pending, self.outstanding.len(),
            self.recording, self.document.is_some(), self.last_start_kind, self.metadata_failures,
            self.last_finish_graph, self.last_event,
        )
    }

    #[allow(dead_code)] // Native acceptance fixture reads this identity.
    pub(super) fn current_id(&self) -> Option<u64> {
        if self.ready.is_none() && self.expected.is_none() && self.active.is_none() {
            self.cursor.current_id()
        } else {
            None
        }
    }

    pub(super) fn boundary(&mut self, recording: bool) {
        self.direct_new = false;
        self.direct_restore = false;
        self.last_event = "boundary";
        self.document = None;
        self.recording = recording;
        self.scope.epoch = self.scope.epoch.saturating_add(1);
        self.ready = None;
        self.cursor.invalidate(self.scope);
        // A still-unstarted single host request retains its original scope.
        // Its matching start/completion may drain it, never record it in the
        // newer epoch. Overlapping or mismatched requests remain unresolved.
        if self.active.is_none() && self.expected.is_none() && !self.unresolved {
            self.cursor.confirm_idle(self.scope);
        }
    }

    pub(super) fn needs_rebind(&self) -> bool {
        self.unknown_pending
    }

    pub(super) fn take_rebind_notice(&mut self) -> bool {
        if self.unknown_pending && !self.rebind_notice {
            self.rebind_notice = true;
            true
        } else {
            false
        }
    }

    pub(super) fn same_document(&mut self, source: Option<&str>) {
        self.last_event = "same-document";
        if let (Some(Expected::Web(_, wanted)), Some(source)) =
            (&self.expected, source.and_then(canonical))
        {
            if *wanted == source && self.active.is_none() && !self.unresolved {
                // The one pending same-document command has actually reached
                // its target; it cannot become a new history-tree occurrence.
                self.expected = None;
            }
        }
        self.gap();
    }

    pub(super) fn gap(&mut self) {
        self.direct_new = false;
        self.direct_restore = false;
        self.document = None;
        // A same-document move can alter the shell/native stack correspondence.
        // A missing native ID or unmatched request may never safely be guessed.
        self.ready = None;
        self.cursor.break_chain();
        if self.expected.is_some() {
            self.unresolved = true;
            self.unknown_pending = true;
        }
        if let Some(flight) = &mut self.active {
            flight.graph = false;
            flight.observable = false;
        } else if !self.unresolved {
            self.cursor.confirm_idle(self.scope);
        }
    }

    pub(super) fn can_end_loading_hint(&self) -> bool {
        self.active.is_none() && self.expected.is_none() && self.ready.is_none()
    }

    pub(super) fn missing_metadata(&mut self) {
        self.last_event = "missing-metadata";
        self.metadata_failures = self.metadata_failures.saturating_add(1);
        self.unresolved = true;
        self.unknown_pending = true;
        self.active = None;
        self.expected = None;
        self.gap();
    }

    fn settle(&mut self) {
        if self.expected.is_none()
            && self.active.is_none()
            && self.ready.is_none()
            && !self.unknown_pending
        {
            // Every prior issue has had a known Start. Remaining older native
            // IDs cannot acquire a new sequence; stale redirects/completions
            // are ignored. No unstarted request is being guessed away.
            self.unresolved = false;
            self.rebind_notice = false;
            self.cursor.confirm_idle(self.scope);
        }
    }

    pub(super) fn issue(&mut self, intent: Intent, target: &str) {
        self.direct_new = false;
        self.direct_restore = false;
        self.last_event = "issue";
        self.document = None;
        self.settle();
        if self.expected.is_some() {
            self.unknown_pending = true;
        }
        // A completed but undispatched event cannot be used as a parent.
        if self.ready.take().is_some() {
            self.cursor.break_chain();
            if self.active.is_none() && self.expected.is_none() && !self.unresolved {
                self.cursor.confirm_idle(self.scope);
            }
        }
        if self.expected.is_some() || self.active.is_some() {
            self.unresolved = true;
            self.cursor.break_chain();
        }
        self.expected_scope = self.scope;
        self.expected = Some(if let Some(url) = canonical(target) {
            if self.recording && !self.unresolved {
                self.cursor.issue(self.scope, intent, &url);
            }
            Expected::Web(intent, url)
        } else {
            self.cursor.break_chain();
            Expected::Html
        });
    }

    /// Returns whether the accepted callback was a new top-level navigation,
    /// not a redirect or a blocked internal pseudo-scheme.
    pub(super) fn start(&mut self, id: u64, requested: &str, redirected: bool, kind: Kind) -> bool {
        self.last_event = "start";
        self.last_start_kind = Some(kind);
        // NavigateToString may supply an empty URI. Its actual native ID is
        // trustworthy only for the one already-issued app-owned HTML request,
        // not an outstanding web intent or an unsolicited navigation.
        let html = html_url(requested)
            || (requested.is_empty() && !redirected && self.expected == Some(Expected::Html));
        let Some(url) = canonical(requested).or_else(|| html.then(String::new)) else {
            if requested.is_empty() || requested.starts_with("data:") {
                self.missing_metadata();
            }
            // Normal Wry rejects external/custom schemes. They must not steal
            // a history-page click's trusted serial or consume a web intent.
            return false;
        };
        if let Some(flight) = self.active.as_mut().filter(|f| f.id == id) {
            if redirected && !html && !flight.html {
                self.direct_new = false;
                self.direct_restore = false;
                flight.url = url;
                if flight.graph {
                    self.cursor
                        .started(flight.scope, flight.sequence, &flight.url, true);
                }
            } else {
                self.gap();
                self.unresolved = true;
                self.unknown_pending = true;
            }
            return false;
        }
        if self.outstanding.contains(&id) {
            // Older known native IDs cannot steal the current host intent,
            // including their late redirect starts.
            return false;
        }
        if self.ready.take().is_some() {
            self.cursor.break_chain();
            if !self.unresolved && self.active.is_none() && self.expected.is_none() {
                self.cursor.confirm_idle(self.scope);
            }
        }
        self.document = None;
        if self.outstanding.len() >= 32 || !self.outstanding.insert(id) {
            self.unknown_pending = true;
            self.unresolved = true;
        }
        if self.active.is_some() {
            self.unresolved = true;
            self.cursor.break_chain();
        }
        self.sequence = self.sequence.saturating_add(1);
        let sequence = self.sequence;
        let expected = self.expected.take();
        let issued_scope = if expected.is_some() {
            self.expected_scope
        } else {
            self.scope
        };
        let host = match &expected {
            Some(Expected::Html) => html,
            Some(Expected::Web(_, wanted)) => !html && *wanted == url && !redirected,
            None => false,
        };
        // Shell Back/Forward are explicit Navigate calls, not native traversal.
        let host_graph = match &expected {
            Some(Expected::Web(Intent::Reload, _)) => kind == Kind::Reload,
            Some(Expected::Web(_, _)) => kind == Kind::New,
            _ => false,
        };
        if expected.is_some() && !host {
            self.unresolved = true;
            self.unknown_pending = true;
            self.cursor.break_chain();
        }
        self.direct_new = host
            && kind == Kind::New
            && matches!(expected, Some(Expected::Web(Intent::New, _)))
            && issued_scope == self.scope
            && !self.unresolved;
        self.direct_restore = host
            && kind == Kind::New
            && matches!(expected, Some(Expected::Web(Intent::Restore, _)))
            && issued_scope == self.scope
            && !self.unresolved;
        let graph = self.recording
            && issued_scope == self.scope
            && !self.unresolved
            && !html
            && !redirected
            && (host && host_graph || expected.is_none() && kind == Kind::New);
        if graph {
            if host {
                self.cursor.started(self.scope, sequence, &url, false);
            } else {
                self.cursor.observed_started(self.scope, sequence, &url);
            }
        } else {
            self.cursor.break_chain();
        }
        self.active = Some(Flight {
            id,
            sequence,
            scope: issued_scope,
            observable: !html && !redirected && !self.unresolved && self.outstanding.len() == 1,
            url,
            html,
            host,
            graph,
        });
        true
    }

    pub(super) fn finish(
        &mut self,
        id: u64,
        success: bool,
        source: String,
        title: String,
    ) -> Option<Finished> {
        self.last_event = "finish";
        self.outstanding.remove(&id);
        if self.active.as_ref().is_none_or(|f| f.id != id) {
            self.settle();
            return None;
        }
        let flight = self.active.take()?;
        let current_scope = flight.scope == self.scope;
        if !current_scope && !self.unresolved && self.expected.is_none() {
            self.cursor.confirm_idle(self.scope);
        }
        let url = canonical(&source);
        // An empty successful native Source is allowed only for a matched
        // app-owned HTML flight. The host independently checks the live source
        // before handing local profile data to an internal renderer.
        let html = flight.html && (html_url(&source) || (flight.host && source.is_empty()));
        let valid = success && (html || !flight.html && url.as_ref() == Some(&flight.url));
        self.ready = Some(flight.sequence);
        self.last_finish_graph = Some(flight.graph);
        Some(Finished {
            sequence: flight.sequence,
            scope: self.scope,
            // Native completion time, never tab activation time, UI dispatch
            // time, the page clock, HTTP status or a background probe.
            observed_at: (flight.observable
                && current_scope
                && valid
                && !self.unresolved
                && !self.unknown_pending
                && self.expected.is_none()
                && self.outstanding.is_empty())
            .then(Instant::now),
            url: if valid {
                url.unwrap_or(source)
            } else {
                String::new()
            },
            title: if valid { title } else { String::new() },
            success: valid,
            html,
            html_ready: valid
                && html
                && current_scope
                && flight.host
                && self.expected.is_none()
                && !self.unresolved,
            host: flight.host,
            barrier_invalidated: !current_scope,
            recordable: current_scope
                && valid
                && !html
                && !self.unresolved
                && self.expected.is_none()
                && self.recording,
            graph: current_scope && flight.graph,
        })
    }

    /// Must run in the owning event loop before applying any UI/history update.
    /// No queued stale completion may modify a tab or either history store.
    pub(super) fn consume(
        &mut self,
        event: &Finished,
        commit: impl FnOnce(Commit<'_>) -> Option<u64>,
    ) -> bool {
        if event.scope != self.scope || self.ready != Some(event.sequence) {
            return false;
        }
        self.last_event = "consume";
        self.ready = None;
        if event.graph {
            let outcome = self.cursor.completed(
                self.scope,
                event.sequence,
                &event.url,
                event.success,
                commit,
            );
            if outcome == Outcome::Ignored {
                self.cursor.break_chain();
            }
        } else {
            self.cursor.break_chain();
        }
        self.settle();
        if event.success && !event.html {
            self.document = Some(Document {
                observed_at: event.observed_at,
                scope: self.scope,
                sequence: event.sequence,
                url: event.url.clone(),
            });
        }
        true
    }

    /// The scroll checkpoint is independent of history recording; however,
    /// it may only sample a committed, quiescent exact native document.
    pub(super) fn verified_scroll_source(&self, url: &str) -> bool {
        self.can_end_loading_hint()
            && !self.unresolved
            && !self.unknown_pending
            && self.outstanding.is_empty()
            && self.document.as_ref().is_some_and(|doc| {
                doc.scope == self.scope && doc.sequence == self.sequence && doc.url == url
            })
    }

    /// No native getter or renderer access here. A recreated controller,
    /// same-document gap, pending navigation or missing metadata has no age.
    pub(super) fn observation_age_secs(&self, url: &str, now: Instant) -> Option<u64> {
        if !self.verified_scroll_source(url) {
            return None;
        }
        now.checked_duration_since(self.document.as_ref()?.observed_at?)
            .map(|d| d.as_secs())
    }

    /// An ordinary successful load of the same URL, a redirect back to it, or
    /// a later reload is not authorization to read a newly opened document.
    pub(super) fn verified_first_quote_source(&self, url: &str) -> bool {
        self.sequence == 1 && self.verified_direct_source(url)
    }

    /// Current exact, consumed native document identity for local context.
    pub(super) fn copy_document_sequence(&self, url: &str) -> Option<u64> {
        (self.verified_scroll_source(url) && self.sequence != 0 && self.sequence != u64::MAX)
            .then_some(self.sequence)
    }
    /// A brand new controller's first *Restore* intent. Unlike merely
    /// matching the final URL, this excludes redirects, reloads, gaps, other
    /// host intents and unconsumed native callbacks.
    pub(super) fn verified_first_restore_source(&self, url: &str) -> bool {
        self.sequence == 1 && self.direct_restore && self.verified_scroll_source(url)
    }

    pub(super) fn verified_direct_source(&self, url: &str) -> bool {
        self.direct_new && self.verified_scroll_source(url)
    }

    pub(super) fn capture_title(&self, source: &str, title: String) -> Option<TitleUpdate> {
        let document = self.document.as_ref()?;
        if canonical(source).as_ref() != Some(&document.url) {
            return None;
        }
        Some(TitleUpdate {
            document: document.clone(),
            title,
        })
    }

    pub(super) fn title_identity<'a>(
        &self,
        update: &'a TitleUpdate,
    ) -> Option<(&'a str, Option<u64>)> {
        let document = self.document.as_ref()?;
        (document.scope == update.document.scope
            && document.sequence == update.document.sequence
            && document.url == update.document.url)
            .then(|| (update.document.url.as_str(), self.current_id()))
    }
}

#[cfg(windows)]
pub(super) struct SourceGuard {
    core: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    source: Option<i64>,
    title: Option<i64>,
}

#[cfg(windows)]
impl Drop for SourceGuard {
    fn drop(&mut self) {
        unsafe {
            if let Some(title) = self.title.take() {
                let _ = self.core.remove_DocumentTitleChanged(title);
            }
            if let Some(source) = self.source.take() {
                let _ = self.core.remove_SourceChanged(source);
            }
        }
    }
}

#[cfg(windows)]
// Only WebView2's task-allocated, NUL-terminated string properties are passed.
pub(super) unsafe fn read_native_string(
    max_bytes: usize,
    getter: impl FnOnce(*mut windows::core::PWSTR) -> windows::core::Result<()>,
) -> Option<String> {
    use webview2_com::CoTaskMemPWSTR;
    use windows::core::PWSTR;
    let mut raw = PWSTR::null();
    let result = getter(&mut raw);
    let owner = CoTaskMemPWSTR::from(raw);
    let value = owner.as_ref();
    let ptr = value.as_pcwstr().0;
    if result.is_err() || ptr.is_null() {
        return None;
    }
    let mut units = Vec::new();
    for i in 0..=max_bytes {
        let unit = *ptr.add(i);
        if unit == 0 {
            return String::from_utf16(&units)
                .ok()
                .filter(|s| s.len() <= max_bytes);
        }
        units.push(unit);
    }
    None
}

#[cfg(windows)]
impl SourceGuard {
    pub(super) fn install(
        view: &wry::WebView,
        on_gap: impl Fn(Option<String>) + 'static,
        on_title: impl Fn(String, String) + 'static,
    ) -> windows::core::Result<Self> {
        use webview2_com::{DocumentTitleChangedEventHandler, SourceChangedEventHandler};
        use windows::core::BOOL;
        use wry::WebViewExtWindows;
        let mut guard = Self {
            core: view.webview(),
            source: None,
            title: None,
        };
        let mut token = 0;
        unsafe {
            guard.core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |sender, args| {
                    let new_document = args.is_some_and(|args| {
                        let mut b = BOOL::default();
                        args.IsNewDocument(&mut b).is_ok() && b.as_bool()
                    });
                    if !new_document {
                        on_gap(
                            sender
                                .and_then(|sender| read_native_string(8192, |p| sender.Source(p))),
                        );
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            guard.source = Some(token);
            let mut token = 0;
            guard.core.add_DocumentTitleChanged(
                &DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(sender) = sender {
                        if let (Some(source), Some(title)) = (
                            read_native_string(8192, |p| sender.Source(p)),
                            read_native_string(2048, |p| sender.DocumentTitle(p)),
                        ) {
                            on_title(source, title);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            guard.title = Some(token);
        }
        Ok(guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "https://fixture.invalid/a";
    const B: &str = "https://fixture.invalid/b";
    const C: &str = "https://fixture.invalid/c";
    fn nav(
        r: &mut Runtime,
        id: u64,
        intent: Intent,
        url: &str,
        commit: impl FnOnce(Commit<'_>) -> Option<u64>,
    ) {
        r.issue(intent, url);
        assert!(r.start(id, url, false, Kind::New));
        let e = r.finish(id, true, url.into(), "Synthetic".into()).unwrap();
        assert!(e.success);
        assert!(r.consume(&e, commit));
    }

    #[test]
    fn observation_belongs_only_to_a_current_unambiguous_top_level_success() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        for mode in [
            "success",
            "failed",
            "wrong-url",
            "gap",
            "in-flight-gap",
            "new-issue",
            "prior-epoch",
            "overlap",
            "recreated",
            "missing",
        ] {
            let mut r = Runtime::new(8, false); // independent of persistent history
            if mode == "overlap" {
                r.start(6, B, false, Kind::New);
            }
            r.start(9, A, false, Kind::New);
            if mode == "in-flight-gap" {
                r.same_document(Some(A));
            }
            if mode == "prior-epoch" {
                r.boundary(false);
            }
            let mut e = r
                .finish(
                    9,
                    mode != "failed",
                    (if mode == "wrong-url" { B } else { A }).into(),
                    String::new(),
                )
                .unwrap();
            // A delayed UI dispatch must not refresh the observation time.
            if let Some(t) = &mut e.observed_at {
                *t = now;
            }
            assert_eq!(r.observation_age_secs(A, now), None);
            assert!(r.consume(&e, |_| panic!("must not persist")));
            match mode {
                "gap" => r.same_document(Some(A)),
                "new-issue" => r.issue(Intent::Reload, A),
                "overlap" => {
                    r.finish(6, true, B.into(), String::new());
                }
                "recreated" => r = Runtime::new(9, false),
                "missing" => r.missing_metadata(),
                _ => {}
            }
            assert_eq!(
                r.observation_age_secs(A, now + Duration::from_secs(125)),
                (mode == "success").then_some(125),
                "{mode}"
            );
            assert_eq!(r.observation_age_secs(B, now), None);
        }
    }

    #[test]
    fn initial_quote_route_requires_consumed_first_direct_host_commit_not_merely_equal_url() {
        for mode in [
            "direct",
            "redirect-return",
            "same-doc-gap",
            "mismatched-url",
            "failed",
            "barrier",
            "observed",
            "reloaded",
            "superseded",
        ] {
            let mut r = Runtime::new(9, false);
            if mode != "observed" {
                r.issue(Intent::New, A)
            }
            assert!(r.start(414, A, false, Kind::New));
            if mode == "redirect-return" {
                r.start(414, B, true, Kind::New);
                r.start(414, A, true, Kind::New);
            }
            if mode == "same-doc-gap" {
                r.same_document(Some(A));
            }
            if mode == "barrier" {
                r.boundary(false)
            }
            let e = r
                .finish(
                    414,
                    mode != "failed",
                    if mode == "mismatched-url" { B } else { A }.into(),
                    "".into(),
                )
                .unwrap();
            assert!(!r.verified_first_quote_source(A));
            assert!(r.consume(&e, |_| panic!("recording off")));
            if mode == "reloaded" {
                nav(&mut r, 415, Intent::New, A, |_| panic!());
            }
            if mode == "superseded" {
                r.issue(Intent::Reload, A)
            }
            assert_eq!(r.verified_first_quote_source(A), mode == "direct", "{mode}");
            assert!(!r.verified_first_quote_source(B));
        }
    }

    #[test]
    fn initial_restore_proof_is_native_consumed_exact_first_and_never_redirected() {
        for mode in [
            "restore",
            "new",
            "redirect",
            "reloaded",
            "gap",
            "superseded",
        ] {
            let mut r = Runtime::new(9, false);
            r.issue(
                if mode == "new" {
                    Intent::New
                } else {
                    Intent::Restore
                },
                A,
            );
            assert!(r.start(81, A, false, Kind::New));
            if mode == "redirect" {
                r.start(81, B, true, Kind::New);
                r.start(81, A, true, Kind::New);
            }
            let done = r.finish(81, true, A.into(), String::new()).unwrap();
            assert!(!r.verified_first_restore_source(A));
            assert!(r.consume(&done, |_| None));
            if mode == "reloaded" {
                nav(&mut r, 82, Intent::Reload, A, |_| None);
            }
            if mode == "gap" {
                r.gap();
            }
            if mode == "superseded" {
                r.issue(Intent::New, A);
            }
            assert_eq!(
                r.verified_first_restore_source(A),
                mode == "restore",
                "{mode}"
            );
            if mode == "restore" {
                assert_eq!(r.copy_document_sequence(A), Some(1));
            }
            assert!(!r.verified_first_restore_source(B));
        }
    }

    #[test]
    fn revisit_navigation_requires_direct_consumed_controller_document_at_later_sequence() {
        let mut r = Runtime::new(9, true);
        nav(&mut r, 1, Intent::New, B, |_| Some(1));
        r.issue(Intent::New, A);
        assert!(r.start(23, A, false, Kind::New));
        let done = r.finish(23, true, A.into(), String::new()).unwrap();
        assert!(!r.verified_direct_source(A));
        assert!(r.consume(&done, |_| Some(2)));
        assert!(r.verified_direct_source(A));
        assert!(!r.verified_first_quote_source(A));
        r.issue(Intent::New, A);
        assert!(r.start(24, A, false, Kind::New));
        r.start(24, B, true, Kind::New);
        r.start(24, A, true, Kind::New);
        let done = r.finish(24, true, A.into(), String::new()).unwrap();
        assert!(r.consume(&done, |_| Some(3)));
        assert!(!r.verified_direct_source(A));
    }

    #[test]
    fn native_ids_need_not_increase_and_explicit_back_reuses_proven_slot() {
        let mut r = Runtime::new(9, true);
        nav(&mut r, 200, Intent::New, A, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: None,
                    url: A
                }
            );
            Some(1)
        });
        nav(&mut r, 1, Intent::New, B, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: Some(1),
                    url: B
                }
            );
            Some(2)
        });
        nav(&mut r, 19, Intent::Back, A, |c| {
            assert_eq!(c, Commit::Reuse { id: 1, url: A });
            Some(1)
        });
        nav(&mut r, 18, Intent::New, C, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: Some(1),
                    url: C
                }
            );
            Some(3)
        });
        assert_eq!(r.current_id(), Some(3));
    }

    #[test]
    fn stale_completion_after_barrier_or_new_issue_never_commits() {
        for clear in [true, false] {
            let mut r = Runtime::new(1, true);
            r.issue(Intent::New, A);
            r.start(3, A, false, Kind::New);
            let event = r.finish(3, true, A.into(), "A".into()).unwrap();
            if clear {
                r.boundary(true);
            } else {
                r.issue(Intent::New, B);
            }
            assert!(!r.consume(&event, |_| panic!("stale history")));
            assert!(r.current_id().is_none());
        }
    }

    #[test]
    fn slow_native_completion_during_clear_does_not_reappear() {
        let mut r = Runtime::new(1, true);
        r.issue(Intent::New, A);
        r.start(77, A, false, Kind::New);
        r.boundary(false);
        r.boundary(true);
        let cleared = r.finish(77, true, A.into(), "A".into()).unwrap();
        assert!(!cleared.recordable);
        assert!(
            cleared.barrier_invalidated,
            "late completion must not recreate cleared tab-local back stack"
        );
        assert!(r.consume(&cleared, |_| panic!("late history")));
        nav(&mut r, 80, Intent::New, B, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: None,
                    url: B
                }
            );
            Some(1)
        });
    }

    #[test]
    fn redirect_is_one_visit_and_old_or_wrong_final_source_is_not_recorded() {
        let mut r = Runtime::new(1, true);
        r.issue(Intent::New, A);
        r.start(11, A, false, Kind::New);
        assert!(!r.start(11, B, true, Kind::New));
        assert!(r.finish(12, true, C.into(), "C".into()).is_none());
        let e = r.finish(11, true, B.into(), "B".into()).unwrap();
        assert!(r.consume(&e, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: None,
                    url: B
                }
            );
            Some(1)
        }));
        r.issue(Intent::New, A);
        r.start(14, A, false, Kind::New);
        let mismatch = r.finish(14, true, C.into(), "C".into()).unwrap();
        assert!(!mismatch.success);
        assert!(r.consume(&mismatch, |_| panic!("wrong final source")));
    }

    #[test]
    fn internal_html_and_denied_visit_uri_do_not_steal_revisit() {
        let mut r = Runtime::new(1, true);
        r.issue(Intent::Restore, "literust://history");
        assert!(r.start(10, "about:blank", false, Kind::New));
        let html = r
            .finish(10, true, "about:blank".into(), String::new())
            .unwrap();
        assert!(html.success && html.html);
        assert!(r.consume(&html, |_| panic!()));
        assert!(!r.start(11, "literust://history-visit/5", false, Kind::New));
        assert!(r.finish(11, false, String::new(), String::new()).is_none());
        nav(&mut r, 12, Intent::Revisit(5), B, |c| {
            assert_eq!(c, Commit::Reuse { id: 5, url: B });
            Some(5)
        });
    }
    #[test]
    fn clear_before_native_start_drains_old_epoch_then_next_document_records() {
        let mut r = Runtime::new(9, true);
        r.issue(Intent::New, A);
        r.boundary(true);
        assert!(r.start(41, A, false, Kind::New));
        let old = r.finish(41, true, A.into(), String::new()).unwrap();
        assert!(!old.recordable);
        assert!(r.consume(&old, |_| panic!("old epoch")));
        assert!(!r.needs_rebind());
        nav(&mut r, 42, Intent::New, B, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: None,
                    url: B
                }
            );
            Some(1)
        });
    }

    #[test]
    fn exact_same_document_target_drains_one_issue_without_inventing_slot() {
        let mut r = Runtime::new(2, true);
        nav(&mut r, 1, Intent::New, A, |_| Some(1));
        let hash = format!("{A}#section");
        r.issue(Intent::New, &hash);
        r.same_document(Some(&hash));
        assert!(!r.needs_rebind());
        assert!(r.current_id().is_none());
        nav(&mut r, 2, Intent::New, B, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: None,
                    url: B
                }
            );
            Some(2)
        });
    }

    #[test]
    fn overlapping_observed_ids_must_all_drain_before_future_history() {
        let mut r = Runtime::new(2, true);
        nav(&mut r, 1, Intent::New, A, |_| Some(1));
        r.issue(Intent::New, B);
        r.start(2, B, false, Kind::New);
        r.issue(Intent::New, C);
        r.start(3, C, false, Kind::New);
        let latest = r.finish(3, true, C.into(), String::new()).unwrap();
        assert!(!latest.recordable);
        assert!(r.consume(&latest, |_| panic!("overlapping graph")));
        assert!(!r.needs_rebind());
        assert!(!r.start(2, B, true, Kind::New));
        nav(&mut r, 4, Intent::New, A, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: None,
                    url: A
                }
            );
            Some(2)
        });
    }
    #[test]
    fn scroll_gate_requires_current_quiescent_native_document_even_when_recording_off() {
        let mut r = Runtime::new(1, false);
        assert!(!r.verified_scroll_source(A));
        nav(&mut r, 1, Intent::New, A, |_| panic!("recording off"));
        assert!(r.verified_scroll_source(A));
        assert!(!r.verified_scroll_source(B));
        r.issue(Intent::Reload, A);
        assert!(!r.verified_scroll_source(A));
        r.start(2, A, false, Kind::Reload);
        assert!(!r.verified_scroll_source(A));
        let event = r.finish(2, true, A.into(), String::new()).unwrap();
        assert!(!r.verified_scroll_source(A));
        assert!(r.consume(&event, |_| panic!("recording off")));
        assert!(r.verified_scroll_source(A));
        r.missing_metadata();
        assert!(!r.verified_scroll_source(A));

        let mut r = Runtime::new(2, true);
        nav(&mut r, 1, Intent::New, A, |_| Some(1));
        assert!(r.verified_scroll_source(A));
        r.same_document(Some(B));
        assert!(!r.verified_scroll_source(B));
        assert!(!r.verified_scroll_source(A));
    }

    #[test]
    fn title_snapshot_only_updates_the_current_committed_document() {
        let mut r = Runtime::new(1, true);
        nav(&mut r, 1, Intent::New, A, |_| Some(10));
        assert!(r.capture_title(B, "wrong".into()).is_none());
        let update = r.capture_title(A, "dynamic".into()).unwrap();
        assert_eq!(r.title_identity(&update), Some((A, Some(10))));
        r.issue(Intent::New, B);
        assert!(r.title_identity(&update).is_none());
        assert!(r.capture_title(A, "old".into()).is_none());
    }

    #[test]
    fn owned_inline_empty_uri_start_settles_without_poisoning_next_web_visit() {
        let mut r = Runtime::new(1, true);
        r.issue(Intent::Restore, "literust://newtab");
        // WebView2 can expose an empty URI for the accepted NavigateToString
        // command. The native ID is still available. It is never a web visit.
        assert!(r.start(90, "", false, Kind::Unknown));
        let home = r
            .finish(90, true, "about:blank".into(), String::new())
            .unwrap();
        assert!(home.success && home.html && home.html_ready && home.host);
        assert!(r.consume(&home, |_| panic!("internal HTML cannot be a graph visit")));
        assert!(!r.needs_rebind());
        nav(&mut r, 91, Intent::New, A, |c| {
            assert_eq!(
                c,
                Commit::Create {
                    parent: None,
                    url: A
                }
            );
            Some(1)
        });
    }
    #[test]
    fn empty_or_invalid_inline_start_never_attributed_to_web_intent() {
        for invalid in ["", "data:text/htmlx"] {
            let mut r = Runtime::new(1, true);
            r.issue(Intent::New, A);
            assert!(!r.start(1, invalid, false, Kind::Unknown));
            assert!(r.finish(1, true, A.into(), String::new()).is_none());
            assert!(r.current_id().is_none());
            assert!(r.needs_rebind());
        }
        let mut r = Runtime::new(1, true);
        r.issue(Intent::Restore, "literust://history");
        assert!(!r.start(2, "data:text/htmlx", false, Kind::Unknown));
        assert!(r
            .finish(2, true, "about:blank".into(), String::new())
            .is_none());
    }
    #[test]
    fn owned_inline_empty_completion_never_records_web_and_requires_host_live_source_gate() {
        let mut r = Runtime::new(1, true);
        r.issue(Intent::Restore, "literust://history");
        assert!(r.start(11, "data:text/html", false, Kind::New));
        let done = r.finish(11, true, String::new(), String::new()).unwrap();
        assert!(done.html && done.html_ready);
        assert!(r.consume(&done, |_| panic!("internal history shell never recorded")));
        assert!(!r.needs_rebind());
    }
    #[test]
    fn two_unstarted_host_requests_cannot_be_discharged_by_one_completion() {
        let mut r = Runtime::new(1, true);
        r.issue(Intent::New, A);
        r.issue(Intent::New, B);
        r.start(1, B, false, Kind::New);
        let b = r.finish(1, true, B.into(), String::new()).unwrap();
        assert!(!b.recordable);
        assert!(r.consume(&b, |_| panic!("ambiguous")));
        assert!(r.needs_rebind());
    }
}
