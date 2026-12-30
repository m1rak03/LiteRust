//! Address-bar navigation, split panes, and tab creation.

use super::{note_diagnostic, Browser, LivePage, UiCommand};
use literust_browser::{
    diagnostics,
    history_cursor::Intent as NavigationIntent,
    omnibox, security, split_view, storage,
    storage::{valid_web_url, Tab, MAX_TABS},
};

impl Browser {
    pub(super) fn navigate(&mut self, input: &str) {
        self.cancel_all_suggestions();
        let Some(url) = literust_browser::navigation::checked_destination_with_theme(
            input,
            self.data.search_engine,
            self.dark_theme(),
        ) else {
            self.notice_localized(
                "Адрес отклонён: опасная схема, встроенные учётные данные или превышение длины.",
            );
            return;
        };
        self.navigate_internal(&url);
    }

    pub(super) fn pick_omnibox(&mut self, target: omnibox::Action, pane: Option<split_view::Pane>) {
        self.cancel_all_suggestions();
        if let Some(pane) = pane {
            if self.data.split.is_none() {
                return;
            }
            self.focus_split_pane(pane);
        }
        match target {
            omnibox::Action::Visit { url } => {
                if valid_web_url(&url) {
                    self.navigate_internal(&url);
                }
            }
            omnibox::Action::Search { query } => {
                let query = query.trim();
                if !query.is_empty() && query.len() <= 512 && !security::reject_address_input(query)
                {
                    let url = self
                        .data
                        .search_engine
                        .search(query, Some(self.dark_theme()));
                    self.navigate_internal(&url);
                }
            }
            omnibox::Action::Tab { id } => {
                if let Some(index) = self.data.tabs.iter().position(|tab| tab.id == id) {
                    self.handle(UiCommand::SelectTab {
                        index,
                        tab_id: Some(id),
                    });
                }
            }
            omnibox::Action::Command { command } => {
                let command = match command {
                    omnibox::Command::Settings => UiCommand::ShowSettings,
                    omnibox::Command::Downloads => UiCommand::ShowDownloads,
                    omnibox::Command::Bookmarks => UiCommand::ShowBookmarks,
                    omnibox::Command::History => UiCommand::ShowHistory,
                    omnibox::Command::NewTab => UiCommand::NewTab,
                    omnibox::Command::Profiles => UiCommand::ShowAccounts,
                };
                self.handle(command);
            }
        }
    }

    pub(super) fn navigate_internal(&mut self, url: &str) {
        self.navigate_internal_as(url, NavigationIntent::New);
    }

    pub(super) fn navigate_internal_as(&mut self, url: &str, intent: NavigationIntent) {
        #[cfg(windows)]
        self.pencil_boundary();
        if !storage::valid_tab_url(url) {
            return;
        }
        if valid_web_url(url) && !security::safe_top_level_navigation(url) {
            self.notice_localized(
                "Опасный адрес: логин или пароль встроен прямо в URL. Переход отменён.",
            );
            return;
        }
        if let Some(warning) = security::hostname_warning(url) {
            self.notice_localized(warning);
        }
        self.data.tabs[self.data.active].navigate(url);
        self.load_active_as(intent);
        self.persist();
    }

