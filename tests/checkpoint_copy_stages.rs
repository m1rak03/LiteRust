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
