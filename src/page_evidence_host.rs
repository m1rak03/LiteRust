//! Evidence is read only on an explicit trusted toolbar action, in a WebView2
//! isolated world. Every asynchronous stage is matched to the owner document.
use super::{window_snapshot, Browser};
use literust_browser::{
    home::script_json,
    page_evidence::{
        self as model, Comparison, Location, Page, Read, Selection, SelectionKind, VisiblePage,
    },
    page_evidence_bridge as wire,
    storage::{self, PendingHistoryClear},
    window_session::WindowSession,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::VecDeque, path::Path, rc::Rc};
#[cfg(windows)]
#[path = "live_revisit_host.rs"]
pub(crate) mod live_revisit;
#[path = "quote_reopen_host.rs"]
mod quote_reopen;
const SCRIPT: &str = include_str!("../ui/page-evidence.js");
const MAX_CDP_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Operation {
    LiveBookmark,
    Quote,
    Snapshot,
    CompareSelection { id: u64 },
    CompareSnapshot { id: u64 },
    Locate { id: u64 },
}
impl Operation {
    fn selection(self) -> bool {
        matches!(
            self,
            Self::LiveBookmark | Self::Quote | Self::CompareSelection { .. }
        )
    }
    fn save(self) -> bool {
        matches!(self, Self::LiveBookmark | Self::Quote | Self::Snapshot)
    }
    fn id(self) -> Option<u64> {
        match self {
            Self::CompareSelection { id } | Self::CompareSnapshot { id } | Self::Locate { id } => {
                Some(id)
            }
            _ => None,
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Command {
    SetRevisit {
        request: u64,
        scope: String,
        id: u64,
        previous: bool,
        enabled: bool,
    },
    ReopenQuote {
        request: u64,
        scope: String,
        id: u64,
    },
    Start {
        request: u64,
        context: String,
        operation: Operation,
    },
    Confirm {
        request: u64,
        token: String,
    },
    Cancel {
        token: String,
    },
    Annotation {
        request: u64,
        scope: String,
        id: u64,
        previous: Option<String>,
        note: Option<String>,
    },
    Remove {
        request: u64,
        scope: String,
        id: u64,
    },
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stage {
    Tree,
    World,
    Read,
    Verify,
    Locate,
}
pub(super) struct Response(Option<String>);
impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PageEvidenceResponse(<local>)")
    }
}
#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    nonce: u64,
    window: u64,
    workspace: u32,
    tab: u64,
    view: u64,
    navigation: u64,
    url: String,
}
impl Stamp {
    fn page(&self) -> Page<'_> {
        Page {
            request: self.nonce,
            window: self.window,
            workspace: self.workspace,
            tab: self.tab,
            view: self.view,
            navigation: self.navigation,
            url: &self.url,
            eligible: true,
        }
    }
    fn key(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}:{}",
            self.window, self.workspace, self.tab, self.view, self.navigation, self.url
        )
    }
}
struct Flight {
    request: u64,
    stamp: Stamp,
    op: Operation,
    stage: Stage,
    world: Option<i32>,
    frame: Option<wire::Frame>,
    captured: Option<String>,
    started: std::time::Instant,
    reopened: bool,
}
struct Offer {
    stamp: Stamp,
    op: Operation,
    text: String,
    saved_at: u64,
}
enum Edit {
    Revisit {
        request: u64,
        scope: String,
        id: u64,
        previous: bool,
        enabled: bool,
    },
    Save {
        request: u64,
        offer: Offer,
    },
    Annotation {
        request: u64,
        scope: String,
        id: u64,
        previous: Option<String>,
        note: Option<String>,
    },
    Remove {
        request: u64,
        scope: String,
        id: u64,
    },
}
#[derive(Default)]
pub(super) struct State {
    #[cfg(windows)]
    pub(crate) live: live_revisit::Host,
    flight: Option<Flight>,
    reopen: Option<quote_reopen::Pending>,
    offer: Option<Offer>,
    pending: Option<Edit>,
    last_payload: RefCell<String>,
    last_context: RefCell<Option<String>>,
}
impl State {
    pub(super) fn close_busy(&self) -> bool {
        self.flight.is_some() || self.pending.is_some()
    }
}
impl Browser {
    fn evidence_scope(&self) -> String {
        format!("{}:{}", self.print_window_instance, self.workspace_id())
    }
    fn evidence_stamp(&self, nonce: u64, visible_only: bool) -> Option<Stamp> {
        // The selected text and toolbar live in WebView2 children. Child keyboard
        // focus is normal; only this exact foreground owner may capture.
        if !cfg!(windows)
            || self.private_mode
            || !self.ready
            || self.window.is_minimized()
            || !self.smart_close_foreground()
            || !self.window.is_visible()
        {
            return None;
        }
        let wrong_panel = if visible_only {
            self.appearance_open || self.panel.is_some()
        } else {
            self.appearance_open && self.panel.as_deref() != Some("page-evidence")
        };
        if wrong_panel {
            return None;
        }
        let tab = self.active_id();
        let p = self.pages.get(&tab)?;
        let url = self.current_url();
        if !storage::valid_web_url(url)
            || !literust_browser::security::safe_top_level_navigation(url)
            || p.loading
            || p.allow_internal_navigation.get()
            || !self.is_visible_tab(tab)
            || p.view.url().ok()?.as_str() != url
        {
            return None;
        }
        Some(Stamp {
            nonce,
            window: self.print_window_instance,
            workspace: self.workspace_id(),
            tab,
            view: p.generation,
            navigation: p.navigation_serial.get(),
            url: url.into(),
        })
    }
    fn evidence_current(&self, stamp: &Stamp, visible_only: bool) -> bool {
        self.evidence_stamp(stamp.nonce, visible_only).as_ref() == Some(stamp)
    }
    fn evidence_panel(&self, scope: &str) -> bool {
        !self.private_mode
            && self.panel.as_deref() == Some("page-evidence")
            && self.evidence_scope() == scope
            && self.smart_close_foreground()
            && !self.window.is_minimized()
    }
    fn evidence_reply(&self, request: u64, status: &str, comparison: Option<Value>) {
        self.send_evidence_reply(
            json!({"request":request,"status":status,"comparison":comparison}),
        );
    }
    fn send_evidence_reply(&self, reply: Value) {
        let p = script_json(&reply);
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.pageEvidenceReply?.({p});"));
    }
    pub(super) fn sync_page_evidence(&self) {
        let stamp = self.evidence_stamp(0, true);
        *self.page_evidence_host.last_context.borrow_mut() = stamp.as_ref().map(Stamp::key);
        let offer = self
            .page_evidence_host
            .offer
            .as_ref()
            .filter(|o| self.evidence_current(&o.stamp, false));
        // The toolbar is privileged, but never deliver ordinary data in a private window.
        #[cfg(windows)]
        let marks = self.revisit_marks();
        #[cfg(not(windows))]
        let marks = std::collections::BTreeMap::<u64, Option<bool>>::new();
        let entries: Vec<_> = if self.private_mode || self.panel.as_deref() != Some("page-evidence")
        {
            Vec::new()
        } else {
            self.data.page_evidence.entries(self.workspace_id()).map(|e|json!({
                "id":e.id(),"kind":e.kind(),"source":e.source(),"literal":e.literal(),"saved_at":e.saved_at(),
                "revisit_allowed":e.revisit_allowed(),"revisit_enabled":e.revisit_enabled(),"mark":marks.get(&e.id()).copied().flatten(),"reopenable":e.reopenable(),"annotation":self.data.page_evidence.annotation(self.workspace_id(),e.id())
            })).collect()
        };
        let state = json!({"private_mode":self.private_mode,"supported":cfg!(windows),"scope":self.evidence_scope(),
            "revisit_badge":if marks.is_empty(){None}else if marks.values().any(|m|*m==Some(false)){Some("missing")}else if marks.values().any(Option::is_none){Some("unknown")}else{Some("present")},"context":stamp.as_ref().map(Stamp::key),"can_capture":stamp.is_some(),"entries":entries,
            "busy":self.page_evidence_host.reopen.is_some()||self.page_evidence_host.flight.is_some()||self.page_evidence_host.pending.is_some(),
            "offer":offer.map(|o|json!({"token":o.stamp.nonce.to_string(),"operation":o.op,"source":o.stamp.url,
                "text":o.text,"saved_at":o.saved_at}))});
        let p = script_json(&state);
        let mut cache = self.page_evidence_host.last_payload.borrow_mut();
        if *cache != p
            && self
                .toolbar
                .evaluate_script(&format!("window.pageEvidenceUpdate?.({p});"))
                .is_ok()
        {
            *cache = p
        }
    }
    /// Run after every event (including focus loss, workspace switches and
    /// navigation). This invalidates a leave-and-return, not just current URL.
    pub(super) fn evidence_deadline(&self) -> Option<std::time::Instant> {
        self.page_evidence_host
            .flight
            .as_ref()
            .map(|f| f.started + std::time::Duration::from_secs(12))
            .or_else(|| self.page_evidence_host.reopen.as_ref().map(|r| r.deadline))
    }
    pub(super) fn invalidate_page_evidence(&mut self) {
        #[cfg(windows)]
        self.poll_live_revisit();
        self.poll_quote_reopen();
        let flight = self
            .page_evidence_host
            .flight
            .as_ref()
            .is_some_and(|f| !self.evidence_flight_current(f));
        if flight {
            if let Some(f) = self.page_evidence_host.flight.take() {
                self.evidence_reply(
                    f.request,
                    if f.reopened { "route_manual" } else { "stale" },
                    None,
                )
            }
        }
        let offer = self
            .page_evidence_host
            .offer
            .as_ref()
            .is_some_and(|o| !self.evidence_current(&o.stamp, false));
        if offer {
            self.page_evidence_host.offer = None;
        }
        let timed_out = self
            .page_evidence_host
            .flight
            .as_ref()
            .is_some_and(|f| f.started.elapsed() >= std::time::Duration::from_secs(12));
        if timed_out {
            self.fail_evidence("unsupported");
        }
        let context = self.evidence_stamp(0, true).as_ref().map(Stamp::key);
        let context_changed = *self.page_evidence_host.last_context.borrow() != context;
        if flight || offer || context_changed {
            self.sync_page_evidence()
        }
    }
    pub(super) fn page_evidence_command(&mut self, command: Command) {
        let ordinary_request = |v: u64| v > 0 && v < (1 << 53);
        match command {
            Command::SetRevisit {
                request,
                scope,
                id,
                previous,
                enabled,
            } => {
                if !cfg!(windows)
                    || !ordinary_request(request)
                    || self.page_evidence_host.pending.is_some()
                    || !self.evidence_panel(&scope)
                {
                    self.evidence_reply(request, "unavailable", None);
                    return;
                }
                self.page_evidence_host.pending = Some(Edit::Revisit {
                    request,
                    scope,
                    id,
                    previous,
                    enabled,
                });
            }
            Command::ReopenQuote { request, scope, id } => {
                if !ordinary_request(request) || !self.evidence_panel(&scope) {
                    self.evidence_reply(request, "unavailable", None);
                    return;
                }
                self.reopen_quote(request, id);
            }
            Command::Start {
                request,
                context,
                operation,
            } => {
                if !ordinary_request(request)
                    || self.page_evidence_host.reopen.is_some()
                    || self.page_evidence_host.flight.is_some()
                    || self.page_evidence_host.pending.is_some()
                {
                    self.evidence_reply(request, "unavailable", None);
                    return;
                }
                let nonce = super::next_print_window_instance();
                let Some(stamp) = self
                    .evidence_stamp(nonce, true)
                    .filter(|s| s.key() == context)
                else {
                    self.evidence_reply(request, "stale", None);
                    return;
                };
                if let Some(id) = operation.id() {
                    if !self
                        .data
                        .page_evidence
                        .entries(stamp.workspace)
                        .any(|e| e.id() == id && e.exact_source(&stamp.url))
                    {
                        self.evidence_reply(request, "wrong_source", None);
                        return;
                    }
                }
                self.start_evidence_flight(request, stamp, operation, false);
            }
            Command::Confirm { request, token } => {
                if !ordinary_request(request)
                    || self.page_evidence_host.pending.is_some()
                    || self.page_evidence_host.offer.as_ref().is_none_or(|o| {
                        o.stamp.nonce.to_string() != token
                            || !self.evidence_current(&o.stamp, false)
                    })
                {
                    self.evidence_reply(request, "stale", None);
                    return;
                }
                let offer = self.page_evidence_host.offer.take().expect("checked offer");
                self.page_evidence_host.pending = Some(Edit::Save { request, offer });
            }
            Command::Cancel { token } => {
                if self
                    .page_evidence_host
                    .offer
                    .as_ref()
                    .is_some_and(|o| o.stamp.nonce.to_string() == token)
                {
                    self.page_evidence_host.offer = None
                }
            }
            Command::Annotation {
                request,
                scope,
                id,
                previous,
                note,
            } => {
                if !ordinary_request(request)
                    || self.page_evidence_host.pending.is_some()
                    || !self.evidence_panel(&scope)
                    || previous
                        .as_ref()
                        .is_some_and(|v| v.len() > model::MAX_NOTE_BYTES)
                    || note
                        .as_ref()
                        .is_some_and(|v| v.len() > model::MAX_NOTE_BYTES)
                {
                    self.evidence_reply(request, "unavailable", None);
                    return;
                }
                self.page_evidence_host.pending = Some(Edit::Annotation {
                    request,
                    scope,
                    id,
                    previous,
                    note,
                });
            }
            Command::Remove { request, scope, id } => {
                if !ordinary_request(request)
                    || self.page_evidence_host.pending.is_some()
                    || !self.evidence_panel(&scope)
                {
                    self.evidence_reply(request, "unavailable", None);
                    return;
                }
                self.page_evidence_host.pending = Some(Edit::Remove { request, scope, id });
            }
        }
        self.sync_page_evidence();
    }
    fn start_evidence_flight(&mut self, request: u64, stamp: Stamp, op: Operation, reopened: bool) {
        self.page_evidence_host.offer = None;
        self.page_evidence_host.flight = Some(Flight {
            request,
            stamp,
            op,
            reopened,
            stage: Stage::Tree,
            world: None,
            frame: None,
            captured: None,
            started: std::time::Instant::now(),
        });
        self.evidence_cdp(Stage::Tree, "Page.getFrameTree", json!({}));
    }
    fn fail_evidence(&mut self, status: &str) {
        if let Some(f) = self.page_evidence_host.flight.take() {
            let status = match status {
                "missing" => "quote_missing",
                "ambiguous" => "quote_ambiguous",
                "candidate_prefix" => status,
                _ if f.reopened => "route_manual",
                _ => status,
            };
            self.evidence_reply(f.request, status, None)
        }
        self.sync_page_evidence();
    }
    fn evidence_cdp(&mut self, stage: Stage, method: &'static str, args: Value) {
        let Some(f) = self.page_evidence_host.flight.as_ref() else {
            return;
        };
        if !self.evidence_flight_current(f) {
            self.fail_evidence("stale");
            return;
        }
        let (nonce, tab) = (f.stamp.nonce, f.stamp.tab);
        self.page_evidence_host.flight.as_mut().unwrap().stage = stage;
        #[cfg(windows)]
        {
            use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
            use windows::core::PCWSTR;
            use wry::WebViewExtWindows;
            let proxy = self.proxy.clone();
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |status, response| {
                    let json =
                        (status.is_ok() && response.len() <= MAX_CDP_BYTES).then_some(response);
                    proxy.send_event(super::AppEvent::PageEvidenceCdp {
                        nonce,
                        stage,
                        response: Response(json),
                    });
                    Ok(())
                },
            ));
            let name: Vec<u16> = method.encode_utf16().chain(Some(0)).collect();
            let args: Vec<u16> = args.to_string().encode_utf16().chain(Some(0)).collect();
            let core = self.pages[&tab].view.webview();
            if unsafe {
                core.CallDevToolsProtocolMethod(PCWSTR(name.as_ptr()), PCWSTR(args.as_ptr()), &done)
            }
            .is_err()
            {
                self.fail_evidence("unsupported")
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (nonce, tab, method, args);
            self.fail_evidence("unsupported")
        }
    }
    fn evidence_eval(&mut self, stage: Stage, arg: Value) {
        let Some(f) = self.page_evidence_host.flight.as_ref() else {
            return;
        };
        let Some(world) = f.world else {
            self.fail_evidence("unsupported");
            return;
        };
        let argument = script_json(&arg);
        // The second, scrolling action must see the one-use marker created in
        // this exact isolated context by the first successful, explicit read.
        // It cannot execute in a reused numeric context of a newer document.
        let token = script_json(&f.stamp.nonce.to_string());
        let expression = if stage == Stage::Locate {
            format!("(()=>{{if(document.visibilityState!=='visible'||globalThis.__liteRustEvidenceLocate!=={token})return {{status:'stale'}};delete globalThis.__liteRustEvidenceLocate;return ({SCRIPT})({argument});}})()")
        } else if matches!(f.op, Operation::Locate { .. }) {
            format!("(()=>{{if(document.visibilityState!=='visible')return {{status:'ineligible'}};delete globalThis.__liteRustEvidenceLocate;const value=({SCRIPT})({argument});if(value.status==='ok')globalThis.__liteRustEvidenceLocate={token};return value;}})()")
        } else {
            format!("(()=>{{if(document.visibilityState!=='visible')return {{status:'ineligible'}};return ({SCRIPT})({argument});}})()")
        };
        self.evidence_cdp(stage,"Runtime.evaluate",json!({"expression":expression,"contextId":world,"returnByValue":true,"silent":true,"awaitPromise":false}));
    }
    pub(super) fn page_evidence_cdp(&mut self, nonce: u64, stage: Stage, response: Response) {
        let Some(f) = self.page_evidence_host.flight.as_ref() else {
            return;
        };
        if f.stamp.nonce != nonce || f.stage != stage {
            return;
        }
        if !self.evidence_flight_current(f) {
            self.fail_evidence("stale");
            return;
        }
        let Some(value) = response
            .0
            .filter(|s| s.len() <= MAX_CDP_BYTES)
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        else {
            self.fail_evidence("unsupported");
            return;
        };
        match stage {
            Stage::Tree => {
                let Some(frame) = wire::frame(&value, &f.stamp.url) else {
                    self.fail_evidence("stale");
                    return;
                };
                // grantUniversalAccess defaults false. Never fall back to a site's main world.
                let args = json!({"frameId":frame.id,"worldName":"LiteRustPageEvidence"});
                self.page_evidence_host.flight.as_mut().unwrap().frame = Some(frame);
                self.evidence_cdp(Stage::World, "Page.createIsolatedWorld", args);
            }
            Stage::World => {
                let Some(world) = value
                    .get("executionContextId")
                    .and_then(Value::as_i64)
                    .and_then(|n| i32::try_from(n).ok())
                    .filter(|n| *n > 0)
                else {
                    self.fail_evidence("unsupported");
                    return;
                };
                let arg = json!({"action":if f.op.selection(){"selection"}else{"snapshot"},"url":f.stamp.url});
                self.page_evidence_host.flight.as_mut().unwrap().world = Some(world);
                self.evidence_eval(Stage::Read, arg);
            }
            Stage::Read => {
                let text = match wire::capture(&value, &f.stamp.url, f.op.selection()) {
                    Ok(v) => v,
                    Err(e) => {
                        self.fail_evidence(e);
                        return;
                    }
                };
                self.page_evidence_host.flight.as_mut().unwrap().captured = Some(text);
                // Native navigation notifications can lag a same-address
                // reload. Require the original browser-provided root and
                // loader ID again before displaying data or dispatching scroll.
                self.evidence_cdp(Stage::Verify, "Page.getFrameTree", json!({}));
            }
            Stage::Verify => {
                if !f
                    .frame
                    .as_ref()
                    .is_some_and(|frame| wire::same_root(frame, &value, &f.stamp.url))
                {
                    self.fail_evidence("stale");
                    return;
                }
                let Some(text) = self
                    .page_evidence_host
                    .flight
                    .as_mut()
                    .unwrap()
                    .captured
                    .take()
                else {
                    self.fail_evidence("invalid");
                    return;
                };
                let f = self.page_evidence_host.flight.as_ref().unwrap();
                if matches!(f.op, Operation::Locate { .. }) {
                    let id = f.op.id().unwrap();
                    let p = f.stamp.page();
                    let read = Read {
                        requested: p,
                        current: Some(p),
                    };
                    let loc =
                        self.data
                            .page_evidence
                            .locate(read, id, VisiblePage::Complete(&text));
                    let range = match loc {
                        Ok(Location::Unique(t)) => {
                            t.utf16_range(Some(p), VisiblePage::Complete(&text))
                        }
                        Ok(Location::Missing) => {
                            let candidate = self
                                .data
                                .page_evidence
                                .entries(f.stamp.workspace)
                                .find(|e| e.id() == id)
                                .and_then(|e| model::manual_quote_fragment(e.literal(), &text))
                                .is_some();
                            self.fail_evidence(if candidate {
                                "candidate_prefix"
                            } else {
                                "missing"
                            });
                            return;
                        }
                        Ok(Location::Ambiguous) => {
                            self.fail_evidence("ambiguous");
                            return;
                        }
                        Err(_) => {
                            self.fail_evidence("invalid");
                            return;
                        }
                    };
                    let Some(range) = range else {
                        self.fail_evidence("stale");
                        return;
                    };
                    let literal = self
                        .data
                        .page_evidence
                        .entries(f.stamp.workspace)
                        .find(|e| e.id() == id)
                        .unwrap()
                        .literal();
                    let arg = json!({"action":"locate","url":f.stamp.url,"literal":literal,"expected":text,"start":range.start,"end":range.end});
                    self.evidence_eval(Stage::Locate, arg);
                    return;
                }
                let f = self.page_evidence_host.flight.take().unwrap();
                if f.op.save() {
                    self.page_evidence_host.offer = Some(Offer {
                        stamp: f.stamp,
                        op: f.op,
                        text,
                        saved_at: super::unix_seconds(),
                    });
                    self.evidence_reply(f.request, "preview", None);
                } else {
                    let p = f.stamp.page();
                    let read = Read {
                        requested: p,
                        current: Some(p),
                    };
                    let id = f.op.id().unwrap();
                    let compared = if f.op.selection() {
                        self.data.page_evidence.compare_selection(
                            read,
                            id,
                            Selection::Visible(&text),
                        )
                    } else {
                        self.data.page_evidence.compare_snapshot(
                            read,
                            id,
                            VisiblePage::Complete(&text),
                        )
                    };
                    match compared {
                        Ok(Comparison::Same) => self.evidence_reply(f.request, "same", None),
                        Ok(Comparison::Different { saved, current }) => self.evidence_reply(
                            f.request,
                            "different",
                            Some(json!({"saved":saved,"current":current})),
                        ),
                        Err(_) => self.evidence_reply(f.request, "invalid", None),
                    }
                }
                self.sync_page_evidence();
            }
            Stage::Locate => match wire::locate_reply(&value) {
                Ok(()) => {
                    let request = f.request;
                    self.page_evidence_host.flight = None;
                    self.evidence_reply(request, "located", None);
                    self.sync_page_evidence();
                }
                Err(status) => self.fail_evidence(status),
            },
        }
    }
}
pub(super) fn process_pending(
    windows: &mut [Browser],
    index: usize,
    pending: &VecDeque<WindowSession>,
    clear: &PendingHistoryClear,
    path: Option<&Path>,
) {
    let Some(edit) = windows[index].page_evidence_host.pending.take() else {
        return;
    };
    let request = match &edit {
        Edit::Revisit { request, .. }
        | Edit::Save { request, .. }
        | Edit::Annotation { request, .. }
        | Edit::Remove { request, .. } => *request,
    };
    let mut snapshot = window_snapshot(windows, index, pending);
    let b = &windows[index];
    let result = (|| {
        let mut removed = None;
        match edit {
            Edit::Revisit {
                scope,
                id,
                previous,
                enabled,
                ..
            } => {
                if !b.evidence_panel(&scope) {
                    return Err("stale");
                }
                snapshot
                    .page_evidence
                    .set_revisit(b.workspace_id(), id, previous, enabled)
                    .map_err(|e| {
                        if e == model::Error::Limit {
                            "limit"
                        } else {
                            "stale"
                        }
                    })?;
            }
            Edit::Save { offer, .. } => {
                if !b.evidence_current(&offer.stamp, false) {
                    return Err("stale");
                }
                let p = offer.stamp.page();
                let read = Read {
                    requested: p,
                    current: Some(p),
                };
                let store = &mut snapshot.page_evidence;
                let id = match offer.op {
                    Operation::Snapshot => store.save_snapshot(
                        read,
                        VisiblePage::Complete(&offer.text),
                        offer.saved_at,
                    ),
                    Operation::Quote => store.save_selection(
                        read,
                        SelectionKind::Quote,
                        Selection::Visible(&offer.text),
                        offer.saved_at,
                    ),
                    Operation::LiveBookmark => store.save_selection(
                        read,
                        SelectionKind::LiveBookmark,
                        Selection::Visible(&offer.text),
                        offer.saved_at,
                    ),
                    _ => return Err("invalid"),
                };
                id.map_err(|e| {
                    if e == model::Error::Limit {
                        "limit"
                    } else {
                        "invalid"
                    }
                })?;
            }
            Edit::Annotation {
                scope,
                id,
                previous,
                note,
                ..
            } => {
                if !b.evidence_panel(&scope)
                    || snapshot.page_evidence.annotation(b.workspace_id(), id)
                        != previous.as_deref()
                {
                    return Err("stale");
                }
                snapshot
                    .page_evidence
                    .set_annotation(b.workspace_id(), id, note.as_deref())
                    .map_err(|_| "invalid")?;
            }
            Edit::Remove { scope, id, .. } => {
                if !b.evidence_panel(&scope) || !snapshot.page_evidence.remove(b.workspace_id(), id)
                {
                    return Err("invalid");
                }
                removed = Some((scope, id));
            }
        };
        clear
            .save_explicit(&snapshot, path.ok_or("save")?)
            .map_err(|_| "save")?;
        Ok(removed)
    })();
    match result {
        Ok(removed) => {
            let profile: Rc<storage::ProfileData> = snapshot.profile.clone();
            for browser in windows.iter_mut() {
                browser.use_shared_profile(profile.clone());
            }
            if let Some((scope, id)) = removed {
                windows[index].send_evidence_reply(
                    json!({"request":request,"status":"saved","removed":{"scope":scope,"id":id}}),
                );
            } else {
                windows[index].evidence_reply(request, "saved", None);
            }
            for browser in windows.iter() {
                browser.sync_toolbar()
            }
        }
        Err(status) => {
            windows[index].evidence_reply(request, status, None);
            windows[index].sync_page_evidence();
        }
    }
}
