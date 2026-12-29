//! Runtime-only checkpoint return and selected-document load observations.
//! Neither the relation nor the refresh ticket is in the session/profile. We
//! never discover context by looking up URLs in other tabs or windows.
use super::{AppEvent, Browser};
use literust_browser::{home::script_json, task_checkpoint::Checkpoint};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct State {
    // No page address, note text or credential enters this table.
    tabs: VecDeque<(u64, u32, u64, usize)>, // actual tab, workspace, checkpoint, saved ordinal
    request: u64,
    pending: Option<(u64, String, Instant, RefreshOrigin)>,
}
#[derive(Clone, Copy)]
enum RefreshOrigin {
    Checkpoint,
    SelectedTab,
}
#[derive(serde::Serialize)]
pub(super) struct TabObservation {
    age_secs: Option<u64>,
    // Display identity is independent of permission to issue an explicit
    // reload. A busy observed document still has a known local age.
    identity: Option<TabObservationIdentity>,
    key: Option<String>,
}
#[derive(serde::Serialize)]
struct TabObservationIdentity {
    workspace: u32,
    document: super::TranslationDocument,
}
#[derive(serde::Serialize)]
pub(super) struct Card<'a> {
    key: String,
    why: &'a str,
    notes: &'a str,
    observed_at: Option<u64>,
    refreshable: bool,
}
impl State {
    fn bind(&mut self, tab: u64, workspace: u32, checkpoint: u64, index: usize) {
        self.tabs.retain(|a| a.0 != tab);
        if self.tabs.len() >= literust_browser::storage::MAX_TABS {
            self.tabs.pop_front();
        }
        self.tabs.push_back((tab, workspace, checkpoint, index));
    }
}
impl Browser {
    pub(super) fn bind_restored_layout(&mut self, id: u64) {
        let workspace = self.workspace_id();
        if self.private_mode {
            return;
        }
        let Some(c) = self.data.task_checkpoints.get(id) else {
            return;
        };
        for (i, t) in self.data.tabs.iter().enumerate() {
            if c.return_page(workspace, i) == Some(t.url.as_str()) {
                self.checkpoint_return.bind(t.id, workspace, id, i);
            }
        }
    }
    pub(super) fn open_checkpoint_tab(&mut self, id: u64, index: usize, context: &str) {
        if self.private_mode
            || self.panel.as_deref() != Some("work-center")
            || self.close_requested
            || self.restart_requested
            || self.office.blocked()
            || context != format!("{}:{}", self.print_window_instance, self.workspace_id())
            || !self.smart_close_foreground()
        {
            return;
        }
        let Some(url) = self
            .data
            .task_checkpoints
            .get(id)
            .and_then(|c| c.return_page(self.workspace_id(), index))
            .map(str::to_owned)
        else {
            return;
        };
        let Some(tab) = self.create_tab(Some(&url)) else {
            return;
        };
        self.checkpoint_return
            .bind(tab, self.workspace_id(), id, index);
        // This button explicitly requests the selected page, independent of
        // the normal preference for links clicked on other websites.
        if let Some(index) = self.data.tabs.iter().position(|t| t.id == tab) {
            self.handle(super::UiCommand::SelectTab {
                index,
                tab_id: Some(tab),
            });
            self.sync_toolbar();
        }
    }
    pub(super) fn checkpoint_return_occupied(&self) -> bool {
        self.returned().is_some()
    }
    fn returned(&self) -> Option<(&Checkpoint, usize)> {
        if self.private_mode {
            return None;
        }
        let &(_, workspace, id, i) =
            self.checkpoint_return
                .tabs
                .iter()
                .find(|&&(tab, workspace, _, _)| {
                    tab == self.active_id() && workspace == self.workspace_id()
                })?;
        let c = self.data.task_checkpoints.get(id)?;
        (c.return_page(workspace, i)? == self.current_url()).then_some((c, i))
    }
    /// Build a token from the currently selected live controller only. No
    /// page JS, native source getter, address or title is used in a token.
    fn refresh_identity(&self) -> Option<(String, bool)> {
        let page = self.pages.get(&self.active_id())?;
        if !page.foreground || page.workspace != self.workspace_id() {
            return None;
        }
        let key = format!(
            "{}:{}:{}:{}:{}:{}",
            self.print_window_instance,
            self.workspace_id(),
            self.active_id(),
            page.generation,
            page.navigation_serial.get(),
            self.usage_clock
        );
        #[cfg(windows)]
        let verified = page._history_observer.is_some()
            && page._history_source.is_some()
            && page
                .history
                .try_borrow()
                .is_ok_and(|r| r.verified_scroll_source(self.current_url()));
        #[cfg(not(windows))]
        let verified = false;
        let refreshable = verified
            && !page.loading
            && !page.busy()
            && !page.allow_internal_navigation.get()
            && !page.pending_html_navigation.get()
            && !self.office.blocked()
            && !self.close_requested
            && !self.restart_requested;
        Some((key, refreshable))
    }
    pub(super) fn tab_observation(&self) -> Option<TabObservation> {
        if self.panel.as_deref() != Some("tools")
            || self.private_mode
            || !literust_browser::storage::valid_web_url(self.current_url())
        {
            return None;
        }
        #[cfg(windows)]
        let age_secs = self
            .pages
            .get(&self.active_id())
            .filter(|p| {
                p.workspace == self.workspace_id()
                    && p.foreground
                    && !p.loading
                    && p._history_source.is_some()
                    && p._history_observer.is_some()
                    && !p.allow_internal_navigation.get()
                    && !p.pending_html_navigation.get()
            })
            .and_then(|p| {
                p.history
                    .try_borrow()
                    .ok()?
                    .observation_age_secs(self.current_url(), Instant::now())
            });
        #[cfg(not(windows))]
        let age_secs: Option<u64> = None;
        let identity = age_secs
            .and_then(|_| self.translation_document())
            .map(|document| TabObservationIdentity {
                workspace: self.workspace_id(),
                document,
            });
        let key = age_secs
            .and_then(|_| self.refresh_identity())
            .and_then(|(key, allowed)| allowed.then_some(key));
        Some(TabObservation {
            age_secs,
            identity,
            key,
        })
    }
    pub(super) fn checkpoint_return_card(&self) -> Option<Card<'_>> {
        let (row, i) = self.returned()?;
        let (key, refreshable) = self.refresh_identity()?;
        Some(Card {
            key,
            why: &row.why,
            notes: &row.notes,
            observed_at: row.tabs[i].observed_at,
            refreshable,
        })
    }
    fn current_refresh_owner(&self, key: &str, origin: RefreshOrigin) -> bool {
        match origin {
            RefreshOrigin::Checkpoint => {
                self.panel.as_deref() == Some("work-center")
                    && self
                        .checkpoint_return_card()
                        .is_some_and(|c| c.key == key && c.refreshable)
            }
            RefreshOrigin::SelectedTab => self
                .tab_observation()
                .is_some_and(|c| c.key.as_deref() == Some(key)),
        }
    }
    fn refresh_owner(&self, key: &str, origin: RefreshOrigin) -> bool {
        if !self.smart_close_foreground() || !self.current_refresh_owner(key, origin) {
            return false;
        }
        let page = &self.pages[&self.active_id()];
        #[cfg(windows)]
        if super::webview_resources::playing_audio(&page.view) != Some(false) {
            return false;
        }
        // Recheck synchronous owner state after native getters (COM can pump events).
        page.view.url().is_ok_and(|u| u == self.current_url())
            && self.smart_close_foreground()
            && self.current_refresh_owner(key, origin)
    }
    pub(super) fn checkpoint_refresh_deadline(&self) -> Option<Instant> {
        self.checkpoint_return.pending.as_ref().map(|p| p.2)
    }
    pub(super) fn expire_checkpoint_refresh(&mut self) {
        if self
            .checkpoint_refresh_deadline()
            .is_some_and(|d| d <= Instant::now())
        {
            self.cancel_checkpoint_refresh();
            self.refresh_blocked();
        }
    }
    pub(super) fn cancel_checkpoint_refresh(&mut self) {
        self.checkpoint_return.pending = None;
    }
    fn refresh_blocked(&self) {
        self.notice(self.ui_language.pick(
            "Страница не обновлена: проверьте несохранённый ввод, операции и выбранную вкладку.",
            "Page not reloaded. Check for edits, ongoing activity or a changed tab.",
        ));
    }
    pub(super) fn refresh_checkpoint_tab(&mut self, key: &str) {
        self.begin_selected_refresh(key, RefreshOrigin::Checkpoint);
    }
    pub(super) fn refresh_observed_tab(&mut self, key: &str) {
        self.begin_selected_refresh(key, RefreshOrigin::SelectedTab);
    }
    fn begin_selected_refresh(&mut self, key: &str, origin: RefreshOrigin) {
        let now = Instant::now();
        if self
            .checkpoint_return
            .pending
            .as_ref()
            .is_some_and(|p| p.2 > now)
        {
            return;
        }
        self.cancel_checkpoint_refresh();
        if !self.refresh_owner(key, origin) {
            self.refresh_blocked();
            return;
        }
        let Some(request) = self.checkpoint_return.request.checked_add(1) else {
            return;
        };
        self.checkpoint_return.request = request;
        self.checkpoint_return.pending =
            Some((request, key.into(), now + Duration::from_secs(2), origin));
        let proxy = self.proxy.clone();
        // The browser panel holds focus and covers the live page during this
        // short assessment; reject editable/opaque documents, even when no
        // trusted input was observed. Only a boolean may cross the boundary.
        let url = script_json(&self.current_url());
        let probe = include_str!("../ui/checkpoint-refresh-probe.js");
        let script = format!("({probe})({url})");
        if self.pages[&self.active_id()]
            .view
            .evaluate_script_with_callback(&script, move |r| {
                let _ = proxy.send_event(AppEvent::CheckpointRefreshAssessed {
                    request,
                    clean: r == "true",
                });
            })
            .is_err()
        {
            self.finish_checkpoint_refresh(request, false);
        }
    }
    pub(super) fn finish_checkpoint_refresh(&mut self, request: u64, clean: bool) {
        if self
            .checkpoint_return
            .pending
            .as_ref()
            .is_none_or(|p| p.0 != request)
        {
            return;
        }
        let (_, key, deadline, origin) = self.checkpoint_return.pending.take().unwrap();
        if !clean
            || Instant::now() >= deadline
            || !self.refresh_owner(&key, origin)
            || Instant::now() >= deadline
        {
            self.refresh_blocked();
            return;
        }
        self.reload_native_page(&self.pages[&self.active_id()], "Selected page reload");
        // Do not rewrite the observation on dispatch, or claim server freshness
        // based on navigation completion, clock age, cache or HTTP status.
        self.sync_toolbar();
    }
}