    pub(super) fn run_split(&mut self, operation: split_view::Operation) {
        self.smart_close_dismiss();
        use split_view::{Operation, SplitView};
        match operation {
            Operation::Open { tab } => {
                let active = self.active_id();
                if !SplitView::supports_tab(&self.data.tabs[self.data.active])
                    || tab == active
                    || !self
                        .data
                        .tabs
                        .iter()
                        .any(|item| item.id == tab && SplitView::supports_tab(item))
                {
                    return;
                }
                if let Some(split) = &mut self.data.split {
                    if split.pane(tab).is_some() {
                        return;
                    }
                    split.panes[split.focus.other().index()] = tab;
                } else {
                    self.data.split = Some(SplitView::new(active, tab));
                }
                self.show_active();
                self.persist();
            }
            Operation::Focus { pane } => self.focus_split_pane(pane),
            Operation::Choose { pane, tab } => {
                let Some(split) = &mut self.data.split else {
                    return;
                };
                let Some(index) = split.choose(&self.data.tabs, pane, tab) else {
                    self.sync_toolbar();
                    return;
                };
                self.data.active = index;
                self.show_active();
                self.persist();
            }
            Operation::Navigate { pane, value } => {
                if self.data.split.is_some() {
                    self.focus_split_pane(pane);
                    self.navigate(&value);
                    if let Some(page) = self.pages.get(&self.active_id()) {
                        let _ = page.view.focus();
                    }
                }
            }
            Operation::Axis { axis } => {
                if let Some(split) = &mut self.data.split {
                    split.axis = axis;
                    self.resize();
                    self.sync_toolbar();
                    self.persist();
                }
            }
            Operation::Resize { percent } => {
                if let Some(split) = &mut self.data.split {
                    split.resize(percent);
                    self.resize();
                    self.sync_toolbar();
                    self.persist();
                }
            }
            Operation::Swap => {
                if let Some(split) = &mut self.data.split {
                    split.swap();
                    self.resize();
                    self.sync_toolbar();
                    self.persist();
                }
            }
            Operation::Close { pane } => {
                let Some(split) = self.data.split else { return };
                if self.pages.get(&split.tab(pane)).is_some_and(LivePage::busy) {
                    self.notice_localized("Завершите печать или загрузку перед закрытием области.");
                    return;
                }
                self.focus_split_pane(pane.other());
                self.data.split = None;
                self.pages.remove(&split.tab(pane));
                self.show_active();
                self.persist();
            }
            Operation::Exit => {
                self.data.split = None;
                self.show_active();
                if self.enforce_page_budget() {
                    self.sync_toolbar();
                }
                self.persist();
            }
        }
    }

    pub(super) fn focus_split_pane(&mut self, pane: split_view::Pane) {
        #[cfg(windows)]
        self.pencil_boundary();
        let Some(split) = &mut self.data.split else {
            return;
        };
        if split.focus == pane {
            return;
        }
        if let Some(index) = self
            .data
            .tabs
            .iter()
            .position(|tab| tab.id == split.tab(pane))
        {
            split.focus = pane;
            self.data.active = index;
            self.smart_close_dismiss();
            self.cancel_obsolete_suggestions();
            self.persist();
            self.sync_toolbar();
        }
    }

    pub(super) fn open_library(&mut self, url: &str) {
        if let Some(index) = self.data.tabs.iter().position(|tab| tab.url == url) {
            self.data.active = index;
            let cached = self.pages.contains_key(&self.active_id());
            self.show_active();
            if cached {
                self.load_active(); // Internal library pages are snapshots.
            }
        } else if self.data.tabs.len() < MAX_TABS {
            self.new_tab(Some(url));
        } else {
            self.navigate_internal(url);
        }
        self.persist();
    }

    pub(super) fn new_tab(&mut self, url: Option<&str>) {
        #[cfg(windows)]
        self.pencil_boundary();
        let _ = self.create_tab(url);
    }

    // The returned id is the tab actually inserted, not a prediction based on the counter.
    pub(super) fn create_tab(&mut self, url: Option<&str>) -> Option<u64> {
        let background =
            url.is_some_and(valid_web_url) && self.data.browser_settings.background_links;
        self.create_tab_with_placement(url, background)
    }

    pub(super) fn create_tab_with_placement(
        &mut self,
        url: Option<&str>,
        background: bool,
    ) -> Option<u64> {
        let id = self.next_tab_id;
        let next = id.checked_add(1)?;
        if id == 0 || self.data.tabs.iter().any(|t| t.id == id) {
            return None;
        }
        if self.data.tabs.len() >= MAX_TABS {
            self.notice_localized("Достигнут лимит 24 вкладок.");
            return None;
        }
        if let Some(url) = url {
            if valid_web_url(url) && !security::safe_top_level_navigation(url) {
                self.notice_localized(
                    "Новая вкладка заблокирована: подозрительные данные пользователя в URL.",
                );
                return None;
            }
        }
        let mut tab = match url {
            Some(url) if valid_web_url(url) => Tab::web(url),
            Some(url) if storage::valid_tab_url(url) => Tab::internal(url),
            _ => Tab::new(),
        };
        tab.id = id;
        self.next_tab_id = next;
        self.fresh_history_tabs.insert(tab.id);
        self.data.tabs.push(tab);
        if !background {
            self.data.active = self.data.tabs.len() - 1;
        }
        if background {
            self.sync_toolbar();
        } else {
            note_diagnostic(diagnostics::Event::TabOpened);
            self.show_active();
        }
        self.persist();
        Some(id)
    }
}
