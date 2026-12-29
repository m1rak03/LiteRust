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

#[test]
fn finished_witness_does_not_hide_terminal_ack_behind_live_model() {
    use pencil_failure::finished_witness;
    // Generic labels mirror Drawing/Drawing/Review/Idle; no Win32 calls.
    let expected = [1u8, 1, 2, 0];
    let valid = [(1, true, 1), (2, true, 1), (3, true, 2), (4, true, 0)];
    let mut refused = valid;
    refused[3] = (4, false, 2); // ordinary refusal may keep Review alive
    assert_eq!(
        finished_witness(true, Some(&refused), expected),
        Err("final ack action refused")
    );
    for n in 0..4 {
        assert_eq!(
            finished_witness(true, Some(&valid[..n]), expected),
            Ok(Some("finished-acks-pending"))
        );
        assert!(finished_witness(false, Some(&valid[..n]), expected).is_err());
    }
    assert_eq!(
        finished_witness(true, None, expected),
        Ok(Some("finished-acks-pending"))
    );
    assert_eq!(
        finished_witness(false, None, expected),
        Err("final ack witness missing")
    );
    assert_eq!(
        finished_witness(true, Some(&valid), expected),
        Ok(Some("finished-model-retiring"))
    );
    assert_eq!(finished_witness(false, Some(&valid), expected), Ok(None));
    let mut extra = valid.to_vec();
    extra.push((5, true, 0));
    assert_eq!(
        finished_witness(true, Some(&extra), expected),
        Err("final ack count surplus")
    );
    // A pending lease, bad receipt, wrong mode or request order must never
    // become an acceptance as a consequence of the new failure priority.
    for live in [false, true] {
        for bits in 0..16 {
            for code in 0..81 {
                for requests in [[1, 2, 3, 4], [1, 2, 2, 4], [2, 1, 3, 4]] {
                    let mut m = code;
                    let ack: [(u64, bool, u8); 4] = std::array::from_fn(|i| {
                        let mode = m % 3;
                        m /= 3;
                        (requests[i], bits & (1 << i) != 0, mode)
                    });
                    let old_pass =
                        !live && pencil_failure::final_ack_issue(Some(&ack), expected).is_none();
                    assert_eq!(
                        finished_witness(live, Some(&ack), expected) == Ok(None),
                        old_pass
                    );
                }
            }
        }
    }
}

#[test]
fn exact_final_refusal_witness_is_categorical_and_does_not_overwrite_other_failures() {
    use pencil_failure::{cause, final_refusal_detail, finished_witness};
    let expected = [1u8, 1, 2, 0];
    let accepted = [(1, true, 1), (2, true, 1), (3, true, 2), (4, true, 0)];
    let mut refused = accepted;
    refused[3] = (4, false, 2);
    let issue = finished_witness(true, Some(&refused), expected).unwrap_err();
    assert_eq!(issue, "final ack action refused");
    for (witness, expected_category) in [
        (Some("command-refused"), "final-ack-action-command-refused"),
        (Some("save-host-busy"), "final-ack-action-save-host-busy"),
        (
            Some("save-storage-refused"),
            "final-ack-action-save-storage-refused",
        ),
        (Some("save-storage-unchanged"), "final-ack-action-refused"),
        (Some("unknown raw secret"), "final-ack-action-refused"),
        (None, "final-ack-action-refused"),
    ] {
        assert_eq!(
            cause(final_refusal_detail(issue, witness)),
            Some(expected_category)
        );
        for other in [
            "final ack count zero",
            "final ack done refused",
            "final ack order",
        ] {
            assert_eq!(final_refusal_detail(other, witness), other);
        }
        assert_eq!(
            finished_witness(true, Some(&accepted), expected),
            Ok(Some("finished-model-retiring"))
        );
        assert_eq!(finished_witness(false, Some(&accepted), expected), Ok(None));
    }
}
