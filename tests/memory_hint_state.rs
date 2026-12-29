#[path = "../src/memory_hint_state.rs"]
mod memory_hint_state;
use memory_hint_state::{HintPlan, MemoryHintState};
use std::time::{Duration, Instant};

fn tick(
    state: &mut MemoryHintState,
    desired_low: bool,
    now: Instant,
    succeeds: bool,
    calls: &mut Vec<bool>,
) -> Option<Instant> {
    match state.plan(desired_low, now) {
        HintPlan::Idle => None,
        HintPlan::Wait(deadline) => Some(deadline),
        HintPlan::RememberLowEpoch => {
            state.remember_low_epoch();
            None
        }
        HintPlan::Set(request) => {
            calls.push(request.low());
            state.record(request, succeeds, now)
        }
    }
}

#[test]
fn failed_low_does_not_claim_success_or_retry_under_same_eligibility() {
    let t = Instant::now();
    let mut state = MemoryHintState::default();
    let mut calls = vec![];
    assert_eq!(tick(&mut state, false, t, true, &mut calls), None);
    assert!(calls.is_empty());
    assert_eq!(tick(&mut state, true, t, false, &mut calls), None);
    assert_eq!(state, MemoryHintState::FailedLow);
    for i in 1..500 {
        assert_eq!(
            tick(
                &mut state,
                true,
                t + Duration::from_millis(i),
                true,
                &mut calls
            ),
            None
        );
    }
    assert_eq!(calls, [true]);
    // Any protection (foreground, Split, audio, pin, form, download, policy)
    // turns the existing eligibility result false. Even a failed Low can
    // have uncertain effects, so Normal must actually be attempted.
    assert_eq!(
        tick(
            &mut state,
            false,
            t + Duration::from_secs(1),
            true,
            &mut calls
        ),
        None
    );
    assert_eq!(calls, [true, false]);
    assert_eq!(state, MemoryHintState::Accepted(false));
    assert_eq!(
        tick(
            &mut state,
            true,
            t + Duration::from_secs(2),
            true,
            &mut calls
        ),
        None
    );
    assert_eq!(calls, [true, false, true]);
}

#[test]
fn failed_normal_cannot_claim_restoration_and_retries_once_at_deadline() {
    let t = Instant::now();
    let mut state = MemoryHintState::default();
    let mut calls = vec![];
    tick(&mut state, true, t, true, &mut calls);
    let restored_at = t + Duration::from_millis(1);
    let deadline = restored_at + Duration::from_secs(2);
    assert_eq!(
        tick(&mut state, false, restored_at, false, &mut calls),
        Some(deadline)
    );
    assert_eq!(
        state,
        MemoryHintState::FailedNormal {
            retry_at: Some(deadline),
            recovery_at: Some(deadline),
            low_epoch_seen: false
        }
    );
    for i in 2..2001 {
        let now = t + Duration::from_millis(i);
        // A rapid return to background must not issue Low while the Normal
        // restoration is uncertain. Both wishes keep the same deadline.
        assert_eq!(
            tick(&mut state, i % 2 == 0, now, true, &mut calls),
            Some(deadline)
        );
    }
    assert_eq!(calls, [true, false]);
    assert_eq!(tick(&mut state, true, deadline, true, &mut calls), None);
    assert_eq!(state, MemoryHintState::Accepted(false));
    assert_eq!(calls, [true, false, false]);
    tick(
        &mut state,
        true,
        deadline + Duration::from_millis(1),
        true,
        &mut calls,
    );
    assert_eq!(calls, [true, false, false, true]);
}

#[test]
fn persistent_restore_failure_is_unknown_and_does_not_create_timer_or_com_storm() {
    let t = Instant::now();
    let mut state = MemoryHintState::default();
    let mut calls = vec![];
    tick(&mut state, true, t, true, &mut calls);
    let due = tick(&mut state, false, t, false, &mut calls).expect("one bounded retry");
    assert_eq!(tick(&mut state, false, due, false, &mut calls), None);
    let cooldown = due + Duration::from_secs(2);
    assert_eq!(
        state,
        MemoryHintState::FailedNormal {
            retry_at: None,
            recovery_at: Some(cooldown),
            low_epoch_seen: false
        }
    );
    for i in 1..10_000 {
        assert_eq!(
            tick(
                &mut state,
                false,
                due + Duration::from_millis(i),
                true,
                &mut calls
            ),
            None
        );
    }
    assert_eq!(calls, [true, false, false]);
    // A new controller has independent default state; the old failure is
    // not reinterpreted as Normal on the same controller.
    let mut fresh = MemoryHintState::default();
    assert_eq!(tick(&mut fresh, false, due, true, &mut calls), None);
    assert_eq!(fresh, MemoryHintState::Unrequested);
    tick(&mut fresh, true, due, true, &mut calls);
    assert_eq!(calls, [true, false, false, true]);
}

