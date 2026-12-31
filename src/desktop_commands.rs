//! Toolbar commands, keyboard shortcuts, and their native actions.

use super::*;

impl Browser {
    pub(super) fn run_shortcut(&mut self, name: &str) {
        if !literust_browser::shortcuts::ACTIONS
            .iter()
            .any(|(id, _, _)| *id == name)
        {
            return;
        }
        startup_log(&format!("Shortcut dispatched: {name}"));
        let command = match name {
            "new_tab" => UiCommand::NewTab,
            "new_window" => UiCommand::NewWindow,
            "close_tab" => UiCommand::CloseTab {
                index: self.data.active,
                tab_id: None,
            },
            "next_tab" => UiCommand::SelectTab {
                index: (self.data.active + 1) % self.data.tabs.len(),
                tab_id: None,
            },
            "previous_tab" => UiCommand::SelectTab {
                index: (self.data.active + self.data.tabs.len() - 1) % self.data.tabs.len(),
                tab_id: None,
            },
            "reload" => UiCommand::Reload,
            "back" => UiCommand::Back,
            "forward" => UiCommand::Forward,
            "home" => UiCommand::Home,
            "private_window" => UiCommand::NewPrivateWindow,
            "bookmark" => UiCommand::ToggleBookmark,
            "bookmarks" => UiCommand::ShowBookmarks,
            "history" => UiCommand::ShowHistory,
            "downloads" => UiCommand::ShowDownloads,
            "print" => UiCommand::PrintPage,
            "settings" => UiCommand::ShowSettings,
            "vpn" => UiCommand::ShowVpn,
            "tools" => UiCommand::ShowTools,
            "accounts" => UiCommand::ShowAccounts,
            "duplicate" => UiCommand::DuplicateTab,
            "address" => {
                let _ = self.toolbar.focus();
                let _ = self
                    .toolbar
                    .evaluate_script("window.openPanel?.(null);window.focusAddress?.();");
                return;
            }
            "reopen_tab" => {
                let workspace = self.workspace_id();
                if let Some(url) = self
                    .closed_tabs
                    .get(&workspace)
                    .and_then(|stack| stack.last())
                    .cloned()
                {
                    let before = self.data.tabs.len();
                    self.new_tab(Some(&url));
                    if self.data.tabs.len() > before {
                        // A full window or a rejected URL must not consume the undo entry.
                        if let Some(stack) = self.closed_tabs.get_mut(&workspace) {
                            stack.pop();
                        }
                        self.handle(UiCommand::SelectTab {
                            index: self.data.tabs.len() - 1,
                            tab_id: None,
                        });
                    }
                }
                return;
            }
            "zoom_in" | "zoom_out" | "zoom_reset" => {
                let current = self.data.browser_settings.zoom_percent;
                let value = match name {
                    "zoom_in" => current.saturating_add(10).min(200),
                    "zoom_out" => current.saturating_sub(10).max(50),
                    _ => 100,
                };
                self.data.browser_settings.zoom_percent = value;
                self.apply_page_zoom();
                self.persist();
                self.sync_toolbar();
                return;
            }
            "find" => {
                #[cfg(windows)]
                if let Some(page) = self.pages.get(&self.active_id()) {
                    if windows_platform::find(&page.view).is_err() {
                        self.notice_localized(
                            "Поиск требует обновления Microsoft WebView2 Runtime.",
                        );
                    }
                }
                return;
            }
            _ => {
                if let Some(number) = name
                    .strip_prefix("tab_")
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| (1..=9).contains(n))
                {
                    let index = if number == 9 {
                        self.data.tabs.len() - 1
                    } else {
                        number - 1
                    };
                    self.handle(UiCommand::SelectTab {
                        index,
                        tab_id: None,
                    });
                }
                return;
            }
        };
        self.handle(command);
    }

    pub(super) fn handle(&mut self, command: UiCommand) {
        #[cfg(windows)]
        self.pencil_boundary();
        if self.appearance_open
            && self.panel.as_deref() != Some("settings")
            && matches!(
                &command,
                UiCommand::NewTab
                    | UiCommand::DuplicateTab
                    | UiCommand::SelectTab { .. }
                    | UiCommand::Home
                    | UiCommand::ShowBookmarks
                    | UiCommand::ShowHistory
                    | UiCommand::ShowDownloads
            )
        {
            self.copy_panel_boundary();
            self.appearance_open = false;
            self.panel = None;
            self.resize();
            let _ = self.toolbar.evaluate_script("window.openPanel?.(null);");
        }
        match command {
            UiCommand::ShowSecurity => {
                self.handle(UiCommand::ShowSettings);
                let _ = self
                    .toolbar
                    .evaluate_script("window.selectSettingsCategory?.('privacy');");
            }
            UiCommand::SaveHome { value } => {
                if !value.valid() {
                    self.notice_localized(
                        "Некорректная компоновка или ссылка. Изменения не сохранены.",
                    );
                    return;
                }
                if let Some(space) = self
                    .data
                    .workspace
                    .current
                    .and_then(|id| self.data.workspaces.get_mut(id))
                {
                    space.home = Some(std::rc::Rc::new(value));
                } else {
                    self.data.home = Some(value);
                }
                self.shared_home_changed = true;
                self.persist();
            }
            UiCommand::WorkspaceCreate { name } => match self.data.create_workspace(&name) {
                Ok(id) => {
                    self.workspace_request = Some(id);
                    self.persist();
                }
                Err(workspaces::CreateError::InvalidName) => {
                    self.notice_localized("Введите уникальное имя пространства.")
                }
                Err(workspaces::CreateError::NoFreeSlot) => self.notice_localized(
                    "Все 12 мест заняты пространствами или зарезервированы снимками задач.",
                ),
            },
            UiCommand::WorkspaceSwitch { id } => {
                if id == 0 || self.data.workspaces.get(id).is_some() {
                    self.workspace_request = Some(id);
                }
            }
            UiCommand::WorkspaceUpdate { id, name, display } => {
                if id == self.workspace_id() && self.data.workspaces.update(id, &name, display) {
                    self.persist();
                    self.sync_workspace_style();
                    self.sync_toolbar();
                } else {
                    self.notice_localized("Не удалось изменить пространство. Проверьте имя.");
                }
            }
            UiCommand::SetSidebar { value } => {
                self.dock_animation = None;
                self.data.sidebar = value.validated();
                self.dock_expanded = false;
                self.dock_peek = false;
                self.persist();
                self.resize();
                self.sync_toolbar();
            }
            UiCommand::DockExpanded {
                open,
                animate,
                peek,
            } => {
                if peek {
                    if self.data.dock_position != layout::DockPosition::Left
                        || self.data.sidebar.mode != "click"
                        || self.dock_expanded
                    {
                        return;
                    }
                    self.dock_peek = open;
                } else {
                    self.dock_peek = false;
                    self.dock_expanded = open;
                }
                let (bounds, _) = self.layout_bounds();
                let target = bounds
                    .size
                    .to_logical::<f64>(self.window.scale_factor())
                    .width;
                if animate
                    && self.data.customization.animations
                    && matches!(
                        self.data.dock_position,
                        layout::DockPosition::Left | layout::DockPosition::Right
                    )
                {
                    self.dock_animation = Some(DrawerAnimation {
                        from: self.dock_width.get(),
                        started: std::time::Instant::now(),
                    });
                } else {
                    self.dock_animation = None;
                    self.dock_width.set(target);
                    let _ = self.dock.set_bounds(bounds);
                }
                #[cfg(windows)]
                {
                    let _ = windows_platform::raise(if self.appearance_open {
                        &self.toolbar
                    } else {
                        &self.dock
                    });
                }
                self.sync_toolbar();
            }
            UiCommand::ProfileCreate { name } => {
                if !self.private_mode {
                    self.update_profiles(Catalog::create_profile(&app_root(), &name));
                }
            }
            UiCommand::ProfileUpdate { id, name, avatar } => {
                if !self.private_mode {
                    self.update_profiles(Catalog::edit(&app_root(), |catalog| {
                        catalog.update(&id, &name, &avatar)
                    }));
                    self.refresh_newtabs();
                }
            }
            UiCommand::ProfileDelete { id } => {
                if !self.private_mode {
                    self.update_profiles(Catalog::delete(&app_root(), &id, current_profile_id()));
                }
            }
            UiCommand::ProfileRestore { id } => {
                if !self.private_mode {
                    self.update_profiles(Catalog::restore(&app_root(), &id));
                }
            }
            UiCommand::ProfilePurge { id } => {
                if !self.private_mode {
                    match Catalog::purge(&app_root(), &id) {
                        Ok(()) => self.invalidate_profile_details(),
                        Err(error) => {
                            self.invalidate_profile_details();
                            self.notice_localized(&error.to_string());
                        }
                    }
                }
            }
            UiCommand::ProfileDetails => {
                self.scan_profiles();
            }
            UiCommand::ProfileBackup => {
                self.backup_requested = !self.private_mode;
            }
            UiCommand::ProfileSwitch { id } => {
                if self.private_mode || id == current_profile_id() {
                    return;
                }
                match Catalog::load(&app_root()) {
                    Ok(catalog) if catalog.profiles.iter().any(|p| p.id == id) => {
                        #[cfg(windows)]
                        if local_profiles::root(&app_root(), &id)
                            .is_ok_and(|root| windows_platform::activate_profile_window(&root))
                        {
                            return;
                        }
                        self.persist();
                        if let Err(error) = std::env::current_exe()
                            .and_then(|exe| Command::new(exe).arg("--profile").arg(&id).spawn())
                        {
                            self.notice(&format!(
                                "{}: {error}",
                                self.ui_language
                                    .pick("Не удалось открыть профиль", "Unable to open profile")
                            ));
                        }
                    }
                    _ => self.notice_localized("Профиль не найден"),
                }
            }
            UiCommand::Shortcut { name } => self.run_shortcut(&name),
            UiCommand::ShortcutRecording { active } => {
                self.shortcuts.borrow_mut().recording = active;
            }
            UiCommand::SetShortcuts { value } => {
                if !value.validate() {
                    self.notice_localized(
                        "Сочетание занято или недопустимо. Изменения не сохранены.",
                    );
                    return;
                }
                self.shortcuts.borrow_mut().bindings = value.clone();
                self.data.shortcuts = value;
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::PasswordAutosave { enabled } => {
                if self.private_mode {
                    return;
                }
                #[cfg(windows)]
                if let Some(page) = self.pages.values().next() {
                    if windows_platform::password_autosave(&page.view, enabled).is_err() {
                        self.notice_localized("WebView2 не смог изменить настройки паролей.");
                        self.sync_toolbar();
                        return;
                    }
                }
                self.data.password_autosave = enabled;
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::ShowPasswords => self.open_service(storage::PASSWORDS),
            UiCommand::ShowAbout => self.open_service(storage::ABOUT),
            UiCommand::SavePalette { name, value } => {
                let name = name.trim();
                if self.private_mode
                    || name.is_empty()
                    || name.len() > 96
                    || name.chars().any(char::is_control)
                {
                    return;
                }
                if let Some(palette) = value {
                    if palette.background_color.is_some_and(|v| v > 0xffffff)
                        || palette.accent.is_some_and(|v| v > 0xffffff)
                        || (self.data.saved_palettes.len() >= 64
                            && !self.data.saved_palettes.contains_key(name))
                    {
                        return;
                    }
                    self.data.saved_palettes.insert(name.into(), palette);
                } else {
                    self.data.saved_palettes.remove(name);
                }
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::DefaultBrowserSettings => {
                #[cfg(windows)]
                if Command::new("explorer.exe")
                    .arg("ms-settings:defaultapps")
                    .spawn()
                    .is_err()
                {
                    self.notice_localized("Откройте приложения по умолчанию в параметрах Windows.");
                }
            }
            UiCommand::ShowSettings => self.open_service(storage::SETTINGS),
            UiCommand::ShowOffice => {
                if !self.private_mode {
                    self.open_service(storage::OFFICE);
                }
            }
            UiCommand::OfficeLoad { request } => self.office_load(request),
            UiCommand::OfficeDirty { session, dirty } => self.office_dirty(session, dirty),
            UiCommand::OfficeSheetDirty { session, dirty } => {
                self.office_sheet_dirty(session, dirty)
            }
            UiCommand::OfficeAck {
                request,
                session,
                dirty,
                sheet_dirty,
            } => self.office_ack(request, session, dirty, sheet_dirty),
            UiCommand::OfficeDialogClosed { expected } => self.office_dialog_closed(expected),
            UiCommand::OfficeNew {
                request,
                expected,
                discard,
            } => self.office_change(request, expected, discard, false),
            UiCommand::OfficeOpen {
                request,
                expected,
                discard,
            } => self.office_change(request, expected, discard, true),
            UiCommand::OfficeSave {
                request,
                expected,
                document,
                save_as,
            } => self.office_save(request, expected, document, save_as),
            UiCommand::OfficeCaptureSelection => self.office_capture_selection(),
            UiCommand::OfficePdfOpen { request, expected } => {
                self.office_pdf_open(request, expected)
            }
            UiCommand::OfficePdfClose => self.office_pdf_close(),
            UiCommand::OfficeImportDocument {
                request,
                expected,
                document,
                discard,
            } => self.office_import_document(request, expected, document, discard),
            UiCommand::OfficeCleanPreview { session, open } => {
                self.office_clean_preview(session, open)
            }
            UiCommand::OfficeCleanExport {
                request,
                expected,
                text,
            } => self.office_clean_export(request, expected, text),
            UiCommand::OfficeExportBegin {
                request,
                expected,
                kind,
                total_bytes,
            } => self.office_export_begin(request, expected, kind, total_bytes),
            UiCommand::OfficeExportChunk {
                request,
                expected,
                id,
                index,
                encoded,
            } => self.office_export_chunk(request, expected, id, index, encoded),
            UiCommand::OfficeExportFinish {
                request,
                expected,
                id,
            } => self.office_export_finish(request, expected, id),
            UiCommand::OfficeExportCancel { request, expected } => {
                self.office_export_cancel(request, expected)
            }
            UiCommand::OfficeSheetSave {
                request,
                expected,
                sheet,
            } => self.office_sheet_save(request, expected, sheet),
            UiCommand::OfficePrepare {
                request,
                expected,
                document,
                layout,
            } => self.office_prepare(request, expected, document, layout),
            UiCommand::OfficeOutput {
                request,
                expected,
                preview_request,
                pdf,
            } => self.office_output(request, expected, preview_request, pdf),
            UiCommand::PageEvidence { command } => self.page_evidence_command(command),
            UiCommand::WorkItemsMutate { request, mutation } => {
                self.queue_work_mutation(request, mutation)
            }
            UiCommand::WorkRemindersDismiss { ticket } => self.edit_work_reminders(ticket, None),
            UiCommand::WorkRemindersQuiet { ticket, quiet } => {
                self.edit_work_reminders(ticket, Some(quiet))
            }
            UiCommand::GoalEdit {
                request,
                context_key,
                edit,
            } => self.queue_goal_edit(request, context_key, edit),
            UiCommand::WorkItemsOpen {
                id,
                revision,
                source_index,
            } => self.work_items_open(id, revision, source_index),
            UiCommand::CheckpointMutate {
                request,
                mutation,
                context_key,
                preview_key,
            } => self.queue_checkpoint_mutation(request, mutation, context_key, preview_key),
            UiCommand::CheckpointReturnTab {
                id,
                tab_index,
                context_key,
            } => self.open_checkpoint_tab(id, tab_index, &context_key),
            UiCommand::CheckpointRefresh { key } => self.refresh_checkpoint_tab(&key),
            UiCommand::TabObservationRefresh { key } => self.refresh_observed_tab(&key),
            UiCommand::CheckpointObserve {
                id,
                tab_index,
                context_key,
            } => self.queue_checkpoint_observe(id, tab_index, context_key),
            UiCommand::CheckpointRestore { id, context_key } => {
                self.queue_checkpoint_restore(id, context_key)
            }
            UiCommand::ShowTools => {
                let _ = self.toolbar.evaluate_script("window.openPanel?.('tools');");
            }
            UiCommand::ShowAccounts => self.open_service(storage::ACCOUNTS),
            UiCommand::ShowAppearance => self.open_service(storage::APPEARANCE),
            UiCommand::ShowVpn => {
                let _ = self.toolbar.evaluate_script("window.openPanel?.('vpn');");
            }
            UiCommand::SetCustomIcon {
                target,
                value,
                rgba,
            } => {
                if self.private_mode {
                    self.notice_localized("Меняйте значки в обычном окне.");
                    return;
                }
                if !literust_browser::icons::valid_target(&target)
                    || (!value.is_empty() && literust_browser::icons::png_bytes(&value).is_none())
                {
                    self.notice_localized("Некорректный значок");
                    return;
                }
                if !value.is_empty()
                    && !self.data.custom_icons.contains_key(&target)
                    && self.data.custom_icons.len() >= 32
                {
                    self.notice_localized("Можно сохранить до 32 своих значков.");
                    return;
                }
                if target == "app" {
                    use base64::Engine;
                    if !value.is_empty()
                        && !base64::engine::general_purpose::STANDARD
                            .decode(&rgba)
                            .is_ok_and(|v| v.len() == 64 * 64 * 4)
                    {
                        self.notice_localized("Некорректный значок приложения");
                        return;
                    }
                    self.data.app_icon_rgba = rgba;
                }
                if value.is_empty() {
                    self.data.custom_icons.remove(&target);
                } else {
                    self.data.custom_icons.insert(target.clone(), value);
                }
                self.persist();
                self.sync_icons();
                if target == "app" {
                    self.update_app_icon();
                }
                self.refresh_newtabs();
                self.notice_localized("Значок сохранён");
            }
            UiCommand::SetBrowserSettings(edit) => {
                let Some(mut value) = edit.resolve(&self.data.browser_settings) else {
                    self.notice_localized(
                        "Для домашней страницы нужен HTTP(S)-адрес без логина и пароля.",
                    );
                    return;
                };
                if self.private_mode {
                    apply_private_settings(&mut value, self.ui_language);
                }
                let language_changed = self.ui_language != value.language;
                if value != self.data.browser_settings {
                    let zoom_changed =
                        value.zoom_percent != self.data.browser_settings.zoom_percent;
                    let history_changed =
                        value.history_enabled != self.data.browser_settings.history_enabled;
                    self.data.browser_settings = value;
                    if history_changed {
                        self.invalidate_history_runtime();
                    }
                    if zoom_changed {
                        self.apply_page_zoom();
                    }
                    self.persist();
                }
                self.sync_toolbar();
                self.notice(if self.private_mode {
                    self.ui_language.pick("Настройки применены только в этом приватном окне.", "Settings applied to this private window only.")
                } else if language_changed {
                    "Язык интерфейса изменится после перезапуска LiteRust. / Restart LiteRust to change the interface language."
                } else {
                    self.ui_language.pick("Настройки браузера сохранены. Режим запуска применяется при следующем обычном запуске.", "Browser settings saved. Startup settings apply the next time LiteRust opens.")
                });
            }
            UiCommand::SetCustomization { value } => {
                let previous = self.data.customization;
                let next = value.validated();
                if previous == next {
                    return;
                }
                self.data.customization = next;
                self.persist();
                let colors_only = storage::Customization {
                    accent: next.accent,
                    background_color: next.background_color,
                    palette: next.palette,
                    ..previous
                } == next;
                if colors_only {
                    self.sync_workspace_style();
                } else {
                    self.refresh_newtabs();
                }
                self.sync_toolbar();
            }
            UiCommand::SetBackground { value } => {
                if !literust_browser::newtab::valid_background(&value) {
                    self.notice_localized("Выберите JPEG или HTTPS-ссылку на изображение.");
                    return;
                }
                self.data.background = value;
                self.persist();
                self.refresh_newtabs();
                self.notice_localized("Фон сохранён. Он появится на новой вкладке.");
            }
            UiCommand::SetSearchEngine { engine } => {
                if self.data.search_engine != engine {
                    self.cancel_all_suggestions();
                }
                self.data.search_engine = engine;
                self.persist();
                self.refresh_newtabs();
                self.sync_toolbar();
            }
            UiCommand::SetDock { position } => {
                self.data.dock_position = position;
                self.dock_peek = false;
                self.dock_animation = None;
                self.resize();
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::VpnProbe { active_server } => {
                if !self.vpn_running
                    || !self.vpn_vault.enabled
                    || self.vpn_probing
                    || self.vpn_importing
                    || (self.vpn_vault.system_scope && !self.system_vpn_running())
                {
                    return;
                }
                if active_server != self.vpn_vault.selected {
                    self.notice_localized(
                        "Активный сервер изменился. Обновите выбор и повторите проверку.",
                    );
                    self.sync_toolbar();
                    return;
                }
                if let Some(port) = self.vpn_port {
                    self.vpn_probing = true;
                    let worker_id = next_vpn_worker_id();
                    self.vpn_worker_id = Some(worker_id);
                    self.vpn_probe = "Проверяем HTTPS через VPN…".into();
                    self.sync_toolbar();
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let result = vpn::probe(port);
                        let _ = proxy.send_event(AppEvent::VpnProbed { worker_id, result });
                    });
                }
            }
            UiCommand::VpnScope { system } => {
                if self.private_mode
                    || self.vpn_importing
                    || self.vpn_probing
                    || self.vpn_vault.enabled
                    || self.vpn_vault.system_scope == system
                {
                    return;
                }
                #[cfg(windows)]
                {
                    let mut next = self.vpn_vault.as_ref().clone();
                    next.system_scope = system;
                    self.vpn_apply_error = "";
                    if literust_browser::vpn_platform::save(&profile_root(), &next).is_err() {
                        self.vpn_apply_failed("Не удалось сохранить область VPN");
                        self.sync_toolbar();
                        return;
                    }
                    self.vpn_vault = std::rc::Rc::new(next);
                    self.sync_toolbar();
                }
                #[cfg(not(windows))]
                self.notice_localized("VPN-хаб поддерживается в Windows-сборке");
            }
            UiCommand::VpnImport {
                value,
                kind,
                active_server,
            } => {
                if self.vpn_importing || self.vpn_probing {
                    self.notice_localized("Дождитесь окончания текущей операции VPN.");
                    self.sync_toolbar();
                    return;
                }
                if active_server != self.vpn_vault.enabled.then_some(self.vpn_vault.selected)
                    || self.private_mode
                    || (self.vpn_vault.enabled
                        && (self.vpn_vault.system_scope
                            || !self.vpn_running
                            || self.vpn_port.is_none()))
                {
                    self.vpn_import_failed("Импорт недоступен в этом режиме VPN");
                    self.sync_toolbar();
                    return;
                }
                if value.len() > vpn::MAX_IMPORT {
                    self.vpn_import_failed("Размер ключей превышает 1 MiB");
                    self.sync_toolbar();
                    return;
                }
                self.vpn_import_error = "";
                self.vpn_importing = true;
                let worker_id = next_vpn_worker_id();
                self.vpn_worker_id = Some(worker_id);
                self.sync_toolbar();
                let proxy = self.proxy.clone();
                let port = self.vpn_port;
                std::thread::spawn(move || {
                    let result = vpn::import_with_kind(&value, port, kind);
                    let _ = proxy.send_event(AppEvent::VpnImported { worker_id, result });
                });
            }
            UiCommand::VpnApply {
                enabled,
                selected,
                system,
            } => {
                if self.private_mode || self.vpn_importing {
                    self.notice_localized(
                        "Изменение VPN доступно в обычном окне после завершения импорта",
                    );
                    return;
                }
                if self.vpn_probing {
                    self.notice_localized("Дождитесь окончания проверки VPN.");
                    self.sync_toolbar();
                    return;
                }
                self.vpn_apply_error = "";
                if enabled && selected >= self.vpn_vault.nodes.len() {
                    self.vpn_apply_failed("Сначала импортируйте и выберите сервер");
                    self.sync_toolbar();
                    return;
                }
                if self.pages.values().any(LivePage::busy) {
                    self.notice_localized("Дождитесь завершения скачиваний перед изменением VPN.");
                    return;
                }
                #[cfg(windows)]
                if self.vpn_vault.enabled && enabled && !self.vpn_vault.system_scope && !system {
                    if self.vpn_vault.selected == selected && self.vpn_running {
                        self.sync_toolbar();
                        return;
                    }
                    let mut candidate = (*self.vpn_vault).clone();
                    candidate.selected = selected;
                    self.vpn_hot_request = Some(candidate);
                    return;
                }
                #[cfg(windows)]
                {
                    let mut next = self.vpn_vault.as_ref().clone();
                    next.system_scope = system;
                    next.enabled = enabled;
                    next.selected = selected;
                    if literust_browser::vpn_platform::save(&profile_root(), &next).is_err() {
                        self.vpn_apply_failed("Не удалось сохранить защищённые настройки VPN");
                        self.sync_toolbar();
                        return;
                    }
                    self.vpn_vault = std::rc::Rc::new(next);
                    self.restart_requested = true;
                }
                #[cfg(not(windows))]
                {
                    let _ = system;
                    self.notice_localized("VPN-хаб поддерживается в Windows-сборке");
                }
            }
            UiCommand::GoogleAccountExternal => {
                if !self.private_mode && google_passwords::open_official_account().is_err() {
                    self.notice_localized("Не удалось открыть системный браузер");
                }
            }
            UiCommand::WindowMinimize => self.window.set_minimized(true),
            UiCommand::WindowMaximize => {
                self.window.set_maximized(!self.window.is_maximized());
                self.sync_toolbar();
            }
            UiCommand::WindowClose => self.window_close_request(),
            UiCommand::WindowDrag => {
                let _ = self.window.drag_window();
            }
            UiCommand::DockReady => {
                self.dock_state_cache.get_mut().clear();
                self.sync_toolbar();
            }
            UiCommand::DuplicateTab => {
                if self.current_url() == storage::OFFICE {
                    return;
                }
                let url = self.data.tabs[self.data.active].url.clone();
                let before = self.data.tabs.len();
                self.new_tab(Some(&url));
                if self.data.tabs.len() > before {
                    self.data.active = self.data.tabs.len() - 1;
                    self.show_active();
                    self.persist();
                }
            }
            UiCommand::SetAccountPrompt { always } => {
                self.data.account_prompt_seen = true;
                self.data.account_prompt_always = always;
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::OpenAccount { provider } => {
                if let Some(url) = literust_browser::accounts::url(&provider) {
                    self.navigate_internal(url);
                    self.persist();
                }
            }
            UiCommand::SetBackgroundStyle { value } => {
                self.data.background_style = value.validated();
                self.persist();
                self.refresh_newtabs();
                self.sync_toolbar();
            }
            UiCommand::NoteCreate => {
                if let Some(id) = self.data.notebook.create(unix_seconds()) {
                    self.note_changed(Some(id));
                } else {
                    self.note_status("Достигнут предел заметок.");
                }
            }
            UiCommand::NoteEdit { id, edit } => {
                if self.data.notebook.edit(id, edit, unix_seconds()) {
                    self.note_changed(None);
                } else {
                    self.note_status("Не удалось обновить заметку.");
                }
            }
            UiCommand::NoteLink { id, attach } => {
                let url = self.current_url().to_owned();
                if self
                    .data
                    .notebook
                    .set_link(id, attach.then_some(url.as_str()), unix_seconds())
                {
                    self.note_changed(None);
                } else {
                    self.note_status("Не удалось связать заметку с текущей страницей.");
                }
            }
            UiCommand::NoteRemove { id } => {
                if self.data.notebook.remove(id) {
                    self.note_changed(None);
                }
            }
            UiCommand::SetHiddenTools { tools } => {
                self.data.hidden_tools = page_tools::hidden_tools(tools);
                self.persist();
                self.sync_toolbar();
            }
            UiCommand::TranslateSelection => self.request_translation(),
            UiCommand::TranslateOpen { language } => {
                if let Some(url) = self
                    .take_current_translation()
                    .and_then(|text| page_tools::translation_address(&text, language))
                {
                    self.new_tab(Some(&url));
                }
            }
            UiCommand::SavePage => self.save_page(),
            UiCommand::PrintPage => {
                if self.current_url() == storage::OFFICE {
                    if self.office.pdf_reader_open() {
                        self.notice(self.ui_language.pick(
                            "Закройте просмотр PDF перед печатью документа редактора.",
                            "Close the PDF reader before printing the editor document.",
                        ));
                    } else {
                        let _ = self
                            .toolbar
                            .evaluate_script("window.officeRequestPreview?.();");
                    }
                } else {
                    self.print_page();
                }
            }
            UiCommand::PrintNative { source } => {
                if self.confirm_print_source(&source) {
                    self.print_page();
                }
            }
            UiCommand::OpenCertificates =>
            {
                #[cfg(windows)]
                if let Err(err) = windows_platform::open_certificates() {
                    self.notice(&format!(
                        "{}: {err}",
                        self.ui_language.pick(
                            "Не удалось открыть сертификаты Windows",
                            "Unable to open Windows certificates"
                        )
                    ));
                }
            }
            UiCommand::PrintPdf {
                source,
                header,
                footer,
                captions,
                backgrounds,
                layout,
            } => {
                if self.confirm_print_source(&source) {
                    self.print_pdf(&header, &footer, captions, backgrounds, layout);
                }
            }
            UiCommand::SetOnlineSuggestions { enabled } => {
                if !self.private_mode {
                    if self.data.online_suggestions != enabled {
                        self.cancel_all_suggestions();
                    }
                    self.data.online_suggestions = enabled;
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::HomeSuggest { query, request } => self.suggest(query, request, true),
            // CancelHomeSuggest is handled only with its trusted InternalCommand document identity.
            UiCommand::CancelHomeSuggest { .. } => {}
            UiCommand::HomeSearch { query } => {
                if self.current_url() == NEW_TAB {
                    self.pick_omnibox(omnibox::Action::Search { query }, None);
                }
            }
            UiCommand::Suggest {
                query,
                request,
                workspace,
            } => {
                if workspace == self.workspace_id() {
                    self.suggest(query, request, false);
                }
            }
            UiCommand::CancelSuggest { request, workspace } => {
                self.cancel_toolbar_suggestions(request, workspace);
            }
            UiCommand::OmniboxPick {
                target,
                workspace,
                pane,
            } => {
                if workspace == self.workspace_id() {
                    self.pick_omnibox(target, pane);
                }
            }
            UiCommand::SuggestionPanel { rows } => {
                let rows = if self.appearance_open { 0 } else { rows.min(6) };
                if self.suggestion_rows != rows {
                    self.suggestion_rows = rows;
                    self.resize();
                }
            }
            UiCommand::Ready => {
                if self.ready {
                    return;
                }
                self.sync_icons();
                if !self.app_icon_applied && self.data.custom_icons.contains_key("app") {
                    self.app_icon_applied = true;
                    self.update_app_icon();
                }
                if self.vpn_vault.enabled
                    && self.vpn_vault.system_scope
                    && !self.system_vpn_running()
                    && !self.private_mode
                {
                    self.notice_localized("VPN всего компьютера не запущен. Защищены только вкладки браузера. Откройте VPN-хаб и подтвердите запрос Windows.");
                }
                if !self.account_prompt_checked {
                    self.account_prompt_checked = true;
                    if !self.private_mode
                        && !std::env::args().any(|a| a == "--resume-after-restart")
                        && (!self.data.account_prompt_seen || self.data.account_prompt_always)
                    {
                        let _ = self
                            .toolbar
                            .evaluate_script("window.openPanel?.('accounts');");
                    }
                }
                self.ready = true;
                startup_log("Toolbar JavaScript ready");
                self.window.set_visible(true);
                let _ = self.toolbar.set_visible(true);
                let _ = self.dock.set_visible(true);
                self.resize();
                let _ = self.toolbar.focus();
                self.window.request_redraw();
                self.sync_toolbar();
                startup_trace::phase(StartupPhase::InterfaceVisible);
                let _ = self.proxy.send_event(AppEvent::InitializePages);
            }
            UiCommand::Navigate { value } => self.navigate(&value),
            UiCommand::Back => {
                if self.data.tabs[self.data.active].go_back() {
                    self.cancel_all_suggestions();
                    self.load_active_as(NavigationIntent::Back);
                    self.persist();
                }
            }
            UiCommand::Forward => {
                if self.data.tabs[self.data.active].go_forward() {
                    self.cancel_all_suggestions();
                    self.load_active_as(NavigationIntent::Forward);
                    self.persist();
                }
            }
            UiCommand::Reload => {
                if !valid_web_url(self.current_url()) {
                    self.load_active();
                } else if let Some(page) = self.pages.get(&self.active_id()) {
                    self.reload_native_page(page, "Reload");
                }
            }
            UiCommand::Home => {
                let home = self.data.browser_settings.home().to_owned();
                self.navigate_internal(&home);
            }
            UiCommand::NewTab => self.new_tab(Some(NEW_TAB)),
            UiCommand::NewWindow => {
                if self.private_mode {
                    if let Err(error) = std::env::current_exe().and_then(|executable| {
                        Command::new(executable)
                            .arg("--profile")
                            .arg(current_profile_id())
                            .arg("--new-window")
                            .spawn()
                    }) {
                        self.notice(&error.to_string());
                    }
                } else {
                    self.new_window_requested = true;
                }
            }
            UiCommand::NextWindow => self.next_window_requested = true,
            UiCommand::Split { operation } => self.run_split(operation),
            UiCommand::TabGroup { operation } => {
                self.smart_close_dismiss();
                let formerly_pinned = self.pinned_page_ids();
                if self
                    .data
                    .tab_groups
                    .apply(&mut self.data.tabs, &mut self.data.active, operation)
                {
                    self.tab_group_resources_changed(formerly_pinned);
                    self.persist();
                    self.sync_toolbar();
                } else {
                    self.notice_localized("Проверьте имя группы и выбранные вкладки.");
                }
            }
            UiCommand::MoveTab {
                source,
                target,
                after,
            } => {
                self.smart_close_dismiss();
                let formerly_pinned = self.pinned_page_ids();
                if self.data.tab_groups.move_tab(
                    &mut self.data.tabs,
                    &mut self.data.active,
                    source,
                    target,
                    after,
                ) {
                    self.tab_group_resources_changed(formerly_pinned);
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::SelectTab { index, tab_id } => {
                if self.tab_selection_matches(index, tab_id) && index != self.data.active {
                    self.data.active = index;
                    self.show_active();
                    self.persist();
                }
            }
            UiCommand::CloseTab { index, tab_id } => {
                self.smart_close_request(index, tab_id);
            }
            UiCommand::WindowCloseDecision {
                window,
                serial,
                close,
            } => self.window_close_decision(&window, &serial, close),
            UiCommand::SmartCloseDecision {
                window,
                serial,
                close,
            } => {
                self.smart_close_decision(&window, &serial, close);
            }
            UiCommand::ToggleBookmark => {
                if self.private_mode {
                    self.notice_localized("В приватном окне закладки не записываются на диск.");
                    return;
                }
                let tab = &self.data.tabs[self.data.active];
                let (url, title) = (tab.url.clone(), tab.title.clone());
                if !self.data.bookmarked(&url)
                    && self.data.bookmarks.len() >= storage::MAX_BOOKMARKS
                {
                    self.notice_localized(
                        "Достигнут лимит закладок. Удалите ненужную закладку перед добавлением.",
                    );
                    return;
                }
                self.data.toggle_bookmark(&url, &title);
                self.persist();
                if self.current_url() == BOOKMARKS {
                    self.load_active();
                } else {
                    self.sync_toolbar();
                }
            }
            UiCommand::ShowBookmarks => self.open_service(BOOKMARKS),
            UiCommand::ShowHistory => self.open_library(HISTORY),
            UiCommand::ShowDownloads => self.open_service(DOWNLOADS),
            UiCommand::DownloadControl { id, operation } => {
                #[cfg(windows)]
                if !self.downloads.control(id, operation) {
                    self.notice_localized("Действие для этой загрузки недоступно.");
                    self.sync_manager();
                }
                #[cfg(not(windows))]
                let _ = (id, operation);
            }
            UiCommand::DownloadFolder { id } => {
                #[cfg(windows)]
                {
                    use tao::platform::windows::WindowExtWindows;
                    let opened = self
                        .data
                        .downloads
                        .iter()
                        .find(|entry| entry.id == id)
                        .is_some_and(|entry| {
                            windows_platform::open_download_folder(
                                windows::Win32::Foundation::HWND(self.window.hwnd() as _),
                                Path::new(&entry.file),
                            )
                        });
                    if !opened {
                        self.notice_localized("Папка загрузки недоступна.");
                    }
                }
                #[cfg(not(windows))]
                let _ = id;
            }
            UiCommand::BookmarkUpdate(edit) => {
                if !self.private_mode {
                    if !self.data.update_bookmark(edit) {
                        self.notice_localized("Закладка или папка недоступна.");
                    }
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::BookmarkRemove { url } => {
                if !self.private_mode {
                    self.data.remove_bookmark(&url);
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::BookmarkFolder { previous, name } => {
                if !self.private_mode {
                    if !self
                        .data
                        .update_bookmark_folder(previous.as_deref(), name.as_deref())
                    {
                        self.notice_localized(
                            "Проверьте имя папки. Имена папок должны быть уникальными.",
                        );
                    }
                    self.persist();
                    self.sync_toolbar();
                }
            }
            UiCommand::ExportBookmarks => {
                if self.private_mode {
                    self.notice_localized("Экспорт закладок недоступен в приватном окне.");
                } else if self.data.bookmarks.is_empty() {
                    self.notice_localized("Нет закладок для экспорта.");
                } else {
                    match export_bookmarks(&self.data) {
                        Ok(path) => self.notice(&format!(
                            "Экспортировано {} закладок: {}",
                            self.data.bookmarks.len(),
                            path.display()
                        )),
                        Err(err) => {
                            self.notice(&format!("Не удалось экспортировать закладки: {err}"))
                        }
                    }
                }
            }
            UiCommand::ClearDownloadHistory => {
                #[cfg(windows)]
                self.data
                    .downloads
                    .retain(|entry| self.downloads.contains(entry.id));
                #[cfg(not(windows))]
                self.data.downloads.clear();
                self.persist();
                if self.current_url() == DOWNLOADS {
                    self.load_active();
                } else {
                    self.sync_toolbar();
                }
                if self.private_mode {
                    self.notice_localized("История завершённых загрузок очищена.");
                }
            }
            UiCommand::ClearHistory => {
                self.invalidate_history_runtime();
                self.data.clear_history();
                self.closed_tabs.clear();
                self.refresh_history_pages();
                self.persist();
                self.sync_toolbar();
                if self.private_mode {
                    self.notice_localized("История LiteRust удалена. Cookies и кэш не затронуты.");
                }
            }
            UiCommand::ImportBookmarks { html_base64 } => {
                if self.private_mode {
                    self.notice_localized("Импорт закладок недоступен в приватном окне.");
                    return;
                }
                match import::import_wire_bookmarks(&mut self.data, &html_base64) {
                    Ok(stats) => {
                        self.persist();
                        if self.current_url() == BOOKMARKS {
                            self.load_active();
                        } else {
                            self.sync_toolbar();
                        }
                        self.notice(&format!(
                            "Импорт завершён: +{} закладок, {} повторов, {} неподдерживаемых, {} сверх лимита.",
                            stats.added, stats.duplicates, stats.rejected, stats.skipped_capacity,
                        ));
                    }
                    Err(err) => self.notice_localized(err),
                }
            }
            UiCommand::AppearancePanel { open, name } => {
                let had_tools = self.panel.as_deref() == Some("tools");
                if open != self.appearance_open
                    || (open && name.as_deref() != self.panel.as_deref())
                {
                    self.copy_panel_boundary();
                    self.cancel_checkpoint_refresh();
                    self.smart_close_dismiss();
                }
                if name.as_deref() == Some("vpn") {
                    let _ = self
                        .toolbar
                        .set_background_color(Self::chrome_background(&self.data));
                }
                self.appearance_open = open;
                self.panel = if open { name } else { None };
                self.diagnostic_preview = None;
                if self.panel.as_deref() != Some("tools") {
                    self.translation_selection = None;
                    self.translation_request = self.translation_request.wrapping_add(1);
                }
                self.suggestion_rows = 0;
                if !open {
                    self.shortcuts.borrow_mut().recording = false;
                }
                if open {
                    let _ = self.toolbar.focus();
                }
                for (id, page) in &self.pages {
                    let _ = page.view.set_visible(
                        (!open || self.panel.as_deref() == Some("vpn")) && self.is_visible_tab(*id),
                    );
                }
                self.resize();
                if had_tools != (self.panel.as_deref() == Some("tools")) {
                    self.sync_toolbar();
                    return;
                }
                self.sync_manager();
                self.sync_work_center();
                self.sync_page_evidence();
            }
            UiCommand::SetAppearance {
                design,
                theme,
                base_palette,
                clear_base,
                reset_colors,
            } => {
                if design >= 30 || theme >= 330 {
                    return;
                }
                if base_palette.as_ref().is_some_and(|base| {
                    base.background_color.is_some_and(|v| v > 0xffffff)
                        || base.accent.is_some_and(|v| v > 0xffffff)
                }) {
                    return;
                }
                if reset_colors {
                    self.data.reset_colors();
                } else if clear_base {
                    self.data.base_palette = None;
                }
                // A newly selected palette replaces the old base after a reset.
                if let Some(base) = base_palette {
                    self.data.base_palette = Some(*base);
                }
                self.data.appearance = storage::Appearance { design, theme };
                self.sync_workspace_style();
                self.persist();
                self.sync_toolbar();
                #[cfg(windows)]
                if let Some(page) = self.pages.get(&self.active_id()) {
                    let _ = windows_platform::color_scheme(&page.view, self.dark_theme());
                }
                let settings = serde_json::to_string(&self.data.appearance).unwrap_or_default();
                for (id, page) in &self.pages {
                    if self
                        .data
                        .tabs
                        .iter()
                        .any(|t| t.id == *id && t.url.starts_with("literust://"))
                    {
                        let _ = page
                            .view
                            .evaluate_script(&format!("window.applyAppearance?.({settings});"));
                    }
                }
            }
            UiCommand::DiscardBackground => self.start_manual_release(),
            UiCommand::SetResourceMode { mode } => self.set_resource_mode(mode),
            UiCommand::SampleResources => self.sample_resources(),
            UiCommand::ReadDiagnostics { preview } => self.show_diagnostics(preview),
            UiCommand::ExportDiagnostics => self.export_diagnostics(),
            UiCommand::SetBackgroundPolicy { policy } => self.set_background_policy(policy),
            UiCommand::OpenGoogleAccount => {
                if self.private_mode {
                    self.notice_localized(
                        "Для постоянного входа откройте Google в обычном окне LiteRust.",
                    );
                    return;
                }
                if let Some(index) = self.data.tabs.iter().position(|t| {
                    url::Url::parse(&t.url).ok().is_some_and(|u| {
                        matches!(
                            u.host_str(),
                            Some("myaccount.google.com" | "accounts.google.com")
                        )
                    })
                }) {
                    self.data.active = index;
                    self.show_active();
                } else if self.data.tabs.len() < MAX_TABS {
                    self.new_tab(Some(google_passwords::OFFICIAL_ACCOUNT_URL));
                } else {
                    self.navigate_internal(google_passwords::OFFICIAL_ACCOUNT_URL);
                }
                self.persist();
            }
            UiCommand::OpenYandexSecurity => self.new_tab(Some("https://id.yandex.ru/security")),
            UiCommand::OpenGooglePasswords => {
                self.new_tab(Some(google_passwords::OFFICIAL_MANAGER_URL));
            }
            UiCommand::ClearSiteData => {
                if let Some(page) = self.pages.get(&self.active_id()) {
                    match page.view.clear_all_browsing_data() {
                        Ok(()) => self.notice_localized(
                            "Запрошена очистка всех данных сайтов WebView2, включая cookies и кэш.",
                        ),
                        Err(err) => {
                            self.notice(&format!("Не удалось очистить данные сайтов: {err}"))
                        }
                    }
                }
            }
            UiCommand::NewPrivateWindow => {
                match std::env::current_exe().and_then(|exe| Command::new(exe).arg("--profile").arg(current_profile_id()).arg("--private").arg(self.ui_language.pick("--ui-ru", "--ui-en")).spawn()) {
                    Ok(_) => self.notice_localized("Открыто отдельное приватное окно. Файлы загрузок всё равно сохраняются на диск."),
                    Err(err) => self.notice(&format!("Не удалось открыть приватное окно: {err}")),
                }
            }
            UiCommand::ToggleNetworkBlocking => {
                self.data.network_blocking = !self.data.network_blocking;
                self.update_filter_for_live_pages();
                self.persist();
                self.sync_toolbar();
                if valid_web_url(self.current_url()) {
                    if let Some(page) = self.pages.get(&self.active_id()) {
                        self.reload_native_page(page, "Filter reload");
                    }
                }
                self.notice(if self.data.network_blocking {
                    "Экспериментальный сетевой фильтр включён. Блокирует ограниченный список рекламных хостов, некоторые сайты могут работать неправильно."
                } else {
                    "Сетевой фильтр выключен. Правила отменены, активная страница обновлена."
                });
            }
            UiCommand::ToggleAutoDiscard => {
                self.set_resource_mode(if self.data.auto_discard {
                    tab_resources::Mode::Manual
                } else {
                    tab_resources::Mode::Automatic
                });
            }
            UiCommand::CycleMemoryMode => {
                let mode = self.resource_mode();
                self.data.cycle_live_tab_budget();
                self.set_resource_mode(mode);
            }
            UiCommand::ToggleSiteAdblock => {
                let url = self.current_url().to_owned();
                if !self.data.network_blocking {
                    self.notice_localized(
                        "Включите сетевой AdBlock, чтобы управлять исключениями для сайтов.",
                    );
                    return;
                }
                let Some(host) = storage::site_host(&url) else {
                    self.notice_localized(
                        "Исключение доступно только для открытого HTTP(S)-сайта.",
                    );
                    return;
                };
                match self.data.toggle_adblock_exception(&url) {
                    Some(is_excepted) => {
                        self.update_filter_for_live_pages();
                        self.persist();
                        self.sync_toolbar();
                        if let Some(page) = self.pages.get(&self.active_id()) {
                            self.reload_native_page(page, "Filter reload");
                        }
                        self.notice(&format!(
                            "Сетевой AdBlock для {host}: {}. Активная страница обновлена.",
                            if is_excepted {
                                "выключен"
                            } else {
                                "включён"
                            },
                        ));
                    }
                    None => self.notice_localized(
                        "Не удалось изменить исключение (возможно, достигнут лимит 256 сайтов).",
                    ),
                }
            }
            UiCommand::ToggleCosmeticFilter => {
                if self.pages.values().any(LivePage::busy) {
                    self.notice_localized(
                        "Дождитесь завершения загрузок перед пересозданием вкладок.",
                    );
                    return;
                }
                self.data.cosmetic_filter = !self.data.cosmetic_filter;
                // Initialization scripts are fixed at WebView construction time.
                // Rebuild all live WebViews for reliable toggle semantics.
                self.pages.clear();
                self.show_active();
                self.persist();
                self.notice_localized("Косметический фильтр переключён. Вкладки перезагрузятся. Он скрывает часть баннеров, но НЕ блокирует рекламные запросы.");
            }
        }
    }
}
