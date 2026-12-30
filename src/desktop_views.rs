//! WebView construction, isolation, lifetime, and loading for browser tabs.

use super::*;

impl Browser {
    fn make_view(&mut self, tab_id: u64) -> wry::Result<LivePage> {
        let generation = self.next_generation;
        let workspace = self.workspace_id();
        self.next_generation = self.next_generation.saturating_add(1);
        let load_proxy = self.proxy.clone();
        let title_proxy = self.proxy.clone();
        let popup_proxy = self.proxy.clone();
        let internal_proxy = self.proxy.clone();
        let bounds = self.page_bounds(self.layout_bounds().1, tab_id);
        let builder = if self.private_mode {
            // WebContext must not be supplied to an incognito view.
            WebViewBuilder::new().with_incognito(true)
        } else {
            WebViewBuilder::new_with_web_context(self.context.as_mut().expect("normal WebContext"))
        };
        let builder =
            routed_builder(builder, self.vpn_port).with_background_color((16, 20, 33, 255));
        #[cfg(windows)]
        let builder = if let Some(environment) = &self.page_environment {
            builder.with_environment(environment.clone())
        } else {
            builder
        };
        let allow_internal_navigation = std::rc::Rc::new(std::cell::Cell::new(true));
        let navigation_mode = allow_internal_navigation.clone();
        let pending_html_navigation = std::rc::Rc::new(std::cell::Cell::new(false));
        let pending_html = pending_html_navigation.clone();
        let navigation_serial = std::rc::Rc::new(std::cell::Cell::new(0));
        let internal_navigation_serial = navigation_serial.clone();
        let history_shell = std::rc::Rc::new(std::cell::Cell::new(None));
        let history_shell_delivered = std::rc::Rc::new(std::cell::Cell::new(None));
        let click_shell = history_shell.clone();
        let click_delivered = history_shell_delivered.clone();
        #[cfg(windows)]
        let pencil_owner = literust_browser::pencil_adapter::PageRevocation::default();
        #[cfg(windows)]
        let pencil_nav = pencil_owner.weak();
        #[cfg(windows)]
        let pencil_load = pencil_owner.weak();
        let mut builder = builder
            .with_visible(false)
            .with_bounds(bounds)
            .with_initialization_script(PAGE_ACTIVITY)
            .with_navigation_handler(move |url| {
                #[cfg(windows)]
                pencil_nav.revoke();
                // NavigateToString uses a runtime-specific navigation URI. Only the
                // next application-requested HTML load receives this allowance.
                if pending_html.replace(false)
                    && (url.is_empty() || url == "about:blank" || url.starts_with("data:text/html"))
                {
                    return true;
                }
                if let Some((token, mode)) = history_page::mode_request(&url) {
                    if navigation_mode.get()
                        && click_shell.get() == Some(token)
                        && click_delivered.get() == Some(token)
                    {
                        let _ = internal_proxy.send_event(AppEvent::HistoryMode(
                            history_mode_host::Request {
                                tab_id,
                                generation,
                                workspace,
                                navigation_serial: internal_navigation_serial.get(),
                                token,
                                mode,
                            },
                        ));
                    }
                    return false;
                }
                if let Some(id) = history_page::visit_id(&url) {
                    if navigation_mode.get() {
                        if let Some(token) = click_shell
                            .get()
                            .filter(|t| click_delivered.get() == Some(*t))
                        {
                            let _ = internal_proxy.send_event(AppEvent::HistoryVisit {
                                tab_id,
                                generation,
                                workspace,
                                navigation_serial: internal_navigation_serial.get(),
                                token,
                                id,
                            });
                        }
                    }
                    return false;
                }
                if navigation_mode.get()
                    && url.starts_with("literust://home/?")
                    && url.len() <= 100_000
                {
                    if let Ok(parsed) = url::Url::parse(&url) {
                        if let Some((_, payload)) =
                            parsed.query_pairs().find(|(key, _)| key == "data")
                        {
                            if let Ok(command) = serde_json::from_str::<UiCommand>(&payload) {
                                if matches!(
                                    command,
                                    UiCommand::SaveHome { .. }
                                        | UiCommand::Navigate { .. }
                                        | UiCommand::HomeSuggest { .. }
                                        | UiCommand::HomeSearch { .. }
                                        | UiCommand::CancelHomeSuggest { .. }
                                ) {
                                    let _ = internal_proxy.send_event(AppEvent::InternalCommand {
                                        tab_id,
                                        generation,
                                        navigation_serial: internal_navigation_serial.get(),
                                        command,
                                    });
                                }
                            }
                        }
                    }
                    return false;
                }
                if navigation_mode.get()
                    && matches!(
                        url.as_str(),
                        "literust://appearance" | "literust://accounts"
                    )
                {
                    let _ = internal_proxy.send_event(AppEvent::InternalCommand {
                        tab_id,
                        generation,
                        navigation_serial: internal_navigation_serial.get(),
                        command: if url == storage::ACCOUNTS {
                            UiCommand::ShowAccounts
                        } else {
                            UiCommand::ShowAppearance
                        },
                    });
                    return false;
                }
                let allowed = permitted_page_navigation(&url)
                    && (url != "about:blank" || navigation_mode.get());
                if allowed && valid_web_url(&url) {
                    navigation_mode.set(false);
                    click_shell.set(None);
                    click_delivered.set(None);
                }
                if !allowed {
                    note_diagnostic(diagnostics::Event::NavigationRejected);
                }
                allowed
            })
            .with_permission_handler(site_permission_policy)
            .with_new_window_req_handler(move |url, _| {
                if valid_web_url(&url) {
                    let _ = popup_proxy.send_event(AppEvent::Popup {
                        tab_id,
                        generation,
                        url,
                    });
                }
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |event, url| {
                #[cfg(windows)]
                if matches!(event, PageLoadEvent::Started) {
                    pencil_load.revoke();
                }
                let _ = load_proxy.send_event(AppEvent::Page {
                    tab_id,
                    generation,
                    url,
                    loading: matches!(event, PageLoadEvent::Started),
                });
            })
            .with_document_title_changed_handler(move |title| {
                if matches!(title.as_str(), "Новая вкладка" | "New tab") {
                    startup_log("New tab document ready");
                }
                let _ = title_proxy.send_event(AppEvent::Title {
                    tab_id,
                    generation,
                    title,
                });
            });
        if self.data.cosmetic_filter {
            builder = builder.with_initialization_script(COSMETIC_FILTER);
        }
        let view = builder.build_as_child(&self.window)?;
        #[cfg(windows)]
        if self.private_mode {
            windows_platform::verify_private(&view)
                .map_err(|error| wry::Error::Io(std::io::Error::other(error)))?;
        }
        #[cfg(windows)]
        if self.page_environment.is_none() {
            let _ = windows_platform::color_scheme(&view, self.dark_theme());
            self.page_environment = Some(view.environment());
        }
        view.zoom(f64::from(self.data.browser_settings.zoom_percent) / 100.0)?;
        #[cfg(windows)]
        if let Some(tab) = self.data.tabs.iter().find(|tab| tab.id == tab_id) {
            if self.filter_enabled_for(&tab.url) {
                if let Err(err) = network_block::apply(&view, true) {
                    eprintln!("Network block rules failed to install: {err}");
                }
            }
        }
        #[cfg(windows)]
        let downloads = windows_platform::configure(
            &view,
            self.proxy.clone(),
            self.shortcuts.clone(),
            &self.downloads,
            self.data.password_autosave && !self.private_mode,
        )
        .map_err(|error| wry::Error::Io(std::io::Error::other(error.to_string())))?;
        #[cfg(not(windows))]
        let downloads = std::rc::Rc::new(std::cell::Cell::new(0));
        #[cfg(windows)]
        windows_platform::page_focus(&view, self.proxy.clone(), tab_id, generation)
            .map_err(|error| wry::Error::Io(std::io::Error::other(error.to_string())))?;
        #[cfg(windows)]
        let _ = webview_resources::watch_audio(&view, self.proxy.clone(), tab_id, generation);
        #[cfg(windows)]
        let history = std::rc::Rc::new(std::cell::RefCell::new(history_runtime::Runtime::new(
            generation,
            !self.private_mode && self.data.browser_settings.history_enabled,
        )));
        #[cfg(windows)]
        let (history_source, history_observer) = {
            let start_state = std::rc::Rc::downgrade(&history);
            let pencil_start = pencil_owner.weak();
            let pencil_finish = pencil_owner.weak();
            let finish_state = std::rc::Rc::downgrade(&history);
            let start_serial = navigation_serial.clone();
            let start_proxy = self.proxy.clone();
            let finish_proxy = self.proxy.clone();
            let observer = history_observer::install(
                &view,
                move |start| {
                    pencil_start.revoke();
                    let Some(state) = start_state.upgrade() else {
                        return;
                    };
                    if let Some(start) = start {
                        let kind = match start.kind {
                            history_observer::Kind::NewDocument => history_runtime::Kind::New,
                            history_observer::Kind::BackOrForward => {
                                history_runtime::Kind::BackForward
                            }
                            history_observer::Kind::Reload => history_runtime::Kind::Reload,
                            history_observer::Kind::Unknown => history_runtime::Kind::Unknown,
                        };
                        if state.borrow_mut().start(
                            start.id,
                            &start.requested,
                            start.redirected,
                            kind,
                        ) {
                            let serial = start_serial.get().wrapping_add(1);
                            start_serial.set(serial);
                            let _ = start_proxy.send_event(AppEvent::NativeHistoryStarted {
                                tab_id,
                                generation,
                                serial,
                            });
                        }
                    } else {
                        state.borrow_mut().missing_metadata();
                        let _ = start_proxy
                            .send_event(AppEvent::ObservationInvalidated { tab_id, generation });
                    }
                },
                move |complete| {
                    if complete.is_none() {
                        pencil_finish.revoke();
                    }
                    let Some(state) = finish_state.upgrade() else {
                        return;
                    };
                    if let Some(complete) = complete {
                        let event = state.borrow_mut().finish(
                            complete.id,
                            complete.success,
                            complete.source,
                            complete.title,
                        );
                        if let Some(event) = event {
                            let _ = finish_proxy.send_event(AppEvent::NativeHistoryFinished {
                                tab_id,
                                generation,
                                event,
                            });
                        }
                    } else {
                        state.borrow_mut().missing_metadata();
                        let _ = finish_proxy
                            .send_event(AppEvent::ObservationInvalidated { tab_id, generation });
                    }
                },
            )
            .ok();
            let gap_state = std::rc::Rc::downgrade(&history);
            let pencil_gap = pencil_owner.weak();
            let gap_serial = navigation_serial.clone();
            let gap_internal = allow_internal_navigation.clone();
            let gap_proxy = self.proxy.clone();
            let title_state = std::rc::Rc::downgrade(&history);
            let title_proxy = self.proxy.clone();
            let source = history_runtime::SourceGuard::install(
                &view,
                move |source| {
                    pencil_gap.revoke();
                    // Internal app-owned HTML has no web-history lineage. Same-document
                    // site movements invalidate the graph and queued document identity.
                    if !gap_internal.get() {
                        if let Some(state) = gap_state.upgrade() {
                            let idle = {
                                let mut state = state.borrow_mut();
                                state.same_document(source.as_deref());
                                state.can_end_loading_hint()
                            };
                            let serial = gap_serial.get().wrapping_add(1);
                            gap_serial.set(serial);
                            if idle {
                                let _ = gap_proxy.send_event(AppEvent::NativeHistoryGap {
                                    tab_id,
                                    generation,
                                    serial,
                                });
                            }
                        }
                    }
                },
                move |source, title| {
                    let Some(state) = title_state.upgrade() else {
                        return;
                    };
                    let update = state.borrow().capture_title(&source, title);
                    if let Some(update) = update {
                        let _ = title_proxy.send_event(AppEvent::NativeHistoryTitle {
                            tab_id,
                            generation,
                            update,
                        });
                    }
                },
            )
            .ok();
            // A missing gap guard cannot safely preserve web-document lineage.
            if observer.is_some() && source.is_some() {
                (source, observer)
            } else {
                (None, None)
            }
        };
        #[cfg(windows)]
        // The stable release does not install experimental native link
        // origin handlers except in an explicitly owned diagnostic process.
        let link_menu = if link_menu_probe::fixture_enabled()
            && !self.private_mode
            && history_source.is_some()
            && history_observer.is_some()
        {
            link_origin_native::Guard::install(
                &view,
                &self.link_origin,
                &history,
                &navigation_serial,
                tab_id,
                generation,
                self.proxy.clone(),
            )
            .ok()
        } else {
            None
        };
        Ok(LivePage {
            #[cfg(windows)]
            pencil_owner,
            #[cfg(windows)]
            _link_menu: link_menu,
            #[cfg(windows)]
            _history_source: history_source,
            #[cfg(windows)]
            _history_observer: history_observer,
            #[cfg(windows)]
            history,
            history_shell,
            history_shell_delivered,
            workspace: self.workspace_id(),
            allow_internal_navigation,
            pending_html_navigation,
            downloads,
            #[cfg(windows)]
            printing: Default::default(),
            view,
            last_used: self.usage_clock,
            last_visible: std::time::Instant::now(),
            generation,
            navigation_serial,
            #[cfg(windows)]
            idle_hint_approved: None,
            #[cfg(windows)]
            memory_hint_low: false,
            loading: false,
            foreground: false,
        })
    }

    pub(super) fn page_bounds(&self, base: Rect, id: u64) -> Rect {
        let Some(split) = self.data.split else {
            return base;
        };
        let Some(pane) = split.pane(id) else {
            return base;
        };
        let scale = self.window.scale_factor();
        let position = base.position.to_logical::<f64>(scale);
        let size = base.size.to_logical::<f64>(scale);
        let pane = split.bounds(
            layout::Bounds {
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
            },
            pane,
        );
        physical_rect(pane.x, pane.y, pane.width, pane.height, scale)
    }

    pub(super) fn is_visible_tab(&self, id: u64) -> bool {
        self.data
            .split
            .map_or_else(|| id == self.active_id(), |split| split.pane(id).is_some())
    }

    fn ensure_page(&mut self, id: u64) -> bool {
        let intent = if self.fresh_history_tabs.remove(&id) {
            NavigationIntent::New
        } else {
            NavigationIntent::Restore
        };
        self.ensure_page_as(id, intent)
    }

    fn ensure_page_as(&mut self, id: u64, intent: NavigationIntent) -> bool {
        if self
            .data
            .tabs
            .iter()
            .any(|t| t.id == id && storage::service_panel(&t.url).is_some())
        {
            return true;
        }
        if self.pages.contains_key(&id) {
            return true;
        }
        match self.make_view(id) {
            Ok(page) => {
                self.copy_controller_created(id, page.generation, intent);
                self.pages.insert(id, page);
                self.load_page(id, intent);
                true
            }
            Err(err) => {
                eprintln!("WebView2 controller creation: {err}");
                note_diagnostic(diagnostics::Event::ControllerFailed);
                self.notice_localized(
                    "Не удалось открыть страницу. Попробуйте снова открыть вкладку.",
                );
                false
            }
        }
    }

    // Both panes stay active. Cached background tabs keep DOM and scroll
    // position until evicted and reloaded through the same creation path.
    pub(super) fn show_active(&mut self) {
        #[cfg(windows)]
        self.pencil_boundary();
        self.cancel_checkpoint_refresh();
        self.smart_close_dismiss();
        let mut active = self.active_id();
        if let Some(split) = self.data.split {
            self.data.split = split.with_selection(&self.data.tabs, active);
        }
        self.usage_clock = self.usage_clock.saturating_add(1);
        let current_ready = self.ensure_page(active);
        if let Some(split) = self.data.split {
            let peer = split.tab(split.focus.other());
            let peer_ready = self.ensure_page(peer);
            if !current_ready || !peer_ready {
                self.data.split = None;
                if !current_ready && peer_ready {
                    self.data.active = self
                        .data
                        .tabs
                        .iter()
                        .position(|tab| tab.id == peer)
                        .unwrap_or(self.data.active);
                    active = peer;
                }
                self.persist();
            }
        }
        self.cancel_obsolete_suggestions();
        let split = self.data.split;
        let now = std::time::Instant::now();
        for (id, page) in &mut self.pages {
            let shown = *id == active || split.is_some_and(|split| split.pane(*id).is_some());
            if shown {
                page.last_used = self.usage_clock;
                page.last_visible = now;
            }
            if shown != page.foreground {
                if !shown {
                    page.last_visible = now;
                }
                page.foreground = shown;
                let _ = page.view.set_visible(
                    shown && (!self.appearance_open || self.panel.as_deref() == Some("vpn")),
                );
                #[cfg(windows)]
                {
                    page.idle_hint_approved = None;
                }
            }
        }
        self.resize();
        #[cfg(windows)]
        let foreground = windows_platform::is_foreground_window(&self.window);
        #[cfg(not(windows))]
        let foreground = self.window.is_focused();
        if self.ready && !self.appearance_open && foreground {
            let target = self
                .pages
                .get(&active)
                .map_or(&self.toolbar, |page| &page.view);
            let _ = target.focus();
        }
        self.refresh_release_candidates();
        self.enforce_page_budget();
        self.update_background_hints(now);
        self.sync_toolbar();
    }

    pub(super) fn load_active(&mut self) {
        self.load_active_as(NavigationIntent::Restore);
    }

    pub(super) fn load_active_as(&mut self, intent: NavigationIntent) {
        #[cfg(windows)]
        self.pencil_boundary();
        self.smart_close_dismiss();
        let id = self.active_id();
        #[cfg(windows)]
        if intent != NavigationIntent::Restore
            && valid_web_url(self.current_url())
            && !self.private_mode
            && self.data.browser_settings.history_enabled
        {
            let ambiguous = self
                .pages
                .get(&id)
                .is_some_and(|p| p.history.borrow().needs_rebind());
            if ambiguous {
                let safe_readonly = self.pages.get(&id).is_some_and(|page| {
                    !page.busy()
                        && page.allow_internal_navigation.get()
                        && page.history_shell_delivered.get().is_some()
                });
                if safe_readonly {
                    // This is a read-only History viewer being explicitly left.
                    self.pages.remove(&id);
                } else {
                    let notify = self
                        .pages
                        .get(&id)
                        .is_some_and(|page| page.history.borrow_mut().take_rebind_notice());
                    if notify {
                        // A web document can have unsaved input or beforeunload
                        // handlers. Never bypass its normal navigation.
                        self.notice(self.ui_language.pick(
                            "Часть посещений нельзя подтвердить. Навигация продолжится; откройте новую вкладку для возобновления записи дерева.",
                            "Some visits cannot be confirmed. Browsing continues; open a new tab to resume recording the tree.",
                        ));
                    }
                }
            }
        }

        if storage::service_panel(self.current_url()).is_some() {
            self.pages.remove(&id);
            if self.data.split.take().is_some() {
                // Back/forward or navigation can convert the visible tab into
                // a toolbar-only service. Return to standalone layout.
                self.show_active();
                return;
            }
        } else if self.pages.contains_key(&id) {
            self.load_page(id, intent);
        } else {
            self.ensure_page_as(id, intent);
            self.show_active();
        }
        self.sync_toolbar();
    }

    fn load_page(&mut self, id: u64, intent: NavigationIntent) {
        let Some(url) = self
            .data
            .tabs
            .iter()
            .find(|tab| tab.id == id)
            .map(|tab| tab.url.clone())
        else {
            return;
        };
        self.load_page_url_as(id, &url, intent);
    }

    pub(super) fn load_page_url(&mut self, id: u64, url: &str) {
        self.load_page_url_as(id, url, NavigationIntent::Restore);
    }

    fn load_page_url_as(&mut self, id: u64, url: &str, intent: NavigationIntent) {
        #[cfg(windows)]
        self.pencil_boundary();
        let Some(page) = self.pages.get(&id) else {
            return;
        };
        let token = page.navigation_serial.get().wrapping_add(1);
        #[cfg(windows)]
        page.history.borrow_mut().issue(intent, url);
        #[cfg(not(windows))]
        let _ = intent;
        page.history_shell.set((url == HISTORY).then_some(token));
        page.history_shell_delivered.set(None);
        page.navigation_serial.set(token);
        #[cfg(windows)]
        self.bind_explicit_revisit(id, url, token);
        // Explicit navigation/reload always uses the latest full Home template.
        self.forget_home_refresh(id);
        let html = match url {
            NEW_TAB => Some(literust_browser::newtab::render_with_profile_localized(
                &self.data,
                self.private_mode,
                self.local_profiles
                    .profiles
                    .iter()
                    .find(|p| p.id == current_profile_id()),
                self.ui_language,
            )),
            BOOKMARKS | HISTORY | DOWNLOADS => {
                Some(render_library(url, &self.data, self.ui_language, token))
            }
            _ => None,
        };
        #[cfg(windows)]
        let html = if url == HISTORY
            && self
                .pages
                .get(&id)
                .is_some_and(|page| page._history_observer.is_none())
        {
            html.map(|html| {
                html.replace(
                    "</body>",
                    &format!(
                        "<script>{}</script></body>",
                        history_page::batch_failed_script(token)
                    ),
                )
            })
        } else {
            html
        };
        let html = html.map(|html| self.themed_html(html));
        let block_for_url = self.filter_enabled_for(url);
        self.cancel_home_document_requests(id);
        if let Some(page) = self.pages.get_mut(&id) {
            // Adjust the CDP rule list before starting a toolbar-initiated navigation.
            // CDP completion is async: this is best-effort and not a security boundary.
            #[cfg(windows)]
            if let Err(err) = network_block::apply(&page.view, block_for_url) {
                eprintln!("Cannot apply per-site network rules: {err}");
            }
            #[cfg(not(windows))]
            let _ = block_for_url;
            if html.is_some() {
                let _ = page.view.set_background_color((16, 20, 33, 255));
            }
            page.loading = valid_web_url(url);
            page.allow_internal_navigation.set(html.is_some());
            page.pending_html_navigation.set(html.is_some());
            let result = match html {
                Some(html) => page.view.load_html(&html),
                None => page.view.load_url(url),
            };
            if let Err(err) = result {
                page.loading = false;
                #[cfg(windows)]
                page.history.borrow_mut().missing_metadata();
                eprintln!("Navigation failed: {err}");
            }
        }
    }

    /// A History tab can be cached in a Split pane, hidden tab, or parked
    /// workspace. Its HTML is a snapshot, so merely syncing the toolbar
    /// would leave erased visits readable. Do not reload any external page.
    pub(super) fn refresh_history_pages(&mut self) {
        let ids = self
            .pages
            .iter()
            .filter_map(|(&id, page)| {
                // This flag is cleared synchronously by the native navigation
                // handler when a page leaves internal HTML for an external site.
                if !page.allow_internal_navigation.get() {
                    return None;
                }
                self.data
                    .tab_in_workspace(page.workspace, id)
                    .is_some_and(|tab| tab.url == HISTORY)
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        for id in ids {
            self.load_page_url(id, HISTORY);
        }
    }
}
