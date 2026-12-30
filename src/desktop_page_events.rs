//! Native page, history, title, and download events.

use super::*;

impl Browser {
    pub(super) fn invalidate_history_runtime(&mut self) {
        #[cfg(windows)]
        self.pencil_boundary();
        #[cfg(windows)]
        self.cancel_live_revisit();
        #[cfg(windows)]
        self.link_origin.boundary();
        #[cfg(windows)]
        self.heading_boundary();
        #[cfg(windows)]
        for page in self.pages.values() {
            page.history
                .borrow_mut()
                .boundary(!self.private_mode && self.data.browser_settings.history_enabled);
        }
    }

    pub(super) fn reload_native_page(&self, page: &LivePage, label: &str) {
        #[cfg(windows)]
        self.pencil_boundary();
        #[cfg(windows)]
        {
            page.history
                .borrow_mut()
                .issue(NavigationIntent::Reload, self.current_url());
            page.navigation_serial
                .set(page.navigation_serial.get().wrapping_add(1));
        }
        if let Err(err) = page.view.reload() {
            #[cfg(windows)]
            page.history.borrow_mut().missing_metadata();
            eprintln!("{label}: {err}");
        }
    }

    pub(super) fn visit_history_node(
        &mut self,
        tab_id: u64,
        generation: u64,
        workspace: workspaces::Id,
        navigation_serial: u64,
        token: u64,
        id: u64,
    ) {
        if self.private_mode
            || self.workspace_id() != workspace
            || self.active_id() != tab_id
            || self.current_url() != HISTORY
            || !self.pages.get(&tab_id).is_some_and(|page| {
                page.generation == generation
                    && page.workspace == workspace
                    && page.allow_internal_navigation.get()
                    && page.navigation_serial.get() == navigation_serial
                    && page.history_shell.get() == Some(token)
                    && page.history_shell_delivered.get() == Some(token)
            })
        {
            return;
        }
        // Never trust a URL supplied by document script. Resolve only the opaque
        // ID from the latest shared profile and repeat normal navigation policy.
        let Some(url) = self
            .data
            .history_tree
            .nodes()
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.url.clone())
        else {
            return;
        };
        self.navigate_internal_as(&url, NavigationIntent::Revisit(id));
    }

    #[cfg(windows)]
    fn fail_history_shell(&self, tab_id: u64, generation: u64) {
        if let Some(page) = self
            .pages
            .get(&tab_id)
            .filter(|p| p.generation == generation && p.allow_internal_navigation.get())
        {
            if let Some(token) = page
                .history_shell
                .get()
                .filter(|t| page.history_shell_delivered.get() != Some(*t))
            {
                let _ = page
                    .view
                    .evaluate_script(&history_page::batch_failed_script(token));
            }
        }
    }

    fn deliver_history_shell(&self, tab_id: u64, generation: u64) {
        let Some(page) = self.pages.get(&tab_id) else {
            return;
        };
        let Some(token) = page.history_shell.get() else {
            return;
        };
        if page.generation != generation
            || !page.allow_internal_navigation.get()
            || page.history_shell_delivered.get() == Some(token)
            || self
                .data
                .tab_in_workspace(page.workspace, tab_id)
                .is_none_or(|tab| tab.url != HISTORY)
        {
            return;
        }
        // The native successful HTML completion may have an empty Source on
        // some runtimes. Never dispatch profile batches into an unidentified
        // live document; verify its current app-owned top-level source first.
        #[cfg(windows)]
        if !page
            .view
            .url()
            .is_ok_and(|url| history_runtime::html_url(&url))
        {
            self.fail_history_shell(tab_id, generation);
            return;
        }
        for script in
            history_page::batch_scripts(&self.data.history, self.data.history_tree.nodes(), token)
        {
            // This identity check is repeated after every native call; the
            // receiving HTML separately rejects a stale/foreign token.
            if page.history_shell.get() != Some(token) || !page.allow_internal_navigation.get() {
                return;
            }
            if page.view.evaluate_script(&script).is_err() {
                let _ = page
                    .view
                    .evaluate_script(&history_page::batch_failed_script(token));
                return;
            }
        }
        if page.history_shell.get() == Some(token) && page.allow_internal_navigation.get() {
            page.history_shell_delivered.set(Some(token));
        }
    }

    #[cfg(windows)]
    pub(super) fn native_history_started(&mut self, tab_id: u64, generation: u64, serial: u64) {
        if let Some(page) = self
            .pages
            .get_mut(&tab_id)
            .filter(|p| p.generation == generation && p.navigation_serial.get() == serial)
        {
            page.loading = true;
            page.idle_hint_approved = None;
            self.cancel_home_document_requests(tab_id);
            self.update_background_hints(std::time::Instant::now());
            if self.is_visible_tab(tab_id) {
                self.sync_toolbar();
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn native_history_title(
        &mut self,
        tab_id: u64,
        generation: u64,
        update: history_runtime::TitleUpdate,
    ) {
        let Some(page) = self
            .pages
            .get(&tab_id)
            .filter(|p| p.generation == generation)
        else {
            return;
        };
        let runtime = page.history.clone();
        let Some((url, visit)) = runtime.borrow().title_identity(&update) else {
            return;
        };
        let title = storage::compact_title(update.title.trim());
        if title.is_empty() {
            return;
        }
        let Some(tab) = self.tab_for_page_mut(tab_id).filter(|tab| tab.url == url) else {
            return;
        };
        tab.title = title.clone();
        if let Some(id) = visit {
            if self
                .data
                .history_tree
                .nodes()
                .iter()
                .any(|node| node.id == id && node.url == url)
            {
                self.data.update_tree_title(self.private_mode, id, &title);
            }
        }
        // The flat list has no occurrence ID; updating its newest equal URL
        // could modify a different tab's record. Keep its completion-time title.
        self.persist();
        if self.active_id() == tab_id {
            self.sync_toolbar();
        }
    }

    #[cfg(windows)]
    pub(super) fn native_history_finished(
        &mut self,
        tab_id: u64,
        generation: u64,
        event: history_runtime::Finished,
    ) {
        let Some(page) = self
            .pages
            .get(&tab_id)
            .filter(|p| p.generation == generation)
        else {
            return;
        };
        let runtime = page.history.clone();
        let consumed = runtime.borrow_mut().consume(&event, |commit| {
            if !event.recordable || self.private_mode || !self.data.browser_settings.history_enabled
            {
                return None;
            }
            use literust_browser::history_cursor::Commit;
            match commit {
                Commit::Create { parent, url } => {
                    self.data
                        .record_tree_visit(self.private_mode, parent, url, &event.title)
                }
                Commit::Reuse { id, url } => {
                    let matches = self
                        .data
                        .history_tree
                        .nodes()
                        .iter()
                        .any(|node| node.id == id && node.url == url);
                    if matches {
                        self.data
                            .update_tree_title(self.private_mode, id, &event.title);
                        Some(id)
                    } else {
                        None
                    }
                }
            }
        });
        if !consumed {
            return;
        }
        if !event.success {
            if let Some(page) = self.pages.get_mut(&tab_id) {
                page.loading = false;
            }
            self.update_background_hints(std::time::Instant::now());
            if self.is_visible_tab(tab_id) {
                self.sync_toolbar();
            }
            return;
        }
        if event.html {
            if event.html_ready {
                self.deliver_history_shell(tab_id, generation);
            } else {
                self.fail_history_shell(tab_id, generation);
            }
        } else {
            let title = storage::compact_title(event.title.trim());
            let title = self.tab_for_page_mut(tab_id).map(|tab| {
                if event.barrier_invalidated || event.host && valid_web_url(&tab.url) {
                    // Never rebuild cleared tab history from a late completion.
                    // A host redirect also replaces its tentative address.
                    if tab.url != event.url {
                        tab.url.clone_from(&event.url);
                    }
                } else {
                    tab.navigate(&event.url);
                }
                if !title.is_empty() {
                    tab.title = title;
                }
                tab.title.clone()
            });
            if event.recordable && !self.private_mode && self.data.browser_settings.history_enabled
            {
                if let Some(title) = title {
                    self.data.record_visit(&event.url, &title);
                }
            }
        }
        self.on_page_event(tab_id, generation, event.url, false);
        self.finish_revisit_navigation(tab_id, generation);
    }

    pub(super) fn on_wry_page(&mut self, tab_id: u64, generation: u64, url: String, loading: bool) {
        #[cfg(windows)]
        let block = self.filter_enabled_for(&url);
        #[cfg(windows)]
        if let Some(page) = self
            .pages
            .get_mut(&tab_id)
            .filter(|p| p.generation == generation && p._history_observer.is_some())
        {
            // Wry's ContentLoading can update network rules, but its completion
            // reports only the sender's current URL and lacks an exact native ID.
            // It must not update a web address/title or record a visit.
            if loading && valid_web_url(&url) {
                let _ = network_block::apply(&page.view, block);
            } else if !loading && page.history.borrow().can_end_loading_hint() {
                // Metadata errors can leave no trustworthy visit. Wry may
                // release the loading spinner, never restore history identity.
                page.loading = false;
                if page.allow_internal_navigation.get() && !valid_web_url(&url) {
                    self.fail_history_shell(tab_id, generation);
                    self.on_page_event(tab_id, generation, url, false);
                } else if self.is_visible_tab(tab_id) {
                    self.sync_toolbar();
                }
            }
            return;
        }
        self.on_page_event(tab_id, generation, url.clone(), loading);
        #[cfg(not(windows))]
        if !loading && (url == "about:blank" || url.starts_with("data:text/html")) {
            self.deliver_history_shell(tab_id, generation);
        }
    }

    pub(super) fn matching_view(&self, tab_id: u64, generation: u64) -> bool {
        self.pages
            .get(&tab_id)
            .is_some_and(|p| p.generation == generation)
    }

    fn on_page_event(&mut self, tab_id: u64, generation: u64, url: String, loading: bool) {
        if !self.matching_view(tab_id, generation) {
            return;
        }
        // Initial NavigateToString callbacks can arrive after load_url. They
        // must not mark the later network navigation as finished.
        if url == "about:blank"
            && self
                .pages
                .get(&tab_id)
                .is_some_and(|p| !p.allow_internal_navigation.get())
        {
            return;
        }
        let enabled_for_url = self.filter_enabled_for(&url);
        if loading {
            self.cancel_home_document_requests(tab_id);
        }
        if let Some(page) = self.pages.get_mut(&tab_id) {
            page.loading = loading;
            if loading {
                page.navigation_serial
                    .set(page.navigation_serial.get().wrapping_add(1));
                #[cfg(windows)]
                {
                    page.idle_hint_approved = None;
                }
            }
            if !loading && valid_web_url(&url) {
                // Preserve readable default HTML on sites that do not specify a background.
                let _ = page.view.set_background_color((255, 255, 255, 255));
            }
            // Handles in-page/cross-site navigation and redirects, possibly after
            // the first request. Do not present this as comprehensive blocking.
            #[cfg(windows)]
            if loading {
                if let Err(err) = network_block::apply(&page.view, enabled_for_url) {
                    eprintln!("Cannot adjust filter on page load: {err}");
                    note_diagnostic(diagnostics::Event::NetworkRulesFailed);
                }
            }
            #[cfg(not(windows))]
            let _ = enabled_for_url;
        }
        if valid_web_url(&url) {
            let _title = self.tab_for_page_mut(tab_id).map(|tab| {
                if tab.url != url {
                    tab.navigate(&url);
                }
                tab.title.clone()
            });
            #[cfg(not(windows))]
            if !loading && !self.private_mode {
                if let Some(title) = _title {
                    self.data.record_visit(&url, &title);
                }
            }
        }
        let mut discarded = false;
        if !loading {
            if self.first_document == Some((tab_id, generation)) && !url.is_empty() {
                startup_trace::phase(StartupPhase::FirstDocumentLoaded);
                note_diagnostic(diagnostics::Event::FirstDocumentLoaded);
                self.first_document = None;
            }
            if valid_web_url(&url) {
                let position = self
                    .tab_for_page_mut(tab_id)
                    .and_then(|tab| tab.scroll_position.take());
                if let (Some([x, y]), Some(page)) = (position, self.pages.get(&tab_id)) {
                    let _ = page.view.evaluate_script(&format!(
                        "requestAnimationFrame(() => {{ if (scrollX === 0 && scrollY === 0) scrollTo({x},{y}); }});"
                    ));
                }
            }
            if self.home_refresh_pending(tab_id) {
                let script =
                    literust_browser::newtab::presentation_script(&self.data, self.ui_language);
                self.sync_home_presentation_page(tab_id, &script);
            }
            discarded = self.enforce_page_budget();
            self.persist();
        }
        self.update_background_hints(std::time::Instant::now());
        if self.is_visible_tab(tab_id) || discarded {
            self.sync_toolbar();
        }
    }

    pub(super) fn on_title(&mut self, tab_id: u64, generation: u64, title: String) {
        if !self.matching_view(tab_id, generation) {
            return;
        }
        let title = storage::compact_title(title.trim());
        if title.is_empty() {
            return;
        }
        if let Some(tab) = self
            .tab_for_page_mut(tab_id)
            .filter(|tab| valid_web_url(&tab.url))
        {
            tab.title = title.clone();
            let url = tab.url.clone();
            #[cfg(not(windows))]
            self.data.update_history_title(&url, &title);
            #[cfg(windows)]
            let _ = url;
            self.persist();
            if self.active_id() == tab_id {
                self.sync_toolbar();
            }
        }
    }

    pub(super) fn on_download_start(&mut self, id: u64, url: String, file: String) {
        self.data.record_download_start(id, url, file);
        note_diagnostic(diagnostics::Event::DownloadStarted);
        self.update_background_hints(std::time::Instant::now());
        if self.data.downloads.len() > storage::MAX_DOWNLOADS {
            #[cfg(windows)]
            let evict = self
                .data
                .downloads
                .iter()
                .position(|entry| !self.downloads.contains(entry.id));
            #[cfg(not(windows))]
            let evict = Some(0);
            if let Some(index) = evict {
                self.data.downloads.remove(index);
            }
        }
        self.persist();
        self.sync_toolbar();
    }
    pub(super) fn on_download_state(
        &mut self,
        id: u64,
        file: &Path,
        status: storage::DownloadStatus,
        progress: storage::DownloadProgress,
    ) {
        let terminal = !progress.can_cancel;
        if terminal {
            let event = match status {
                storage::DownloadStatus::Completed => diagnostics::Event::DownloadCompleted,
                storage::DownloadStatus::Cancelled => diagnostics::Event::DownloadCancelled,
                _ => diagnostics::Event::DownloadInterrupted,
            };
            note_diagnostic(event);
        }
        self.data.record_download_state(id, file, status, progress);
        self.update_background_hints(std::time::Instant::now());
        if terminal {
            self.enforce_page_budget();
        }
        self.persist();
        if self.current_url() == DOWNLOADS {
            self.load_active();
        } else {
            self.sync_toolbar();
        }
    }
}
