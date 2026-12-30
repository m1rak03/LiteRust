//! Profile persistence, shared settings, workspace selection, and bookmark export.

use super::*;

impl Browser {
    pub(super) fn update_profiles(&mut self, result: std::io::Result<Catalog>) {
        match result {
            Ok(catalog) => {
                self.local_profiles = catalog;
                self.invalidate_profile_details();
            }
            Err(error) => self.notice_localized(&error.to_string()),
        }
    }

    pub(super) fn invalidate_profile_details(&mut self) {
        self.profile_revision = self.profile_revision.wrapping_add(1);
        self.profile_details = None;
        self.scan_profiles();
        self.sync_toolbar();
    }

    pub(super) fn scan_profiles(&mut self) {
        if self.private_mode || self.profile_scan_pending {
            return;
        }
        let revision = self.profile_revision;
        let proxy = self.proxy.clone();
        self.profile_scan_pending = true;
        self.sync_toolbar();
        std::thread::spawn(move || {
            let base = app_root();
            let result = Catalog::load(&base).and_then(|catalog| {
                let details = catalog.details(&base)?;
                Ok((catalog, details))
            });
            let _ = proxy.send_event(AppEvent::ProfilesScanned { revision, result });
        });
    }

    pub(super) fn on_profiles_scanned(
        &mut self,
        revision: u64,
        result: std::io::Result<(Catalog, ProfileDetails)>,
    ) {
        self.profile_scan_pending = false;
        if revision != self.profile_revision {
            self.scan_profiles();
            return;
        }
        match result {
            Ok((catalog, details)) => {
                self.local_profiles = catalog;
                self.profile_details = Some(details);
            }
            Err(error) => self.notice_localized(&error.to_string()),
        }
        self.sync_toolbar();
    }

    pub(super) fn write_profile_backup(&self, snapshot: &BrowserData) {
        if self.private_mode {
            return;
        }
        let path = profile_root().join("Backups");
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path = path.join(format!("browser-data-{timestamp}.json"));
        match fs::create_dir_all(path.parent().expect("backup directory"))
            .and_then(|()| snapshot.backup_metadata(&path))
        {
            Ok(()) => self.notice(&format!(
                "{}: {}",
                self.ui_language
                    .pick("Резервная копия сохранена", "Backup saved"),
                path.display()
            )),
            Err(error) => self.notice(&format!(
                "{}: {error}",
                self.ui_language.pick(
                    "Не удалось создать резервную копию",
                    "Unable to create backup"
                )
            )),
        }
    }

    pub(super) fn persist(&self) {
        if !self.private_mode {
            self.dirty.set(true);
        }
    }

    pub(super) fn session(&self) -> window_session::WindowSession {
        let size = self.window.inner_size();
        let placement = self
            .window
            .outer_position()
            .ok()
            .filter(|_| !self.window.is_minimized())
            .and_then(|p| {
                let current = window_session::Placement {
                    x: p.x,
                    y: p.y,
                    width: size.width,
                    height: size.height,
                    maximized: self.window.is_maximized(),
                };
                current.valid().then_some(current)
            });
        window_session::WindowSession {
            tabs: self.data.tabs.clone(),
            tab_groups: self.data.tab_groups.clone(),
            split: self.data.split,
            active: self.data.active,
            placement: placement.or(self.data.placement),
            workspace: self.data.workspace.clone(),
        }
    }

    pub(super) fn apply_page_zoom(&self) {
        #[cfg(windows)]
        self.pencil_boundary();
        let zoom = f64::from(self.data.browser_settings.zoom_percent) / 100.0;
        for page in self.pages.values() {
            let _ = page.view.zoom(zoom);
        }
    }

