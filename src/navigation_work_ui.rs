//! Privileged work-center bridge. User edits are committed against the current
//! assembled multi-window profile before any live shared state is published.
use super::{window_snapshot, AppEvent, Browser};
use literust_browser::{
    checkpoint_scroll::{self, Batch, Target, Ticket},
    goal_session,
    home::script_json,
    storage::{self, PendingHistoryClear},
    task_checkpoint::{CheckpointSource, TaskCheckpoints},
    window_session::WindowSession,
    work_center::{self, CheckpointMutation, WorkMutation},
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct State {
    preview: RefCell<(String, u64)>,
    last_payload: RefCell<String>,
    pending: Option<Edit>,
    restore: Option<(u64, String, bool)>,
    pub(super) copy: RefCell<super::checkpoint_copy_host::State>,
    next_capture: u64,
}
impl State {
    pub(super) fn close_busy(&self) -> bool {
        self.pending.is_some() || self.restore.is_some()
    }
}
struct SaveCapture {
    context: String,
    preview: String,
    why: String,
    notes: String,
    deadline: Instant,
    batch: Batch,
}
enum Edit {
    Goal {
        request: u64,
        context_key: String,
        edit: goal_session::Edit,
    },
    Work {
        request: u64,
        mutation: WorkMutation,
    },
    Checkpoint {
        request: u64,
        mutation: CheckpointMutation,
        context_key: String,
    },
    Capture {
        request: u64,
        capture: SaveCapture,
    },
    Observe {
        id: u64,
        tab_index: usize,
        target: Target,
    },
}

impl Browser {
    fn work_context(&self) -> String {
        format!("{}:{}", self.print_window_instance, self.workspace_id())
    }
    pub(super) fn work_available(&self) -> bool {
        !self.private_mode && self.panel.as_deref() == Some("work-center")
    }
    fn checkpoint_session(&self) -> WindowSession {
        let mut session = self.session();
        // A live page's stored scroll can be out of date; never claim it
        // observed unless the host has captured it for this exact document.
        for tab in &mut session.tabs {
            if self.pages.contains_key(&tab.id) {
                tab.scroll_position = None;
            }
        }
        session
    }
    fn checkpoint_preview(&self, now: u64) -> (Option<serde_json::Value>, Option<String>) {
        if self.private_mode {
            return (None, None);
        }
        let session = self.checkpoint_session();
        let mut preview = TaskCheckpoints::default();
        if preview
            .save(CheckpointSource::from(&session), "preview", "", now.max(1))
            .is_err()
        {
            return (None, None);
        }
        let Some(checkpoint) = preview.entries().first() else {
            return (None, None);
        };
        let tabs: Vec<_> = checkpoint
            .tabs
            .iter()
            .map(|t| {
                serde_json::json!({
                    "url":t.url,"title":t.title,"address_shortened":t.address_shortened,
                    "scroll_available":t.scroll_position.is_some()
                })
            })
            .collect();
        let live: Vec<_> = session
            .tabs
            .iter()
            .map(|t| {
                (
                    t.id,
                    self.pages.get(&t.id).map(|p| {
                        #[cfg(windows)]
                        let ready = p._history_observer.is_some()
                            && p._history_source.is_some()
                            && p.history
                                .try_borrow()
                                .is_ok_and(|runtime| runtime.verified_scroll_source(&t.url));
                        #[cfg(not(windows))]
                        let ready = false;
                        (
                            p.workspace,
                            p.generation,
                            p.navigation_serial.get(),
                            p.loading,
                            p.allow_internal_navigation.get(),
                            p.pending_html_navigation.get(),
                            ready,
                        )
                    }),
                )
            })
            .collect();
        // Includes only sanitized detached metadata and controller identity,
        // not the original omitted address or form content.
        let fingerprint = serde_json::json!([
            &tabs,
            checkpoint.active,
            &checkpoint.groups,
            &checkpoint.split,
            &checkpoint.tabs,
            live
        ])
        .to_string();
        let mut cache = self.navigation_work.preview.borrow_mut();
        if cache.0 != fingerprint {
            cache.0 = fingerprint;
            cache.1 = cache.1.saturating_add(1);
        }
        (
            Some(serde_json::Value::Array(tabs)),
            Some(cache.1.to_string()),
        )
    }
    pub(super) fn sync_work_center(&self) {
        if self.panel.as_deref() != Some("work-center") {
            self.navigation_work.last_payload.borrow_mut().clear();
            return;
        }
        let now = super::unix_seconds();
        let (preview, key) = self.checkpoint_preview(now);
        let state = if self.private_mode {
            serde_json::json!({"private_mode":true,"items":[],"entries":[],"now":now})
        } else {
            let active = work_center::page_source(&self.data.tabs, self.data.active);
            serde_json::json!({
                "private_mode":false,"items":self.data.work_items.entries(),
                "entries":self.data.task_checkpoints.entries().iter().filter(|c|c.visible_in(self.workspace_id())).collect::<Vec<_>>(), "now":now,
                "context_key":self.work_context(),"preview_key":key,"active_tabs":preview,
                "active_url":active.as_ref().map(|s| &s.url),
                "active_title":active.as_ref().map(|s| &s.title),
                "active_address_shortened":active.as_ref().map(|s| s.shortened)
            })
        };
        let mut state = state;
        if !self.private_mode {
            state["goal_edit"] = serde_json::json!(goal_session::edit_view(&self.data));
            state["annotations"] =
                serde_json::json!(goal_session::annotations(&self.data, self.workspace_id()));
        }
        let copy_nonce = self.copy_enrich(&mut state);
        let payload = script_json(&state);
        let mut previous = self.navigation_work.last_payload.borrow_mut();
        if *previous != payload
            && self
                .toolbar
                .evaluate_script(&format!("window.workCenterUpdate?.({payload});"))
                .is_ok()
        {
            *previous = payload;
            if let Some(nonce) = copy_nonce {
                self.copy_published(nonce);
            }
        }
    }
    fn work_ack(&self, kind: &str, request: u64, ok: bool, error: Option<&str>) {
        let payload = script_json(&serde_json::json!({"request":request,"ok":ok,"error":error}));
        let callback = if kind == "checkpoint" {
            "checkpointAck"
        } else {
            "workItemsAck"
        };
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.{callback}?.({payload});"));
    }
    fn unavailable_work(&self) -> &'static str {
        self.ui_language.pick(
            "Действие недоступно или окно изменилось.",
            "Action unavailable or window changed.",
        )
    }
    fn valid_request(request: u64) -> bool {
        request > 0 && request < (1 << 53)
    }
    pub(super) fn queue_work_mutation(&mut self, request: u64, mutation: WorkMutation) {
        if !self.work_available()
            || !Self::valid_request(request)
            || self.navigation_work.pending.is_some()
        {
            self.work_ack("work", request, false, Some(self.unavailable_work()));
            return;
        }
        self.navigation_work.pending = Some(Edit::Work { request, mutation });
    }
    pub(super) fn queue_goal_edit(
        &mut self,
        request: u64,
        context_key: String,
        edit: goal_session::Edit,
    ) {
        if !self.work_available()
            || !Self::valid_request(request)
            || self.work_context() != context_key
            || self.close_requested
            || self.restart_requested
            || self.navigation_work.pending.is_some()
        {
            self.work_ack("work", request, false, Some(self.unavailable_work()));
            return;
        }
        self.navigation_work.pending = Some(Edit::Goal {
            request,
            context_key,
            edit,
        });
    }
    fn scroll_target(&self, capture: u64, tab_id: u64, native_source: bool) -> Option<Target> {
        if !self.work_available() || self.close_requested || self.restart_requested {
            return None;
        }
        #[cfg(not(windows))]
        {
            let _ = (capture, tab_id, native_source);
            // No synchronous native top-level identity observer on this backend.
            None
        }
        #[cfg(windows)]
        {
            let tab = self.data.tabs.iter().find(|t| t.id == tab_id)?;
            let page = self.pages.get(&tab_id)?;
            if page.workspace != self.workspace_id()
                || page.loading
                || page.allow_internal_navigation.get()
                || page.pending_html_navigation.get()
                || page._history_observer.is_none()
                || page._history_source.is_none()
            {
                return None;
            }
            let target = Target::new(
                Ticket {
                    capture,
                    window: self.print_window_instance,
                    workspace: self.workspace_id(),
                    tab: tab_id,
                    generation: page.generation,
                    navigation: page.navigation_serial.get(),
                },
                &tab.url,
            )?;
            // Source is read natively. Do not evaluate a script on a page whose
            // readiness/source is merely inferred from the tab strip.
            if native_source && !page.view.url().is_ok_and(|url| url == tab.url)
                || page.navigation_serial.get() != target.ticket.navigation
                || !page
                    .history
                    .try_borrow()
                    .ok()?
                    .verified_scroll_source(&tab.url)
            {
                return None;
            }
            Some(target)
        }
    }

    fn capture_preview_matches(&self, save: &SaveCapture) -> bool {
        if !self.work_available()
            || self.close_requested
            || self.restart_requested
            || self.work_context() != save.context
        {
            return false;
        }
        let (preview, key) = self.checkpoint_preview(super::unix_seconds());
        preview.is_some() && key.as_deref() == Some(&save.preview)
    }
    fn capture_positions(
        &self,
        save: &SaveCapture,
        native_source: bool,
    ) -> Option<Vec<(u64, [i32; 2])>> {
        if !self.capture_preview_matches(save) {
            return None;
        }
        let positions = save.batch.positions(|target| {
            self.scroll_target(target.ticket.capture, target.ticket.tab, native_source)
        })?;
        // A later native getter may pump another controller's events. The
        // final pass uses synchronous owner tokens/known committed source,
        // not another sequence of potentially reentrant COM reads.
        if native_source
            && (save
                .batch
                .positions(|target| {
                    self.scroll_target(target.ticket.capture, target.ticket.tab, false)
                })
                .as_ref()
                != Some(&positions)
                || !self.capture_preview_matches(save))
        {
            return None;
        }
        Some(positions)
    }

    pub(super) fn checkpoint_capture_deadline(&self) -> Option<Instant> {
        match self.navigation_work.pending.as_ref()? {
            Edit::Capture { capture, .. } => Some(capture.deadline),
            _ => None,
        }
    }

    pub(super) fn checkpoint_scroll_result(&mut self, ticket: Ticket, position: Option<[i32; 2]>) {
        let Some(Edit::Capture { capture, .. }) = &self.navigation_work.pending else {
            return;
        };
        if Instant::now() >= capture.deadline || capture.batch.ticket(ticket).is_none() {
            return;
        }
        let current = self.scroll_target(ticket.capture, ticket.tab, true);
        if let Some(Edit::Capture { capture, .. }) = &mut self.navigation_work.pending {
            capture.batch.record(ticket, current.as_ref(), position);
        }
    }

    pub(super) fn queue_checkpoint_mutation(
        &mut self,
        request: u64,
        mutation: CheckpointMutation,
        context_key: String,
        preview_key: Option<String>,
    ) {
        if !self.work_available()
            || self.work_context() != context_key
            || self.close_requested
            || self.restart_requested
            || !Self::valid_request(request)
            || self.navigation_work.pending.is_some()
        {
            self.work_ack("checkpoint", request, false, Some(self.unavailable_work()));
            return;
        }
        let CheckpointMutation::Save { why, notes } = mutation else {
            self.navigation_work.pending = Some(Edit::Checkpoint {
                request,
                mutation,
                context_key,
            });
            return;
        };
        let (preview, key) = self.checkpoint_preview(super::unix_seconds());
        let Some(key) = key.filter(|key| preview.is_some() && Some(key) == preview_key.as_ref())
        else {
            self.work_ack("checkpoint", request, false, Some(self.unavailable_work()));
            return;
        };
        // Validate the explicit edit's text, layout, and component budget
        // before communicating with any website controller. The outer sealed
        // profile is checked again in the same strict commit as before.
        let initial = self.checkpoint_session();
        let mut check = self.data.task_checkpoints.clone();
        if check
            .save(
                CheckpointSource::from(&initial).in_workspace(self.workspace_id()),
                &why,
                &notes,
                super::unix_seconds(),
            )
            .is_err()
        {
            self.work_ack("checkpoint", request, false, Some(self.unavailable_work()));
            return;
        }
        let Some(serial) = self.navigation_work.next_capture.checked_add(1) else {
            self.work_ack("checkpoint", request, false, Some(self.unavailable_work()));
            return;
        };
        self.navigation_work.next_capture = serial;
        let targets: Vec<_> = initial
            .tabs
            .iter()
            .filter_map(|t| self.scroll_target(serial, t.id, true))
            .collect();
        let Some(batch) = Batch::new(targets.clone()) else {
            self.work_ack("checkpoint", request, false, Some(self.unavailable_work()));
            return;
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        self.navigation_work.pending = Some(Edit::Capture {
            request,
            capture: SaveCapture {
                context: context_key,
                preview: key,
                why,
                notes,
                deadline,
                batch,
            },
        });
        for target in targets {
            let ticket = target.ticket;
            // The exact identity and source must still match immediately
            // before evaluation; a replaced controller is not a fallback.
            if self.scroll_target(serial, ticket.tab, true).as_ref() != Some(&target) {
                self.checkpoint_scroll_result(ticket, None);
                continue;
            }
            let proxy = self.proxy.clone();
            if self.pages[&ticket.tab]
                .view
                .evaluate_script_with_callback(&target.script(), move |json| {
                    let _ = proxy.send_event(AppEvent::CheckpointScroll {
                        ticket,
                        position: checkpoint_scroll::position(&json),
                    });
                })
                .is_err()
            {
                self.checkpoint_scroll_result(ticket, None)
            }
        }
    }
    pub(super) fn work_items_open(&mut self, id: u64, revision: u64, source_index: Option<usize>) {
        if !self.work_available() {
            return;
        }
        let url = work_center::open_address(
            &self.data.work_items,
            id,
            revision,
            source_index,
            self.private_mode,
        )
        .map(str::to_owned);
        if let Some(url) = url {
            self.new_tab(Some(&url));
        } else {
            self.notice(self.unavailable_work());
        }
    }
    pub(super) fn queue_checkpoint_observe(
        &mut self,
        id: u64,
        tab_index: usize,
        context_key: String,
    ) {
        if !self.work_available()
            || self.work_context() != context_key
            || self.navigation_work.pending.is_some()
        {
            return;
        }
        let saved = self
            .data
            .task_checkpoints
            .get(id)
            .filter(|c| c.visible_in(self.workspace_id()))
            .and_then(|c| c.tabs.get(tab_index))
            .filter(|tab| !tab.address_shortened && tab.url == self.current_url());
        let Some(target) = saved.and_then(|_| self.scroll_target(1, self.active_id(), true)) else {
            self.notice(self.unavailable_work());
            return;
        };
        self.navigation_work.pending = Some(Edit::Observe {
            id,
            tab_index,
            target,
        });
    }
    pub(super) fn queue_copy_restore(&mut self, id: u64, context_key: String) -> bool {
        if !self.work_available()
            || self.work_context() != context_key
            || self.navigation_work.pending.is_some()
            || self.navigation_work.restore.is_some()
            || self.close_requested
            || self.restart_requested
            || self.office.blocked()
        {
            return false;
        }
        self.navigation_work.restore = Some((id, context_key, true));
        true
    }
    pub(super) fn queue_checkpoint_restore(&mut self, id: u64, context_key: String) {
        if self.work_available() && self.work_context() == context_key {
            self.cancel_copy_transfer();
            self.navigation_work.restore = Some((id, context_key, false));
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
    let Some(edit) = windows[index].navigation_work.pending.take() else {
        return;
    };
    if let Edit::Capture { capture, .. } = &edit {
        let ready = capture.batch.complete() || Instant::now() >= capture.deadline;
        if !ready && windows[index].capture_positions(capture, false).is_some() {
            windows[index].navigation_work.pending = Some(edit);
            return;
        }
    }
    let (kind, request) = match &edit {
        Edit::Work { request, .. } | Edit::Goal { request, .. } => ("work", Some(*request)),
        Edit::Checkpoint { request, .. } | Edit::Capture { request, .. } => {
            ("checkpoint", Some(*request))
        }
        Edit::Observe { .. } => ("checkpoint", None),
    };
    let mut snapshot = window_snapshot(windows, index, pending);
    let mut changed_tab = None;
    let result = (|| {
        if !windows[index].work_available() {
            return Err("unavailable");
        }
        match edit {
            Edit::Goal {
                context_key, edit, ..
            } => {
                let owner = &windows[index];
                if owner.work_context() != context_key
                    || owner.close_requested
                    || owner.restart_requested
                {
                    return Err("unavailable");
                }
                changed_tab = goal_session::apply(&mut snapshot, owner.private_mode, edit)
                    .map_err(|_| "invalid")?;
            }
            Edit::Work { mutation, .. } => {
                work_center::apply(&mut snapshot.work_items, mutation).map_err(|_| "invalid")?;
                goal_session::reconcile(&mut snapshot);
            }
            Edit::Checkpoint {
                mutation,
                context_key,
                ..
            } => {
                if windows[index].work_context() != context_key {
                    return Err("unavailable");
                }
                let CheckpointMutation::Remove { id } = mutation else {
                    return Err("invalid");
                };
                if !snapshot
                    .task_checkpoints
                    .get(id)
                    .is_some_and(|c| c.visible_in(windows[index].workspace_id()))
                    || !snapshot.task_checkpoints.remove(id)
                {
                    return Err("invalid");
                }
            }
            Edit::Capture { capture, .. } => {
                let browser = &windows[index];
                // Revalidate after assembling the multi-window snapshot, even
                // if every result had arrived before this event was dispatched.
                let positions = browser
                    .capture_positions(&capture, true)
                    .ok_or("unavailable")?;
                let mut session = browser.checkpoint_session();
                for (id, pos) in &positions {
                    let tab = session
                        .tabs
                        .iter_mut()
                        .find(|t| t.id == *id)
                        .ok_or("unavailable")?;
                    tab.scroll_position = Some(*pos)
                }
                snapshot
                    .task_checkpoints
                    .save(
                        CheckpointSource::from(&session).in_workspace(browser.workspace_id()),
                        &capture.why,
                        &capture.notes,
                        super::unix_seconds(),
                    )
                    .map_err(|_| "invalid")?;
                // Native getters may pump events. No pending success or
                // profile mutation has occurred if any identity changed.
                if browser.capture_positions(&capture, true).as_ref() != Some(&positions) {
                    return Err("unavailable");
                }
            }
            Edit::Observe {
                id,
                tab_index,
                target,
            } => {
                let browser = &windows[index];
                if browser.active_id() != target.ticket.tab
                    || !snapshot
                        .task_checkpoints
                        .get(id)
                        .is_some_and(|c| c.visible_in(browser.workspace_id()))
                    || browser.scroll_target(1, browser.active_id(), true).as_ref() != Some(&target)
                {
                    return Err("unavailable");
                }
                snapshot
                    .task_checkpoints
                    .observe(id, tab_index, browser.current_url(), super::unix_seconds())
                    .map_err(|_| "invalid")?;
            }
        }
        clear
            .save_explicit(&snapshot, path.ok_or("save")?)
            .map_err(|_| "save")
    })();
    if result.is_ok() {
        // No mutable live mark before strict durable commit. The event loop does
        // not dispatch another browser command between snapshot and publication.
        if let Some(change) = changed_tab {
            if let Some(tab) = windows[index]
                .data
                .tabs
                .iter_mut()
                .find(|t| t.id == change.id)
            {
                tab.goal_mark = change.mark;
            }
        }
        let fitted: Rc<storage::ProfileData> = snapshot.profile.clone();
        for browser in windows.iter_mut() {
            browser.use_shared_profile(fitted.clone());
        }
        if let Some(request) = request {
            windows[index].work_ack(kind, request, true, None);
        } else {
            windows[index].notice(
                windows[index]
                    .ui_language
                    .pick("Наблюдение сохранено.", "Observation saved."),
            );
        }
        for browser in windows.iter() {
            browser.sync_toolbar();
        }
    } else {
        let error = match result {
            Err("save") => windows[index].ui_language.pick(
                "Не удалось сохранить. Проверьте лимит профиля, место и права доступа.",
                "Not saved. Check the profile size limit, disk space and permissions.",
            ),
            _ => windows[index].ui_language.pick(
                "Изменение отклонено. Обновите данные и попробуйте снова.",
                "Change rejected. Refresh the data and try again.",
            ),
        };
        if let Some(request) = request {
            windows[index].work_ack(kind, request, false, Some(error));
        } else {
            windows[index].notice(error);
        }
        windows[index].sync_work_center();
    }
}
type RestoreTake = (
    WindowSession,
    u64,
    Option<literust_browser::checkpoint_copy_protocol::Plan>,
);
pub(super) fn take_restore(browser: &mut Browser) -> Option<RestoreTake> {
    let (id, ctx, copy_requested) = browser.navigation_work.restore.take()?;
    if !browser.work_available() || browser.work_context() != ctx {
        if copy_requested {
            browser.cancel_copy_transfer();
        }
        return None;
    }
    let session = browser
        .data
        .task_checkpoints
        .get(id)
        .filter(|r| r.visible_in(browser.workspace_id()))
        .and_then(|r| r.restored_session().ok());
    let Some(session) = session else {
        if copy_requested {
            browser.cancel_copy_transfer();
        }
        return None;
    };
    let plan = if copy_requested {
        match browser.take_copy_plan(id) {
            Ok(p) => Some(p),
            Err(_) => {
                browser.cancel_copy_transfer();
                return None;
            }
        }
    } else {
        None
    };
    Some((
        WindowSession {
            tabs: session.tabs,
            tab_groups: session.tab_groups,
            split: session.split,
            active: session.active,
            ..Default::default()
        },
        id,
        plan,
    ))
}
