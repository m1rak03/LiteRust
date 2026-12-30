//! Desktop bridge: arm only the nearest deadline; push anonymous counts to owned controls.
//! No page IPC, URLs, navigation, profile writes, notification permissions or periodic wake.
use super::Browser;
use literust_browser::work_reminders::{Gate, Session, View};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(super) struct State {
    pub(super) session: Rc<RefCell<Session>>,
    shown: RefCell<Option<View>>,
    ticket: Cell<u64>,
    deadline: Cell<Option<Instant>>,
}
impl Browser {
    fn reminder_gate(&self) -> Gate {
        if self.private_mode {
            Gate::Private
        } else if self.ready
            && self.smart_close_foreground()
            && !self.close_requested
            && !self.restart_requested
        {
            Gate::Active
        } else {
            Gate::Inactive
        }
    }
    pub(super) fn reminder_deadline(&self) -> Option<Instant> {
        self.work_reminders.deadline.get()
    }
    pub(super) fn sync_work_reminders(&self) {
        if !self.ready {
            return;
        }
        let gate = self.reminder_gate();
        let instant = Instant::now();
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let state = &self.work_reminders;
        let view = state
            .session
            .borrow_mut()
            .view(&self.data.work_items, wall.as_secs(), gate);
        state.deadline.set(
            view.wait_from(wall)
                .and_then(|wait| instant.checked_add(wait)),
        );
        if state.shown.borrow().as_ref() == Some(&view) {
            return;
        }
        let ticket = state.ticket.get().saturating_add(1);
        let payload = serde_json::json!({"available":view.available(),"quiet":view.quiet(),"count":view.count(),"ticket":ticket});
        if self
            .toolbar
            .evaluate_script(&format!("window.workReminderUpdate?.({payload});"))
            .is_ok()
        {
            state.ticket.set(ticket);
            state.shown.replace(Some(view));
        }
    }
    pub(super) fn edit_work_reminders(&self, ticket: u64, quiet: Option<bool>) {
        let gate = self.reminder_gate();
        let state = &self.work_reminders;
        if gate == Gate::Active
            && self.panel.as_deref() == Some("work-center")
            && ticket != 0
            && ticket == state.ticket.get()
        {
            if let Some(shown) = state.shown.borrow().as_ref().filter(|s| s.available()) {
                let mut session = state.session.borrow_mut();
                if let Some(quiet) = quiet {
                    session.set_quiet(quiet);
                } else {
                    session.dismiss(&self.data.work_items, super::unix_seconds(), gate, shown);
                }
            }
        }
        self.sync_work_reminders();
    }
}
