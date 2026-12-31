//! Native window construction and privileged toolbar/dock WebViews.

use super::*;

pub(super) fn create_browser(
    target: &EventLoopWindowTarget<WindowMessage>,
    event_loop: &EventLoopProxy<WindowMessage>,
    data: BrowserData,
    options: WindowOptions,
    sibling: Option<&Browser>,
) -> Result<Browser, Box<dyn std::error::Error>> {
    create_browser_with_fixture_toolbar(
        target,
        event_loop,
        data,
        options,
        sibling,
        false,
        #[cfg(windows)]
        None,
    )
}

pub(super) fn create_browser_with_fixture_toolbar(
    target: &EventLoopWindowTarget<WindowMessage>,
    event_loop: &EventLoopProxy<WindowMessage>,
    data: BrowserData,
    options: WindowOptions,
    sibling: Option<&Browser>,
    copy_restore: bool,
    #[cfg(windows)] fixture: Option<&mut history_cross_window_self_test::Fixture>,
) -> Result<Browser, Box<dyn std::error::Error>> {
    let private_mode = options.private_mode;
    let title = if private_mode {
        data.browser_settings
            .language
            .pick("LiteRust — приватное окно", "LiteRust — private window")
    } else {
        concat!("LiteRust ", env!("CARGO_PKG_VERSION"))
    };
    let chrome_background = Browser::chrome_background(&data);
    let mut builder = WindowBuilder::new()
        .with_maximized(true)
        .with_decorations(false)
        .with_visible(false)
        .with_background_color(chrome_background)
        .with_window_icon(
            tao::window::Icon::from_rgba(
                include_bytes!("../packaging/default-icon.rgba").to_vec(),
                64,
                64,
            )
            .ok(),
        )
        .with_title(title)
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(690.0, 400.0));
    if let Some(place) = data.placement.filter(|place| {
        target.available_monitors().any(|monitor| {
            let (pos, size) = (monitor.position(), monitor.size());
            place.overlaps(pos.x, pos.y, size.width, size.height)
        })
    }) {
        builder = builder
            .with_position(PhysicalPosition::new(place.x, place.y))
            .with_inner_size(PhysicalSize::new(place.width, place.height))
            .with_maximized(place.maximized);
    }
    let window = builder.build(target)?;
    startup_trace::phase(StartupPhase::WindowCreated);
    let proxy = BrowserProxy {
        window: window.id(),
        event_loop: event_loop.clone(),
    };
    #[cfg(windows)]
    let copy_focus = (!private_mode && checkpoint_copy_host::enabled())
        .then(|| std::rc::Rc::new(checkpoint_copy_host::focus_monitor()));
    #[cfg(windows)]
    if !private_mode {
        windows_platform::install_window_request(&window, proxy.clone(), copy_focus.clone())?;
        windows_platform::register_profile_window(&window, &profile_root())?;
    }
    let catalog = options.local_profiles;
    let vpn_port = options.vpn_port;
    let context = (!private_mode).then(|| WebContext::new(Some(profile_root().join("WebView2"))));
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let language = data.browser_settings.language;
    let toolbar_proxy = proxy.clone();
    startup_log("Creating toolbar WebView");
    let mut ui_context = WebContext::new(Some(profile_root().join("Interface-v2")));
    let toolbar_builder = if private_mode {
        WebViewBuilder::new()
    } else {
        WebViewBuilder::new_with_web_context(&mut ui_context)
    };
    #[cfg(windows)]
    let toolbar_builder = match sibling {
        Some(browser) => toolbar_builder.with_environment(browser.toolbar.environment()),
        None => toolbar_builder,
    };
    #[cfg(not(windows))]
    let _ = sibling;
    let toolbar_initial_document = std::cell::Cell::new(true);
    // Wry defaults to requesting MoveFocus during controller creation even
    // when invisible. A confirmed context-copy destination is not armed yet.
    // Let the unchanged Ready path show the frame and focus its toolbar.
    let toolbar_builder = routed_builder(toolbar_builder, vpn_port)
        .with_visible(false)
        .with_focused(!copy_restore)
        .with_background_color(chrome_background)
        .with_incognito(private_mode)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_bounds(rect(0.0, 0.0, size.width, TOOLBAR_HEIGHT))
        .with_navigation_handler(move |_url| {
            let allowed = toolbar_initial_document.replace(false);
            startup_log(if allowed {
                "Interface navigation allowed"
            } else {
                "Interface navigation rejected"
            });
            allowed
        })
        .with_on_page_load_handler(|event, _| {
            startup_log(if matches!(event, PageLoadEvent::Finished) {
                "Interface document finished"
            } else {
                "Interface document loading"
            })
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            if request.uri() == "about:blank" && request.body().len() <= 2_100_000 {
                if let Some(command) =
                    literust_browser::checkpoint_copy_protocol::Command::parse(request.body())
                {
                    let _ = toolbar_proxy.send_event(AppEvent::CheckpointCopy(command));
                    return;
                }
                #[cfg(windows)]
                {
                    if let Some(command) =
                        literust_browser::pencil_adapter_state::parse_toolbar(request.body())
                    {
                        let _ = toolbar_proxy.send_event(AppEvent::PencilCommand(command));
                        return;
                    }
                    if request.body().len() <= 2048 {
                        if let Ok(link_origin_native::ToolbarCommand::ConfirmLinkGroup {
                            preview,
                            title,
                            color,
                        }) = serde_json::from_str(request.body())
                        {
                            let _ = toolbar_proxy.send_event(AppEvent::ConfirmLinkGroup {
                                preview,
                                title,
                                color,
                            });
                            return;
                        }
                    }
                    #[derive(Deserialize)]
                    #[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
                    enum HeadingWire {
                        HeadingSync {
                            operation: literust_browser::split_heading_host::Command,
                        },
                    }
                    if request.body().len() <= 512 {
                        if let Ok(HeadingWire::HeadingSync { operation }) =
                            serde_json::from_str(request.body())
                        {
                            let _ = toolbar_proxy.send_event(AppEvent::HeadingCommand(operation));
                            return;
                        }
                    }
                }
                if let Ok(command) = serde_json::from_str::<UiCommand>(request.body()) {
                    if matches!(command, UiCommand::Ready) {
                        startup_log("Main toolbar IPC ready");
                    }
                    let _ = toolbar_proxy.send_event(AppEvent::Ui(command));
                }
            }
        });
    let toolbar_html = security::control_document(&literust_browser::i18n::template(
        &TOOLBAR
            .replace("/* APPEARANCE_SCRIPT */", APPEARANCE_SCRIPT)
            .replace(
                "/* PENCIL_TOOLBAR_CSS */",
                include_str!("../ui/pencil-toolbar.css"),
            )
            .replace(
                "/* PENCIL_TOOLBAR_SCRIPT */",
                include_str!("../ui/pencil-toolbar.js"),
            )
            .replace(
                "/* PAGE_EVIDENCE_CSS */",
                include_str!("../ui/page-evidence-panel.css"),
            )
            .replace(
                "/* PAGE_EVIDENCE_SCRIPT */",
                include_str!("../ui/page-evidence-panel.js"),
            )
            .replace(
                "/* HEADING_CONTROL_SCRIPT */ null",
                include_str!("../ui/split-heading-control.js"),
            )
            .replace(
                "/* SECTION_RAIL_SCRIPT */ null",
                include_str!("../ui/section-rail.js"),
            )
            .replace(
                "/* WORK_REMINDERS_SCRIPT */",
                include_str!("../ui/work-reminders.js"),
            )
            .replace("/* WORK_ITEMS_CSS */", include_str!("../ui/work-items.css"))
            .replace(
                "/* CHECKPOINT_CSS */",
                include_str!("../ui/task-checkpoint.css"),
            )
            .replace(
                "/* WORK_ITEMS_SCRIPT */",
                include_str!("../ui/work-items.js"),
            )
            .replace(
                "/* CHECKPOINT_SCRIPT */",
                include_str!("../ui/task-checkpoint.js"),
            )
            .replace(
                "/* OFFICE_EDITOR_CSS */",
                include_str!("../ui/office-editor.css"),
            )
            .replace(
                "/* OFFICE_SHEETS_CSS */",
                include_str!("../ui/office-sheets.css"),
            )
            .replace(
                "/* OFFICE_CLEAN_CSS */",
                include_str!("../ui/office-clean-export.css"),
            )
            .replace(
                "/* OFFICE_EDITOR_SCRIPT */",
                include_str!("../ui/office-editor.js"),
            )
            .replace(
                "/* OFFICE_PRINT_SCRIPT */",
                include_str!("../ui/office-print.js"),
            )
            .replace(
                "/* OFFICE_SHEETS_SCRIPT */",
                include_str!("../ui/office-sheets.js"),
            )
            .replace(
                "/* OFFICE_FORMATS_SCRIPT */",
                include_str!("../ui/office-formats.js"),
            )
            .replace(
                "/* OFFICE_CLEAN_SCRIPT */",
                include_str!("../ui/office-clean-export.js"),
            )
            .replace(
                "/* OFFICE_HOST_SCRIPT */",
                include_str!("../ui/office-host.js"),
            )
            .replace("{{LITERUST_VERSION}}", env!("CARGO_PKG_VERSION")),
        language,
    ))?;
    #[cfg(windows)]
    let toolbar = if let Some(fixture) = fixture {
        fixture.build_a_toolbar(toolbar_builder, &window, &toolbar_html)?
    } else {
        toolbar_builder
            .with_html(toolbar_html)
            .build_as_child(&window)?
    };
    #[cfg(not(windows))]
    let toolbar = toolbar_builder
        .with_html(toolbar_html)
        .build_as_child(&window)?;

    startup_trace::phase(StartupPhase::ToolbarCreated);
    let dock_proxy = proxy.clone();
    let dock_builder = if private_mode {
        WebViewBuilder::new()
    } else {
        WebViewBuilder::new_with_web_context(&mut ui_context)
    };
    #[cfg(windows)]
    let dock_builder = dock_builder.with_environment(toolbar.environment());
    let dock_initial_document = std::cell::Cell::new(true);
    let dock = routed_builder(dock_builder, vpn_port)
        .with_visible(false)
        .with_focused(!copy_restore)
        .with_background_color(chrome_background)
        .with_incognito(private_mode)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_html(security::control_document(
            &literust_browser::i18n::template(
                &DOCK.replace("/* APPEARANCE_SCRIPT */", APPEARANCE_SCRIPT),
                language,
            ),
        )?)
        .with_bounds(rect(
            0.0,
            TOOLBAR_HEIGHT,
            54.0,
            (size.height - TOOLBAR_HEIGHT).max(1.0),
        ))
        .with_navigation_handler(move |_url| {
            let allowed = dock_initial_document.replace(false);
            startup_log(if allowed {
                "Interface navigation allowed"
            } else {
                "Interface navigation rejected"
            });
            allowed
        })
        .with_on_page_load_handler(|event, _| {
            startup_log(if matches!(event, PageLoadEvent::Finished) {
                "Interface document finished"
            } else {
                "Interface document loading"
            })
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            if request.uri() == "about:blank" && request.body().len() < 4096 {
                if let Ok(command) = serde_json::from_str::<UiCommand>(request.body()) {
                    // The dock only needs fixed navigation/settings actions.
                    if matches!(
                        command,
                        UiCommand::DockReady
                            | UiCommand::DockExpanded { .. }
                            | UiCommand::SetSidebar { .. }
                            | UiCommand::ShowAccounts
                            | UiCommand::NewTab
                            | UiCommand::NewPrivateWindow
                            | UiCommand::DuplicateTab
                            | UiCommand::PrintPage
                            | UiCommand::ShowTools
                            | UiCommand::Home
                            | UiCommand::ShowSecurity
                            | UiCommand::ShowSettings
                            | UiCommand::ShowAppearance
                            | UiCommand::ShowVpn
                            | UiCommand::ShowBookmarks
                            | UiCommand::ShowHistory
                            | UiCommand::ShowDownloads
                            | UiCommand::DiscardBackground
                    ) {
                        let _ = dock_proxy.send_event(AppEvent::Ui(command));
                    }
                }
            }
        })
        .build_as_child(&window)?;
    let mut browser = Browser::new(
        window,
        toolbar,
        dock,
        context,
        data,
        proxy,
        private_mode,
        catalog,
        #[cfg(windows)]
        options.downloads,
    );
    #[cfg(windows)]
    {
        browser.navigation_work.copy.borrow_mut().focus = copy_focus;
    }
    if let Some(peer) = sibling {
        browser.work_reminders.session = peer.work_reminders.session.clone();
    }
    #[cfg(windows)]
    {
        windows_platform::install_shortcuts(
            &browser.toolbar,
            browser.proxy.clone(),
            browser.shortcuts.clone(),
        )?;
        windows_platform::install_shortcuts(
            &browser.dock,
            browser.proxy.clone(),
            browser.shortcuts.clone(),
        )?;
    }
    #[cfg(windows)]
    {
        browser.page_environment = sibling.and_then(|peer| peer.page_environment.clone());
    }
    browser.vpn_vault = options.vpn_vault;
    browser.vpn_port = options.vpn_port;
    browser.vpn_running = options.vpn_running;
    // New and restored windows cannot reset an in-flight shared worker or
    // make an old result appear to belong to a different route.
    if let Some(peer) = sibling {
        browser.vpn_importing = peer.vpn_importing;
        browser.vpn_import_error = peer.vpn_import_error;
        browser.vpn_apply_error = peer.vpn_apply_error;
        browser.vpn_probing = peer.vpn_probing;
        browser.vpn_probe.clone_from(&peer.vpn_probe);
    }
    browser.system_vpn_active = options.system_vpn_active;
    browser.resize();
    startup_trace::phase(StartupPhase::InterfaceCreated);
    note_diagnostic(diagnostics::Event::WindowOpened);
    startup_log("Browser interface WebViews created");

    Ok(browser)
}
