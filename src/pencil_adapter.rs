//! Unwired Windows-only adapter for the owned positional pencil. Actual app
//! admission is disabled: closed-shadow scroll coverage, exact original-world
//! cleanup, guarded save/compositor ordering, and integrated native UI conformance must pass.
//! No public debug port, global hook/capture, page DOM mutation or implicit open.
use crate::{
    pencil_adapter_state::{Ack, Action, Command, Completion, Model, State, WindowGate},
    pencil_drawing::{self as drawing, Color, Width},
    pencil_host::{self as host, Call, Host, NativeSnapshot, Progress, Ticket},
    pencil_profile::{self as storage, PencilSlot, ProfileDraft},
    pencil_surface::{self as native, Notice, Placement, Surface},
    pencil_surface_ink::Style,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Instant,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CoTaskMemPWSTR,
    DevToolsProtocolEventReceivedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2Controller, ICoreWebView2DevToolsProtocolEventReceiver,
    },
};
use windows::{
    core::{w, Interface, PCWSTR, PWSTR},
    Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::*,
    },
};
use wry::{WebView, WebViewExtWindows};

/// Separate blocker: flipping the pure observer's constant alone must not
/// activate unproved native cleanup, Save and actual browser entry-point work.
pub const ADAPTER_CONFORMANCE_READY: bool = false;
pub fn product_ready() -> bool {
    host::PRODUCT_ADMISSION_READY && ADAPTER_CONFORMANCE_READY
}
const MAX_CDP: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Disabled,
    Owner,
    Native,
    State,
    Storage,
    Cleanup,
    UncertainSave,
}
type Result<T> = std::result::Result<T, Error>;

/// Internal Rust events only, scoped to the exact owning BrowserProxy window.
/// Never deserialize this enum from toolbar/dock/site IPC or log raw responses.
pub enum Event {
    Reply {
        ticket: Ticket,
        response: Option<String>,
    },
    Stroke {
        epoch: u64,
        count: usize,
    },
    Revoked {
        epoch: u64,
    },
}
impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PencilAdapterEvent(<redacted>)")
    }
}