#[test]
fn new_desired_normal_epoch_can_retry_once_but_rapid_flapping_cannot_storm() {
    let t = Instant::now();
    let mut state = MemoryHintState::default();
    let mut calls = vec![];
    tick(&mut state, true, t, true, &mut calls);
    let due = tick(&mut state, false, t, false, &mut calls).unwrap();
    tick(&mut state, false, due, false, &mut calls);
    let cooldown = due + Duration::from_secs(2);
    // Only a genuine desired Low→Normal transition can re-arm restoration.
    // Low must not be sent while the controller is in unknown Normal state.
    for i in 1..2000 {
        let now = due + Duration::from_millis(i);
        let actual = tick(&mut state, i % 2 == 1, now, false, &mut calls);
        assert_eq!(actual, if i % 2 == 1 { None } else { Some(cooldown) });
    }
    assert_eq!(calls, [true, false, false]);
    assert_eq!(tick(&mut state, false, cooldown, false, &mut calls), None);
    assert_eq!(calls, [true, false, false, false]);
    assert_eq!(
        tick(
            &mut state,
            false,
            cooldown + Duration::from_secs(30),
            true,
            &mut calls
        ),
        None
    );
    // Another explicitly observed Low→Normal target epoch can recover;
    // still no Low call occurs before Normal is accepted.
    let later = cooldown + Duration::from_secs(31);
    tick(&mut state, true, later, true, &mut calls);
    tick(
        &mut state,
        false,
        later + Duration::from_millis(1),
        true,
        &mut calls,
    );
    assert_eq!(state, MemoryHintState::Accepted(false));
    assert_eq!(calls, [true, false, false, false, false]);
    tick(
        &mut state,
        true,
        later + Duration::from_millis(2),
        true,
        &mut calls,
    );
    assert_eq!(calls, [true, false, false, false, false, true]);
}

#[test]
fn success_path_has_identical_transition_count_order_and_no_deadlines() {
    let t = Instant::now();
    for mask in 0..4096u32 {
        let mut state = MemoryHintState::default();
        let mut actual = vec![];
        let mut expected = vec![];
        let mut old_low = false;
        for i in 0..12 {
            let low = mask & (1 << i) != 0;
            if low != old_low {
                expected.push(low);
                old_low = low;
            }
            assert_eq!(
                tick(
                    &mut state,
                    low,
                    t + Duration::from_millis(i),
                    true,
                    &mut actual
                ),
                None
            );
        }
        assert_eq!(actual, expected, "input mask {mask}");
    }
}

#[test]
fn controller_recreation_cannot_inherit_old_retry_and_same_controller_nav_keeps_hint() {
    let start = Instant::now();
    let mut old_controller = MemoryHintState::default();
    let mut calls = vec![];
    tick(&mut old_controller, true, start, true, &mut calls);
    // Navigation of the same live controller is not a new WebView; its
    // memory target must be restored, not reset to the constructor default.
    let nav = start + Duration::from_secs(1);
    let old_due = tick(&mut old_controller, false, nav, false, &mut calls).unwrap();
    assert_eq!(calls, [true, false]);
    // Eviction/close/recreation drops the controller-local state entirely.
    let mut new_controller = MemoryHintState::default();
    assert_eq!(
        tick(&mut new_controller, false, old_due, true, &mut calls),
        None
    );
    assert_eq!(calls, [true, false]);
    // No stale scheduled recovery can target the new controller. Its own
    // eligible transition has ordinary semantics.
    tick(&mut new_controller, true, old_due, true, &mut calls);
    assert_eq!(calls, [true, false, true]);
    assert_eq!(new_controller, MemoryHintState::Accepted(true));
    assert!(matches!(
        old_controller,
        MemoryHintState::FailedNormal {
            retry_at: Some(_),
            ..
        }
    ));
}
