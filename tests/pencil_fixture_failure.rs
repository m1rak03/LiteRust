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

#[test]
fn finished_ack_failure_preserves_exact_oracle_and_categorizes_ordinal() {
    use literust_browser::pencil_adapter_state::Mode;
    use pencil_failure::{cause, final_ack_issue};
    let expected = [Mode::Drawing, Mode::Drawing, Mode::Review, Mode::Idle];
    let valid = [
        (1, true, Mode::Drawing),
        (2, true, Mode::Drawing),
        (3, true, Mode::Review),
        (4, true, Mode::Idle),
    ];
    let category = |acks: Option<&[(u64, bool, Mode)]>| {
        final_ack_issue(acks, expected).map(|error| cause(error).expect("fixed category"))
    };
    assert_eq!(category(None), Some("final-ack-witness-missing"));
    for (count, label) in [
        (0, "final-ack-count-zero"),
        (1, "final-ack-count-one"),
        (2, "final-ack-count-two"),
        (3, "final-ack-count-three"),
    ] {
        assert_eq!(category(Some(&valid[..count])), Some(label));
    }
    assert_eq!(category(Some(&valid)), None);
    let mut extra = valid.to_vec();
    extra.push((5, true, Mode::Idle));
    assert_eq!(category(Some(&extra)), Some("final-ack-count-surplus"));
    for (i, refused, wrong_mode) in [
        (0, "final-ack-begin-refused", "final-ack-begin-mode"),
        (1, "final-ack-undo-refused", "final-ack-undo-mode"),
        (2, "final-ack-done-refused", "final-ack-done-mode"),
        (3, "final-ack-action-refused", "final-ack-action-mode"),
    ] {
        let mut ack = valid;
        ack[i].1 = false;
        assert_eq!(category(Some(&ack)), Some(refused));
        let mut ack = valid;
        ack[i].2 = if valid[i].2 == Mode::Idle {
            Mode::Drawing
        } else {
            Mode::Idle
        };
        assert_eq!(category(Some(&ack)), Some(wrong_mode));
    }
    let mut out_of_order = valid;
    out_of_order[1].0 = out_of_order[0].0;
    assert_eq!(category(Some(&out_of_order)), Some("final-ack-order"));
    // Original accepted set over all four mode/ok combinations and request
    // sequences: the new classifier changes only why a case is rejected.
    let modes = [Mode::Idle, Mode::Drawing, Mode::Review];
    for bits in 0..16 {
        for mode_number in 0..81 {
            for requests in [[1, 2, 3, 4], [2, 1, 3, 4], [1, 2, 2, 4]] {
                let mut ack = valid;
                let mut digits = mode_number;
                for i in 0..4 {
                    ack[i] = (requests[i], bits & (1 << i) != 0, modes[digits % 3]);
                    digits /= 3;
                }
                let old = ack
                    .iter()
                    .zip(expected)
                    .all(|((_, ok, mode), wanted)| *ok && *mode == wanted)
                    && !ack.windows(2).any(|a| a[0].0 >= a[1].0);
                assert_eq!(category(Some(&ack)).is_none(), old);
            }
        }
    }
}