/// Hosted test only: exact workflow arguments, nonce-bound loopback document
/// and already-owned empty temporary-profile lock. Never enables ordinary app.
#[derive(Clone)]
pub struct FixturePermit {
    source: String,
    lock: std::sync::Weak<()>,
    // Shared by the owning hosted fixture only. Survives adapter teardown;
    // do not recreate a lease, repeat a native probe, or retain native data.
    begin: Rc<Cell<(&'static str, &'static str)>>,
    // First produced negative final-action receipt; fixture scope only.
    // Never stores request IDs, owner data, or storage/host error strings.
    final_refusal: Rc<Cell<Option<&'static str>>>,
}
impl FixturePermit {
    pub fn admit(lock: &crate::profile::ProfileLock, source: &str) -> Option<Self> {
        use std::{env, path::PathBuf};
        if env::args().skip(1).collect::<Vec<_>>()
            != ["--session-self-test", "navigation-workflows"]
            || env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
            || env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
            || env::var("RUNNER_OS").as_deref() != Ok("Windows")
            || env::var("LITERUST_WF_PHASE").as_deref() != Ok("pencil")
            || !matches!(
                env::var("LITERUST_PENCIL_TEST_ACTION").as_deref(),
                Ok("save" | "dismiss" | "revoke")
            )
            || env::vars_os().any(|(k, _)| {
                k.to_string_lossy()
                    .to_ascii_uppercase()
                    .starts_with("WEBVIEW2_")
            })
        {
            return None;
        }
        let nonce = env::var("LITERUST_WF_NONCE").ok()?;
        let port: u16 = env::var("LITERUST_WF_PORT").ok()?.parse().ok()?;
        if nonce.len() != 32
            || !nonce
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || port == 0
            || source != format!("http://127.0.0.1:{port}/{nonce}/pencil")
        {
            return None;
        }
        let root = PathBuf::from(env::var_os("LOCALAPPDATA")?);
        let name = root.file_name()?.to_str()?;
        let temp = env::temp_dir().canonicalize().ok()?;
        use std::os::windows::fs::MetadataExt;
        let expected = temp.join(name).join("LiteRustBrowser");
        if !root.is_absolute()
            || !name.starts_with(&format!("literust-wf-{nonce}-pencil-"))
            || root.canonicalize().ok()? != temp.join(name)
            || root.join("LiteRustBrowser").canonicalize().ok()? != expected
            || lock.owned_root()? != expected.as_path()
            || std::fs::symlink_metadata(&root).ok()?.file_attributes() & 0x400 != 0
            || std::fs::symlink_metadata(&expected).ok()?.file_attributes() & 0x400 != 0
        {
            return None;
        }
        Some(Self {
            source: source.into(),
            begin: Rc::new(Cell::new(("draw-begin-not-dispatched", "draw-awaiting"))),
            final_refusal: Rc::new(Cell::new(None)),
            lock: std::sync::Arc::downgrade(lock.pencil_token()),
        })
    }
    fn stage(&self, stage: &'static str) {
        let (_, cause) = self.begin.get();
        if cause == "draw-awaiting" {
            self.begin.set((stage, cause));
        }
    }
    pub fn fixture_begin_trace(&self) -> (&'static str, &'static str) {
        self.begin.get()
    }
    pub fn fixture_final_refusal(&self) -> Option<&'static str> {
        self.final_refusal.get()
    }
    fn final_refused(&self, ack: Option<&Ack>, category: &'static str) {
        if ack.is_some_and(|a| !a.ok) && self.final_refusal.get().is_none() {
            self.final_refusal.set(Some(category));
        }
    }
    fn failed(&self, cause: &'static str) {
        let (stage, old) = self.begin.get();
        if stage != "draw-begin-not-dispatched" && old == "draw-awaiting" {
            self.begin.set((stage, cause));
        }
    }
    fn failed_host(&self, error: host::Error) {
        self.failed(match error {
            host::Error::Unavailable => "draw-host-unavailable",
            host::Error::Busy => "draw-host-busy",
            host::Error::Changed => "draw-host-changed",
            host::Error::Invalid => "draw-host-invalid",
            host::Error::Timeout => "draw-host-timeout",
            host::Error::Exhausted => "draw-host-exhausted",
            host::Error::Cleanup => "draw-host-cleanup",
        });
    }
    pub fn fixture_begin_retired(&self) {
        self.failed("draw-retired");
    }
    fn matches(&self, n: &NativeSnapshot) -> bool {
        self.lock.upgrade().is_some() && n.workspace == 0 && n.source == self.source
    }
    fn matches_slot(&self, slot: &PencilSlot<'_>) -> bool {
        slot.same_fixture_lock(&self.lock)
    }
}
/// Exact LivePage-owned native lifecycle latch, dropped before its WebView.
#[derive(Default)]
pub struct PageRevocation(Rc<RefCell<Option<Revoker>>>);
#[derive(Clone)]
pub struct PageWeakRevocation(Weak<RefCell<Option<Revoker>>>);
impl PageRevocation {
    pub fn weak(&self) -> PageWeakRevocation {
        PageWeakRevocation(Rc::downgrade(&self.0))
    }
    pub fn revoke(&self) {
        self.weak().revoke();
    }
}
impl Drop for PageRevocation {
    fn drop(&mut self) {
        self.revoke();
    }
}
impl PageWeakRevocation {
    pub fn revoke(&self) {
        if let Some(slot) = self.0.upgrade() {
            let r = slot.borrow().clone();
            if let Some(r) = r {
                r.revoke();
            }
        }
    }
}

/// Caller constructs fresh from exact current Browser/LivePage fields on every
/// operation. The adapter rechecks HWND/controller/viewport/focus itself: the
/// snapshot does not assert those facts just by containing equal numbers.
pub struct Live<'a> {
    pub view: &'a WebView,
    pub toolbar: &'a WebView,
    pub root: HWND,
    pub snapshot: &'a NativeSnapshot,
}
fn pid(hwnd: HWND) -> bool {
    unsafe {
        let mut p = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut p)) != 0 && p == std::process::id()
    }
}
fn parent(controller: &ICoreWebView2Controller, root: HWND) -> Option<HWND> {
    unsafe {
        let mut p = HWND::default();
        controller.ParentWindow(&mut p).ok()?;
        (pid(root)
            && pid(p)
            && GetParent(p).ok() == Some(root)
            && GetAncestor(p, GA_ROOT) == root
            && IsWindowVisible(p).as_bool())
        .then_some(p)
    }
}
impl Live<'_> {
    pub fn checked(&self) -> Option<&NativeSnapshot> {
        self.check_snapshot(self.snapshot)
    }
    fn check_snapshot<'n>(&self, n: &'n NativeSnapshot) -> Option<&'n NativeSnapshot> {
        unsafe {
            if n.pid != std::process::id()
                || n.root != self.root.0 as u64
                || n.workspace!=0 // current sidecar supports ordinary workspace only
            || GetForegroundWindow() != self.root
                || IsIconic(self.root).as_bool()
                || !IsWindowVisible(self.root).as_bool()
            {
                return None;
            }
            let c = self.view.controller();
            let p = parent(&c, self.root)?;
            let t = parent(&self.toolbar.controller(), self.root)?;
            if self.toolbar.url().ok()?.as_str() != "about:blank"
                || p == t
                || n.parent != p.0 as u64
                || n.controller != c.as_raw() as u64
                || self.view.url().ok()?.as_str() != n.source
            {
                return None;
            }
            let mut r = RECT::default();
            GetClientRect(p, &mut r).ok()?;
            let place = Placement {
                x: 0,
                y: 0,
                width: r.right - r.left,
                height: r.bottom - r.top,
            };
            let v = native::observe_viewport(self.view, self.root, place, 0, 0).ok()?;
            if (v.left, v.top, v.width, v.height, v.dpi, v.zoom_bp)
                != (n.left, n.top, n.width, n.height, n.dpi, n.zoom_bp)
            {
                return None;
            }
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(0, &mut info).ok()?;
            let f = info.hwndFocus;
            if f.is_invalid()
                || info.hwndActive != self.root
                || GetForegroundWindow() != self.root
                || !(f == p || f == t || IsChild(p, f).as_bool() || IsChild(t, f).as_bool())
                || !info.hwndMenuOwner.is_invalid()
                || !info.hwndMoveSize.is_invalid()
                || info.flags.0 & 0x1e != 0
            {
                return None;
            }
            Some(n)
        }
    }
}

