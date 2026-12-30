#[path = "../src/checkpoint_copy_stages.rs"]
#[allow(dead_code)] // The native host has more categories than these small trace cases.
mod stages;
use stages::{Probe, Stage};

#[test]
fn ordinary_process_does_not_record_or_consume_any_category() {
    let p = Probe::new();
    p.mark(Stage::Attached);
    assert!(!p.enabled());
    assert!(p.stages().is_empty());
    p.enable();
    p.mark(Stage::Attached);
    assert_eq!(p.stages(), vec![Stage::Attached]);
}

#[test]
fn repeated_polling_keeps_first_stage_order_and_terminal_reason() {
    let p = Probe::new();
    p.enable();
    p.mark(Stage::ControllerBound);
    for _ in 0..32768 {
        p.mark(Stage::AwaitCommittedDocument);
        p.mark(Stage::ControllerBound);
    }
    p.mark(Stage::AwaitDirectFirstRestore);
    p.mark(Stage::TransferExpired);
    assert_eq!(
        p.stages(),
        vec![
            Stage::ControllerBound,
            Stage::AwaitCommittedDocument,
            Stage::AwaitDirectFirstRestore,
            Stage::TransferExpired
        ]
    );
}

#[test]
fn real_timeout_reports_destination_native_categories_not_just_logical_stage() {
    let fixture = include_str!("../src/navigation_workflow_test.rs");
    let host = include_str!("../src/checkpoint_copy_host.rs");
    let native = include_str!("../src/checkpoint_copy_focus_windows.rs");
    assert!(fixture.contains("checkpoint_copy_host::fixture_report(w)"));
    assert!(host.contains("monitor.report()"));
    assert!(native.contains("first_blur=") && native.contains("first_deactivation="));
    assert!(native.contains("consume="));
}

mod initial_focus {
    //! Source wiring is part of this contract: the real native acceptance fixture
    //! must still prove the eventual copied card. These checks do not fabricate
    //! focus events and never treat a hidden window as a receipt owner.

    const WINDOW: &str = include_str!("../src/desktop_window.rs");
    const RUNTIME: &str = include_str!("../src/desktop_runtime.rs");
    const COMMANDS: &str = include_str!("../src/desktop_commands.rs");
    const COPY: &str = include_str!("../src/checkpoint_copy_host.rs");
    const MONITOR: &str = include_str!("../src/checkpoint_copy_focus_windows.rs");
    const RESTORE: &str = include_str!("../src/navigation_work_ui.rs");

    fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
        let remainder = s.split_once(start).expect("begin marker").1;
        remainder.split_once(end).expect("end marker").0
    }

    #[test]
    fn confirmed_copy_defers_creation_focus_in_both_invisible_webview_children() {
        let constructor = WINDOW
            .split_once("fn create_browser_with_fixture_toolbar(")
            .expect("native browser constructor")
            .1;
        let toolbar = between(
            constructor,
            "let toolbar_builder = routed_builder(toolbar_builder, vpn_port)",
            ".with_navigation_handler",
        );
        let dock = between(
            constructor,
            "let dock = routed_builder(dock_builder, vpn_port)",
            ".with_navigation_handler",
        );
        for child in [toolbar, dock] {
            assert!(child.contains(".with_visible(false)"));
            assert!(
                child.contains(".with_focused(!copy_restore)"),
                "hidden child still requests startup focus"
            );
        }
        assert!(constructor.contains(".build_as_child(&window)"));
    }

    #[test]
    fn only_confirmed_copy_plan_selects_deferral_all_other_window_paths_preserved() {
        // Non-copy Restore, automatic session restore, ordinary New Window and
        // startup (including private processes) keep the existing focus default.
        // include_str! preserves checkout line endings. Normalize CRLF only;
        // keep the exact multiline argument/default assertions on every OS.
        let runtime = RUNTIME.replace("\r\n", "\n");
        let window = WINDOW.replace("\r\n", "\n");
        let call = between(
            &runtime,
            "if let Some((session,checkpoint_id,copy_plan))",
            "Ok(mut browser)=>",
        );
        assert!(call.contains("target,&proxy,data,lens,Some(source),copy_plan.is_some(),"));
        assert!(
            runtime.contains("match create_browser(target, &proxy, data, options, Some(source))")
        );
        assert!(runtime.contains("match create_browser(target, &proxy, data, lens, Some(source))"));
        let wrapper = between(
            &window,
            "fn create_browser(",
            "fn create_browser_with_fixture_toolbar(",
        );
        assert!(wrapper.contains("sibling,\n        false,"));
        assert!(!wrapper.contains("copy_restore: bool"));
        assert!(call.contains("match create_browser_with_fixture_toolbar("));
        let initial = between(
            &runtime,
            "let mut windows = vec![create_browser_with_fixture_toolbar(",
            ")?];",
        );
        assert!(initial.contains("None,\n        false,"));
        let private_launch = between(
            COMMANDS,
            "UiCommand::NewWindow => {",
            "UiCommand::NextWindow",
        );
        assert!(private_launch.contains("if self.private_mode"));
        assert!(private_launch.contains(".arg(\"--new-window\")"));
        assert!(private_launch.contains(".spawn()"));
        let availability = between(RESTORE, "fn work_available(&self)", "fn checkpoint_session");
        assert!(availability.contains("!self.private_mode"));
        let take = RESTORE.split_once("pub(super) fn take_restore(").unwrap().1;
        let availability = take.find("if !browser.work_available()").unwrap();
        let plan = take.find("match browser.take_copy_plan(id)").unwrap();
        assert!(availability < plan);
        assert!(take.contains("Ok(p) => Some(p)"));
    }

    #[test]
    fn readiness_and_real_focus_denials_remain_in_place() {
        let ready = between(
            COMMANDS,
            "            UiCommand::Ready => {",
            "            UiCommand::Navigate",
        );
        let show_parent = ready.find("self.window.set_visible(true)").unwrap();
        let show_toolbar = ready.find("self.toolbar.set_visible(true)").unwrap();
        let show_dock = ready.find("self.dock.set_visible(true)").unwrap();
        let toolbar_focus = ready.find("self.toolbar.focus()").unwrap();
        let first_controller = ready.find("AppEvent::InitializePages").unwrap();
        assert!(
            show_parent < show_toolbar
                && show_toolbar < show_dock
                && show_dock < toolbar_focus
                && toolbar_focus < first_controller
        );
        assert_eq!(ready.matches(".focus()").count(), 1);
        assert!(COPY.contains("state.incoming = None;"));
        assert!(COPY.contains("m.consume("));
        assert!(MONITOR.contains("!IsWindowVisible(frame).as_bool() || IsIconic(frame).as_bool()"));
        assert!(MONITOR.contains("GetForegroundWindow() != frame"));
    }
}

#[test]
fn verified_release_gate_is_windows_only_without_fixture_authority() {
    let host = include_str!("../src/checkpoint_copy_host.rs").replace("\r\n", "\n");
    assert!(host.contains("const RELEASE_ACTIVATION_VERIFIED: bool = true;"));
    let gate = host
        .split_once("pub(super) fn enabled() -> bool {")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0
        .trim();
    assert_eq!(gate, "cfg!(windows) && RELEASE_ACTIVATION_VERIFIED");
    let native = include_str!("../src/navigation_workflow_test.rs");
    assert!(native.contains("super::checkpoint_copy_host::enable_owned_fixture_diagnostics();"));
    let standard_job = include_str!("../.github/workflows/windows-build.yml");
    let phases = standard_job
        .split_once("foreach ($phase in @(")
        .unwrap()
        .1
        .split_once("))")
        .unwrap()
        .0;
    assert_eq!(phases.matches("'checkpoint-copy'").count(), 1);
}
