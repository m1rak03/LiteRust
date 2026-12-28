#[path = "../examples/heading_wheel/model.rs"]
mod model;
use model::{admit, exact_match, unchanged, Native, Sample};

#[test]
fn a_device_wheel_has_no_route_without_one_owned_focused_hit() {
    let n = Native {
        owner: true,
        focus: Some(0),
        hit: Some(0),
        modified: false,
        lines: -1.0,
    };
    assert_eq!(admit(n), Some((0, 1)));
    for bad in [
        Native { owner: false, ..n },
        Native { focus: None, ..n },
        Native { hit: None, ..n },
        Native {
            focus: Some(1),
            ..n
        },
        Native { hit: Some(1), ..n },
        Native {
            modified: true,
            ..n
        },
        Native { lines: 0.0, ..n },
        Native {
            lines: f32::NAN,
            ..n
        },
        Native { lines: -50.0, ..n },
        Native {
            focus: Some(2),
            hit: Some(2),
            ..n
        },
    ] {
        assert_eq!(admit(bad), None);
    }
    assert_eq!(
        admit(Native {
            focus: Some(1),
            hit: Some(1),
            lines: 1.0,
            ..n
        }),
        Some((1, -1))
    );
}

#[test]
fn admitted_wheel_and_actual_same_pane_motion_are_both_required() {
    let before = Sample {
        trusted: 0,
        rejected: 0,
        y: 0,
        direction: 0,
    };
    let moved = Sample {
        trusted: 1,
        rejected: 0,
        y: 120,
        direction: 1,
    };
    assert!(exact_match(&[before; 2], &[moved, before], (0, 1)));
    assert!(exact_match(&[before; 2], &[before, moved], (1, 1)));
    for after in [
        [before; 2],
        [Sample { y: 120, ..before }, before],
        [Sample { y: 0, ..moved }, before],
        [
            Sample {
                rejected: 1,
                ..moved
            },
            before,
        ],
        [
            Sample {
                trusted: 2,
                ..moved
            },
            before,
        ],
        [
            Sample {
                direction: -1,
                ..moved
            },
            before,
        ],
        [moved, moved],
        [before, moved],
    ] {
        assert!(!exact_match(&[before; 2], &after, (0, 1)));
    }
    assert!(!exact_match(&[before; 2], &[moved, before], (2, 1)));
    assert!(unchanged(&[before; 2], &[before; 2]));
    assert!(!unchanged(&[before; 2], &[moved, before]));
}
