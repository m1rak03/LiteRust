//! Native chrome presentation, toolbar state, drawer geometry, and internal library rendering.

use super::*;

#[derive(Serialize)]
struct ToolbarState<'a> {
    #[cfg(windows)]
    pencil_toolbar: Option<literust_browser::pencil_adapter_state::Model>,
    goal_summary: Option<literust_browser::goal_session::Summary<'a>>,
    #[cfg(windows)]
    heading_sync: literust_browser::split_heading_host::ToolbarState,
    settings_tab: bool,
    password_autosave: bool,
    base_palette: &'a Option<storage::Palette>,
    saved_palettes: &'a std::collections::BTreeMap<String, storage::Palette>,
    service_panel: Option<&'static str>,
    print_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkpoint_return: Option<checkpoint_return_host::Card<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkpoint_copied_context: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tab_observation: Option<checkpoint_return_host::TabObservation>,
    sidebar: &'a layout::Sidebar,
    local_profiles: Catalog,
    profile_details: Option<&'a ProfileDetails>,
    profile_scan_pending: bool,
    current_profile: &'a str,
    workspaces: Vec<WorkspaceSummary<'a>>,
    current_workspace: workspaces::Id,
    maximized: bool,
    shortcuts: &'a literust_browser::shortcuts::Shortcuts,
    shortcut_catalog: &'a [(&'static str, String, &'static str)],
    background_style: storage::BackgroundStyle,
    account_prompt_always: bool,
    hidden_tools: &'a [String],
    customization: storage::Customization,
    browser_settings: storage::BrowserSettings,
    search_engine: literust_browser::navigation::SearchEngine,
    online_suggestions: bool,
    tabs: Vec<TabSummary<'a>>,
    tab_groups: &'a [tab_groups::TabGroup],
    split: Option<SplitSummary<'a>>,
    appearance: storage::Appearance,
    dock_position: layout::DockPosition,
    vpn_enabled: bool,
    vpn_system_scope: bool,
    vpn_system_running: bool,
    vpn_running: bool,
    vpn_nodes: Vec<&'a str>,
    vpn_details: Vec<String>,
    vpn_probe: String,
    vpn_import_error: String,
    vpn_apply_error: String,
    vpn_probing: bool,
    vpn_selected: usize,
    vpn_importing: bool,
    active: usize,
    url: &'a str,
    loading: bool,
    translation_document: Option<TranslationDocument>,
    bookmarked: bool,
    bookmarks: usize,
    history: usize,
    downloads: usize,
    can_back: bool,
    can_forward: bool,
    live_ids: Vec<u64>,
    private_mode: bool,
    cosmetic_filter: bool,
    network_blocking: bool,
    site_host: Option<String>,
    site_adblock_exception: bool,
    live_tab_budget: u8,
    resource_mode: tab_resources::Mode,
    background_policy: tab_resources::BackgroundPolicy,
    url_warning: Option<String>,
    auto_discard: bool,
}

#[derive(Serialize)]
struct WorkspaceSummary<'a> {
    id: workspaces::Id,
    name: &'a str,
    display: &'a workspaces::Display,
}

#[derive(Serialize)]
struct TabSummary<'a> {
    goal_marked: bool,
    #[cfg(windows)]
    #[serde(skip_serializing_if = "Option::is_none")]
    link_group: Option<link_origin_native::Preview>,
    id: u64,
    group: Option<u32>,
    title: &'a str,
    icon: &'static str,
    split_eligible: bool,
}

#[derive(Serialize)]
struct SplitSummary<'a> {
    #[serde(flatten)]
    layout: split_view::SplitView,
    urls: [&'a str; 2],
    warnings: [Option<String>; 2],
}

