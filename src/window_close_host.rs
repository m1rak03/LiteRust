//! Ordinary close (native X/Alt+F4 and the trusted toolbar X). A review is
//! window-owned and never enumerates, probes, or names tabs from another workspace.
use super::{AppEvent, Browser, LivePage};
use literust_browser::{
    home,
    office_document::OfficeRevision,
    storage,
    window_close::{Decision, Monitor, Reading, Site},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct State {
    monitor: Monitor<Snapshot>,
    held: bool,
    dock_held: bool,
    pages_held: Vec<(u64, u64)>,
    deadline: Option<Instant>,
}
#[derive(PartialEq)]
struct Tab {
    id: u64,
    view: Option<(u64, u64)>,
    probe: Option<Site>,
    downloads: usize,
    printing: bool,
}
#[derive(PartialEq)]
struct Snapshot {
    window: u64,
    workspace: u32,
    active: u64,
    tabs: Vec<Tab>,
    // Only aggregate guard bits on retained views, not their ids or contents.
    retained: bool,
    retained_busy: bool,
    office: Option<OfficeRevision>,
    office_drafts: u8,
    office_busy: bool,
    note: Option<Instant>,
    work: bool,
    evidence: bool,
}
impl Snapshot {
    fn blocked(&self) -> bool {
        self.retained_busy
            || self.office_busy
            || self.note.is_some()
            || self.work
            || self.evidence
            || self.tabs.iter().any(|t| t.printing || t.downloads > 0)
    }
    fn sites(&self) -> Vec<Site> {
        std::iter::once(Site::Toolbar)
            .chain(self.tabs.iter().filter_map(|t| t.probe))
            .collect()
    }
}
// Never disable the browser frame or another window. The caller records which
// child it actually disabled and resolves the very same controller on release.
#[cfg(windows)]
fn input_enabled(view: &super::WebView, window: &tao::window::Window, enable: bool) -> bool {
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::{
        Foundation::HWND,
        UI::{
            Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled},
            WindowsAndMessaging::IsChild,
        },
    };
    use wry::WebViewExtWindows;
    unsafe {
        let mut child = HWND::default();
        let parent = HWND(window.hwnd() as _);
        if view.controller().ParentWindow(&mut child).is_err()
            || child == parent
            || !IsChild(parent, child).as_bool()
        {
            return false;
        }
        if IsWindowEnabled(child).as_bool() == enable {
            return false;
        }
        let _ = EnableWindow(child, enable);
        IsWindowEnabled(child).as_bool() == enable
    }
}
#[cfg(not(windows))]
fn input_enabled(view: &super::WebView, _: &tao::window::Window, enable: bool) -> bool {
    view.set_visible(enable).is_ok()
}
impl Browser {
    #[cfg(windows)]
    pub(super) fn pencil_window_close_clear(&self) -> bool {
        !self.window_close.monitor.active() && !self.window_close.held
    }
    fn window_close_input_guard(&mut self) -> bool {
        #[cfg(windows)]
        self.pencil_boundary();
        if self.window_close.held {
            return true;
        }
        self.window_close.held = true;
        if self.ready {
            self.window_close.dock_held = input_enabled(&self.dock, &self.window, false);
            if !self.window_close.dock_held {
                return false;
            }
        }
        for (&id, p) in &self.pages {
            // A hidden view cannot receive real keyboard/mouse input. Do not
            // inspect or touch retained workspaces or already-hidden panels.
            if p.workspace != self.workspace_id()
                || !p.foreground
                || (self.appearance_open && self.panel.as_deref() != Some("vpn"))
            {
                continue;
            }
            if !input_enabled(&p.view, &self.window, false) {
                return false;
            }
            self.window_close.pages_held.push((id, p.generation));
        }
        true
    }
    fn window_close_snapshot(&self) -> Snapshot {
        let workspace = self.workspace_id();
        let tabs = self
            .data
            .tabs
            .iter()
            .map(|t| {
                let p = self.pages.get(&t.id).filter(|p| p.workspace == workspace);
                let probe = p.and_then(|p| {
                    if !p.allow_internal_navigation.get() || super::valid_web_url(&t.url) {
                        Some(Site::Web(t.id))
                    } else if t.url == storage::NEW_TAB {
                        Some(Site::Home(t.id))
                    } else {
                        None
                    }
                });
                Tab {
                    id: t.id,
                    view: p.map(|p| (p.generation, p.navigation_serial.get())),
                    probe,
                    downloads: p.map_or(0, |p| p.downloads.get()),
                    printing: p.is_some_and(LivePage::printing),
                }
            })
            .collect();
        Snapshot {
            window: self.print_window_instance,
            workspace,
            active: self.active_id(),
            tabs,
            retained: self.pages.values().any(|p| p.workspace != workspace),
            retained_busy: self
                .pages
                .values()
                .any(|p| p.workspace != workspace && p.busy()),
            office: self.office.revision(),
            office_drafts: self.office.draft_count(),
            office_busy: self.office.blocked(),
            note: self.note_save_at,
            work: self.navigation_work.close_busy(),
            evidence: self.page_evidence_host.close_busy(),
        }
    }
    pub(super) fn window_close_dismiss(&mut self) {
        if !self.window_close.monitor.active() && !self.window_close.held {
            return;
        }
        self.window_close.held = false;
        for (id, generation) in self.window_close.pages_held.drain(..) {
            if let Some(p) = self.pages.get(&id).filter(|p| p.generation == generation) {
                let _ = input_enabled(&p.view, &self.window, true);
            }
        }
        if std::mem::take(&mut self.window_close.dock_held) {
            let _ = input_enabled(&self.dock, &self.window, true);
        }
        self.window_close.monitor.reset();
        let had_probe = self.office.cancel_window_close_probe();
        if self.office.take_close_allow(None) || had_probe {
            let _ = self.toolbar.evaluate_script("window.officeUnfreeze?.();");
        }
        self.window_close.deadline = None;
        self.close_requested = false;
        let _ = self
            .toolbar
            .evaluate_script("window.smartCloseDismiss?.();");
    }
    pub(super) fn window_close_request(&mut self) {
        #[cfg(windows)]
        self.pencil_boundary();
        self.smart_close_dismiss();
        let snapshot = self.window_close_snapshot();
        let sites = snapshot.sites();
        let retained = snapshot.retained;
        if let Some(n) = self
            .window_close
            .monitor
            .start(snapshot, sites.iter().copied(), retained)
        {
            if !self.window_close_input_guard() {
                self.window_close_dismiss();
                self.notice(self.ui_language.pick(
                    "Не удалось проверить окно. Оно осталось открытым.",
                    "Could not check this window. It was kept open.",
                ));
                return;
            }
            self.window_close_probe(n, sites);
        }
    }
    fn window_close_probe(&mut self, serial: u64, sites: Vec<Site>) {
        self.window_close.deadline = Some(Instant::now() + Duration::from_secs(2));
        let tr = |ru, en| self.ui_language.pick(ru, en);
        let payload = home::script_json(&serde_json::json!({
            "scope":"window","window":self.print_window_instance.to_string(),"serial":serial.to_string(),
            "title":tr("Перед закрытием окна","Before closing this window"),
            "text":tr("Проверяю вкладки и черновики…","Checking tabs and drafts…"),
            "keep":tr("Оставить","Keep"),"close":tr("Закрыть окно","Close window"),"blocked":true
        }));
        // Modal and inventory read execute in one trusted toolbar JS task. User
        // editing is excluded before the first clean reply, until Keep or closure.
        let toolbar_script=format!("(()=>{{window.smartClosePrompt({payload});return document.querySelector('#smart-close-dialog')?.open?window.windowCloseDrafts?.():null}})()");
        for site in sites {
            let (view, script) = match site {
                Site::Toolbar => (&self.toolbar, toolbar_script.as_str()),
                Site::Web(id) | Site::Home(id) => {
                    let Some(p) = self
                        .pages
                        .get(&id)
                        .filter(|p| p.workspace == self.workspace_id())
                    else {
                        continue;
                    };
                    (
                        &p.view,
                        if matches!(site, Site::Home(_)) {
                            "window.windowCloseHome?.()"
                        } else {
                            "window.__liteRustCloseActivity?.()"
                        },
                    )
                }
            };
            let proxy = self.proxy.clone();
            // Tiny allowlist; no raw reply is forwarded, cached or logged. Only a
            // trusted Home/toolbar may ever certify its own local state clean.
            let _ = view.evaluate_script_with_callback(script, move |s| {
                let reading = match site {
                    Site::Toolbar => match s
                        .parse::<u8>()
                        .ok()
                        .filter(|&n| n < 64 && n.to_string() == s)
                    {
                        Some(0) => Reading::Clean,
                        Some(n) => Reading::Drafts(n),
                        None => Reading::Unknown,
                    },
                    Site::Home(_) if s == r#""clean""# => Reading::Clean,
                    _ if s == r#""edited""# => Reading::Edited,
                    _ => Reading::Unknown,
                };
                let _ = proxy.send_event(AppEvent::WindowCloseReading {
                    serial,
                    site,
                    reading,
                });
            });
        }
    }
    pub(super) fn window_close_reading(&mut self, n: u64, site: Site, r: Reading) {
        if self.window_close.monitor.record(n, site, r) {
            self.window_close_finish(n);
        }
    }
    fn window_close_finish(&mut self, n: u64) {
        let s = self.window_close_snapshot();
        let timeout = self
            .window_close
            .deadline
            .is_some_and(|d| Instant::now() >= d);
        let blocked = s.blocked();
        match self.window_close.monitor.finish(n, &s, blocked, timeout) {
            Decision::Ignore => (),
            Decision::Admit => {
                // A frozen Office probe might fail to call back. Never strand a
                // disabled child or let its eventual response approve a retry.
                self.window_close.deadline = self
                    .office
                    .has_session()
                    .then(|| Instant::now() + Duration::from_secs(3));
                self.persist();
                self.close_requested = true; // existing native guards still run
            }
            Decision::Review => {
                self.window_close.deadline = None;
                let tr = |ru, en| self.ui_language.pick(ru, en);
                let mut rows = Vec::new();
                for (site, r) in self.window_close.monitor.readings() {
                    match site {
                        Site::Toolbar => match r {
                            Reading::Drafts(mask) => {
                                let labels = [
                                    tr("Настройки", "Settings"),
                                    tr("Закладки", "Bookmarks"),
                                    tr("Задача", "Work item"),
                                    tr("Снимок задачи", "Checkpoint"),
                                    tr("Цитаты", "Evidence"),
                                    "VPN",
                                ];
                                for (i, label) in labels.iter().enumerate() {
                                    if mask & (1 << i) != 0 {
                                        rows.push(label.to_string());
                                    }
                                }
                            }
                            Reading::Unknown => rows.push(
                                tr("Черновики панели: неизвестно", "Toolbar drafts: unknown")
                                    .to_owned(),
                            ),
                            _ => (),
                        },
                        Site::Web(id) | Site::Home(id) if r != Reading::Clean => {
                            if let Some(idx) = s.tabs.iter().position(|t| t.id == id) {
                                let reason = if r == Reading::Edited {
                                    tr("были правки", "edits observed")
                                } else {
                                    tr("не проверено", "unknown")
                                };
                                rows.push(format!(
                                    "{} {}: {reason}",
                                    tr("Вкладка", "Tab"),
                                    idx + 1
                                ));
                            }
                        }
                        _ => (),
                    }
                }
                let downloads = s
                    .tabs
                    .iter()
                    .map(|t| t.downloads)
                    .fold(0usize, usize::saturating_add);
                let print = s.tabs.iter().filter(|t| t.printing).count();
                if downloads > 0 {
                    rows.push(format!("{}: {downloads}", tr("Загрузки", "Downloads")))
                }
                if print > 0 {
                    rows.push(format!(
                        "{}: {print}",
                        tr("Печать/сохранение страницы", "Printing/page saves")
                    ))
                }
                if s.office_drafts > 0 {
                    rows.push(format!(
                        "{}: {}",
                        tr("Черновики Office", "Office drafts"),
                        s.office_drafts
                    ))
                }
                if s.office_busy && s.office_drafts == 0 {
                    rows.push(tr("Операция Office", "Office operation").into())
                }
                if s.note.is_some() {
                    rows.push(tr("Сохранение заметок", "Saving notes").into())
                }
                if s.work || s.evidence {
                    rows.push(
                        tr(
                            "Операция с задачей или цитатой",
                            "Work item or evidence operation",
                        )
                        .into(),
                    )
                }
                if s.retained {
                    rows.push(
                        tr(
                            "Открытые страницы других пространств этого окна тоже закроются. Их содержимое не проверялось.",
                            "Live pages kept for other workspaces of this window will also close. They were not inspected.",
                        )
                        .into(),
                    )
                }
                if blocked {
                    rows.push(
                        tr(
                            "Сначала завершите операции или сохраните правки.",
                            "Finish active operations or save edits first.",
                        )
                        .into(),
                    )
                }
                let payload = home::script_json(&serde_json::json!({
                    "scope":"window","window":s.window.to_string(),"serial":n.to_string(),
                    "title":tr("Перед закрытием окна","Before closing this window"),"text":rows.join(" · "),
                    "keep":tr("Оставить","Keep"),"close":tr("Закрыть окно","Close window"),"blocked":blocked
                }));
                if self
                    .toolbar
                    .evaluate_script(&format!("window.smartClosePrompt?.({payload});"))
                    .is_err()
                {
                    self.window_close_dismiss()
                } else if self.smart_close_foreground() {
                    let _ = self.toolbar.focus();
                }
            }
            _ => {
                self.window_close_dismiss();
                self.window_close.deadline = None;
                self.notice(self.ui_language.pick(
                    "Состояние изменилось. Окно оставлено открытым.",
                    "State changed. This window was kept open.",
                ));
            }
        }
    }
    pub(super) fn window_close_decision(&mut self, window: &str, serial: &str, close: bool) {
        let Ok(n) = serial.parse::<u64>() else {
            return;
        };
        if window != self.print_window_instance.to_string()
            || serial != n.to_string()
            || !self.window_close.monitor.accepts_choice(n, close)
        {
            return;
        }
        let snap = self.window_close_snapshot();
        let sites = snap.sites();
        let close = close && self.smart_close_foreground();
        match self.window_close.monitor.choose(n, &snap, close) {
            Decision::Verify => self.window_close_probe(self.window_close.monitor.serial(), sites),
            Decision::Keep => self.window_close_dismiss(),
            _ => (),
        }
    }
    pub(super) fn window_close_admitted(&self) -> Option<u64> {
        if !self.window_close.monitor.active() {
            return None;
        }
        let snapshot = self.window_close_snapshot();
        (!snapshot.blocked() && self.window_close.monitor.admitted(&snapshot))
            .then(|| self.window_close.monitor.serial())
    }
    pub(super) fn window_close_deadline(&self) -> Option<Instant> {
        self.window_close.deadline
    }
    pub(super) fn window_close_poll(&mut self, now: Instant) {
        if !self.window_close.monitor.active() {
            return;
        }
        if !self
            .window_close
            .monitor
            .matches(&self.window_close_snapshot())
        {
            self.window_close_dismiss();
        } else if self.window_close.deadline.is_some_and(|d| d <= now) {
            if self.window_close_admitted().is_some() {
                self.window_close_dismiss();
            } else {
                self.window_close_finish(self.window_close.monitor.serial())
            }
        }
    }
}
