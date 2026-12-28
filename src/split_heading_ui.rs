//! Browser-owned Split heading transport. All CDP methods and scripts are fixed
//! by the host; page data can only be bounded, typed heading results.
use serde_json::Value;

const MAX_RESPONSE: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(windows)]
enum Step {
    Frame,
    World,
    Object,
    VerifyCapture,
    Capture,
    Captured,
    VerifyPair,
    Apply,
    RailSource,
    RailRecheck,
    RailTarget,
    Done,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WireOutline {
    labels: Vec<String>,
    current: Option<usize>,
}

fn decode_response(raw: &str) -> Option<Value> {
    if raw.len() > MAX_RESPONSE {
        return None;
    }
    let val = serde_json::from_str::<Value>(raw).ok()?;
    (val.is_object() && val.get("exceptionDetails").is_none() && val.get("error").is_none())
        .then_some(val)
}
fn object_id(value: &Value) -> Option<&str> {
    if value.pointer("/result/type")?.as_str()? != "object" {
        return None;
    }
    let id = value.pointer("/result/objectId")?.as_str()?;
    (!id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)).then_some(id)
}
fn capture(value: &Value) -> Option<WireOutline> {
    let o = serde_json::from_value::<WireOutline>(value.pointer("/result/value")?.clone()).ok()?;
    (o.labels.len() <= 128
        && o.labels.iter().all(|s| s.len() <= 192)
        && o.current.is_none_or(|i| i < o.labels.len()))
    .then_some(o)
}

#[derive(Debug, PartialEq, Eq)]
struct FrameStamp {
    id: String,
    loader: String,
}