#[derive(Clone)]
pub struct Revoker {
    lease: host::Revoker,
    surface: Rc<RefCell<Option<native::Revoker>>>,
}
impl Revoker {
    /// Native lifecycle callback calls this synchronously BEFORE any effects.
    /// Hidden+cancelled now, Guard destruction on owning page/adapter teardown.
    pub fn revoke(&self) {
        self.lease.revoke();
        let surface = self.surface.borrow().clone();
        if let Some(s) = surface {
            s.revoke();
        }
    }
    pub fn revoked(&self) -> bool {
        self.lease.revoked()
    }
    pub fn paint_current(&self, now: Instant) -> bool {
        if self.lease.paint_current(now) {
            true
        } else {
            self.revoke();
            false
        }
    }
}

/// Bound to a single original WebView2 controller. No method to choose a URL,
/// endpoint or substitute a different core. Receiver registered before any call.
struct Transport {
    core: ICoreWebView2,
    receiver: ICoreWebView2DevToolsProtocolEventReceiver,
    token: i64,
    revoker: Revoker,
    events: Rc<dyn Fn(Event)>,
    outstanding: Option<Ticket>,
}
unsafe fn bounded_event_string(
    args:&webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DevToolsProtocolEventReceivedEventArgs,
) -> Option<String> {
    let mut raw = PWSTR::null();
    let result = args.ParameterObjectAsJson(&mut raw);
    let owner = CoTaskMemPWSTR::from(raw);
    let ptr = owner.as_ref().as_pcwstr().0;
    if result.is_err() || ptr.is_null() {
        return None;
    }
    let mut units = Vec::new();
    for i in 0..=1024 {
        let unit = *ptr.add(i);
        if unit == 0 {
            return String::from_utf16(&units).ok().filter(|s| s.len() <= 1024);
        }
        units.push(unit);
    }
    None
}
impl Transport {
    fn attach(
        view: &WebView,
        revoker: Revoker,
        epoch: u64,
        events: Rc<dyn Fn(Event)>,
    ) -> Result<Self> {
        unsafe {
            let core = view.webview();
            let identity = core.as_raw() as usize;
            let receiver = core
                .GetDevToolsProtocolEventReceiver(w!("Runtime.bindingCalled"))
                .map_err(|_| Error::Native)?;
            let mut token = 0;
            let r = revoker.clone();
            let out = events.clone();
            let handler =
                DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |sender, args| {
                    let invalid = match (sender, args) {
                        (Some(sender), Some(args)) if sender.as_raw() as usize == identity => {
                            bounded_event_string(&args)
                                .is_none_or(|raw| r.lease.binding_event(&raw))
                        }
                        _ => true,
                    };
                    if invalid {
                        r.revoke();
                        out(Event::Revoked { epoch });
                    }
                    Ok(())
                }));
            receiver
                .add_DevToolsProtocolEventReceived(&handler, &mut token)
                .map_err(|_| Error::Native)?;
            Ok(Self {
                core,
                receiver,
                token,
                revoker,
                events,
                outstanding: None,
            })
        }
    }
    fn submit(&mut self, c: Call) -> Result<()> {
        if self.revoker.revoked() || self.outstanding.is_some() {
            return Err(Error::Owner);
        }
        self.outstanding = Some(c.ticket);
        let out = self.events.clone();
        let ticket = c.ticket;
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, raw| {
                let response = (status.is_ok() && raw.len() <= MAX_CDP).then_some(raw);
                out(Event::Reply { ticket, response });
                Ok(())
            }));
        let method: Vec<u16> = c.method.encode_utf16().chain(Some(0)).collect();
        let args: Vec<u16> = c.args.to_string().encode_utf16().chain(Some(0)).collect();
        if unsafe {
            self.core.CallDevToolsProtocolMethod(
                PCWSTR(method.as_ptr()),
                PCWSTR(args.as_ptr()),
                &handler,
            )
        }
        .is_err()
        {
            self.outstanding = None;
            self.revoker.revoke();
            return Err(Error::Native);
        }
        Ok(())
    }
    fn received(&mut self, ticket: Ticket) -> bool {
        if self.outstanding != Some(ticket) {
            return false;
        }
        self.outstanding = None;
        true
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .receiver
                .remove_DevToolsProtocolEventReceived(self.token);
        }
    }
}

