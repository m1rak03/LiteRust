//! Window-owned adapter; all mutations happen on the event loop thread.
use super::{AppEvent, Browser, LivePage, Tab};
use literust_browser::{
    diagnostics, home,
    smart_close::{self, Choice, Document, Form, Guards, Outcome, Scope, Target, Ticket},
    storage,
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct State {
    controller: smart_close::Controller,
    pending: Option<Pending>,
    epoch: u64,
}

#[derive(Clone, Copy)]
struct Pending {
    ticket: Ticket,
    document: Document,
    deadline: Option<Instant>,
}

impl Browser {
    #[cfg(windows)]
    pub(super) fn pencil_smart_close_clear(&self) -> bool {
        self.smart_close.pending.is_none()
    }
    pub(super) fn smart_close_foreground(&self) -> bool {
        #[cfg(windows)]
        {
            super::windows_platform::is_foreground_window(&self.window)
        }
        #[cfg(not(windows))]
        {
            self.window.is_focused()
        }
    }

    pub(super) fn smart_close_dismiss(&mut self) {
        self.window_close_dismiss();
        self.smart_close.controller.invalidate();
        if self.smart_close.pending.take().is_some() {
            self.smart_close.epoch = self.smart_close.epoch.saturating_add(1);
            let _ = self
                .toolbar
                .evaluate_script("window.smartCloseDismiss?.();");
        }
    }

    fn smart_close_target(&self, id: u64) -> Option<Target> {
        let tab = self.data.tabs.iter().find(|tab| tab.id == id)?;
        let page = self.pages.get(&id);
        if page.is_some_and(|p| p.workspace != self.workspace_id()) || self.close_requested {
            return None;
        }
        let last = self.data.tabs.len() == 1;
        let guards = Guards {
            download: if last {
                self.pages.values().any(|p| p.downloads.get() > 0)
            } else {
                page.is_some_and(|p| p.downloads.get() > 0)
            },
            print: if last {
                self.pages.values().any(LivePage::printing)
            } else {
                page.is_some_and(LivePage::printing)
            },
            office: (last || tab.url == storage::OFFICE) && self.office.blocked(),
        };
        Some(Target {
            document: Document {
                window: self.print_window_instance,
                workspace: self.workspace_id(),
                tab: id,
                view: page.map(|p| (p.generation, p.navigation_serial.get())),
                context_epoch: self.smart_close.epoch,
            },
            // close_tab_now always keeps the window, even for the last tab.
            scope: Scope::OneTab,
            guards,
        })
    }

    pub(super) fn smart_close_request(&mut self, index: usize, id: Option<u64>) {
        if !self.tab_selection_matches(index, id) {
            return;
        }
        self.smart_close_dismiss();
        let id = self.data.tabs[index].id;
        let Some(target) = self.smart_close_target(id) else {
            return;
        };
        // Only an external, live WebView needs the web-document probe. Keep the
        // existing local service/Office protocol; non-live tabs have no web draft.
        let external = self.pages.get(&id).is_some_and(|page| {
            super::valid_web_url(&self.data.tabs[index].url)
                || !page.allow_internal_navigation.get()
        });
        if !external {
            self.close_tab_now(index, Some(id));
            return;
        }
        if target.guards != Guards::default() {
            self.smart_close_blocked(target.guards);
            return;
        }
        if !self.smart_close_foreground() {
            return;
        }
        let Outcome::Probe(ticket) = self.smart_close.controller.begin(target) else {
            return;
        };
        self.smart_close.pending = Some(Pending {
            ticket,
            document: target.document,
            deadline: Some(Instant::now() + Duration::from_secs(2)),
        });
        let proxy = self.proxy.clone();
        let Some(page) = self.pages.get(&id) else {
            self.smart_close_dismiss();
            return;
        };
        let result = page.view.evaluate_script_with_callback(
            "window.__liteRustCloseActivity?.()",
            move |reply| {
                // Never pass web-originated strings into an event, log, or store.
                let _ = proxy.send_event(AppEvent::SmartCloseAssessed {
                    ticket,
                    form: Form::from_web_reply(&reply),
                });
            },
        );
        if result.is_err() {
            self.smart_close_assessed(ticket, Form::Unknown);
        }
    }

    pub(super) fn smart_close_assessed(&mut self, ticket: Ticket, form: Form) {
        let Some(pending) = self
            .smart_close
            .pending
            .filter(|p| p.ticket == ticket && p.deadline.is_some())
        else {
            return;
        };
        let now = self
            .smart_close_target(pending.document.tab)
            .filter(|_| self.smart_close_foreground());
        let form = if pending
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            Form::Unknown
        } else {
            form
        };
        match self.smart_close.controller.assessed(ticket, now, form) {
            Outcome::Prompt(_, form) => {
                let Some(p) = self.smart_close.pending.as_mut() else {
                    return;
                };
                p.deadline = None;
                let mut title = self
                    .data
                    .tabs
                    .iter()
                    .find(|tab| tab.id == pending.document.tab)
                    .map(|tab| tab.title.chars().take(160).collect::<String>())
                    .unwrap_or_default();
                if title.trim().is_empty() {
                    title = self.ui_language.pick("Вкладка", "Tab").to_owned();
                }
                let text = match form {
                    Form::Edited => self.ui_language.pick(
                        "На странице вводили данные. Закрыть только эту вкладку?",
                        "Data was entered on this page. Close only this tab?",
                    ),
                    _ => self.ui_language.pick(
                        "Не удалось проверить несохранённые данные. Закрыть только эту вкладку?",
                        "Unsaved changes could not be checked. Close only this tab?",
                    ),
                };
                let payload = home::script_json(&serde_json::json!({
                    "window":pending.document.window.to_string(), "serial":ticket.serial().to_string(), "title":title,
                    "text":text,"keep":self.ui_language.pick("Оставить","Keep"),
                    "close":self.ui_language.pick("Закрыть вкладку","Close tab"),
                }));
                if self
                    .toolbar
                    .evaluate_script(&format!("window.smartClosePrompt?.({payload});"))
                    .is_err()
                {
                    self.smart_close_dismiss();
                } else {
                    let _ = self.toolbar.focus();
                }
            }
            Outcome::Blocked(guards) => {
                self.smart_close_dismiss();
                self.smart_close_blocked(guards);
            }
            // Web replies cannot yield HostClean, even with malformed JS output.
            _ => self.smart_close_dismiss(),
        }
    }

    pub(super) fn smart_close_decision(&mut self, window: &str, serial: &str, close: bool) {
        // IDs cross JS as canonical decimal strings, preserving all u64 bits.
        fn id(s: &str) -> Option<u64> {
            if s.is_empty() || s.len() > 20 {
                return None;
            }
            let n = s.parse::<u64>().ok()?;
            (n.to_string() == s).then_some(n)
        }
        let Some((window, serial)) = id(window).zip(id(serial)) else {
            return;
        };
        let Some(ticket) = self
            .smart_close
            .controller
            .pending_ui_ticket(window, serial)
        else {
            return;
        };
        let Some(pending) = self.smart_close.pending.filter(|p| p.ticket == ticket) else {
            return;
        };
        let target = self
            .smart_close_target(pending.document.tab)
            .filter(|_| self.smart_close_foreground());
        let result = self.smart_close.controller.decide(
            ticket,
            target,
            if close {
                Choice::CloseThisTab
            } else {
                Choice::Keep
            },
        );
        // decide consumed the ticket. Check immediately before mutation, with
        // no intervening WebView calls (even dialog-dismiss script execution).
        match result {
            Outcome::CloseSingle(document) => {
                if self
                    .smart_close_target(document.tab)
                    .is_some_and(|current| {
                        current.document == document && current.guards == Guards::default()
                    })
                {
                    if let Some(index) =
                        self.data.tabs.iter().position(|tab| tab.id == document.tab)
                    {
                        self.close_tab_now(index, Some(document.tab));
                    }
                }
                self.smart_close_dismiss();
            }
            Outcome::Blocked(guards) => {
                self.smart_close_dismiss();
                self.smart_close_blocked(guards);
            }
            _ => self.smart_close_dismiss(),
        }
    }

    fn smart_close_blocked(&self, guards: Guards) {
        if guards.office {
            self.notice(self.ui_language.pick(
                "Сохраните или отмените правки в офисном центре перед закрытием.",
                "Save or discard Office edits before closing.",
            ));
        } else {
            self.notice_localized("Завершите печать или загрузку перед закрытием вкладки.");
        }
    }

    pub(super) fn smart_close_deadline(&self) -> Option<Instant> {
        self.smart_close.pending.and_then(|p| p.deadline)
    }

    pub(super) fn poll_smart_close(&mut self, now: Instant) {
        let Some(pending) = self.smart_close.pending else {
            return;
        };
        // Dismiss immediately for a replaced WebView/document/scope or a lost
        // window, not merely when the user later clicks an obsolete dialog.
        if !self.smart_close_foreground()
            || self
                .smart_close_target(pending.document.tab)
                .is_none_or(|target| target.document != pending.document)
        {
            self.smart_close_dismiss();
        } else if pending.deadline.is_some_and(|deadline| deadline <= now) {
            self.smart_close_assessed(pending.ticket, Form::Unknown);
        }
    }

    /// Existing close mutation path. Only after user action/preflight, and with
    /// the final native guards still intact; no generic queued CloseTab replay.
    fn close_tab_now(&mut self, index: usize, tab_id: Option<u64>) {
        if !self.tab_selection_matches(index, tab_id) {
            return;
        }
        if self.office.blocked()
            && (self.data.tabs[index].url == storage::OFFICE || self.data.tabs.len() == 1)
        {
            self.notice(self.ui_language.pick(
                "Сохраните или отмените правки в офисном центре перед закрытием.",
                "Save or discard Office edits before closing.",
            ));
            return;
        }
        let closed_id = self.data.tabs[index].id;
        let office_tab = self.data.tabs[index].url == storage::OFFICE;
        if office_tab && self.office.has_session() && !self.office.take_close_allow(Some(closed_id))
        {
            self.office_probe_close(Some(closed_id));
            return;
        }
        // Keep the legacy window-wide safeguards on the last tab,
        // even though a single-tab close now keeps the parent window.
        let busy = if self.data.tabs.len() == 1 {
            self.pages.values().any(LivePage::busy)
        } else {
            self.pages.get(&closed_id).is_some_and(LivePage::busy)
        };
        if busy {
            let _ = self.toolbar.evaluate_script("window.officeUnfreeze?.();");
            self.notice_localized("Завершите печать или загрузку перед закрытием вкладки.");
            return;
        }
        if office_tab {
            self.office_reset();
        }
        let split_peer = self
            .data
            .split
            .and_then(|split| split.pane(closed_id).map(|pane| split.tab(pane.other())));
        if split_peer.is_some() {
            self.data.split = None;
        }
        let closed_active = index == self.data.active;
        let closed_tabs = self.closed_tabs.entry(self.workspace_id()).or_default();
        closed_tabs.push(self.data.tabs[index].url.clone());
        if closed_tabs.len() > 25 {
            closed_tabs.remove(0);
        }
        self.pages.remove(&closed_id);
        self.fresh_history_tabs.remove(&closed_id);
        self.data.tabs.remove(index);
        if self.data.tabs.is_empty() {
            let mut tab = Tab::new();
            tab.id = self.next_tab_id;
            self.next_tab_id = self.next_tab_id.saturating_add(1);
            self.data.tabs.push(tab);
            self.data.active = 0;
            self.data.tab_groups = Default::default();
            // A tab confirmation must never authorize closing the window
            // (which may also own retained pages in other workspaces).
            super::note_diagnostic(diagnostics::Event::TabClosed);
            self.show_active();
            self.persist();
            return;
        } else if closed_active {
            self.data.active = index.min(self.data.tabs.len() - 1);
        } else if index < self.data.active {
            self.data.active -= 1;
        }
        if let Some(peer) = split_peer {
            if let Some(active) = self.data.tabs.iter().position(|tab| tab.id == peer) {
                self.data.active = active;
            }
        }
        self.data
            .tab_groups
            .organize(&mut self.data.tabs, &mut self.data.active);
        super::note_diagnostic(diagnostics::Event::TabClosed);
        self.show_active();
        self.persist();
    }
}