    pub(super) fn use_shared_profile(&mut self, profile: std::rc::Rc<storage::ProfileData>) {
        #[cfg(windows)]
        self.pencil_boundary();
        // Record a real shared checkpoint revision boundary, including any
        // later return to a previous cloned store. The copied destination
        // card is independent; only pending review/restore is revoked.
        if self.data.task_checkpoints.copy_revision() != profile.task_checkpoints.copy_revision() {
            self.copy_panel_boundary();
        }
        let zoom_changed =
            profile.browser_settings.zoom_percent != self.data.browser_settings.zoom_percent;
        let rules_changed = profile.network_blocking != self.data.network_blocking
            || profile.adblock_exceptions != self.data.adblock_exceptions;
        let icon_changed = profile.custom_icons != self.data.custom_icons;
        let next_customization = profile.customization;
        let old_customization = self.data.customization;
        let home_markup_changed = icon_changed
            || profile.background != self.data.background
            || profile.background_style != self.data.background_style
            || profile.search_engine != self.data.search_engine
            || storage::Customization {
                accent: next_customization.accent,
                background_color: next_customization.background_color,
                palette: next_customization.palette,
                ..old_customization
            } != next_customization;
        let sidebar_changed = profile.dock_position != self.data.dock_position
            || profile.sidebar.width != self.data.sidebar.width
            || profile.sidebar.mode != self.data.sidebar.mode;
        let theme_changed = profile.appearance != self.data.appearance;
        let old_customization = self.data.display_customization();
        if profile.shortcuts.0 != self.data.shortcuts.0 {
            self.shortcuts.borrow_mut().bindings = profile.shortcuts.clone();
        }
        let policy_changed = self.data.background_policy != profile.background_policy;
        let suggestions_changed = profile.search_engine != self.data.search_engine
            || profile.online_suggestions != self.data.online_suggestions;
        let old_mode = self.resource_mode();
        let history_changed =
            self.data.browser_settings.history_enabled != profile.browser_settings.history_enabled;
        self.data.profile = profile;
        if history_changed {
            self.invalidate_history_runtime();
        }
        if suggestions_changed {
            self.cancel_all_suggestions();
        }
        if policy_changed || old_mode != self.resource_mode() {
            self.background_policy_changed();
        }
        if zoom_changed {
            self.apply_page_zoom();
        }
        if theme_changed {
            let appearance = serde_json::to_string(&self.data.appearance).unwrap_or_default();
            for tab in self
                .data
                .tabs
                .iter()
                .filter(|tab| tab.url.starts_with("literust://"))
            {
                if let Some(page) = self.pages.get(&tab.id) {
                    let _ = page
                        .view
                        .evaluate_script(&format!("window.applyAppearance?.({appearance});"));
                }
            }
        }
        let new_customization = self.data.display_customization();
        if old_customization != new_customization {
            self.sync_workspace_style();
        }
        if rules_changed {
            self.update_filter_for_live_pages();
        }
        if icon_changed {
            self.sync_icons();
        }
        if home_markup_changed {
            self.refresh_newtabs();
        }
        if sidebar_changed {
            self.dock_animation = None;
            self.dock_expanded = false;
            self.dock_peek = false;
            self.resize();
        }
        self.enforce_page_budget();
    }

    pub(super) fn tab_selection_matches(&self, index: usize, id: Option<u64>) -> bool {
        self.data
            .tabs
            .get(index)
            .is_some_and(|tab| id.is_none_or(|id| id == tab.id))
    }

    pub(super) fn workspace_id(&self) -> workspaces::Id {
        self.data.workspace.current.unwrap_or(0)
    }

    fn retained_workspace_mut(
        &mut self,
        id: workspaces::Id,
    ) -> Option<&mut workspaces::TabSession> {
        if !self.attached_workspaces.contains(&id) || id == self.workspace_id() {
            return None;
        }
        if id == 0 {
            return self.data.workspace.ordinary.as_mut();
        }
        self.data
            .workspaces
            .get_mut(id)?
            .session
            .as_mut()
            .map(std::rc::Rc::make_mut)
    }