/// Not wired into Browser. Root must keep this before dropping LivePage views;
/// composed Revoker lives in page-scoped native callbacks, not global state.
pub struct Adapter {
    state: State,
    // Idle availability is bound to a specific native snapshot too, rather
    // than letting a stale toolbar Begin silently target a different tab.
    ui_scope: NativeSnapshot,
    gate: Rc<WindowGate>,
    availability_epoch: u64,
    page: PageWeakRevocation,
    fixture: Option<FixturePermit>,
    host: Host,
    transport: Option<Transport>,
    revoker: Option<Revoker>,
    surface: Option<Surface>,
    draft: Option<ProfileDraft>,
    epoch: Option<u64>,
    intentional_close: Rc<Cell<bool>>,
    events: Rc<dyn Fn(Event)>,
}
impl Adapter {
    pub fn new(
        owner: String,
        availability_epoch: u64,
        ui_scope: NativeSnapshot,
        gate: Rc<WindowGate>,
        page: PageWeakRevocation,
        fixture: Option<FixturePermit>,
        events: Rc<dyn Fn(Event)>,
    ) -> Result<Self> {
        let state = State::new(owner, availability_epoch).map_err(|_| Error::State)?;
        gate.claim(availability_epoch).map_err(|_| Error::State)?;
        Ok(Self {
            state,
            ui_scope,
            gate,
            availability_epoch,
            page,
            fixture,
            host: Host::default(),
            transport: None,
            revoker: None,
            surface: None,
            draft: None,
            epoch: None,
            intentional_close: Rc::new(Cell::new(false)),
            events,
        })
    }
    fn authorized(&self) -> bool {
        product_ready()
            || self
                .fixture
                .as_ref()
                .is_some_and(|p| p.matches(&self.ui_scope))
    }
    pub fn fixture_path_count(&self) -> Option<usize> {
        self.fixture
            .as_ref()
            .filter(|p| p.matches(&self.ui_scope))?;
        Some(self.state.path_count())
    }
    pub fn fixture_surface(&self) -> Option<HWND> {
        if !self
            .fixture
            .as_ref()
            .is_some_and(|p| p.matches(&self.ui_scope))
        {
            return None;
        }
        self.surface
            .as_ref()
            .filter(|s| s.current())
            .map(Surface::handle)
    }
    pub fn toolbar(&self, live: &Live<'_>) -> Option<Model> {
        if !self.authorized()
            || self.revoker.as_ref().is_some_and(Revoker::revoked)
            || !self.gate.current(self.availability_epoch)
            || live.checked() != Some(&self.ui_scope)
        {
            return None;
        }
        self.state.model()
    }
    pub fn revoker(&self) -> Option<Revoker> {
        self.revoker.clone()
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.host.deadline()
    }
    fn submit(&mut self, call: Call) -> Result<()> {
        if let Some(f) = &self.fixture {
            if let Some(stage) = self.host.fixture_begin_stage() {
                f.stage(stage);
            }
        }
        self.transport.as_mut().ok_or(Error::Owner)?.submit(call)
    }
    fn live(&mut self, live: &Live<'_>) -> Result<()> {
        if !self.gate.current(self.availability_epoch)
            || live.checked() != Some(&self.ui_scope)
            || self.revoker.as_ref().is_none_or(Revoker::revoked)
            || self.host.owner(live.checked(), Instant::now()).is_none()
        {
            return Err(Error::Owner);
        }
        Ok(())
    }
    fn fixture_error(&self, e: Error) {
        if let Some(f) = &self.fixture {
            f.failed(match e {
                Error::Disabled => "draw-disabled",
                Error::Owner => "draw-owner-changed",
                Error::Native => "draw-native-failed",
                Error::State => "draw-state-refused",
                Error::Storage => "draw-storage-unavailable",
                Error::Cleanup => "draw-host-cleanup",
                Error::UncertainSave => "draw-state-refused",
            });
        }
    }
    fn teardown(&mut self) {
        if let Some(r) = self.revoker.take() {
            r.revoke();
            if let Some(page) = self.page.0.upgrade() {
                let mut slot = page.borrow_mut();
                if slot
                    .as_ref()
                    .is_some_and(|x| Rc::ptr_eq(&x.surface, &r.surface))
                {
                    slot.take();
                }
            }
        }
        self.surface = None;
        if let Some(mut d) = self.draft.take() {
            d.dismiss();
        }
        self.host.revoke();
        // Original isolated context cleanup is not yet proven; never send
        // evaluation to a reused numeric context. Quarantine the lease and
        // detach native receiver. This is a release blocker, not a clean ACK.
        let unproved = if let Some(cleanup) = self.host.take_cleanup() {
            let _ = self.host.acknowledge_cleanup(cleanup.epoch, false);
            true
        } else {
            false
        };
        self.gate.retire(self.availability_epoch, unproved);
        self.transport = None;
        self.epoch = None;
        self.state.retire();
    }
    pub fn revoke(&mut self) {
        self.teardown()
    }
    pub fn command(&mut self, command: Command, live: &Live<'_>) -> Result<Option<Ack>> {
        if command.command == Action::Begin {
            if let Some(f) = &self.fixture {
                f.stage("draw-accept-command");
            }
        }
        // Guard before any host lease allocation, native call or store read.
        if !self.authorized() {
            return Err(Error::Disabled);
        }
        if !self.gate.current(self.availability_epoch) || live.checked() != Some(&self.ui_scope) {
            self.fixture_error(Error::Owner);
            self.teardown();
            return Err(Error::Owner);
        }
        // Conservative timestamp immediately before accepting the command.
        // Waiting behind a Poll must never extend this accepted-time budget.
        let accepted_at = Instant::now();
        let action =
            match self.state.accept(command.clone()) {
                Ok(a) => a,
                Err(_) => {
                    self.fixture_error(Error::State);
                    return self
                        .state
                        .refuse(&command)
                        .inspect(|ack| {
                            if let Some(f) = self.fixture.as_ref().filter(|_| {
                                matches!(command.command, Action::Save | Action::Dismiss)
                            }) {
                                f.final_refused(Some(ack), "command-refused");
                            }
                        })
                        .map(Some)
                        .ok_or(Error::State);
                }
            };
        let result = self.command_inner(action, live, accepted_at);
        if let Err(e) = &result {
            self.fixture_error(*e);
            self.teardown();
        }
        result
    }
    fn command_inner(
        &mut self,
        action: Action,
        live: &Live<'_>,
        accepted_at: Instant,
    ) -> Result<Option<Ack>> {
        let ack = |st: &mut State, c| st.complete(c).map(Some).map_err(|_| Error::State);
        match action {
            Action::Begin => {
                if let Some(f) = &self.fixture {
                    f.stage("draw-create-lease");
                }
                let n = live.checked().ok_or(Error::Owner)?;
                let call = self
                    .host
                    .begin(n, Instant::now())
                    .inspect_err(|e| {
                        if let Some(f) = &self.fixture {
                            f.failed_host(*e);
                        }
                    })
                    .map_err(|_| Error::Owner)?;
                let epoch = call.ticket.epoch();
                self.epoch = Some(epoch);
                let revoker = Revoker {
                    lease: self.host.revoker().ok_or(Error::Owner)?,
                    surface: Rc::new(RefCell::new(None)),
                };
                if let Some(f) = &self.fixture {
                    f.stage("draw-bind-page-owner");
                }
                let page = self.page.0.upgrade().ok_or(Error::Owner)?;
                {
                    let mut v = page.borrow_mut();
                    if v.as_ref().is_some_and(|r| !r.revoked()) {
                        return Err(Error::Owner);
                    }
                    *v = Some(revoker.clone());
                }
                self.revoker = Some(revoker.clone());
                if let Some(f) = &self.fixture {
                    f.stage("draw-attach-receiver");
                }
                self.transport = Some(Transport::attach(
                    live.view,
                    revoker,
                    epoch,
                    self.events.clone(),
                )?);
                self.submit(call)?;
                Ok(None)
            }
            Action::Undo => {
                self.live(live)?;
                let s = self.surface.as_ref().ok_or(Error::State)?;
                if s.stroke_count() != Some(self.state.path_count())
                    || !s.undo().map_err(|_| Error::Native)?
                {
                    return Err(Error::State);
                }
                let remaining = s.stroke_count().ok_or(Error::Owner)?;
                self.live(live)?;
                ack(&mut self.state, Completion::Undone { remaining })
            }
            Action::Done => {
                self.live(live)?;
                if self.state.path_count() == 0 {
                    return ack(&mut self.state, Completion::Refused);
                }

                let s = self.surface.take().ok_or(Error::State)?;
                if s.stroke_count() != Some(self.state.path_count()) {
                    return Err(Error::State);
                }
                s.done().map_err(|_| Error::Native)?;
                let paths = s.completed().map_err(|_| Error::Native)?;
                if paths.is_empty() || paths.len() != self.state.path_count() {
                    return Err(Error::State);
                }
                // Synchronous native teardown BEFORE Review; never queue a
                // delayed hide or tell the toolbar the child has vanished early.
                self.intentional_close.set(true);
                let result = s.dismiss();
                self.intentional_close.set(false);
                result.map_err(|_| Error::Native)?;
                if let Some(r) = &self.revoker {
                    r.surface.borrow_mut().take();
                }
                self.live(live)?;
                let o = self
                    .host
                    .owner(live.checked(), Instant::now())
                    .ok_or(Error::Owner)?;
                let d = self.draft.as_mut().ok_or(Error::Storage)?;
                for p in &paths {
                    let style = p.style();
                    d.add(Some(o), style.color, style.width, p.points())
                        .map_err(|_| Error::Storage)?;
                }
                self.live(live)?;
                ack(
                    &mut self.state,
                    Completion::Reviewed {
                        remaining: paths.len(),
                        child_destroyed: true,
                    },
                )
            }
            Action::Save => {
                self.live(live)?;
                if self.surface.is_some() || self.draft.is_none() {
                    return Err(Error::State);
                }
                let request = self.state.pending_save_request().ok_or(Error::State)?;
                match self.host.request_explicit_save(
                    live.checked(),
                    Instant::now(),
                    accepted_at,
                    request,
                ) {
                    Ok(Some(call)) => {
                        self.submit(call)?;
                        Ok(None)
                    }
                    // The same pending toolbar command awaits an already
                    // owned Poll. No Save proof/write has been attempted.
                    Ok(None) => Ok(None),
                    // Any other busy state remains refused; never retry a Save.
                    Err(host::Error::Busy) => {
                        ack(&mut self.state, Completion::Refused).inspect(|ack| {
                            if let Some(f) = &self.fixture {
                                f.final_refused(ack.as_ref(), "save-host-busy");
                            }
                        })
                    }
                    Err(_) => Err(Error::Owner),
                }
            }
            Action::Dismiss => {
                self.live(live)?;
                if let Some(s) = self.surface.take() {
                    s.dismiss().map_err(|_| Error::Native)?;
                }
                if let Some(mut d) = self.draft.take() {
                    d.dismiss();
                }
                let out = ack(
                    &mut self.state,
                    Completion::Dismissed {
                        child_destroyed: true,
                    },
                )?;
                self.teardown();
                Ok(out)
            }
        }
    }
    pub fn poll(&mut self, live: &Live<'_>) -> Result<()> {
        if !self.authorized() {
            return Err(Error::Disabled);
        }
        if self.revoker.is_none() {
            return Ok(());
        }
        let result = (|| {
            if live.checked() != Some(&self.ui_scope) {
                return Err(Error::Owner);
            }
            if let Some(s) = &self.surface {
                if !s.current() {
                    return Err(Error::Owner);
                }
            }
            if let Some(call) = self
                .host
                .poll(live.checked(), Instant::now())
                .inspect_err(|e| {
                    if let Some(f) = &self.fixture {
                        f.failed_host(*e);
                    }
                })
                .map_err(|_| Error::Owner)?
            {
                self.submit(call)?
            }
            Ok(())
        })();
        if let Err(e) = &result {
            self.fixture_error(*e);
            self.teardown();
        }
        result
    }
    pub fn receive(
        &mut self,
        event: Event,
        live: &Live<'_>,
        slot: Option<&PencilSlot<'_>>,
        // Browser must inspect its actual current native and logical owner
        // on every guard invocation; no cache or UI message pumping.
        observe: &mut dyn FnMut() -> Option<NativeSnapshot>,
    ) -> Result<Option<Ack>> {
        if !self.authorized() {
            return Err(Error::Disabled);
        }
        let result = self.receive_inner(event, live, slot, observe);
        if let Err(e) = &result {
            self.fixture_error(*e);
            self.teardown();
        }
        result
    }
    fn receive_inner(
        &mut self,
        event: Event,
        live: &Live<'_>,
        slot: Option<&PencilSlot<'_>>,
        observe: &mut dyn FnMut() -> Option<NativeSnapshot>,
    ) -> Result<Option<Ack>> {
        match event {
            Event::Revoked { epoch } if Some(epoch) == self.epoch => Err(Error::Owner),
            Event::Stroke { epoch, count } if Some(epoch) == self.epoch => {
                self.live(live)?;
                if self
                    .surface
                    .as_ref()
                    .and_then(Surface::stroke_count)
                    .is_none_or(|actual| actual < count)
                {
                    return Err(Error::State);
                }
                self.state.stroke(count).map_err(|_| Error::State)?;
                Ok(None)
            }
            Event::Reply { ticket, response } if Some(ticket.epoch()) == self.epoch => {
                if !self.transport.as_mut().is_some_and(|t| t.received(ticket)) {
                    return Err(Error::Owner);
                }
                match self
                    .host
                    .reply(live.checked(), Instant::now(), ticket, response.as_deref())
                    .inspect_err(|e| {
                        if let Some(f) = &self.fixture {
                            f.failed_host(*e);
                        }
                    })
                    .map_err(|_| Error::Owner)?
                {
                    Progress::Ignored => Ok(None),
                    Progress::Next(call) => {
                        self.submit(call)?;
                        Ok(None)
                    }
                    Progress::SaveAfterPoll { call, request } => {
                        if self.state.pending_save_request() != Some(request)
                            || self.surface.is_some()
                            || self.draft.is_none()
                        {
                            return Err(Error::State);
                        }
                        // Owner, native focus/geometry and the ORIGINAL lease
                        // still have to be live before the fresh Save proof.
                        self.live(live)?;
                        self.submit(call)?;
                        Ok(None)
                    }
                    // The pure host uses Ready for both initial admission
                    // AND successful periodic proof. Only an explicit pending
                    // Begin may allocate a new native surface or draft.
                    Progress::Ready if self.state.pending() != Some(Action::Begin) => {
                        self.live(live)?;
                        Ok(None)
                    }
                    Progress::Ready => {
                        if let Some(f) = &self.fixture {
                            f.stage("draw-confirm-lease");
                        }
                        let owner = self
                            .host
                            .owner(live.checked(), Instant::now())
                            .ok_or(Error::Owner)?;
                        let viewport = owner.viewport;
                        if let Some(f) = &self.fixture {
                            f.stage("draw-open-draft");
                        }
                        let slot = slot.ok_or(Error::Storage)?;
                        if self.fixture.as_ref().is_some_and(|p| !p.matches_slot(slot)) {
                            return Err(Error::Disabled);
                        }
                        let d = slot.begin(owner).map_err(|_| Error::Storage)?;
                        let r = self.revoker.clone().ok_or(Error::Owner)?;
                        let admit = r.clone();
                        let gate = self.gate.clone();
                        let ui_epoch = self.availability_epoch;
                        let notice = r.clone();
                        let emit = self.events.clone();
                        let intentional = self.intentional_close.clone();
                        let epoch = ticket.epoch();
                        if let Some(f) = &self.fixture {
                            f.stage("draw-create-child");
                        }
                        let s = Surface::open(
                            live.view,
                            Some(live.toolbar),
                            live.root,
                            Placement {
                                x: 0,
                                y: 0,
                                width: i32::try_from(viewport.width).map_err(|_| Error::Owner)?,
                                height: i32::try_from(viewport.height).map_err(|_| Error::Owner)?,
                            },
                            viewport,
                            Style {
                                color: Color::Amber,
                                width: Width::Thick,
                            },
                            Rc::new(move || {
                                gate.current(ui_epoch) && admit.paint_current(Instant::now())
                            }),
                            Rc::new(move |n| match n {
                                Notice::Stroke { count, .. } => {
                                    emit(Event::Stroke { epoch, count })
                                }
                                Notice::Revoked if !intentional.get() => {
                                    notice.lease.revoke();
                                    emit(Event::Revoked { epoch });
                                }
                                _ => {}
                            }),
                        )
                        .inspect_err(|e| {
                            if let Some(f) = &self.fixture {
                                f.failed(e.fixture_category());
                            }
                        })
                        .map_err(|_| Error::Native)?;
                        *r.surface.borrow_mut() = Some(s.revoker());
                        self.draft = Some(d);
                        self.surface = Some(s);
                        if let Some(f) = &self.fixture {
                            f.stage("draw-recheck-child-owner");
                        }
                        self.live(live)?;
                        let ack = self
                            .state
                            .complete(Completion::Began)
                            .map_err(|_| Error::State)?;
                        if let Some(f) = &self.fixture {
                            f.stage("draw-child-ready");
                        }
                        Ok(Some(ack))
                    }
                    Progress::SaveReady => {
                        if self.state.pending() != Some(Action::Save) || self.surface.is_some() {
                            return Err(Error::State);
                        }
                        let slot = slot.ok_or_else(|| {
                            if let Some(f) = &self.fixture {
                                f.failed("draw-save-slot-missing");
                            }
                            Error::Storage
                        })?;
                        if self.fixture.as_ref().is_some_and(|p| !p.matches_slot(slot)) {
                            return Err(Error::Disabled);
                        }
                        let initial = observe()
                            .filter(|n| live.check_snapshot(n).is_some() && n == &self.ui_scope);
                        let authorization = self
                            .host
                            .take_save_authorization(initial.as_ref(), Instant::now())
                            .ok_or(Error::Owner)?;
                        let draft = self.draft.as_mut().ok_or_else(|| {
                            if let Some(f) = &self.fixture {
                                f.failed("draw-save-draft-missing");
                            }
                            Error::Storage
                        })?;
                        let gate = &self.gate;
                        let ui_epoch = self.availability_epoch;
                        // Guard invokes an independently fresh Browser snapshot
                        // and native measurement at transaction entry, staged
                        // CAS/rename, and after OS replacement. Never a copied
                        // Owner or queued retry. Product remains false until
                        // original-world cleanup and compositor race proved.
                        // Only the explicitly admitted fixture records bounded
                        // provenance of existing observations and the same minimum
                        // cap. No extra observation or clock read is permitted.
                        let fixture_limit = self
                            .fixture
                            .as_ref()
                            .map(|_| authorization.fixture_expiry_limit());
                        let observed = Cell::new(0u8);
                        let (outcome, denial) = authorization.with_probe_report(
                            || {
                                let native = observe().filter(|n| {
                                    gate.current(ui_epoch) && live.check_snapshot(n).is_some()
                                });
                                let now = Instant::now();
                                if fixture_limit.is_some() {
                                    observed.set(observed.get().saturating_add(1));
                                }
                                (native, now)
                            },
                            |current| slot.save(draft, current),
                        );
                        // This is evidence only. A denied probe never makes a
                        // failed transaction determinate or grants a new Save.
                        if let (Err(error), Some(f)) = (&outcome, &self.fixture) {
                            use host::SaveProbeDenial as D;
                            let category = match (error, denial) {
                                (storage::Error::Storage(_), _) => None,
                                (_, Some(D::Expired)) if fixture_limit.is_some() => {
                                    f.stage(host::fixture_save_probe_stage(observed.get()));
                                    fixture_limit.map(|limit| {
                                        limit.fixture_category(matches!(
                                            error,
                                            storage::Error::Indeterminate
                                        ))
                                    })
                                }
                                (storage::Error::Indeterminate, _) => {
                                    Some("draw-save-indeterminate")
                                }
                                (_, Some(D::Revoked)) => Some("draw-save-probe-revoked"),
                                (_, Some(D::OwnerChanged)) => Some("draw-save-probe-owner-changed"),
                                (_, Some(D::ClockRegressed)) => {
                                    Some("draw-save-probe-clock-regressed")
                                }
                                (_, Some(D::Expired)) => Some("draw-save-probe-expired"),
                                (storage::Error::Unavailable, None) => {
                                    Some("draw-save-slot-unavailable")
                                }
                                (storage::Error::Changed, None) => Some("draw-save-slot-changed"),
                                (storage::Error::Model(drawing::Error::Unavailable), None) => {
                                    Some("draw-save-model-unavailable")
                                }
                                (storage::Error::Model(drawing::Error::Changed), None) => {
                                    Some("draw-save-model-changed")
                                }
                                (storage::Error::Model(drawing::Error::Invalid), None) => {
                                    Some("draw-save-model-invalid")
                                }
                                (storage::Error::Model(drawing::Error::Limit), None) => {
                                    Some("draw-save-model-limit")
                                }
                                (storage::Error::Model(drawing::Error::NotFound), None) => {
                                    Some("draw-save-model-not-found")
                                }
                            };
                            if let Some(category) = category {
                                f.failed(category);
                            }
                        }
                        match outcome {
                            Ok(_) => {
                                if self.revoker.as_ref().is_none_or(Revoker::revoked) {
                                    return Err(Error::UncertainSave);
                                }
                                let out = self
                                    .state
                                    .complete(Completion::Saved)
                                    .map(Some)
                                    .map_err(|_| Error::UncertainSave)?;
                                self.teardown();
                                Ok(out)
                            }
                            // A returned Storage error does not establish that
                            // the prior bytes were verified (e.g. a read or lock
                            // failure before comparison). Preserve the existing
                            // refusal path; possible replacement is separately
                            // represented by Indeterminate.
                            Err(storage::Error::Indeterminate) => Err(Error::UncertainSave),
                            Err(storage::Error::Storage(_)) => {
                                self.live(live)?;
                                self.state
                                    .complete(Completion::Refused)
                                    .map(Some)
                                    .map_err(|_| Error::State)
                                    .inspect(|ack| {
                                        if let Some(f) = &self.fixture {
                                            f.final_refused(ack.as_ref(), "save-storage-refused");
                                        }
                                    })
                            }
                            Err(_) => Err(Error::Storage),
                        }
                    }
                }
            }
            _ => Ok(None), // retired epoch
        }
    }
}
impl Drop for Adapter {
    fn drop(&mut self) {
        self.teardown();
    }
}
