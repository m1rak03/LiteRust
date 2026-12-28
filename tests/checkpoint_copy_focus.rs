#[path = "../src/checkpoint_copy_focus.rs"]
mod focus;
use focus::Handoff;

#[test]
fn fresh_frame_can_pass_one_proven_toolbar_handoff_only() {
    let h = Handoff::default();
    #[cfg(windows)]
    assert_eq!(h.phase(), focus::Phase::Dormant);
    assert!(!h.consume(true, true));
    assert!(h.arm());
    #[cfg(windows)]
    assert_eq!(h.phase(), focus::Phase::Armed);
    h.native_blur(true); // exact foreground root -> exact toolbar child
    #[cfg(windows)]
    assert_eq!(h.phase(), focus::Phase::Credit);
    assert!(h.consume(true, true));
    #[cfg(windows)]
    assert_eq!(h.phase(), focus::Phase::Spent);
    assert!(!h.consume(true, true)); // no credit to reuse
    #[cfg(windows)]
    assert_eq!(h.phase(), focus::Phase::Revoked);
}

#[test]
fn loss_or_unknown_between_raw_callback_and_delivery_cannot_be_repaired() {
    for external in [false, true] {
        let h = Handoff::default();
        assert!(h.arm());
        h.native_blur(true);
        if external {
            h.deactivate();
        } else {
            h.native_blur(false);
        }
        h.native_blur(true); // back inside is not renewed authority
        assert!(h.revoked());
        assert!(!h.consume(true, true));
        assert!(!h.arm());
    }
}

#[test]
fn no_handoff_for_missing_observation_wrong_live_owner_or_late_controller() {
    for (raw, live, initial) in [
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        let h = Handoff::default();
        assert!(h.arm());
        if raw {
            h.native_blur(true);
        }
        assert!(!h.consume(live, initial));
        assert!(!h.consume(true, true));
    }
}

#[test]
fn dormant_and_second_raw_notification_never_mint_a_ticket() {
    let h = Handoff::default();
    h.native_blur(true);
    h.deactivate();
    assert!(!h.revoked());
    assert!(h.arm());
    h.native_blur(true);
    h.native_blur(true);
    assert!(h.revoked());
    assert!(!h.consume(true, true));
}

#[test]
fn deactivation_after_credit_was_consumed_is_still_terminal() {
    let h = Handoff::default();
    assert!(h.arm());
    h.native_blur(true);
    assert!(h.consume(true, true));
    h.deactivate(); // e.g. another application immediately activates and returns
    assert!(h.revoked());
    assert!(!h.arm());
    assert!(!h.consume(true, true));
}

#[test]
fn raw_handoff_alone_cannot_install_and_returning_to_frame_cannot_repair_it() {
    let h = Handoff::default();
    assert!(!h.receipt_ready());
    assert!(h.arm());
    assert!(h.receipt_ready()); // still requires observed frame gain and live receipt checks
    h.native_blur(true);
    assert!(!h.receipt_ready());
    h.frame_regained(); // delayed notification must NOT be authorized by new focus
    assert!(h.revoked());
    assert!(!h.receipt_ready());
    assert!(!h.consume(true, true));
}
