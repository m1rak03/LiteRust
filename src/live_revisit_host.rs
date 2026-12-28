//! Browser-owned one-shot verification. Only an address-bar/toolbar navigation
//! or an explicit selection of an already-loaded tab can authorize a read.
//! No profile-load, background navigation, page IPC, or timer starts a check.
use super::{wire, Browser, Stamp, SCRIPT};
use crate::{AppEvent, UiCommand};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows::core::{BOOL, PCWSTR};
use wry::WebViewExtWindows;

#[derive(Default)]
pub(crate) struct Host {
    // Exists only for the synchronous handle(trusted command) call.
    input: Option<String>,
    waiting: Option<(Stamp, Instant)>,
    flight: Option<Flight>,
    // Only booleans for the current document. Never put them in history/profile.
    display: Option<Display>,
    budget: literust_browser::page_evidence::RevisitBudget,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Tree,
    World,
    Object,
    Bound,
    Read,
    Verify,
}
type Targets = Vec<(u64, String)>;
struct Display {
    stamp: Stamp,
    targets: Targets,
    marks: BTreeMap<u64, Option<bool>>,
}
struct Flight {
    stamp: Stamp,
    step: Step,
    frame: Option<wire::Frame>,
    object: Option<String>,
    targets: Targets,
    result: Option<Vec<Option<bool>>>,
    deadline: Instant,
}
pub(crate) struct Reply {
    nonce: u64,
    step: Step,
    data: Option<Value>,
}
impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LiveRevisitReply(<local>)")
    }
}
// Native acceptance observes only categorical stages, never renderer payloads.
// Distinguish the exact one-record enum from a failed or malformed read.
impl Reply {
    pub(crate) fn fixture_category(&self) -> &'static str {
        match self.step {
            Step::Tree => "revisit tree",
            Step::World => "revisit isolated world",
            Step::Object => "revisit retained document",
            Step::Bound => "revisit bound frame",
            Step::Verify => "revisit verified frame",
            Step::Read => match self.data.as_ref().and_then(|v| wire::revisit_marks(v, 1)) {
                Some(m) if m == [Some(true)] => "revisit present",
                Some(m) if m == [Some(false)] => "revisit missing",
                Some(m) if m == [None] => "revisit unknown",
                _ => "revisit read failed",
            },
        }
    }
}
const MAX_AGE: Duration = Duration::from_secs(8);
fn group(n: u64) -> String {
    format!("LiteRustLiveRevisit{n}")
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
impl Browser {
    fn revisit_foreground(&self, panel_ok: bool) -> bool {
        !self.private_mode
            && self.ready
            && self.window.is_visible()
            && !self.window.is_minimized()
            // A child WebView2 can hold keyboard focus while this exact native
            // frame is foreground. Keep the same owner check as evidence capture.
            && crate::windows_platform::is_foreground_window(&self.window)
            && self.data.split.is_none()
            && self.data.browser_settings.history_enabled
            && (!self.appearance_open && self.panel.is_none()
                || panel_ok && self.panel.as_deref() == Some("page-evidence"))
    }
    fn revisit_owned(&self, s: &Stamp, panel_ok: bool) -> bool {
        self.revisit_foreground(panel_ok)
            && self.evidence_current(s, !panel_ok)
            && self.pages.get(&s.tab).is_some_and(|p| {
                let visible = panel_ok && self.panel.as_deref() == Some("page-evidence") || {
                    let mut v = BOOL::default();
                    unsafe { p.view.controller().IsVisible(&mut v) }.is_ok() && v.as_bool()
                };
                p.workspace == s.workspace
                    && p.foreground
                    && visible
                    && p._history_source.is_some()
                    && p._history_observer.is_some()
                    && p.history
                        .try_borrow()
                        .is_ok_and(|r| r.verified_scroll_source(&s.url))
            })
    }
    fn revisit_targets(&self, s: &Stamp) -> Targets {
        self.data
            .page_evidence
            .revisit_targets(s.workspace, &s.url)
            .map(|e| (e.id(), e.literal().to_owned()))
            .collect()
    }
    fn targets_current(&self, s: &Stamp, targets: &Targets) -> bool {
        self.data
            .page_evidence
            .revisit_targets(s.workspace, &s.url)
            .map(|e| (e.id(), e.literal()))
            .eq(targets.iter().map(|(id, literal)| (*id, literal.as_str())))
    }
    /// Called only for AppEvent::Ui, not generic handle() or page IPC.
    pub(crate) fn prepare_explicit_revisit(&mut self, cmd: &UiCommand) -> Option<u64> {
        self.page_evidence_host.live.input = None;
        if !matches!(
            cmd,
            UiCommand::Navigate { .. }
                | UiCommand::OmniboxPick { .. }
                | UiCommand::SelectTab { .. }
        ) {
            return None;
        }
        if !self.revisit_foreground(false) {
            return None;
        }
        let w = self.workspace_id();
        let url = match cmd {
            UiCommand::Navigate { value } => {
                literust_browser::navigation::checked_destination_with_theme(
                    value,
                    self.data.search_engine,
                    self.dark_theme(),
                )
            }
            UiCommand::OmniboxPick {
                target: crate::omnibox::Action::Visit { url },
                workspace,
                pane: None,
            } if *workspace == w => Some(url.clone()),
            UiCommand::SelectTab {
                index,
                tab_id: Some(id),
            } if *index != self.data.active && self.tab_selection_matches(*index, Some(*id)) => {
                return Some(*id)
            }
            UiCommand::OmniboxPick {
                target: crate::omnibox::Action::Tab { id },
                workspace,
                pane: None,
            } if *workspace == w && self.active_id() != *id => return Some(*id),
            _ => None,
        };
        if let Some(url) = url.filter(|u| {
            self.data
                .page_evidence
                .revisit_targets(w, u)
                .next()
                .is_some()
        }) {
            self.page_evidence_host.live.input = Some(url)
        }
        None
    }
    pub(crate) fn bind_explicit_revisit(&mut self, tab: u64, url: &str, issue_serial: u64) {
        // Invalidate any previous queued visit, including a second issue to the same URL.
        if self
            .page_evidence_host
            .live
            .waiting
            .as_ref()
            .is_some_and(|(s, _)| s.tab == tab)
        {
            self.page_evidence_host.live.waiting = None
        }
        if self.page_evidence_host.live.input.as_deref() != Some(url)
            || self.active_id() != tab
            || !self.revisit_foreground(false)
        {
            return;
        }
        self.page_evidence_host.live.input = None;
        let Some(p) = self.pages.get(&tab) else {
            return;
        };
        if p.workspace != self.workspace_id()
            || p._history_source.is_none()
            || p._history_observer.is_none()
        {
            return;
        }
        let Some(navigation) = issue_serial.checked_add(1) else {
            return;
        };
        self.page_evidence_host.live.waiting = Some((
            Stamp {
                nonce: crate::next_print_window_instance(),
                window: self.print_window_instance,
                workspace: p.workspace,
                tab,
                view: p.generation,
                navigation,
                url: url.into(),
            },
            Instant::now() + MAX_AGE,
        ));
    }
    pub(crate) fn finish_explicit_revisit(&mut self, selected: Option<u64>) {
        self.page_evidence_host.live.input = None;
        if selected.is_some_and(|id| id == self.active_id()) {
            if let Some(stamp) = self.evidence_stamp(crate::next_print_window_instance(), true) {
                self.begin_live_revisit(stamp);
            }
        }
    }
    fn begin_live_revisit(&mut self, stamp: Stamp) {
        if !self.revisit_owned(&stamp, false)
            || self.page_evidence_host.reopen.is_some()
            || self.page_evidence_host.flight.is_some()
            || self.page_evidence_host.offer.is_some()
            || self.page_evidence_host.pending.is_some()
        {
            return;
        }
        let targets = self.revisit_targets(&stamp);
        if targets.is_empty() || targets.len() > 4 {
            return;
        }
        let figures = targets.iter().map(|(id, _)| (*id, None)).collect();
        let h = &mut self.page_evidence_host.live;
        if h.flight.is_some()
            || !h.budget.claim(
                stamp.tab,
                stamp.view,
                stamp.navigation,
                Instant::now(),
                |id, view| self.pages.get(&id).is_some_and(|p| p.generation == view),
            )
        {
            return;
        }
        h.display = Some(Display {
            stamp: stamp.clone(),
            targets: targets.clone(),
            marks: figures,
        });
        h.flight = Some(Flight {
            stamp,
            step: Step::Tree,
            frame: None,
            object: None,
            targets,
            result: None,
            deadline: Instant::now() + MAX_AGE,
        });
        self.live_cdp(Step::Tree, "Page.getFrameTree", json!({}));
        self.sync_page_evidence();
    }
    pub(super) fn revisit_marks(&self) -> BTreeMap<u64, Option<bool>> {
        if let Some(d) = &self.page_evidence_host.live.display {
            if self.revisit_owned(&d.stamp, true) && self.targets_current(&d.stamp, &d.targets) {
                return d.marks.clone();
            }
        }
        BTreeMap::new()
    }
    fn current_live_flight(&self) -> bool {
        self.page_evidence_host
            .live
            .flight
            .as_ref()
            .is_some_and(|f| {
                Instant::now() < f.deadline
                    && self.revisit_owned(&f.stamp, false)
                    && self.targets_current(&f.stamp, &f.targets)
            })
    }
    pub(crate) fn cancel_live_revisit(&mut self) {
        let h = &mut self.page_evidence_host.live;
        h.waiting = None;
        h.input = None;
        let shown = h.display.take().is_some();
        self.end_live_flight();
        if shown {
            self.sync_page_evidence()
        }
    }
    /// The only queued read trigger is a genuine, consumed native completion,
    /// never event-loop maintenance, a timeout, renderer callbacks or Wry hints.
    pub(crate) fn finish_revisit_navigation(&mut self, tab: u64, generation: u64) {
        if !self
            .page_evidence_host
            .live
            .waiting
            .as_ref()
            .is_some_and(|(s, _)| s.tab == tab && s.view == generation)
        {
            return;
        }
        let (s, deadline) = self.page_evidence_host.live.waiting.take().unwrap();
        if Instant::now() < deadline
            && self.revisit_owned(&s, false)
            && self.pages[&s.tab]
                .history
                .try_borrow()
                .is_ok_and(|r| r.verified_direct_source(&s.url))
        {
            self.begin_live_revisit(s)
        }
    }
    pub(super) fn poll_live_revisit(&mut self) {
        if let Some((s, t)) = &self.page_evidence_host.live.waiting {
            let authorized = self.revisit_foreground(false)
                && self.active_id() == s.tab
                && self.workspace_id() == s.workspace
                && self.current_url() == s.url
                && Instant::now() < *t
                && self.pages.get(&s.tab).is_some_and(|p| {
                    p.workspace == s.workspace
                        && p.generation == s.view
                        && (p.navigation_serial.get() == s.navigation
                            || p.navigation_serial.get().checked_add(1) == Some(s.navigation))
                });
            if !authorized {
                self.page_evidence_host.live.waiting = None
            }
        }
        if self.page_evidence_host.live.flight.is_some() && !self.current_live_flight() {
            self.end_live_flight()
        }
        if self.page_evidence_host.live.display.is_some() && self.revisit_marks().is_empty() {
            self.page_evidence_host.live.display = None;
            self.sync_page_evidence()
        }
    }
    fn end_live_flight(&mut self) {
        let Some(f) = self.page_evidence_host.live.flight.take() else {
            return;
        };
        if let Some(p) = self
            .pages
            .get(&f.stamp.tab)
            .filter(|p| p.generation == f.stamp.view)
        {
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            let name = wide("Runtime.releaseObjectGroup");
            let args = wide(&json!({"objectGroup":group(f.stamp.nonce)}).to_string());
            let _ = unsafe {
                p.view.webview().CallDevToolsProtocolMethod(
                    PCWSTR(name.as_ptr()),
                    PCWSTR(args.as_ptr()),
                    &done,
                )
            };
        }
    }
    fn live_cdp(&mut self, step: Step, method: &'static str, args: Value) {
        if !self.current_live_flight() {
            self.end_live_flight();
            return;
        }
        let f = self.page_evidence_host.live.flight.as_mut().unwrap();
        f.step = step;
        let nonce = f.stamp.nonce;
        let proxy = self.proxy.clone();
        let done =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, raw| {
                let max = if step == Step::Read { 1024 } else { 48 * 1024 };
                let data = (status.is_ok() && raw.len() <= max)
                    .then(|| serde_json::from_str::<Value>(&raw).ok())
                    .flatten()
                    .filter(|v| {
                        v.is_object()
                            && v.get("exceptionDetails").is_none()
                            && v.get("error").is_none()
                    });
                let _ = proxy.send_event(AppEvent::LiveRevisitCdp(Reply { nonce, step, data }));
                Ok(())
            }));
        let name = wide(method);
        let args = wide(&args.to_string());
        if unsafe {
            self.pages[&f.stamp.tab]
                .view
                .webview()
                .CallDevToolsProtocolMethod(PCWSTR(name.as_ptr()), PCWSTR(args.as_ptr()), &done)
        }
        .is_err()
        {
            self.end_live_flight()
        }
    }
    pub(crate) fn live_revisit_reply(&mut self, r: Reply) {
        if !self
            .page_evidence_host
            .live
            .flight
            .as_ref()
            .is_some_and(|f| f.stamp.nonce == r.nonce && f.step == r.step)
        {
            return;
        }
        if !self.current_live_flight() {
            self.end_live_flight();
            return;
        }
        let Some(v) = r.data else {
            self.end_live_flight();
            return;
        };
        let f = self.page_evidence_host.live.flight.as_mut().unwrap();
        // Never touch frame descendants, not even for a negative result.
        if matches!(r.step, Step::Tree | Step::Bound | Step::Verify)
            && v.pointer("/frameTree/childFrames")
                .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
        {
            self.end_live_flight();
            return;
        }
        match r.step {
            Step::Tree => {
                let Some(frame) = wire::frame(&v, &f.stamp.url) else {
                    self.end_live_flight();
                    return;
                };
                let args = json!({"frameId":frame.id,"worldName":"LiteRustLiveRevisit"});
                f.frame = Some(frame);
                self.live_cdp(Step::World, "Page.createIsolatedWorld", args)
            }
            Step::World => {
                let Some(id) = v["executionContextId"]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .filter(|n| *n > 0)
                else {
                    self.end_live_flight();
                    return;
                };
                self.live_cdp(Step::Object,"Runtime.evaluate",json!({"contextId":id,"expression":"document","objectGroup":group(r.nonce),"returnByValue":false,"silent":true,"userGesture":false}));
            }
            Step::Object => {
                let id = v
                    .pointer("/result/objectId")
                    .and_then(Value::as_str)
                    .filter(|s| {
                        !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
                    });
                if v.pointer("/result/type").and_then(Value::as_str) != Some("object")
                    || id.is_none()
                {
                    self.end_live_flight();
                    return;
                }
                f.object = id.map(str::to_owned);
                self.live_cdp(Step::Bound, "Page.getFrameTree", json!({}));
            }
            Step::Bound | Step::Verify => {
                if !f
                    .frame
                    .as_ref()
                    .is_some_and(|old| wire::same_root(old, &v, &f.stamp.url))
                {
                    self.end_live_flight();
                    return;
                }
                if r.step == Step::Bound {
                    let literals: Vec<_> = f.targets.iter().map(|(_, q)| q).collect();
                    let args = json!({"objectId":f.object,"functionDeclaration":format!("function(r){{if(this!==document||document.visibilityState!=='visible')return {{status:'unknown'}};return ({SCRIPT})(r)}}"),
                    "arguments":[{"value":{"action":"revisit","url":f.stamp.url,"literals":literals}}],"returnByValue":true,"silent":true,"userGesture":false,"awaitPromise":false});
                    self.live_cdp(Step::Read, "Runtime.callFunctionOn", args)
                } else {
                    if let Some(result) = f.result.take() {
                        self.page_evidence_host.live.display = Some(Display {
                            stamp: f.stamp.clone(),
                            targets: f.targets.clone(),
                            marks: f.targets.iter().map(|(id, _)| *id).zip(result).collect(),
                        })
                    }
                    self.end_live_flight();
                    self.sync_page_evidence();
                }
            }
            Step::Read => {
                let Some(result) = wire::revisit_marks(&v, f.targets.len()) else {
                    self.end_live_flight();
                    return;
                };
                f.result = Some(result);
                self.live_cdp(Step::Verify, "Page.getFrameTree", json!({}))
            }
        }
    }
}