fn frame_stamp(value: &Value, expected: &str) -> Option<FrameStamp> {
    let tree = value.get("frameTree")?;
    if tree
        .get("childFrames")
        .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
    {
        return None;
    }
    let frame = tree.get("frame")?;
    if frame.get("parentId").is_some() {
        return None;
    }
    let raw = frame.get("url")?.as_str()?;
    if raw.len() > 8192 {
        return None;
    }
    let mut observed = url::Url::parse(raw).ok()?;
    let wanted = url::Url::parse(expected).ok()?;
    if !matches!(observed.scheme(), "https" | "http") {
        return None;
    }
    if let Some(fragment) = frame.get("urlFragment") {
        let fragment = fragment.as_str()?.strip_prefix('#')?;
        if fragment.len() > 8192 || observed.fragment().is_some() {
            return None;
        }
        observed.set_fragment(Some(fragment));
    }
    if observed != wanted {
        return None;
    }
    let identifier = |key: &str| {
        let id = frame.get(key)?.as_str()?;
        (!id.is_empty()
            && id.len() <= 256
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        .then(|| id.to_owned())
    };
    Some(FrameStamp {
        id: identifier("id")?,
        loader: identifier("loaderId")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn bounded_messages_reject_non_objects_and_cdp_exceptions() {
        assert!(decode_response("{}").is_some());
        assert!(decode_response("[]").is_none());
        assert!(decode_response(r#"{"exceptionDetails":{}}"#).is_none());
        assert!(decode_response(&" ".repeat(MAX_RESPONSE + 1)).is_none());
    }
    #[test]
    fn capture_accepts_only_typed_outline_and_checks_all_fields() {
        let wrap = |v: Value| json!({"result":{"value":v}});
        let o = capture(&wrap(json!({"labels":["Раздел"],"current":0}))).unwrap();
        assert_eq!(o.labels, ["Раздел"]);
        assert_eq!(o.current, Some(0));
        for v in [
            json!({"labels":["x"],"current":1}),
            json!({"labels":["x"],"current":0,"source":"page"}),
            json!({"labels":vec!["x";129],"current":0}),
            json!({"labels":["x".repeat(193)],"current":0}),
            json!({"labels":["x"],"current":"0"}),
        ] {
            assert!(capture(&wrap(v)).is_none());
        }
        assert!(capture(&wrap(Value::Null)).is_none());
    }
    #[test]
    fn root_frame_must_be_exact_current_http_url_and_have_no_child_frames() {
        let url = "https://fixture.invalid/a#section";
        let tree = json!({"frameTree":{"frame":{"id":"AAA-1","loaderId":"Load-1","url":"https://fixture.invalid/a","urlFragment":"#section"}}});
        assert_eq!(
            frame_stamp(&tree, url),
            Some(FrameStamp {
                id: "AAA-1".into(),
                loader: "Load-1".into()
            })
        );
        assert!(frame_stamp(&tree, "https://fixture.invalid/a").is_none());
        assert!(frame_stamp(&tree, "https://other.invalid/a#section").is_none());
        let mut child = tree.clone();
        child["frameTree"]["childFrames"] = json!([{}]);
        assert!(frame_stamp(&child, url).is_none());
        let mut invalid = tree.clone();
        invalid["frameTree"]["frame"]["id"] = json!("bad\0id");
        assert!(frame_stamp(&invalid, url).is_none());
    }
    #[test]
    fn a_same_url_reload_is_not_the_document_bound_by_the_toolbar_request() {
        let url = "https://fixture.invalid/";
        let tree =
            |loader| json!({"frameTree":{"frame":{"id":"same-frame","loaderId":loader,"url":url}}});
        assert_ne!(
            frame_stamp(&tree("loader-before"), url),
            frame_stamp(&tree("loader-after"), url)
        );
    }
    #[test]
    fn absent_or_invalid_loader_and_nested_frame_are_not_eligible() {
        let url = "https://fixture.invalid/";
        let mut tree = json!({"frameTree":{"frame":{"id":"same-frame","url":url}}});
        assert!(frame_stamp(&tree, url).is_none());
        for invalid in [
            json!(""),
            json!("bad\u{0000}id"),
            json!(42),
            json!("x".repeat(257)),
        ] {
            tree["frameTree"]["frame"]["loaderId"] = invalid;
            assert!(frame_stamp(&tree, url).is_none());
        }
        tree["frameTree"]["frame"]["loaderId"] = json!("loader");
        tree["frameTree"]["frame"]["parentId"] = json!("parent");
        assert!(frame_stamp(&tree, url).is_none());
    }
    #[test]
    fn object_handle_is_opaque_bounded_nul_free() {
        assert_eq!(
            object_id(&json!({"result":{"type":"object","objectId":"-12.3.4"}})),
            Some("-12.3.4")
        );
        for id in ["", "a\0b", &"x".repeat(257)] {
            assert!(object_id(&json!({"result":{"type":"object","objectId":id}})).is_none());
        }
        assert!(object_id(&json!({"result":{"type":"string","objectId":"id"}})).is_none());
    }
}
#[cfg(windows)]
mod native {
    use super::{capture, decode_response, frame_stamp, object_id, FrameStamp, Step, WireOutline};
    use crate::{AppEvent, Browser};
    use literust_browser::{
        navigation_context::{Document, Outline, Resolution, Scope, TabKey, Ticket},
        section_rail::{Direction, Progress},
        split_heading_host::{Action, Command, Control, Sender, ToolbarState, VisibleSplit},
    };
    use serde_json::{json, Value};
    use std::{
        cell::{Cell, RefCell},
        fmt,
        time::{Duration, Instant},
    };
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows::core::{BOOL, PCWSTR};
    use wry::WebViewExtWindows;

    const ADAPTER: &str = include_str!("../ui/navigation-headings.js");
    const DEADLINE: Duration = Duration::from_secs(4);
    #[derive(Default)]
    pub(crate) struct State {
        epoch: Cell<u64>,
        inner: RefCell<Inner>,
    }
    #[derive(Default)]
    struct Inner {
        control: Control,
        pending: Option<Pending>,
    }
    struct Pane {
        step: Step,
        frame: Option<FrameStamp>,
        object: Option<String>,
        outline: Option<WireOutline>,
    }
    impl Default for Pane {
        fn default() -> Self {
            Self {
                step: Step::Frame,
                frame: None,
                object: None,
                outline: None,
            }
        }
    }
    struct Pending {
        ticket: Ticket,
        live: VisibleSplit,
        deadline: Instant,
        panes: [Pane; 2],
        direction: Option<Direction>,
        progress: Progress,
        indices: [usize; 2],
    }
    pub(crate) struct Reply {
        ticket: Ticket,
        document: Document,
        step: Step,
        value: Option<Value>,
    }
    impl fmt::Debug for Reply {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("HeadingReply(<redacted>)")
        }
    }
    fn rail_args(object: &str, t: Ticket, index: usize, verify: bool) -> Value {
        let function = if verify {
            "function(id,index){return this.sectionAt(id,index);}"
        } else {
            "function(id,index){return this.advance(id,index);}"
        };
        json!({"objectId":object,"functionDeclaration":function,"arguments":[{"value":t.capture_id()},{"value":index}],"returnByValue":true,"silent":true,"userGesture":false})
    }
    fn group(ticket: Ticket) -> String {
        format!("liteRustHeading-{}", ticket.capture_id())
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    impl Browser {
        fn heading_live(&self) -> Option<VisibleSplit> {
            if !self.ready
                || self.close_requested
                || self.restart_requested
                || self.private_mode
                || !self.data.browser_settings.history_enabled
                || self.appearance_open
                || self.panel.is_some()
                || self.window.is_minimized()
                || !crate::windows_platform::is_foreground_window(&self.window)
                || self.office.blocked()
            {
                return None;
            }
            let scope = Scope::normal(
                self.print_window_instance,
                self.workspace_id(),
                self.heading_sync.epoch.get(),
                false,
                true,
            )?;
            let split = self.data.split?;
            if self.active_id() != split.panes[split.focus.index()] {
                return None;
            }
            let doc = |id| {
                let tab = self.data.tabs.iter().find(|t| t.id == id)?;
                let page = self.pages.get(&id)?;
                if page.workspace != self.workspace_id()
                    || page.loading
                    || !page.foreground
                    || page.allow_internal_navigation.get()
                    || page._history_source.is_none()
                    || page._history_observer.is_none()
                    || !crate::storage::valid_web_url(&tab.url)
                    || !crate::security::safe_top_level_navigation(&tab.url)
                    || page.navigation_serial.get() == 0
                    || page
                        .history
                        .borrow()
                        .capture_title(&tab.url, String::new())
                        .is_none()
                {
                    return None;
                }
                let mut visible = BOOL::default();
                if unsafe { page.view.controller().IsVisible(&mut visible) }.is_err()
                    || !visible.as_bool()
                {
                    return None;
                }
                Some(Document {
                    tab: TabKey { scope, tab: id },
                    view: page.generation,
                    navigation: page.navigation_serial.get(),
                })
            };
            Some(VisibleSplit {
                panes: [doc(split.panes[0])?, doc(split.panes[1])?],
                focused: split.focus.index(),
            })
        }
        fn heading_send(
            &self,
            ticket: Ticket,
            doc: Document,
            step: Step,
            method: &'static str,
            params: Value,
        ) {
            let Some(page) = self.pages.get(&doc.tab.tab).filter(|p| {
                p.generation == doc.view && p.navigation_serial.get() == doc.navigation
            }) else {
                return;
            };
            let proxy = self.proxy.clone();
            let on_error = proxy.clone();
            let done =
                CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, raw| {
                    let value = result.ok().and_then(|_| decode_response(&raw));
                    let _ = proxy.send_event(AppEvent::HeadingReply(Reply {
                        ticket,
                        document: doc,
                        step,
                        value,
                    }));
                    Ok(())
                }));
            let name = wide(method);
            let args = wide(&params.to_string());
            if unsafe {
                page.view.webview().CallDevToolsProtocolMethod(
                    PCWSTR(name.as_ptr()),
                    PCWSTR(args.as_ptr()),
                    &done,
                )
            }
            .is_err()
            {
                let _ = on_error.send_event(AppEvent::HeadingReply(Reply {
                    ticket,
                    document: doc,
                    step,
                    value: None,
                }));
            }
        }
        fn heading_release(&self, ticket: Ticket, doc: Document) {
            // An old native view may still exist in a parked workspace. Release
            // only that controller's exact request group; never its replacement.
            let Some(page) = self
                .pages
                .get(&doc.tab.tab)
                .filter(|p| p.generation == doc.view)
            else {
                return;
            };
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            let name = wide("Runtime.releaseObjectGroup");
            let args = wide(&json!({"objectGroup":group(ticket)}).to_string());
            let _ = unsafe {
                page.view.webview().CallDevToolsProtocolMethod(
                    PCWSTR(name.as_ptr()),
                    PCWSTR(args.as_ptr()),
                    &done,
                )
            };
        }
        fn heading_release_pending(&self, p: Pending) {
            if let Some((ru, en)) = p.progress.interrupted() {
                self.notice(self.ui_language.pick(ru, en));
            }
            for doc in p.live.panes {
                self.heading_release(p.ticket, doc);
            }
        }
        pub(crate) fn heading_boundary(&self) {
            self.heading_sync
                .epoch
                .set(self.heading_sync.epoch.get().saturating_add(1));
            self.heading_invalidate();
        }
        pub(crate) fn heading_invalidate(&self) {
            let old = {
                let mut s = self.heading_sync.inner.borrow_mut();
                s.control.update(None);
                s.pending.take()
            };
            if let Some(old) = old {
                self.heading_release_pending(old);
            }
        }
        pub(crate) fn heading_state(&self) -> ToolbarState {
            let current = self.heading_live();
            let (payload, old) = {
                let mut s = self.heading_sync.inner.borrow_mut();
                s.control.update(current);
                let old = if s.pending.as_ref().is_some_and(|p| current != Some(p.live)) {
                    s.pending.take()
                } else {
                    None
                };
                (s.control.state(), old)
            };
            if let Some(old) = old {
                self.heading_release_pending(old);
            }
            payload
        }
        pub(crate) fn heading_command(&mut self, command: Command) {
            let direction = match &command {
                Command::Step { direction, .. } => Some(*direction),
                _ => None,
            };
            let _ = self.heading_state();
            let current = self.heading_live();
            let (action, pending) = {
                let mut state = self.heading_sync.inner.borrow_mut();
                let mut action = Action::Ignore;
                // A capture holds at most two isolated object groups. Ignore
                // another Align until the result/deadline; allow explicit Off.
                if state.pending.is_none()
                    || matches!(
                        command,
                        Command::Set { enabled: false, .. } | Command::Rail { enabled: false, .. }
                    )
                {
                    action = state.control.command(Sender::Toolbar, current, command);
                }
                let pending = if matches!(action, Action::Changed) {
                    state.pending.take()
                } else {
                    None
                };
                (action, pending)
            };
            if let Some(p) = pending {
                self.heading_release_pending(p);
            }
            if let Action::Capture { ticket, .. } = action {
                let Some(live) = current else {
                    return;
                };
                self.heading_sync.inner.borrow_mut().pending = Some(Pending {
                    ticket,
                    live,
                    deadline: Instant::now() + DEADLINE,
                    panes: Default::default(),
                    direction,
                    progress: Progress::Idle,
                    indices: [0; 2],
                });
                for document in live.panes {
                    self.heading_send(
                        ticket,
                        document,
                        Step::Frame,
                        "Page.getFrameTree",
                        json!({}),
                    );
                }
            }
            self.sync_toolbar();
        }
        pub(crate) fn heading_deadline(&self) -> Option<Instant> {
            self.heading_sync
                .inner
                .borrow()
                .pending
                .as_ref()
                .map(|p| p.deadline)
        }
        pub(crate) fn heading_poll(&self, now: Instant) {
            let ticket = self
                .heading_sync
                .inner
                .borrow()
                .pending
                .as_ref()
                .and_then(|p| (p.deadline <= now).then_some(p.ticket));
            if let Some(ticket) = ticket {
                self.heading_timeout(ticket);
            }
        }
        fn heading_timeout(&self, ticket: Ticket) {
            let _ = self.heading_state();
            let current = self.heading_live();
            let old = {
                let mut state = self.heading_sync.inner.borrow_mut();
                if state.pending.as_ref().is_none_or(|p| p.ticket != ticket) {
                    return;
                }
                state.control.failed(current, ticket);
                state.pending.take()
            };
            if let Some(p) = old {
                self.heading_release_pending(p);
            }
            self.sync_toolbar();
        }
        pub(crate) fn heading_reply(&self, reply: Reply) {
            let _ = self.heading_state();
            let current = self.heading_live();
            let Some(mut p) = self.heading_sync.inner.borrow_mut().pending.take() else {
                if reply.step == Step::Object {
                    self.heading_release(reply.ticket, reply.document);
                }
                return;
            };
            let member = p.live.panes.iter().position(|&d| d == reply.document);
            if reply.ticket != p.ticket
                || member.is_none()
                || p.panes[member.unwrap()].step != reply.step
            {
                // Preserve a newer request and clean any object allocated by an
                // older evaluation which completed after its first cleanup.
                if reply.ticket != p.ticket && reply.step == Step::Object {
                    self.heading_release(reply.ticket, reply.document);
                }
                self.heading_sync.inner.borrow_mut().pending = Some(p);
                return;
            }
            let i = member.unwrap();
            if current != Some(p.live) || Instant::now() >= p.deadline {
                self.heading_sync
                    .inner
                    .borrow_mut()
                    .control
                    .failed(current, p.ticket);
                self.heading_release_pending(p);
                self.sync_toolbar();
                return;
            }
            let result = (|| {
                let val = reply.value?;
                let root = || {
                    let url = &self
                        .data
                        .tabs
                        .iter()
                        .find(|t| t.id == reply.document.tab.tab)?
                        .url;
                    frame_stamp(&val, url)
                };
                match reply.step {
                    Step::Frame => {
                        let frame = root()?;
                        let params = json!({"frameId":frame.id,"worldName":"LiteRustHeadingSync","grantUniveralAccess":false});
                        p.panes[i].frame = Some(frame);
                        p.panes[i].step = Step::World;
                        Some(("Page.createIsolatedWorld", params))
                    }
                    Step::World => {
                        let context = val.get("executionContextId")?.as_u64()?;
                        if context == 0 || context > i32::MAX as u64 {
                            return None;
                        }
                        // ContextId from createIsolatedWorld is used immediately;
                        // future calls go only to an object in that world.
                        let expected = url::Url::parse(
                            &self
                                .data
                                .tabs
                                .iter()
                                .find(|t| t.id == reply.document.tab.tab)?
                                .url,
                        )
                        .ok()?;
                        let expected = json!(expected.as_str()).to_string();
                        // Retain the isolated object before taking any outline.
                        // Re-check the loader before asking this object to read.
                        let expression=format!("(()=>{{if(location.href!=={expected})return null;return ({ADAPTER});}})()");
                        p.panes[i].step = Step::Object;
                        Some((
                            "Runtime.evaluate",
                            json!({"contextId":context,"expression":expression,"objectGroup":group(p.ticket),"silent":true,"returnByValue":false,"userGesture":false,"awaitPromise":false}),
                        ))
                    }
                    Step::Object => {
                        p.panes[i].object = Some(object_id(&val)?.to_owned());
                        p.panes[i].step = Step::VerifyCapture;
                        Some(("Page.getFrameTree", json!({})))
                    }
                    Step::VerifyCapture | Step::VerifyPair => {
                        if p.panes[i].frame.as_ref()? != &root()? {
                            return None;
                        }
                        if reply.step == Step::VerifyPair {
                            p.panes[i].step = Step::Done;
                            return Some(("", Value::Null));
                        }
                        let object = p.panes[i].object.as_ref()?;
                        let args = json!({"objectId":object,"functionDeclaration":"function(id){return this.capture(id);}","arguments":[{"value":p.ticket.capture_id()}],"returnByValue":true,"silent":true,"userGesture":false});
                        p.panes[i].step = Step::Capture;
                        Some(("Runtime.callFunctionOn", args))
                    }
                    Step::Capture => {
                        p.panes[i].outline = Some(capture(&val)?);
                        p.panes[i].step = Step::Captured;
                        Some(("", Value::Null))
                    }
                    Step::RailSource | Step::RailTarget => {
                        match val.pointer("/result/value")?.as_str()? {
                            "confirmed" if reply.step == Step::RailSource => {
                                p.progress = Progress::SourceConfirmed;
                                let obj = p.panes[i].object.as_ref()?;
                                p.panes[i].step = Step::RailRecheck;
                                Some((
                                    "Runtime.callFunctionOn",
                                    rail_args(obj, p.ticket, p.indices[i], true),
                                ))
                            }
                            "confirmed" => {
                                p.progress = Progress::Complete;
                                self.heading_sync
                                    .inner
                                    .borrow_mut()
                                    .control
                                    .applied(current, p.ticket, true);
                                Some(("", Value::Null))
                            }
                            "refused" => {
                                p.progress = if reply.step == Step::RailTarget {
                                    Progress::TargetRefused
                                } else {
                                    Progress::Idle
                                };
                                None
                            }
                            _ => None,
                        }
                    }
                    Step::RailRecheck => {
                        if val.pointer("/result/value")?.as_bool() != Some(true) {
                            return None;
                        }
                        // After first write: repeat the full two-loader barrier, no
                        // compensating scroll, no command to a replacement object.
                        for pane in &mut p.panes {
                            pane.step = Step::Captured;
                        }
                        Some(("", Value::Null))
                    }
                    Step::Apply => {
                        let success = val
                            .pointer("/result/value")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        self.heading_sync
                            .inner
                            .borrow_mut()
                            .control
                            .applied(current, p.ticket, success);
                        p.panes[i].step = Step::Done;
                        Some(("", Value::Null))
                    }
                    Step::Done | Step::Captured => None,
                }
            })();
            let Some((method, params)) = result else {
                self.heading_sync
                    .inner
                    .borrow_mut()
                    .control
                    .failed(current, p.ticket);
                self.heading_release_pending(p);
                self.sync_toolbar();
                return;
            };
            if matches!(reply.step, Step::Apply | Step::RailTarget) {
                if p.progress == Progress::Complete {
                    self.notice(self.ui_language.pick(
                        "Обе панели подтвердили переход к разделу.",
                        "Both panes confirmed the section move.",
                    ));
                }
                self.heading_release_pending(p);
                self.sync_toolbar();
                return;
            }
            if !method.is_empty() {
                let next = p.panes[i].step;
                let ticket = p.ticket;
                self.heading_sync.inner.borrow_mut().pending = Some(p);
                self.heading_send(ticket, reply.document, next, method, params);
                return;
            }
            // Barrier: only after BOTH outlines arrive revalidate BOTH loaders.
            // A reused frame ID and an unchanged URL are not a document identity.
            if p.panes.iter().all(|pane| pane.step == Step::Captured) {
                let ticket = p.ticket;
                let docs = p.live.panes;
                for pane in &mut p.panes {
                    pane.step = Step::VerifyPair;
                }
                self.heading_sync.inner.borrow_mut().pending = Some(p);
                for doc in docs {
                    self.heading_send(
                        ticket,
                        doc,
                        Step::VerifyPair,
                        "Page.getFrameTree",
                        json!({}),
                    );
                }
                return;
            }
            if p.panes.iter().all(|pane| pane.step == Step::Done) {
                let source = p.live.focused;
                let target = 1 - source;
                if p.progress == Progress::SourceConfirmed {
                    let ticket = p.ticket;
                    let doc = p.live.panes[target];
                    let args = rail_args(
                        p.panes[target].object.as_ref().unwrap(),
                        ticket,
                        p.indices[target],
                        false,
                    );
                    p.panes[target].step = Step::RailTarget;
                    p.progress = Progress::TargetDispatched;
                    self.heading_sync.inner.borrow_mut().pending = Some(p);
                    self.heading_send(
                        ticket,
                        doc,
                        Step::RailTarget,
                        "Runtime.callFunctionOn",
                        args,
                    );
                    return;
                }
                let from = p.panes[source].outline.as_ref().unwrap();
                let to = p.panes[target].outline.as_ref().unwrap();
                let a = from.labels.iter().map(String::as_str).collect::<Vec<_>>();
                let b = to.labels.iter().map(String::as_str).collect::<Vec<_>>();
                let mut wanted = from.current;
                if let (Some(dir), Some(cur)) = (p.direction, from.current) {
                    let Some(index) = dir.adjacent(cur, from.labels.len()) else {
                        self.heading_sync
                            .inner
                            .borrow_mut()
                            .control
                            .edge(current, p.ticket);
                        self.notice(self.ui_language.pick(
                            "В этом направлении больше нет разделов.",
                            "There are no more sections in this direction.",
                        ));
                        self.heading_release_pending(p);
                        self.sync_toolbar();
                        return;
                    };
                    wanted = Some(index);
                    p.indices[source] = index;
                }
                let resolution = self.heading_sync.inner.borrow_mut().control.finish(
                    current,
                    p.ticket,
                    Outline {
                        ticket: p.ticket,
                        document: p.live.panes[source],
                        labels: &a,
                        current: wanted,
                    },
                    Outline {
                        ticket: p.ticket,
                        document: p.live.panes[target],
                        labels: &b,
                        current: to.current,
                    },
                );
                let current = self.heading_live();
                if let Resolution::Scroll { target: doc, index } = resolution {
                    if self
                        .heading_sync
                        .inner
                        .borrow_mut()
                        .control
                        .take_scroll(current, p.ticket)
                    {
                        if p.direction.is_some() {
                            p.indices[target] = index;
                            let ticket = p.ticket;
                            let doc = p.live.panes[source];
                            let args = rail_args(
                                p.panes[source].object.as_ref().unwrap(),
                                ticket,
                                p.indices[source],
                                false,
                            );
                            p.panes[source].step = Step::RailSource;
                            p.progress = Progress::SourceDispatched;
                            self.heading_sync.inner.borrow_mut().pending = Some(p);
                            self.heading_send(
                                ticket,
                                doc,
                                Step::RailSource,
                                "Runtime.callFunctionOn",
                                args,
                            );
                            return;
                        }
                        let object = p.panes[target].object.as_ref().unwrap();
                        let args = json!({"objectId":object,"functionDeclaration":"function(id,index){return this.scroll(id,index);}","arguments":[{"value":p.ticket.capture_id()},{"value":index}],"returnByValue":true,"silent":true,"userGesture":false});
                        p.panes[target].step = Step::Apply;
                        let ticket = p.ticket;
                        self.heading_sync.inner.borrow_mut().pending = Some(p);
                        self.heading_send(ticket, doc, Step::Apply, "Runtime.callFunctionOn", args);
                        return;
                    }
                }
                self.heading_release_pending(p);
                self.sync_toolbar();
                return;
            }
            self.heading_sync.inner.borrow_mut().pending = Some(p);
        }
    }
}
#[cfg(windows)]
pub(crate) use native::{Reply, State};