impl Browser {
    pub(super) fn refresh_newtabs(&mut self) {
        // Presentation updates are non-destructive; a Home editor can be open
        // in either Split pane, in another tab, or parked in a workspace.
        let script = literust_browser::newtab::presentation_script(&self.data, self.ui_language);
        for &id in self.pages.keys() {
            self.sync_home_presentation_page(id, &script);
        }
        self.sync_workspace_style();
        // Icons/profile avatar and other full-template changes are refreshed
        // through a guarded release of hidden clean Home documents only.
        self.schedule_home_refresh();
    }
    pub(super) fn sync_home_presentation_page(&self, id: u64, script: &str) {
        if let Some(page) = self.pages.get(&id).filter(|page| {
            page.allow_internal_navigation.get()
                && self
                    .data
                    .tab_in_workspace(page.workspace, id)
                    .is_some_and(|tab| tab.url == NEW_TAB)
        }) {
            let _ = page.view.evaluate_script(script);
        }
    }
    pub(super) fn sync_icons(&self) {
        if let Ok(json) = serde_json::to_string(&self.data.custom_icons) {
            let script = format!("window.setCustomIcons?.({json});");
            let _ = self.toolbar.evaluate_script(&script);
            let _ = self.dock.evaluate_script(&script);
        }
    }
    pub(super) fn update_app_icon(&self) {
        use base64::Engine;
        let rgba = base64::engine::general_purpose::STANDARD
            .decode(&self.data.app_icon_rgba)
            .ok();
        self.window.set_window_icon(
            rgba.and_then(|bytes| tao::window::Icon::from_rgba(bytes, 64, 64).ok())
                .or_else(|| {
                    tao::window::Icon::from_rgba(
                        include_bytes!("../packaging/default-icon.rgba").to_vec(),
                        64,
                        64,
                    )
                    .ok()
                }),
        );
        #[cfg(windows)]
        if !self.private_mode {
            let root = profile_root();
            let icon = root.join("custom.ico");
            let icon_path = if let Some(bytes) = self
                .data
                .custom_icons
                .get("app")
                .and_then(|value| literust_browser::icons::ico(value))
            {
                if fs::write(&icon, bytes).is_err() {
                    return;
                }
                icon
            } else {
                let _ = fs::remove_file(&icon);
                match std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|p| p.join("literust.ico")))
                {
                    Some(p) => p,
                    None => return,
                }
            };
            // Fixed script; user-supplied image bytes never become shell code.
            let script = r#"$s=New-Object -ComObject WScript.Shell;foreach($p in @((Join-Path ([Environment]::GetFolderPath('Desktop')) 'LiteRust.lnk'),(Join-Path ([Environment]::GetFolderPath('Programs')) 'LiteRust/LiteRust.lnk'))){if(Test-Path $p){$l=$s.CreateShortcut($p);if($l.TargetPath -eq $env:LITERUST_EXE){$l.IconLocation=$env:LITERUST_ICON;$l.Save()}}}"#;
            use std::os::windows::process::CommandExt;
            let Ok(powershell) =
                security::windows_system_binary("WindowsPowerShell/v1.0/powershell.exe")
            else {
                return;
            };
            let _ = Command::new(powershell)
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .env("LITERUST_ICON", icon_path)
                .env("LITERUST_EXE", std::env::current_exe().unwrap_or_default())
                .creation_flags(0x08000000)
                .spawn();
        }
    }

    pub(super) fn sync_home(&self, persisted: bool) {
        let Some(value) = self.data.active_home() else {
            return;
        };
        let json = literust_browser::home::script_json(value);
        for tab in self.data.tabs.iter().filter(|tab| tab.url == NEW_TAB) {
            if let Some(page) = self.pages.get(&tab.id).filter(|page| {
                page.workspace == self.workspace_id() && page.allow_internal_navigation.get()
            }) {
                let _ = page
                    .view
                    .evaluate_script(&format!("if(location.href==='about:blank'||location.href.startsWith('data:text/html'))window.homeSync?.({json},{persisted});"));
            }
        }
    }

    pub(super) fn sync_toolbar(&self) {
        #[cfg(windows)]
        self.sync_lineage();
        let url = self.current_url();
        let goal_mark = literust_browser::goal_session::active_mark(&self.data, self.private_mode);
        let state = ToolbarState {
            #[cfg(windows)]
            pencil_toolbar: self.pencil_toolbar_model(),
            goal_summary: literust_browser::goal_session::summary(&self.data, self.private_mode),
            #[cfg(windows)]
            heading_sync: self.heading_state(),
            settings_tab: url == storage::SETTINGS,
            service_panel: storage::service_panel(url),
            print_source: self.print_source(),
            checkpoint_return: self.checkpoint_return_card(),
            checkpoint_copied_context: self.copied_context_payload(),
            tab_observation: self.tab_observation(),
            base_palette: &self.data.base_palette,
            saved_palettes: &self.data.saved_palettes,
            password_autosave: self.data.password_autosave && !self.private_mode,
            sidebar: &self.data.sidebar,
            local_profiles: self.local_profiles.for_ui(if self.private_mode {
                ""
            } else {
                current_profile_id()
            }),
            profile_details: self.profile_details.as_ref(),
            profile_scan_pending: self.profile_scan_pending,
            current_profile: current_profile_id(),
            workspaces: self
                .data
                .workspaces
                .items()
                .iter()
                .map(|space| WorkspaceSummary {
                    id: space.id,
                    name: &space.name,
                    display: &space.display,
                })
                .collect(),
            current_workspace: self.workspace_id(),
            maximized: self.window.is_maximized(),
            background_style: self.data.background_style,
            account_prompt_always: self.data.account_prompt_always,
            hidden_tools: &self.data.hidden_tools,
            tabs: self
                .data
                .tabs
                .iter()
                .map(|t| {
                    let (icon, title) = match t.url.as_str() {
                        NEW_TAB => ("home", self.ui_language.pick("Новая вкладка", "New tab")),
                        storage::OFFICE => (
                            "print",
                            self.ui_language.pick("Офисный центр", "Office Center"),
                        ),
                        storage::SETTINGS => {
                            ("settings", self.ui_language.pick("Настройки", "Settings"))
                        }
                        storage::APPEARANCE => (
                            "appearance",
                            self.ui_language.pick("Оформление", "Appearance"),
                        ),
                        storage::PASSWORDS => ("key", self.ui_language.pick("Пароли", "Passwords")),
                        storage::ABOUT => (
                            "info",
                            self.ui_language.pick("О браузере", "About LiteRust"),
                        ),
                        storage::ACCOUNTS => {
                            ("user", self.ui_language.pick("Аккаунты", "Accounts"))
                        }
                        BOOKMARKS => ("bookmarks", self.ui_language.pick("Закладки", "Bookmarks")),
                        HISTORY => ("history", self.ui_language.pick("История", "History")),
                        DOWNLOADS => ("downloads", self.ui_language.pick("Загрузки", "Downloads")),
                        _ => ("globe", t.title.as_str()),
                    };
                    TabSummary {
                        goal_marked: goal_mark.is_some() && t.goal_mark == goal_mark,
                        #[cfg(windows)]
                        link_group: self.link_preview(t.id),
                        id: t.id,
                        group: t.group,
                        title,
                        icon,
                        split_eligible: split_view::SplitView::supports_tab(t),
                    }
                })
                .collect(),
            tab_groups: self.data.tab_groups.entries(),
            split: self.data.split.map(|layout| SplitSummary {
                layout,
                urls: layout.panes.map(|id| {
                    self.data
                        .tabs
                        .iter()
                        .find(|tab| tab.id == id && !tab.url.starts_with("literust://"))
                        .map_or("", |tab| tab.url.as_str())
                }),
                warnings: layout.panes.map(|id| {
                    self.data
                        .tabs
                        .iter()
                        .find(|tab| tab.id == id)
                        .and_then(|tab| security::hostname_warning(&tab.url))
                        .map(|warning| literust_browser::i18n::template(warning, self.ui_language))
                }),
            }),
            customization: self.data.customization,
            shortcuts: &self.data.shortcuts,
            shortcut_catalog: &self.shortcut_catalog,
            browser_settings: self.data.browser_settings.clone(),
            appearance: self.data.appearance,
            search_engine: self.data.search_engine,
            online_suggestions: self.data.online_suggestions && !self.private_mode,
            dock_position: self.data.dock_position,
            vpn_enabled: self.vpn_vault.enabled,
            vpn_system_scope: self.vpn_vault.system_scope,
            vpn_system_running: self.system_vpn_running(),
            vpn_running: self.vpn_running,
            vpn_nodes: self
                .vpn_vault
                .nodes
                .iter()
                .map(|n| n.name.as_str())
                .collect(),
            vpn_details: self.vpn_vault.nodes.iter().map(vpn::description).collect(),
            vpn_probe: literust_browser::i18n::template(&self.vpn_probe, self.ui_language),
            vpn_import_error: literust_browser::i18n::template(
                self.vpn_import_error,
                self.ui_language,
            ),
            vpn_apply_error: literust_browser::i18n::template(
                self.vpn_apply_error,
                self.ui_language,
            ),
            vpn_probing: self.vpn_probing,
            vpn_selected: self.vpn_vault.selected,
            vpn_importing: self.vpn_importing,
            active: self.data.active,
            url: if url == NEW_TAB { "" } else { url },
            loading: self
                .pages
                .get(&self.active_id())
                .is_some_and(|page| page.loading),
            translation_document: self.translation_document(),
            bookmarked: self.data.bookmarked(url),
            bookmarks: self.data.bookmarks.len(),
            history: self.data.history.len(),
            downloads: self.data.downloads.len(),
            can_back: self.data.tabs[self.data.active].can_go_back(),
            can_forward: self.data.tabs[self.data.active].can_go_forward(),
            live_ids: self
                .pages
                .iter()
                .filter_map(|(id, page)| (page.workspace == self.workspace_id()).then_some(*id))
                .collect(),
            private_mode: self.private_mode,
            cosmetic_filter: self.data.cosmetic_filter,
            network_blocking: self.data.network_blocking,
            site_host: storage::site_host(url),
            site_adblock_exception: self.data.adblock_exception_for(url),
            live_tab_budget: self.data.live_tab_budget,
            resource_mode: self.resource_mode(),
            background_policy: self.data.background_policy,
            url_warning: security::hostname_warning(url)
                .map(|warning| literust_browser::i18n::template(warning, self.ui_language)),
            auto_discard: self.data.auto_discard,
        };
        if let Ok(payload) = serde_json::to_string(&state) {
            let dock_state = serde_json::json!({"sidebar":self.data.sidebar,"peek":self.dock_peek,"manual":self.dock_expanded,"expanded":self.dock_peek||self.dock_expanded||self.data.sidebar.mode=="pinned","appearance":self.data.appearance,"position":self.data.dock_position,"customization":self.data.display_customization(),"animations":self.data.customization.animations,"vpn_enabled":self.vpn_vault.enabled,"vpn_running":self.vpn_running && (!self.vpn_vault.system_scope || self.system_vpn_running())});
            let dock_state = dock_state.to_string();
            let mut previous = self.dock_state_cache.borrow_mut();
            if *previous != dock_state
                && self
                    .dock
                    .evaluate_script(&format!("window.dockUpdate?.({dock_state});"))
                    .is_ok()
            {
                *previous = dock_state;
            }
            let mut previous = self.toolbar_state_cache.borrow_mut();
            if !self.ready || *previous != payload {
                match self
                    .toolbar
                    .evaluate_script(&format!("window.browserUpdate?.({payload});"))
                {
                    Ok(()) if self.ready => *previous = payload,
                    Ok(()) => {}
                    Err(error) => eprintln!("Cannot update toolbar: {error}"),
                }
            }
        }
        self.sync_manager();
        self.sync_work_reminders();
        self.sync_work_center();
        self.sync_page_evidence();
    }

    pub(super) fn sync_manager(&self) {
        match self.panel.as_deref() {
            Some("tools") => self.sync_notes(None),
            Some("bookmarks-manager") => {
                let bookmarks = serde_json::json!({
                    "items": self.data.bookmarks, "folders": self.data.bookmark_folders
                });
                let _ = self
                    .toolbar
                    .evaluate_script(&format!("window.bookmarkManagerUpdate?.({bookmarks});"));
            }
            Some("downloads-manager") => {
                let entries: Vec<_> = self.data.downloads.iter().rev().map(|entry| {
                    #[cfg(windows)]
                    let live = self.downloads.progress(entry.id);
                    #[cfg(not(windows))]
                    let live: Option<storage::DownloadProgress> = None;
                    let name = page_tools::download_label(&entry.file);
                    serde_json::json!({
                        "id": entry.id, "name": name, "search_name": page_tools::download_search_name(&entry.file),
                        "source": entry.url, "status": entry.state(),
                        "started_at": entry.started_at, "has_folder": Path::new(&entry.file).is_absolute(),
                        "progress": live.unwrap_or(storage::DownloadProgress {
                            received: entry.received, total: entry.total, ..Default::default()
                        })
                    })
                }).collect();
                if let Ok(json) = serde_json::to_string(&entries) {
                    let _ = self
                        .toolbar
                        .evaluate_script(&format!("window.downloadManagerUpdate?.({json});"));
                }
            }
            _ => {}
        }
    }

    fn sync_notes(&self, select: Option<u64>) {
        if self.panel.as_deref() != Some("tools") {
            return;
        }
        let mut cache = self.note_cache.borrow_mut();
        let current = &self.data.notebook;
        if select.is_none() && cache.as_ref() == Some(current) {
            return;
        }
        let changes: Vec<_> = current
            .entries()
            .iter()
            .filter(|note| cache.as_ref().and_then(|old| old.get(note.id)) != Some(note.as_ref()))
            .collect();
        let removed: Vec<_> = cache
            .as_ref()
            .into_iter()
            .flat_map(notes::Notebook::entries)
            .filter(|note| current.get(note.id).is_none())
            .map(|note| note.id)
            .collect();
        let update = literust_browser::home::script_json(&serde_json::json!({
            "changes":changes,"removed":removed,"select":select,"reset":cache.is_none(),
        }));
        if self
            .toolbar
            .evaluate_script(&format!("window.notesUpdate?.({update});"))
            .is_ok()
        {
            *cache = Some(current.clone());
        }
    }

    pub(super) fn note_status(&self, message: &'static str) {
        let message = literust_browser::home::script_json(&literust_browser::i18n::template(
            message,
            self.ui_language,
        ));
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.noteStatus?.({message});"));
    }

    pub(super) fn note_changed(&mut self, select: Option<u64>) {
        self.sync_notes(select);
        if self.private_mode {
            self.note_status("Заметка сохранена в этом приватном окне.");
        } else {
            self.note_save_at =
                Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
            self.note_status("Сохранение заметки…");
        }
    }

    pub(super) fn translation_document(&self) -> Option<TranslationDocument> {
        let tab = self.active_id();
        let page = self.pages.get(&tab)?;
        (valid_web_url(self.current_url())
            && !page.loading
            && !page.allow_internal_navigation.get())
        .then_some(TranslationDocument {
            tab,
            view: page.generation,
            navigation: page.navigation_serial.get(),
        })
    }

    pub(super) fn take_current_translation(&mut self) -> Option<String> {
        let (document, text) = self.translation_selection.take()?;
        (self.panel.as_deref() == Some("tools") && self.translation_document() == Some(document))
            .then_some(text)
    }

    pub(super) fn request_translation(&mut self) {
        self.translation_selection = None;
        self.translation_request = self.translation_request.wrapping_add(1);
        let Some(document) = self.translation_document() else {
            self.translation_preview(None, None);
            return;
        };
        let page = &self.pages[&document.tab];
        let request = self.translation_request;
        let proxy = self.proxy.clone();
        if page
            .view
            .evaluate_script_with_callback(
                r"(() => {
              let snippet = '';
              for (const char of window.getSelection()?.toString() || '') {
                if (snippet.length >= 1000) break;
                snippet += char;
              }
              return snippet;
            })()",
                move |json| {
                    let _ = proxy.send_event(AppEvent::TranslationSelected {
                        document,
                        request,
                        text: page_tools::selected_text(&json),
                    });
                },
            )
            .is_err()
        {
            self.translation_preview(None, Some(document));
        }
    }

    pub(super) fn translation_preview(
        &self,
        text: Option<&str>,
        document: Option<TranslationDocument>,
    ) {
        let payload = literust_browser::home::script_json(&text);
        let origin = literust_browser::home::script_json(&document);
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.translationPreview?.({payload},{origin});"));
    }

    pub(super) fn save_page(&self) {
        let Some(page) = self
            .pages
            .get(&self.active_id())
            .filter(|_| valid_web_url(self.current_url()))
        else {
            self.notice_localized("Откройте сайт, чтобы сохранить страницу.");
            return;
        };
        if page.printing() {
            self.notice_localized("Дождитесь окончания печати или сохранения.");
            return;
        }
        #[cfg(windows)]
        if windows_platform::save_page(&page.view, page.printing.clone(), self.proxy.clone())
            .is_ok()
        {
            return;
        }
        self.notice_localized("Для сохранения страницы обновите Microsoft WebView2 Runtime.");
    }

    pub(super) fn open_service(&mut self, url: &str) {
        if self.current_url() == url {
            if let Some(panel) = storage::service_panel(url) {
                let _ = self
                    .toolbar
                    .evaluate_script(&format!("window.openPanel?.('{panel}');"));
            }
            return;
        }
        if let Some(index) = self.data.tabs.iter().position(|tab| tab.url == url) {
            self.data.split = None;
            self.data.active = index;
            self.show_active();
            self.persist();
        } else if self.data.tabs.len() < MAX_TABS {
            self.data.split = None;
            self.new_tab(Some(url));
        } else {
            self.notice_localized("Достигнут лимит 24 вкладок.");
        }
    }

    pub(super) fn vpn_import_failed(&mut self, message: &'static str) {
        self.vpn_import_error = message;
        self.notice_localized(message);
    }

    pub(super) fn vpn_apply_failed(&mut self, message: &'static str) {
        self.vpn_apply_error = message;
        self.notice_localized(message);
    }

    pub(super) fn notice_localized(&self, message: &str) {
        self.notice(&literust_browser::i18n::template(message, self.ui_language));
    }

    pub(super) fn notice(&self, message: &str) {
        if let Ok(text) = serde_json::to_string(message) {
            let _ = self
                .toolbar
                .evaluate_script(&format!("window.browserNotice?.({text});"));
        }
    }

    pub(super) fn filter_enabled_for(&self, url: &str) -> bool {
        self.data.network_blocking && !self.data.adblock_exception_for(url)
    }

    pub(super) fn update_filter_for_live_pages(&self) {
        #[cfg(windows)]
        for (tab_id, page) in &self.pages {
            if let Ok(url) = page.view.url() {
                if let Err(err) = network_block::apply(&page.view, self.filter_enabled_for(&url)) {
                    eprintln!("Cannot update network filtering for tab {tab_id}: {err}");
                }
            }
        }
    }

    pub(super) fn frame_inset(&self) -> f64 {
        if self.window.is_maximized() {
            0.0
        } else {
            6.0
        }
    }

    pub(super) fn content_top(&self) -> f64 {
        TOOLBAR_HEIGHT
            + if self.data.split.is_some() {
                SPLIT_TOOLBAR_HEIGHT
            } else {
                0.0
            }
    }

    fn toolbar_height(&self) -> f64 {
        let height = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor())
            .height;
        if self.appearance_open {
            (height - 2.0 * self.frame_inset()).max(self.content_top())
        } else {
            (self.content_top()
                + f64::from(self.suggestion_rows) * 34.0
                + if self.suggestion_rows > 0 { 8.0 } else { 0.0 })
            .min((height - 2.0 * self.frame_inset()).max(self.content_top()))
        }
    }

    pub(super) fn themed_html(&self, html: String) -> String {
        let settings = serde_json::to_string(&self.data.appearance).unwrap_or_default();
        let customization =
            serde_json::to_string(&self.data.display_customization()).unwrap_or_default();
        html.replace(
            "</head>",
            &format!(
                "<script>{APPEARANCE_SCRIPT}\nwindow.applyAppearance({settings});window.applyCustomization({customization});</script></head>"
            ),
        )
    }

    pub(super) fn layout_bounds(&self) -> (Rect, Rect) {
        let scale = self.window.scale_factor();
        let inset = self.frame_inset();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        let (mut dock, page) = layout::arrange_sidebar(
            size.width - 2.0 * inset,
            size.height - 2.0 * inset,
            self.content_top(),
            self.data.dock_position,
            &self.data.sidebar,
            self.dock_expanded,
        );
        if self.dock_peek
            && !self.dock_expanded
            && self.data.dock_position == layout::DockPosition::Left
        {
            dock = layout::peek_sidebar(dock, size.width - 2.0 * inset);
        }
        (
            physical_rect(
                dock.x + inset,
                dock.y + inset,
                dock.width,
                dock.height,
                scale,
            ),
            physical_rect(
                page.x + inset,
                page.y + inset,
                page.width,
                page.height,
                scale,
            ),
        )
    }

    pub(super) fn chrome_background(data: &BrowserData) -> (u8, u8, u8, u8) {
        let prefs = data.display_customization();
        let theme = usize::from(data.appearance.theme);
        let palette = theme / 5;
        let hue = [
            155., 205., 265., 335., 35., 175., 235., 12., 85., 295., 215.,
        ]
        .get(palette)
        .copied()
        .unwrap_or_else(|| (palette.saturating_sub(11) as f64 * 360. / 55. + 0.7) % 360.);
        let saturation = match palette {
            10 => 0.06,
            0..=9 => 0.24,
            _ => (18 + (palette - 11) % 5 * 6) as f64 / 100.,
        };
        let light = [0.07_f64, 0.13, 0.97, 0.94, 0.][theme % 5];
        let channel = |n: f64| {
            let k = (n + hue / 30.) % 12.;
            ((light - saturation * light.min(1. - light) * (k - 3.).min(9. - k).clamp(-1., 1.))
                * 255.)
                .round() as u8
        };
        let base = prefs
            .background_color
            .map(|rgb| [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8])
            .unwrap_or_else(|| [channel(0.), channel(8.), channel(4.)]);
        let rgb = prefs.palette[6].map_or(base, |rgba| {
            let alpha = rgba & 255;
            std::array::from_fn(|i| {
                let fg = (rgba >> [24, 16, 8][i]) & 255;
                ((fg * alpha + u32::from(base[i]) * (255 - alpha) + 127) / 255) as u8
            })
        });
        (rgb[0], rgb[1], rgb[2], 255)
    }

    pub(super) fn dark_theme(&self) -> bool {
        !matches!(self.data.appearance.theme % 5, 2 | 3)
    }

    pub(super) fn animate_drawer(&mut self) {
        let Some(animation) = self.dock_animation.as_ref() else {
            return;
        };
        let progress = animation.started.elapsed().as_secs_f64() / 0.2;
        let (bounds, _) = self.layout_bounds();
        let scale = self.window.scale_factor();
        let size = bounds.size.to_logical::<f64>(scale);
        // Snap to the same bounds as the page layout, including after resize or DPI changes.
        if progress >= 1.0 {
            let _ = self.dock.set_bounds(bounds);
            self.dock_width.set(size.width);
            self.dock_animation = None;
            return;
        }
        let width =
            animation.from + (size.width - animation.from) * (1.0 - (1.0 - progress).powi(3));
        let mut position = bounds.position.to_logical::<f64>(scale);
        if matches!(self.data.dock_position, layout::DockPosition::Right) {
            position.x += size.width - width;
        }
        if (width - self.dock_width.get()).abs() >= 0.5 {
            let _ = self.dock.set_bounds(physical_rect(
                position.x,
                position.y,
                width,
                size.height,
                scale,
            ));
            self.dock_width.set(width);
        }
    }

    pub(super) fn resize(&self) {
        #[cfg(windows)]
        self.pencil_boundary();
        let _ = self.toolbar.evaluate_script(&format!(
            "window.updateWindowState?.({});",
            self.window.is_maximized()
        ));
        let scale = self.window.scale_factor();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        #[cfg(windows)]
        {
            if self.panel.as_deref() == Some("vpn")
                && storage::service_panel(self.current_url()).is_none()
            {
                let w = size.width - 2.0 * self.frame_inset();
                let px = |value: f64| (value.max(0.0) * scale).round() as i32;
                let clipped = windows_platform::popup_region(
                    &self.toolbar,
                    Some((
                        px(w),
                        px(self.content_top()),
                        px((w - 570.0).max(10.0)),
                        px(w - 10.0),
                        px((self.content_top() + 440.0).min(self.toolbar_height())),
                    )),
                );
                if clipped.is_ok() {
                    self.vpn_clipped.set(true);
                }
            } else if self.vpn_clipped.get()
                && windows_platform::popup_region(&self.toolbar, None).is_ok()
            {
                self.vpn_clipped.set(false);
            }
        }
        let _ = self.toolbar.set_bounds(physical_rect(
            self.frame_inset(),
            self.frame_inset(),
            size.width - 2.0 * self.frame_inset(),
            self.toolbar_height(),
            scale,
        ));
        let (dock_bounds, bounds) = self.layout_bounds();
        if self.dock_animation.is_none() {
            self.dock_width.set(
                dock_bounds
                    .size
                    .to_logical::<f64>(self.window.scale_factor())
                    .width,
            );
            let _ = self.dock.set_bounds(dock_bounds);
        }
        for (id, page) in &self.pages {
            let _ = page.view.set_bounds(self.page_bounds(bounds, *id));
        }
        #[cfg(windows)]
        {
            let _ = windows_platform::raise(if self.appearance_open || self.suggestion_rows > 0 {
                &self.toolbar
            } else {
                &self.dock
            });
            self.office_reader_resize();
        }
    }
}