    pub(super) fn select_workspace(&mut self, id: workspaces::Id) {
        #[cfg(windows)]
        self.pencil_boundary();
        #[cfg(windows)]
        if id != self.workspace_id() {
            self.cancel_live_revisit();
            self.heading_boundary();
        }
        let previous = self.workspace_id();
        if id == previous {
            return;
        }
        if self.office.blocked() {
            self.notice(self.ui_language.pick(
                "Сохраните или отмените правки в офисном центре перед сменой пространства.",
                "Save or discard Office edits before switching workspaces.",
            ));
            return;
        }
        let mut session = if id == 0 {
            self.data.workspace.ordinary.take().unwrap_or_default()
        } else {
            let Some(space) = self.data.workspaces.get_mut(id) else {
                return;
            };
            space
                .session
                .take()
                .map(std::rc::Rc::unwrap_or_clone)
                .unwrap_or_default()
        };
        if self.attached_workspaces.insert(id) || session.tabs.is_empty() {
            session.clean();
            session.assign_ids(&mut self.next_tab_id);
        }
        self.office_reset();
        #[cfg(windows)]
        self.link_origin.boundary();
        let outgoing = self.data.exchange_tab_session(session);
        if previous == 0 {
            self.data.workspace.ordinary = Some(outgoing);
        } else if let Some(space) = self.data.workspaces.get_mut(previous) {
            space.session = Some(std::rc::Rc::new(outgoing));
        }
        self.data.workspace.current = (id != 0).then_some(id);
        self.appearance_open = false;
        self.panel = None;
        self.suggestion_rows = 0;
        // A workspace change replaces the tab strip and omnibox context.
        let _ = self.toolbar.evaluate_script("window.workspaceChanged?.();");
        self.show_active();
        self.sync_workspace_style();
        self.sync_home(false);
        self.enforce_page_budget();
        self.sync_toolbar();
        self.persist();
    }

    pub(super) fn sync_workspace_style(&self) {
        let settings =
            serde_json::to_string(&self.data.display_customization()).unwrap_or_default();
        for tab in self
            .data
            .tabs
            .iter()
            .filter(|tab| tab.url.starts_with("literust://"))
        {
            if let Some(page) = self
                .pages
                .get(&tab.id)
                .filter(|page| page.allow_internal_navigation.get())
            {
                let _ = page
                    .view
                    .evaluate_script(&format!("window.applyCustomization?.({settings});"));
            }
        }
    }

    pub(super) fn tab_for_page_mut(&mut self, tab_id: u64) -> Option<&mut Tab> {
        let id = self.pages.get(&tab_id)?.workspace;
        let tabs = if id == self.workspace_id() {
            &mut self.data.tabs
        } else {
            &mut self.retained_workspace_mut(id)?.tabs
        };
        tabs.iter_mut().find(|tab| tab.id == tab_id)
    }

    pub(super) fn page_popup(&mut self, tab_id: u64, generation: u64, url: &str) {
        let Some(page) = self
            .pages
            .get(&tab_id)
            .filter(|page| page.generation == generation)
        else {
            return;
        };
        if page.workspace == self.workspace_id() {
            self.new_tab(Some(url));
            return;
        }
        let id = page.workspace;
        let tab_id = self.next_tab_id;
        if !valid_web_url(url) {
            return;
        }
        if let Some(session) = self
            .retained_workspace_mut(id)
            .filter(|session| session.tabs.len() < MAX_TABS)
        {
            let mut tab = Tab::web(url);
            tab.id = tab_id;
            session.tabs.push(tab);
            self.next_tab_id += 1;
            self.persist();
        }
    }
}

/// Export a Chrome-compatible Netscape bookmarks HTML file. Only browser
/// metadata is exported; passwords and cookies are never touched.
pub(super) fn export_bookmarks(data: &BrowserData) -> std::io::Result<PathBuf> {
    let downloads = std::env::var_os("USERPROFILE")
        .map(|home| PathBuf::from(home).join("Downloads"))
        .filter(|path| path.is_dir());
    let dir = downloads.unwrap_or_else(|| profile_root().join("Exports"));
    fs::create_dir_all(&dir)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let content = data.bookmarks_as_html();
    // create_new is intentional: exports never silently replace an older file.
    for suffix in 0..100u32 {
        let name = if suffix == 0 {
            format!("literust-bookmarks-{stamp}.html")
        } else {
            format!("literust-bookmarks-{stamp}-{suffix}.html")
        };
        let path = dir.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                if let Err(err) = file
                    .write_all(content.as_bytes())
                    .and_then(|_| file.sync_all())
                {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(err);
                }
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "слишком много файлов экспорта за секунду",
    ))
}
