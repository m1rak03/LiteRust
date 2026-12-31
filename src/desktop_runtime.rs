//! Startup, private mode, event loop, and shared window-session coordination.

use super::*;

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    run_browser(
        #[cfg(windows)]
        None,
    )
}

// Private sessions never restore saved tabs or record browsing history; their
// toolbar language is chosen at startup, not persisted for the next process.
pub(super) fn apply_private_settings(
    settings: &mut storage::BrowserSettings,
    language: storage::Language,
) {
    settings.history_enabled = false;
    settings.startup = storage::Startup::NewTab;
    settings.language = language;
}

pub(super) fn run_browser(
    #[cfg(windows)] mut workflow: Option<navigation_workflow_test::Driver>,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    let mut cross_test = history_cross_window_self_test::Fixture::from_args()?;
    let base = app_root();
    let known_profiles = Catalog::load(&base)?;
    let args: Vec<String> = std::env::args().collect();
    let private_mode = args.iter().any(|arg| arg == "--private");
    let restarting = args.iter().any(|arg| arg == "--resume-after-restart");
    let launch_url = args
        .windows(2)
        .find(|p| p[0] == "--open-url")
        .map(|p| p[1].as_str())
        .filter(|url| valid_web_url(url) && security::safe_top_level_navigation(url));
    let new_window = args.iter().any(|arg| arg == "--new-window");
    let selected = args
        .windows(2)
        .find(|pair| pair[0] == "--profile")
        .map(|pair| pair[1].clone())
        .unwrap_or_else(|| known_profiles.selected.clone());
    if !known_profiles
        .profiles
        .iter()
        .any(|profile| profile.id == selected)
    {
        return Err(std::io::Error::other("Локальный профиль не найден").into());
    }
    let _ = CURRENT_PROFILE.set(selected);
    let (catalog, _profile_lock) = if private_mode {
        (known_profiles, None)
    } else {
        let mut attempts = 0;
        loop {
            match Catalog::activate(&base, current_profile_id()) {
                Ok((catalog, lock)) => break (catalog, Some(lock)),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    #[cfg(windows)]
                    if !restarting {
                        let root = profile_root();
                        let accepted = if let Some(url) = launch_url {
                            windows_platform::forward_url(&root, url)
                        } else if new_window {
                            windows_platform::request_profile_window(&root)
                        } else {
                            windows_platform::activate_profile_window(&root)
                        };
                        if accepted {
                            return Ok(());
                        }
                    }
                    // The owner may still be creating its window, or closing for a restart.
                    if attempts >= if restarting { 40 } else { 8 } {
                        return Err(error.into());
                    }
                    attempts += 1;
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                Err(error) => return Err(error.into()),
            }
        }
    };

    let diagnostics = if private_mode {
        base.join("diagnostics")
    } else {
        profile_root().join("diagnostics")
    };
    if fs::create_dir_all(&diagnostics).is_ok() {
        let file = diagnostics.join(if private_mode {
            "private-startup.log"
        } else {
            "startup.log"
        });
        startup_trace::open(&file);
        #[cfg(windows)]
        link_menu_probe::note(link_menu_probe::Stage::Armed);
    }
    let journal = (!private_mode && diagnostics.is_dir()).then(|| diagnostics.join("events.jsonl"));
    let _ = DIAGNOSTICS.set(diagnostics::Journal::open(journal));
    note_diagnostic(diagnostics::Event::StartupBegun);
    startup_trace::phase(StartupPhase::ProfilesOpened);
    // Fail before creating any native window: an absent runtime must not leave
    // a blank window while WebView construction is attempted.
    #[cfg(windows)]
    {
        startup_log("Checking WebView2 Runtime");
        let version = wry::webview_version().map_err(|error| {
            note_diagnostic(diagnostics::Event::RuntimeUnavailable);
            std::io::Error::other(format!(
                "Microsoft Edge WebView2 Runtime не найден или недоступен.\n\nУстановите WebView2 Runtime с официального сайта Microsoft:\nhttps://go.microsoft.com/fwlink/p/?LinkId=2124703\n\nПосле установки снова запустите LiteRust. Сам браузер Edge устанавливать не обязательно.\n\nДиагностика: {error}"
            ))
        })?;
        if version.trim().is_empty() {
            return Err(std::io::Error::other("WebView2 вернул пустую версию. Установите Microsoft WebView2 Runtime: https://go.microsoft.com/fwlink/p/?LinkId=2124703").into());
        }
        startup_log(&format!("WebView2 Runtime available: {version}"));
        note_diagnostic(diagnostics::Event::RuntimeAvailable);
    }
    startup_trace::phase(StartupPhase::RuntimeChecked);
    startup_log("Creating event loop and window");
    let event_loop = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let (mut data, data_file) = if private_mode {
        // No normal profile opened and no browser-data.json read/written.
        let mut data = BrowserData::default().clean();
        let language = if args.iter().any(|arg| arg == "--ui-en") {
            storage::Language::En
        } else {
            storage::Language::Ru
        };
        apply_private_settings(&mut data.browser_settings, language);
        (data, None)
    } else {
        let root = profile_root();
        fs::create_dir_all(&root)?;
        let file = root.join("browser-data.json");
        (
            BrowserData::load_for_startup(&file, restarting)?,
            Some(file),
        )
    };
    startup_trace::phase(StartupPhase::SettingsLoaded);
    note_diagnostic(diagnostics::Event::ProfileOpened);
    #[cfg(windows)]
    let mut vpn_vault = literust_browser::vpn_platform::load(&profile_root())?;
    #[cfg(windows)]
    if private_mode {
        vpn_vault.system_scope = false;
    }
    #[cfg(not(windows))]
    let vpn_vault = vpn::Vault::default();
    #[cfg(windows)]
    if std::env::args().any(|a| a == "--vpn-off") {
        vpn_vault.enabled = false;
        if !private_mode {
            literust_browser::vpn_platform::save(&profile_root(), &vpn_vault)?;
        }
    }
    #[cfg(windows)]
    let mut vpn_tunnel = if vpn_vault.enabled {
        let Some(tunnel) =
            vpn_startup_dialog::start(&profile_root(), &mut vpn_vault, private_mode)?
        else {
            return Ok(());
        };
        Some(tunnel)
    } else {
        None
    };
    #[cfg(windows)]
    let mut vpn_relay = if !private_mode && !vpn_vault.system_scope {
        vpn_tunnel
            .as_ref()
            .map(|t| t.backend().and_then(literust_browser::vpn_hot::Relay::new))
            .transpose()?
    } else {
        None
    };
    #[cfg(windows)]
    let vpn_port = vpn_relay
        .as_ref()
        .map(|r| r.port())
        .or_else(|| vpn_tunnel.as_ref().map(|t| t.port));
    #[cfg(windows)]
    let mut system_vpn = if vpn_vault.enabled && vpn_vault.system_scope && !private_mode {
        let result = literust_browser::system_vpn::SystemTunnel::start(
            vpn_tunnel.as_ref().unwrap().socks_port,
        );
        if result.is_err() {
            startup_log("System VPN unavailable; browser remains proxied");
            note_diagnostic(diagnostics::Event::SystemTunnelUnavailable);
        }
        result.ok()
    } else {
        None
    };
    #[cfg(not(windows))]
    let vpn_port: Option<u16> = None;
    #[cfg(windows)]
    let system_vpn_active = system_vpn.is_some();
    #[cfg(not(windows))]
    let system_vpn_active = false;
    #[cfg(windows)]
    windows_platform::Downloads::reserve_ids(data.downloads.len());
    if vpn_port.is_some() {
        note_diagnostic(diagnostics::Event::ProxyStarted);
    }
    let options = WindowOptions {
        private_mode,
        #[cfg(windows)]
        downloads: windows_platform::Downloads::default(),
        local_profiles: catalog,
        vpn_vault: std::rc::Rc::new(vpn_vault),
        vpn_port,
        vpn_running: vpn_port.is_some(),
        system_vpn_active,
    };
    let mut pending_sessions =
        std::collections::VecDeque::from(std::mem::take(&mut data.additional_windows));
    let mut restore_failed = false;
    let proxy = event_loop.create_proxy();
    let mut windows = vec![create_browser_with_fixture_toolbar(
        &event_loop,
        &proxy,
        data,
        options.clone(),
        None,
        false,
        #[cfg(windows)]
        cross_test.as_mut(),
    )?];
    #[cfg(windows)]
    if let Some(source) = workflow
        .as_ref()
        .and_then(navigation_workflow_test::Driver::pencil_source)
    {
        windows[0].pencil_enable_fixture(
            _profile_lock
                .as_ref()
                .ok_or("pencil fixture needs isolated lock")?,
            source,
        )?;
    }
    if let Some(url) = launch_url {
        windows[0].new_tab(Some(url));
    }
    if new_window && !private_mode {
        windows[0].new_window_requested = true;
    }
    let mut focused = windows[0].window.id();
    let mut placement_save_at = None;
    // Keep an explicit history clear pending until both recovery and primary
    // snapshots are saved, even when a write fails and is retried later.
    let mut pending_clear = storage::PendingHistoryClear::default();
    let mut writeback = storage::ProfileWriteback::default();
    startup_log("Entering event loop");

    event_loop.run(move |event, target, control_flow| {
        let now = std::time::Instant::now();
        #[cfg(windows)]
        let workflow_tick = workflow.is_some() && matches!(&event, Event::MainEventsCleared);
        #[cfg(windows)]
        if let (Some(driver), Event::UserEvent(WindowMessage::Browser {window,event})) = (workflow.as_mut(), &event) {
            if *window == windows[0].window.id() { driver.observe(event); }
        }
        let mut handled = None;
        let mut refresh = false;
        let mut history_cleared = false;
        #[cfg(windows)]
        {
            if windows[0].vpn_running && vpn_tunnel.as_mut().is_some_and(|tunnel| !tunnel.alive()) {
                if let Some(relay) = &mut vpn_relay { relay.replace(None); }
                note_diagnostic(diagnostics::Event::ProxyStopped);
                for browser in &mut windows {
                    browser.vpn_running = false;
                    browser.vpn_probe.clear();
                    browser.notice_localized("VPN остановился. Прямое соединение не включается. Откройте VPN-хаб.");
                }
                refresh = true;
            }
            if system_vpn.as_ref().is_some_and(|tunnel| !tunnel.alive()) {
                system_vpn.take();
                for browser in &mut windows {
                    browser.system_vpn_active = false;
                    browser.notice_localized("VPN всего ПК остановлен. Windows может использовать обычную сеть. Браузер остаётся на своём прокси.");
                }
                refresh = true;
            }
        }
        #[cfg(windows)]
        let cross_tick = matches!(event, Event::MainEventsCleared);
        match event {
            #[cfg(windows)]
            Event::UserEvent(WindowMessage::Browser { event: AppEvent::DownloadBytesChanged, .. }) => {
                for browser in windows.iter().filter(|browser| browser.panel.as_deref() == Some("downloads-manager")) {
                    browser.sync_manager();
                }
            }
            Event::UserEvent(WindowMessage::Browser { window, event }) => {
                #[cfg(windows)]
                let event = if let Some(test) = cross_test.as_mut() {
                    match test.before_dispatch(&windows, window, event) {
                        Ok(Some(event)) => event,
                        Ok(None) => return, // only the genuine in-flight selection held by this fixture
                        Err(error) => test.fail(error),
                    }
                } else { event };
                #[cfg(windows)]
                let event = if let Some(driver) = workflow.as_mut().filter(|_| windows.first().is_some_and(|browser| browser.window.id() == window)) {
                    match driver.before_dispatch(event) {
                        Some(event) => event,
                        None => return, // only a real pending snapshot Verify held by this native fixture
                    }
                } else { event };
                if let Some(index) = windows.iter().position(|browser| browser.window.id() == window) {
                    history_cleared = matches!(&event, AppEvent::Ui(UiCommand::ClearHistory));
                    if !private_mode {
                        pending_clear.visits |= history_cleared;
                        pending_clear.downloads |= matches!(&event, AppEvent::Ui(UiCommand::ClearDownloadHistory));
                    }
                    let (before, tail) = windows.split_at_mut(index);
                    let (sender, after) = tail.split_first_mut().expect("event window");
                    dispatch_window_browser_event(sender, before.iter().chain(after.iter()), event);
                    handled = Some(index);
                }
            }
            Event::WindowEvent { window_id, event, .. } => {
                if let Some(browser) = windows.iter_mut().find(|browser| browser.window.id() == window_id) {
                    match event {
                        WindowEvent::Focused(true) => {
                            browser.copy_focus_gained();
                            browser.sync_work_reminders();
                            #[cfg(windows)]
                            browser.sync_lineage();
                            focused = window_id;
                            if browser.ready && browser.window.is_focused() {
                                if browser.appearance_open {
                                    let _ = browser.toolbar.focus();
                                } else if let Some(page) = browser.pages.get(&browser.active_id()) {
                                    let _ = page.view.focus();
                                }
                            }
                            placement_save_at = Some(now + std::time::Duration::from_millis(250));
                        }
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                            browser.resize();
                            #[cfg(windows)]
                            browser.sync_toolbar();
                            placement_save_at = Some(now + std::time::Duration::from_millis(250));
                        }
                        WindowEvent::Moved(_) => {
                            #[cfg(windows)]
                            browser.pencil_boundary();
                            placement_save_at=Some(now+std::time::Duration::from_millis(250));
                        },
                        WindowEvent::Focused(false) => {
                            #[cfg(windows)]
                            if !windows_platform::is_foreground_window(&browser.window){browser.pencil_boundary();}
                            browser.copy_focus_boundary();
                            browser.sync_work_reminders();
                            #[cfg(windows)]
                            if !windows_platform::is_foreground_window(&browser.window) {
                                browser.sync_lineage();
                                browser.cancel_live_revisit();
                                browser.heading_invalidate();
                            }
                            if !browser.smart_close_foreground() {
                                browser.cancel_checkpoint_refresh();
                                browser.smart_close_dismiss();
                            }
                        }
                        WindowEvent::CloseRequested => {
                            #[cfg(windows)]
                            browser.pencil_boundary();
                            browser.window_close_request();
                        },
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        if let Some(sender) = handled {
            if let Some(id) = windows[sender].workspace_request.take() {
                let owner = workspace_owner(&windows, sender, id);
                if id != 0 && pending_sessions.iter().any(|session| session.workspace.current == Some(id)) {
                    windows[sender].notice_localized("Окно этого пространства ещё восстанавливается.");
                } else {
                    windows[owner].select_workspace(id);
                    if owner != sender {
                        windows[owner].window.set_minimized(false);
                        windows[owner].window.set_focus();
                    }
                    focused = windows[owner].window.id();
                    handled = Some(owner);
                }
            }
        }
        #[cfg(windows)]
        if let Some(index) = handled {
            if let Some(next) = windows[index].vpn_hot_request.take() {
                let result = vpn_relay.as_mut().ok_or_else(|| std::io::Error::other("Не найден локальный маршрут VPN")).and_then(|relay|
                    literust_browser::vpn_platform::switch_browser_route(&profile_root(), &next, relay, &mut vpn_tunnel));
                match result {
                    Ok(()) => {
                        windows[index].vpn_vault = std::rc::Rc::new(next);
                        for browser in &mut windows {
                            browser.vpn_running = true;
                            browser.vpn_probe.clear();
                            browser.vpn_apply_error = "";
                            browser.cancel_all_suggestions();
                        }
                        windows[index].notice_localized("VPN-сервер изменён без перезапуска. Доступность можно проверить в VPN-хабе.");
                        refresh = true;
                    }
                    Err(error) => {
                        windows[index].vpn_apply_failed(literust_browser::vpn_platform::switch_failure_message(&error));
                        windows[index].sync_toolbar();
                    }
                }
            }
        }
        let mut home_changed = false;
        if let Some(index) = handled {
            if history_cleared {
                // Pending restored windows have not been attached yet.
                for session in &mut pending_sessions {
                    session.clear_navigation_history();
                }
            }
            let profile = windows[index].data.profile.clone();
            let vpn_vault = windows[index].vpn_vault.clone();
            let vpn_importing = windows[index].vpn_importing;
            let vpn_import_error = windows[index].vpn_import_error;
            let vpn_apply_error = windows[index].vpn_apply_error;
            let vpn_probing = windows[index].vpn_probing;
            let vpn_probe = windows[index].vpn_probe.clone();
            home_changed = std::mem::take(&mut windows[index].shared_home_changed);
            for (peer, browser) in windows.iter_mut().enumerate() {
                if peer != index && !std::rc::Rc::ptr_eq(&browser.data.profile, &profile) {
                    browser.use_shared_profile(profile.clone());
                    browser.sync_toolbar();
                }
                if history_cleared && peer != index {
                    // The shared profile is already cleared; window-local
                    // navigation and cached history must follow it.
                    browser.invalidate_history_runtime();
                    browser.data.clear_window_history();
                    browser.closed_tabs.clear();
                    browser.refresh_history_pages();
                    browser.sync_toolbar();
                }
                if !std::rc::Rc::ptr_eq(&browser.vpn_vault, &vpn_vault)
                    || (browser.vpn_importing, browser.vpn_probing, &browser.vpn_probe, browser.vpn_import_error, browser.vpn_apply_error)
                    != (vpn_importing, vpn_probing, &vpn_probe, vpn_import_error, vpn_apply_error)
                {
                    browser.vpn_vault = vpn_vault.clone();
                    browser.vpn_importing = vpn_importing;
                    browser.vpn_import_error = vpn_import_error;
                    browser.vpn_apply_error = vpn_apply_error;
                    browser.vpn_probing = vpn_probing;
                    browser.vpn_probe.clone_from(&vpn_probe);
                    browser.sync_toolbar();
                }
            }
        }
        if let Some(index) = handled {
            history_mode_host::process(&mut windows, index, focused, &pending_sessions, &pending_clear, data_file.as_deref());
        }
        for browser in windows.iter_mut() {
            #[cfg(windows)]
            browser.pencil_process(_profile_lock.as_ref());
            browser.expire_checkpoint_refresh();
            browser.invalidate_page_evidence();
        }
        let mut changed = false;
        for index in 0..windows.len() {
            page_evidence_host::process_pending(&mut windows, index, &pending_sessions, &pending_clear, data_file.as_deref());
            // An explicit checkpoint can be waiting on WebView callbacks;
            // poll all owners on native/session changes and on its deadline.
            navigation_work_ui::process_pending(&mut windows,index,&pending_sessions,&pending_clear,data_file.as_deref());
        }
        if let Some(index) = handled {
            if let Some((session,checkpoint_id,copy_plan))=navigation_work_ui::take_restore(&mut windows[index]) {
                if windows.len()+pending_sessions.len()<window_session::MAX_WINDOWS {
                    let source=&windows[index];
                    let data=next_window_data(source.data.profile.clone(),session);
                    let lens=window_options(source,&options);
                    match create_browser_with_fixture_toolbar(
                        target,&proxy,data,lens,Some(source),copy_plan.is_some(),
                        #[cfg(windows)]
                        None,
                    ) {
                        Ok(mut browser)=> {
                            browser.bind_restored_layout(checkpoint_id);
                            if let Some(plan)=copy_plan{checkpoint_copy_host::attached(&windows[index],&browser,plan);}
                            browser.account_prompt_checked=true;
                            focused=browser.window.id();
                            windows.push(browser);
                            changed=true;
                        }
                        Err(_)=>{
                            if copy_plan.is_some(){windows[index].cancel_copy_transfer();}
                            windows[index].notice(windows[index].ui_language.pick(
                                "Не удалось восстановить отдельное окно.","Could not restore a separate window."));
                        },
                    }
                } else {
                    if copy_plan.is_some(){windows[index].cancel_copy_transfer();}
                    windows[index].notice_localized("Достигнут предел открытых окон.");
                }
            }
        }
        checkpoint_copy_host::process(&windows);
        if refresh {
            windows.iter().for_each(Browser::sync_toolbar);
        }

        for browser in windows.iter_mut().filter(|browser| browser.close_requested) {
            // Recheck immediately before the original native preflight, including
            // when returning from an asynchronous Office editor freeze.
            if browser.window_close_admitted().is_none() {
                browser.close_requested=false;
                browser.window_close_dismiss();
                let _=browser.toolbar.evaluate_script("window.officeUnfreeze?.();");
                continue;
            }
            if browser.office.blocked() {
                browser.close_requested=false;
                browser.notice(browser.ui_language.pick("Сохраните или отмените правки в офисном центре перед закрытием.", "Save or discard Office edits before closing."));
                continue;
            }
            if browser.office.has_session()&&!browser.office.take_close_allow(None) {
                browser.close_requested=false;browser.office_probe_close(None);continue;
            }
            if browser.pages.values().any(LivePage::busy) {
                browser.close_requested = false;
                let _=browser.toolbar.evaluate_script("window.officeUnfreeze?.();");
                browser.notice_localized("Завершите печать или загрузку перед закрытием окна.");
                if browser.pages.values().any(|page| page.downloads.get() > 0) {
                    browser.open_service(DOWNLOADS);
                }
            }
        }
        if let Some(index) = windows.iter().position(|browser| browser.close_requested) {
            changed = true;
            if windows.len() > 1 {
                let closed = windows.remove(index);
                note_diagnostic(diagnostics::Event::WindowClosed);
                if let Some(id) = closed.data.workspace.current {
                    let mut profile = closed.data.profile.clone();
                    if let Some(space) = std::rc::Rc::make_mut(&mut profile).workspaces.get_mut(id) {
                        space.session = Some(std::rc::Rc::new(closed.data.tab_session()));
                    }
                    for browser in &mut windows {
                        browser.use_shared_profile(profile.clone());
                    }
                }
                // Only closing the worker's originating window cancels its
                // reply. Closing a peer must not allow a competing operation.
                if closed.vpn_worker_id.is_some() {
                    for browser in &mut windows {
                        if closed.vpn_importing {
                            browser.vpn_importing = false;
                            browser.vpn_import_error = "Импорт отменён при закрытии окна. Ключи не изменены.";
                        }
                        if closed.vpn_probing {
                            browser.vpn_probing = false;
                            browser.vpn_probe = "Проверка отменена при закрытии окна.".into();
                        }
                        browser.sync_toolbar();
                    }
                }
                if focused == closed.window.id() {
                    let next = &windows[index.min(windows.len()-1)].window;
                    focused = next.id();
                    next.set_focus();
                }
            }
        }
        // Restore children after the preceding shell has processed its own Ready
        // event. WebView2 pumps native messages while creating a controller.
        if !restore_failed && !pending_sessions.is_empty()
            && windows.iter().all(|browser| browser.ready && !browser.initial_page_pending && !browser.close_requested)
        {
            let source = &windows[0];
            let session = pending_sessions.front().expect("pending session").clone();
            let data = next_window_data(source.data.profile.clone(), session);
            let options = window_options(source, &options);
            match create_browser(target, &proxy, data, options, Some(source)) {
                Ok(mut browser) => {
                    browser.account_prompt_checked = true;
                    pending_sessions.pop_front();
                    windows.push(browser);
                    changed = true;
                }
                Err(error) => {
                    restore_failed = true;
                    note_diagnostic(diagnostics::Event::WindowRestoreFailed);
                    source.notice(&error.to_string());
                }
            }
        }
        if let Some(index) = windows.iter().position(|browser| browser.new_window_requested && !browser.initial_page_pending) {
            windows[index].new_window_requested = false;
            if windows.len() + pending_sessions.len() < window_session::MAX_WINDOWS {
                let source = &windows[index];
                let data = next_window_data(source.data.profile.clone(), window_session::WindowSession {
                    tabs: vec![Tab::new()], ..Default::default()
                });
                let lens = window_options(source, &options);
                match create_browser(target, &proxy, data, lens, Some(source)) {
                    Ok(mut browser) => {
                        browser.account_prompt_checked = true;
                        focused = browser.window.id();
                        windows.push(browser);
                        changed = true;
                    }
                    Err(error) => windows[index].notice(&format!("{}: {error}", windows[index].ui_language.pick("Не удалось открыть окно", "Unable to open window"))),
                }
            } else {
                windows[index].notice_localized("Достигнут предел открытых окон.");
            }
        }
        if let Some(index) = windows.iter().position(|browser| browser.next_window_requested) {
            windows[index].next_window_requested = false;
            let next = &windows[(index+1)%windows.len()].window;
            next.set_minimized(false);
            next.set_focus();
        }

        let first = windows.iter().position(|browser| browser.window.id() == focused).unwrap_or(0);
        let restart = windows.iter_mut().any(|browser| std::mem::take(&mut browser.restart_requested));
        let dirty = windows.iter().fold(changed, |pending, browser| browser.dirty.replace(false) || pending);
        let placement_due = placement_save_at.is_some_and(|time| time <= now);
        if placement_due { placement_save_at = None; }
        let note_save_at = windows.iter().filter_map(|browser| browser.note_save_at).min();
        let notes_due = note_save_at.is_some_and(|deadline| deadline <= now);
        let last_window_close = windows.len() == 1 && windows[0].close_requested;
        let save = writeback.request(private_mode, dirty || placement_due || notes_due, restart || last_window_close);
        let backup = windows.iter().position(|browser| browser.backup_requested);
        let mut persisted = false;
        if save || backup.is_some() {
            let mut snapshot = window_snapshot(&windows, first, &pending_sessions);
            if save {
                if let Some(path) = &data_file {
                    match pending_clear.save_fitted(&mut snapshot, path) {
                        Ok(cleared) => {
                            // The exact committed snapshot may have shed only
                            // oldest tree nodes to fit the total profile budget.
                            // Do not leave any live window showing pruned visits.
                            if !std::rc::Rc::ptr_eq(&windows[first].data.profile, &snapshot.profile) {
                                for browser in &mut windows {
                                    browser.use_shared_profile(snapshot.profile.clone());
                                    browser.refresh_history_pages();
                                    browser.sync_toolbar();
                                }
                                windows[first].notice(windows[first].ui_language.pick(
                                    "Часть старых ветвей истории удалена из-за общего лимита размера профиля.",
                                    "Some oldest history branches were removed to fit the total profile size limit.",
                                ));
                            }
                            writeback.committed();
                            persisted = true;
                            placement_save_at = None;
                            if cleared.visits {
                                windows[first].notice_localized("История LiteRust удалена. Cookies и кэш не затронуты.");
                            }
                            if cleared.downloads {
                                windows[first].notice_localized("История завершённых загрузок очищена.");
                            }
                        }
                        Err(error) => {
                            eprintln!("Failed to persist browser state: {error}");
                            note_diagnostic(diagnostics::Event::ProfileSaveFailed);
                            windows[first].notice_localized("Не удалось сохранить профиль. Проверьте свободное место и права доступа.");
                        }
                    }
                }
            }
            if let Some(index) = backup {
                windows[index].backup_requested = false;
                windows[index].write_profile_backup(&snapshot);
            }
        }
        if save {
            for browser in &mut windows {
                if browser.note_save_at.take().is_some() {
                    browser.note_status(if persisted { "Заметки сохранены." } else { "Не удалось сохранить заметки на диске." });
                }
            }
        }
        if home_changed {
            windows.iter().for_each(|browser| browser.sync_home(persisted));
        }
        if (restart || last_window_close) && !writeback.permits_exit(private_mode, &pending_clear) {
            // A close approval is one-shot. Release its modal/input guards;
            // recovering storage alone must never replay the user's old click.
            if last_window_close {
                let browser = &mut windows[0];
                browser.window_close_dismiss();
                // Office preflight already consumed close_allow before this write.
                if browser.office.has_session() {
                    let _ = browser.toolbar.evaluate_script("window.officeUnfreeze?.();");
                }
            }
            windows[first].notice(windows[first].ui_language.pick(
                "Профиль не сохранён. Браузер остался открыт. Проверьте место на диске и права доступа, затем повторите закрытие или перезапуск.",
                "Profile not saved. The browser stayed open. Check disk space and permissions, then try closing or restarting again.",
            ));
        } else if restart {
            match std::env::current_exe().and_then(|exe| Command::new(exe).arg("--profile").arg(current_profile_id()).arg("--resume-after-restart").spawn()) {
                Ok(_) => {
                    #[cfg(windows)] { system_vpn.take(); vpn_tunnel.take(); }
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                Err(_) => windows[first].notice_localized("Настройки VPN сохранены. Закройте и заново запустите LiteRust для применения."),
            }
        } else if last_window_close {
            note_diagnostic(diagnostics::Event::WindowClosed);
            #[cfg(windows)] { system_vpn.take(); vpn_tunnel.take(); }
            *control_flow = ControlFlow::Exit;
            return;
        }
        for browser in &mut windows {
            browser.animate_drawer();
            browser.poll_release(now);
            browser.poll_smart_close(now);
            #[cfg(windows)] browser.heading_poll(now);
            if browser.reminder_deadline().is_some_and(|deadline| deadline <= now) {
                browser.sync_work_reminders();
                if browser.panel.as_deref()==Some("work-center") {browser.sync_work_center();}
            }
            browser.window_close_poll(now);
        }
        #[cfg(windows)]
        if let Some(test) = cross_test.as_mut() {
            if cross_tick {
                match test.advance(&windows) {
                    Ok(true) => { *control_flow = ControlFlow::Exit; return; }
                    Ok(false) => (),
                    Err(error) => test.fail(error),
                }
            }
            *control_flow = ControlFlow::WaitUntil(now + std::time::Duration::from_millis(25));
            return;
        }
        #[cfg(windows)]
        let section_at=windows.iter().filter_map(Browser::heading_deadline).min();
        #[cfg(not(windows))]
        let section_at=None;
        let work_due_at=windows.iter().filter_map(Browser::reminder_deadline).min();
        let animation_at = windows.iter().any(|browser| browser.dock_animation.is_some())
            .then(|| now + std::time::Duration::from_millis(16));
        let vpn_at = vpn_port.is_some().then(|| now + std::time::Duration::from_secs(2));
        let note_at = windows.iter().filter_map(|browser| browser.note_save_at).min();
        let release_at = windows.iter().filter_map(Browser::release_deadline).min();
        let smart_close_at = windows.iter().flat_map(|b|[b.smart_close_deadline(),b.window_close_deadline()]).flatten().min();
        let checkpoint_at=windows.iter().flat_map(|b|[b.checkpoint_capture_deadline(),b.checkpoint_refresh_deadline(),b.copy_deadline()]).flatten().min();
        let evidence_at = windows.iter().filter_map(Browser::evidence_deadline).min();
        #[cfg(windows)]
        let pencil_at=windows.iter().filter_map(Browser::pencil_deadline).min();
        #[cfg(not(windows))]
        let pencil_at=None;
        *control_flow = [animation_at, placement_save_at, vpn_at, note_at, release_at, smart_close_at, checkpoint_at, evidence_at, work_due_at, section_at,pencil_at].into_iter().flatten().min()
            .map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        // Self-test steps only exercise owned controls; normal dispatch, durable writes,
        // checkpoint window creation, focus checks and WebView callbacks above are unmodified.
        #[cfg(windows)]
        if let Some(driver) = workflow.as_mut() {
            if workflow_tick && driver.tick(&windows) {
                *control_flow=ControlFlow::Exit;
            } else {
                let next=now+std::time::Duration::from_millis(25);
                if matches!(*control_flow,ControlFlow::Wait) || matches!(*control_flow,ControlFlow::WaitUntil(old) if old>next) {
                    *control_flow=ControlFlow::WaitUntil(next);
                }
            }
        }
    });
}

fn window_options(source: &Browser, initial: &WindowOptions) -> WindowOptions {
    WindowOptions {
        local_profiles: source.local_profiles.clone(),
        vpn_vault: source.vpn_vault.clone(),
        vpn_running: source.vpn_running,
        system_vpn_active: source.system_vpn_active,
        ..initial.clone()
    }
}

fn workspace_owner(windows: &[Browser], sender: usize, id: workspaces::Id) -> usize {
    if id == 0 {
        return sender;
    }
    windows
        .iter()
        .position(|browser| browser.attached_workspaces.contains(&id))
        .unwrap_or(sender)
}

pub(super) fn window_snapshot(
    windows: &[Browser],
    first: usize,
    pending: &std::collections::VecDeque<window_session::WindowSession>,
) -> BrowserData {
    let initial = windows[first].session();
    BrowserData {
        tabs: initial.tabs,
        tab_groups: initial.tab_groups,
        split: initial.split,
        active: initial.active,
        placement: initial.placement,
        workspace: initial.workspace,
        additional_windows: windows
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != first)
            .map(|(_, browser)| browser.session())
            .chain(pending.iter().cloned())
            .collect(),
        profile: windows[first].data.profile.clone(),
    }
}

fn next_window_data(
    profile: std::rc::Rc<storage::ProfileData>,
    session: window_session::WindowSession,
) -> BrowserData {
    BrowserData {
        tabs: session.tabs,
        tab_groups: session.tab_groups,
        split: session.split,
        active: session.active,
        placement: session.placement,
        workspace: session.workspace,
        additional_windows: Vec::new(),
        profile,
    }
}
