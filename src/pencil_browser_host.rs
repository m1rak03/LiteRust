//! Browser-owned Windows adapter wiring. Product admission remains false;
//! only a hosted, nonce-bound synthetic fixture can exercise this plumbing.
use super::{AppEvent, Browser};
use literust_browser::{
    pencil_adapter::{self as native, Adapter, Event, FixturePermit, Live},
    pencil_adapter_state::{Command, Mode, Model, WindowGate},
    pencil_host::{Gate, NativeSnapshot},
    pencil_profile::{PencilSlot, Scope},
    pencil_surface::{self, Placement},
    profile::ProfileLock,
};
use std::{collections::VecDeque, rc::Rc, time::Instant};
use tao::platform::windows::WindowExtWindows;
use windows::{
    core::Interface,
    Win32::{
        Foundation::{HWND, RECT},
        UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
    },
};
use wry::WebViewExtWindows;

enum Pending {
    Command(Command),
    Event(Event),
}
#[derive(Default)]
pub(super) struct State {
    gate: Rc<WindowGate>,
    epoch: u64,
    scope: Option<NativeSnapshot>,
    adapter: Option<Adapter>,
    fixture: Option<FixturePermit>,
    queue: VecDeque<Pending>,
    blocked: bool,
    last_model: String,
    fixture_acks: Vec<(u64, bool, Mode)>,
}
impl State {
    fn enabled(&self) -> bool {
        native::product_ready() || self.fixture.is_some()
    }
    fn retire(&mut self) {
        if let Some(mut adapter) = self.adapter.take() {
            if let Some(f) = &self.fixture {
                f.fixture_begin_retired();
            }
            if adapter.revoker().is_some() {
                self.blocked = true;
            }
            adapter.revoke();
        }
        self.scope = None;
        self.queue.clear();
    }
    fn enqueue(&mut self, p: Pending) {
        if !self.enabled() || self.blocked {
            return;
        }
        if self.queue.len() >= 128 {
            self.retire();
            self.blocked = true;
            return;
        }
        self.queue.push_back(p);
    }
}
impl Browser {
    pub(super) fn pencil_enable_fixture(
        &self,
        lock: &ProfileLock,
        source: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.pencil_window.borrow_mut().fixture =
            Some(FixturePermit::admit(lock, source).ok_or("pencil fixture scope refused")?);
        Ok(())
    }
    /// Synchronous page-owned revoke first. It also works when a reentrant COM
    /// callback occurs while the mutable window adapter is already borrowed.
    pub(super) fn pencil_boundary(&self) {
        if self.pencil_window.try_borrow().is_ok_and(|s| !s.enabled()) {
            return;
        }
        for page in self.pages.values() {
            page.pencil_owner.revoke();
        }
        if let Ok(mut state) = self.pencil_window.try_borrow_mut() {
            state.retire();
        }
    }
    pub(super) fn pencil_command(&self, c: Command) {
        if let Ok(mut state) = self.pencil_window.try_borrow_mut() {
            state.enqueue(Pending::Command(c));
        }
    }
    pub(super) fn pencil_event(&self, e: Event) {
        if let Ok(mut state) = self.pencil_window.try_borrow_mut() {
            state.enqueue(Pending::Event(e));
        }
    }
    fn pencil_snapshot(&self) -> Option<NativeSnapshot> {
        self.pencil_snapshot_checked().ok()
    }
    /// Same fail-closed admission checks; categorical errors are exposed
    /// only in the explicitly permitted synthetic fixture, never raw data.
    fn pencil_snapshot_checked(&self) -> Result<NativeSnapshot, &'static str> {
        let tab = self.active_id();
        let page = self.pages.get(&tab).ok_or("active-page-missing")?;
        let source = self.current_url();
        if !self.ready || self.initial_page_pending {
            return Err("browser-startup");
        }
        if self.private_mode || self.workspace_id() != 0 {
            return Err("ordinary-workspace");
        }
        if self.data.split.is_some()
            || self.appearance_open
            || self.panel.is_some()
            || self.suggestion_rows != 0
            || self.dock_animation.is_some()
            || self.dock_peek
            || self.dock_expanded
        {
            return Err("layout-or-panel");
        }
        if self.close_requested
            || self.restart_requested
            || !self.window.is_visible()
            || self.window.is_minimized()
            || !self.smart_close_foreground()
        {
            return Err("foreground-window");
        }
        if self.office.blocked()
            || self.page_evidence_host.close_busy()
            || self.navigation_work.close_busy()
            || !self.pencil_window_close_clear()
            || !self.pencil_smart_close_clear()
        {
            return Err("modal-or-other-work");
        }
        if !self.data.browser_settings.history_enabled {
            return Err("history-disabled");
        }
        if page.workspace != 0
            || !page.foreground
            || !self.is_visible_tab(tab)
            || page.busy()
            || page.loading
            || page.allow_internal_navigation.get()
        {
            return Err("page-not-quiescent");
        }
        if page._history_observer.is_none() || page._history_source.is_none() {
            return Err("history-observers-missing");
        }
        if !literust_browser::security::safe_top_level_navigation(source)
            || !super::storage::valid_web_url(source)
            || source.contains(['?', '#', '\\'])
            || url::Url::parse(source)
                .map_err(|_| "source-canonical")?
                .as_str()
                != source
        {
            return Err("source-canonical");
        }
        if !page
            .history
            .try_borrow()
            .map_err(|_| "history-borrowed")?
            .verified_scroll_source(source)
        {
            return Err("history-document-unverified");
        }
        let view_url = page.view.url().map_err(|_| "page-source-unavailable")?;
        if source != view_url {
            return Err("page-source-mismatch");
        }
        if self
            .toolbar
            .url()
            .map_err(|_| "toolbar-source-unavailable")?
            .as_str()
            != "about:blank"
        {
            return Err("toolbar-source-mismatch");
        }
        let root = HWND(self.window.hwnd() as _);
        let controller = page.view.controller();
        let mut parent = HWND::default();
        let mut toolbar = HWND::default();
        let mut dock = HWND::default();
        unsafe {
            controller
                .ParentWindow(&mut parent)
                .map_err(|_| "page-parent-unavailable")?;
            self.toolbar
                .controller()
                .ParentWindow(&mut toolbar)
                .map_err(|_| "toolbar-parent-unavailable")?;
            self.dock
                .controller()
                .ParentWindow(&mut dock)
                .map_err(|_| "dock-parent-unavailable")?;
            let own = |p: HWND| {
                let mut pid = 0;
                !p.is_invalid()
                    && GetWindowThreadProcessId(p, Some(&mut pid)) != 0
                    && pid == std::process::id()
                    && GetParent(p).ok() == Some(root)
                    && GetAncestor(p, GA_ROOT) == root
                    && IsWindowVisible(p).as_bool()
                    && IsWindowEnabled(p).as_bool()
            };
            if parent == toolbar
                || parent == dock
                || toolbar == dock
                || !own(parent)
                || !own(toolbar)
                || !own(dock)
            {
                return Err("native-child-ownership-or-visibility");
            }
            if !(super::windows_platform::has_page_focus(&page.view)
                || super::windows_platform::has_page_focus(&self.toolbar))
            {
                return Err("native-page-toolbar-focus");
            }
            let mut r = RECT::default();
            GetClientRect(parent, &mut r).map_err(|_| "native-client-rect")?;
            let v = pencil_surface::observe_viewport(
                &page.view,
                root,
                Placement {
                    x: 0,
                    y: 0,
                    width: r.right - r.left,
                    height: r.bottom - r.top,
                },
                0,
                0,
            )
            .map_err(|_| "native-viewport-dpi-zoom")?;
            let mut pr = RECT::default();
            let mut tr = RECT::default();
            let mut dr = RECT::default();
            GetWindowRect(parent, &mut pr).map_err(|_| "native-page-screen-rect")?;
            GetWindowRect(toolbar, &mut tr).map_err(|_| "native-toolbar-screen-rect")?;
            GetWindowRect(dock, &mut dr).map_err(|_| "native-dock-screen-rect")?;
            let overlap = |a: RECT, b: RECT| {
                a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
            };
            if overlap(pr, tr) || overlap(pr, dr) {
                return Err("native-child-overlap");
            }
            Ok(NativeSnapshot {
                window: self.print_window_instance,
                workspace: 0,
                tab,
                generation: page.generation,
                navigation: page.navigation_serial.get(),
                root: root.0 as u64,
                controller: controller.as_raw() as u64,
                parent: parent.0 as u64,
                pid: std::process::id(),
                source: source.to_owned(),
                current_url: source.to_owned(),
                view_url,
                left: v.left,
                top: v.top,
                width: v.width,
                height: v.height,
                dpi: v.dpi,
                zoom_bp: v.zoom_bp,
                gate: Gate {
                    ready: true,
                    ordinary: true,
                    history_enabled: true,
                    history_verified: true,
                    visible: true,
                    foreground: true,
                    exact_native_owner: true,
                    allowed_focus: true,
                    layout_clear: true,
                    not_loading: true,
                    not_modal: true,
                    single: true,
                    not_closing: true,
                },
            })
        }
    }
    pub(super) fn pencil_toolbar_model(&self) -> Option<Model> {
        let state = self.pencil_window.try_borrow().ok()?;
        if !state.enabled() || state.blocked {
            return None;
        }
        let snapshot = self.pencil_snapshot()?;
        let page = self.pages.get(&snapshot.tab)?;
        state.adapter.as_ref()?.toolbar(&Live {
            view: &page.view,
            toolbar: &self.toolbar,
            root: HWND(self.window.hwnd() as _),
            snapshot: &snapshot,
        })
    }
    pub(super) fn pencil_fixture_snapshot(&self) -> Result<NativeSnapshot, &'static str> {
        self.pencil_window
            .try_borrow()
            .map_err(|_| "window-pencil-borrowed")?
            .fixture
            .as_ref()
            .ok_or("fixture-permit-missing")?;
        self.pencil_snapshot_checked()
    }
    pub(super) fn pencil_fixture_model_wait(&self, n: &NativeSnapshot) -> &'static str {
        let Ok(state) = self.pencil_window.try_borrow() else {
            return "window-pencil-borrowed";
        };
        if state.fixture.is_none() {
            return "fixture-permit-missing";
        }
        if state.blocked {
            return "adapter-blocked";
        }
        if state.scope.as_ref() != Some(n) {
            return "adapter-scope-not-bound";
        }
        if state.adapter.is_none() {
            return "adapter-uncreated";
        }
        "adapter-native-recheck"
    }
    pub(super) fn pencil_fixture_acks(&self) -> Option<Vec<(u64, bool, Mode)>> {
        let state = self.pencil_window.try_borrow().ok()?;
        state.fixture.as_ref()?;
        Some(state.fixture_acks.clone())
    }
    pub(super) fn pencil_fixture_begin_trace(&self) -> Option<(&'static str, &'static str)> {
        let state = self.pencil_window.try_borrow().ok()?;
        Some(state.fixture.as_ref()?.fixture_begin_trace())
    }
    pub(super) fn pencil_fixture_final_refusal(&self) -> Option<&'static str> {
        let state = self.pencil_window.try_borrow().ok()?;
        state.fixture.as_ref()?.fixture_final_refusal()
    }
    pub(super) fn pencil_fixture_count(&self) -> Option<usize> {
        let state = self.pencil_window.try_borrow().ok()?;
        state.fixture.as_ref()?;
        state.adapter.as_ref()?.fixture_path_count()
    }
    pub(super) fn pencil_fixture_surface(&self) -> Option<HWND> {
        let state = self.pencil_window.try_borrow().ok()?;
        state.fixture.as_ref()?;
        state.adapter.as_ref()?.fixture_surface()
    }
    pub(super) fn pencil_deadline(&self) -> Option<Instant> {
        self.pencil_window
            .try_borrow()
            .ok()?
            .adapter
            .as_ref()?
            .deadline()
    }
    pub(super) fn pencil_process(&self, lock: Option<&ProfileLock>) {
        if self.pencil_window.try_borrow().is_ok_and(|s| !s.enabled()) {
            return;
        }
        let snapshot = self.pencil_snapshot();
        let (acks, refresh, uncertain) = {
            let Ok(mut state) = self.pencil_window.try_borrow_mut() else {
                return;
            };
            let mut acks = Vec::new();
            let mut uncertain = false;
            if state.scope.as_ref() != snapshot.as_ref() {
                state.retire();
            }
            if let Some(snapshot) = snapshot.as_ref().filter(|_| !state.blocked) {
                let Some(page) = self.pages.get(&snapshot.tab) else {
                    return;
                };
                let live = Live {
                    view: &page.view,
                    toolbar: &self.toolbar,
                    root: HWND(self.window.hwnd() as _),
                    snapshot,
                };
                if state.adapter.is_none() {
                    let Some(epoch) = state.epoch.checked_add(1).filter(|v| *v < (1 << 53)) else {
                        state.blocked = true;
                        return;
                    };
                    state.epoch = epoch;
                    let proxy = self.proxy.clone();
                    let token = format!(
                        "{}:{}:{}:{}",
                        snapshot.window, snapshot.tab, snapshot.generation, epoch
                    );
                    match Adapter::new(
                        token,
                        epoch,
                        snapshot.clone(),
                        state.gate.clone(),
                        page.pencil_owner.weak(),
                        state.fixture.clone(),
                        Rc::new(move |event| {
                            let _ = proxy.send_event(AppEvent::PencilEvent(event));
                        }),
                    ) {
                        Ok(adapter) => {
                            state.adapter = Some(adapter);
                            state.scope = Some(snapshot.clone());
                        }
                        Err(_) => state.blocked = true,
                    }
                }
                let slot = lock.and_then(|l| PencilSlot::new(Scope::Profile(l)).ok());
                while let Some(pending) = state.queue.pop_front() {
                    let Some(adapter) = state.adapter.as_mut() else {
                        break;
                    };
                    let result = match pending {
                        Pending::Command(c) => adapter.command(c, &live),
                        Pending::Event(e) => {
                            adapter.receive(e, &live, slot.as_ref(), &mut || self.pencil_snapshot())
                        }
                    };
                    match result {
                        Ok(Some(ack)) => acks.push(ack),
                        Ok(None) => {}
                        Err(e) => {
                            uncertain = e == native::Error::UncertainSave;
                            state.retire();
                            state.blocked = true;
                            break;
                        }
                    }
                }
                if let Some(a) = state.adapter.as_mut() {
                    if a.poll(&live).is_err() {
                        state.retire();
                        state.blocked = true;
                    }
                }
                if state
                    .adapter
                    .as_ref()
                    .is_some_and(|a| a.toolbar(&live).is_none())
                {
                    state.retire();
                    state.blocked = true;
                }
            } else {
                state.retire();
            }
            let model = state.adapter.as_ref().and_then(|a| {
                let n = snapshot.as_ref()?;
                let p = self.pages.get(&n.tab)?;
                a.toolbar(&Live {
                    view: &p.view,
                    toolbar: &self.toolbar,
                    root: HWND(self.window.hwnd() as _),
                    snapshot: n,
                })
            });
            if state.fixture.is_some() {
                for ack in &acks {
                    if state.fixture_acks.len() < 16 {
                        state
                            .fixture_acks
                            .push((ack.request, ack.ok, ack.model.mode));
                    }
                }
            }
            let payload = serde_json::to_string(&model).unwrap_or_default();
            let refresh = state.last_model != payload;
            state.last_model = payload;
            (acks, refresh, uncertain)
        };
        for ack in acks {
            let json = literust_browser::home::script_json(&ack);
            let _ = self
                .toolbar
                .evaluate_script(&format!("window.pencilToolbarAck?.({json});"));
        }
        if uncertain {
            self.notice(self.ui_language.pick(
                "Результат записи рисунка не подтверждён. Повтор заблокирован.",
                "Drawing save outcome is uncertain. Retry blocked.",
            ));
        }
        if refresh {
            self.sync_toolbar();
        }
    }
}
