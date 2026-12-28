#![allow(clippy::module_inception)]
#[path = "../src/navigation_workflow_test/pencil_failure.rs"]
mod pencil_failure;

#[test]
fn failures_are_specific_fixed_labels_not_a_permission_or_raw_error() {
    for (error, expected) in [
        ("invalid synthetic driver receipt", "receipt-invalid"),
        ("missing native path count", "path-count-missing"),
        ("unexpected stroke count", "path-count-unexpected"),
        ("Undo replaced native child", "child-replaced"),
        ("fixture owner/viewport changed", "viewport-changed"),
        (
            "Hit target invalidated during pointer sequence: press point occluded",
            "hit-origin-occluded",
        ),
        (
            "Hit target invalidated during pointer sequence: unavailable target",
            "hit-unavailable",
        ),
        (
            "Pointer target moved during click: horizontal",
            "hit-position-horizontal",
        ),
        (
            "Pointer target moved during click: vertical",
            "hit-position-vertical",
        ),
        (
            "Pointer target moved during click: both axes",
            "hit-position-both",
        ),
    ] {
        assert_eq!(pencil_failure::cause(error), Some(expected));
    }
    // Arbitrary strings stay unknown; even a timeout detail is never emitted.
    assert_eq!(
        pencil_failure::cause("https://private.invalid/?key=secret"),
        None
    );
    assert_eq!(
        pencil_failure::cause("Hit target invalidated during pointer sequence: secret"),
        None
    );
    assert_eq!(
        pencil_failure::cause("Timed out waiting for exact native condition (raw detail)"),
        Some("fixture-deadline")
    );
}