fn library_row(href: &str, title: &str, subtitle: &str, badge: &str) -> String {
    let label = if title.is_empty() { href } else { title };
    format!(
        "<a class=\"entry\" href=\"{}\" title=\"{}\"><span class=\"entry-text\"><strong>{}</strong><small>{}</small></span><span class=\"tag\">{}</span></a>",
        escape_html(href), escape_html(href), escape_html(label),
        escape_html(subtitle), escape_html(badge)
    )
}

pub(super) fn render_library(
    kind: &str,
    data: &BrowserData,
    language: storage::Language,
    token: u64,
) -> String {
    let (title, lead, entries): (&str, &str, Vec<String>) = match kind {
        BOOKMARKS => ("Закладки", "Избранные сайты. Звёздочка в адресной строке добавляет или удаляет закладку.",
            data.bookmarks.iter().rev().map(|b| library_row(&b.url, &b.title, &b.url, "★")).collect()),
        HISTORY => ("История", "Сохранённые посещения (до 1500). Историю можно очистить через меню ⋯ вверху.", vec![]),
        DOWNLOADS => ("Загрузки", "Список загрузок. Файлы сохраняет движок WebView2; здесь отображается их статус.",
            data.downloads.iter().rev().take(150).map(|d| {
                // This page must not expose local file:// links or paths as hrefs.
                format!("<div class=\"entry\"><span class=\"entry-text\"><strong class=\"download-name\">{}</strong><small>{}</small></span><span class=\"tag\">{}</span></div>",
                    escape_html(&page_tools::download_label(&d.file)),
                    escape_html(&d.url), escape_html(&literust_browser::i18n::template(&d.status, language)))
            }).collect()),
        _ => ("LiteRust", "", vec![]),
    };
    let content = if kind == HISTORY {
        String::new()
    } else if entries.is_empty() {
        literust_browser::i18n::template(
            "<div class=\"empty\">Здесь пока ничего нет</div>",
            language,
        )
    } else {
        entries.join("\n")
    };
    let template = literust_browser::i18n::template(LIBRARY, language);
    let template = if kind == HISTORY {
        history_page::enhance(&template, language, token, data.history_view_mode)
    } else {
        template
    };
    template
        .replace(
            "__TITLE__",
            &literust_browser::i18n::template(title, language),
        )
        .replace(
            "__LEAD__",
            &literust_browser::i18n::template(lead, language),
        )
        .replace("<!-- ENTRIES -->", &content)
}
