use literust_browser::window_close::{Decision, Monitor, Reading, Site};
fn initial(m: &mut Monitor<Vec<u64>>, state: Vec<u64>) -> u64 {
    m.start(state, [Site::Toolbar, Site::Web(3)], false)
        .unwrap()
}
#[test]
fn altered_or_replayed_window_review_cannot_close() {
    let mut m = Monitor::default();
    let s = vec![2, 7];
    let n = initial(&mut m, s.clone());
    let newer = initial(&mut m, s.clone());
    assert!(!m.record(n, Site::Web(3), Reading::Edited));
    assert!(!m.record(newer, Site::Web(9), Reading::Edited));
    assert!(m.record(newer, Site::Web(3), Reading::Edited));
    assert!(!m.record(newer, Site::Web(3), Reading::Unknown));
    assert!(m.record(newer, Site::Toolbar, Reading::Clean));
    assert_eq!(m.finish(newer, &s, false, false), Decision::Review);
    assert_eq!(m.choose(n, &s, true), Decision::Ignore);
    assert_eq!(m.choose(newer, &[9].to_vec(), true), Decision::Keep);
    assert_eq!(m.choose(newer, &s, true), Decision::Ignore);
}
#[test]
fn confirm_rechecks_signals_and_only_commits_equal_unblocked_snapshot() {
    for (now, blocked, want) in [
        (Reading::Edited, false, Decision::Keep),
        (Reading::Unknown, true, Decision::Keep),
        (Reading::Unknown, false, Decision::Admit),
    ] {
        let mut m = Monitor::default();
        let s = vec![4, 2];
        let n = initial(&mut m, s.clone());
        m.record(n, Site::Toolbar, Reading::Clean);
        assert_eq!(m.finish(n, &s, false, true), Decision::Review); // timeout: unknown
        assert_eq!(m.choose(n, &s, true), Decision::Verify);
        let v = m.serial();
        assert_ne!(v, n);
        assert!(!m.record(n, Site::Web(3), Reading::Edited));
        m.record(v, Site::Web(3), now);
        m.record(v, Site::Toolbar, Reading::Clean);
        assert_eq!(m.finish(v, &s, blocked, false), want);
        assert_eq!(m.admitted(&s), want == Decision::Admit);
        assert!(!m.admitted(&vec![4, 1]));
        m.reset();
        assert!(!m.admitted(&s));
    }
}
#[test]
fn blocked_and_keep_never_authorize_and_app_only_clean_has_no_modal() {
    let mut m = Monitor::default();
    for blocked in [true, false] {
        let n = m.start(vec![1], [Site::Toolbar], false).unwrap();
        m.record(n, Site::Toolbar, Reading::Clean);
        assert_eq!(
            m.finish(n, &vec![1], blocked, false),
            if blocked {
                Decision::Review
            } else {
                Decision::Admit
            }
        );
        if blocked {
            assert_eq!(m.choose(n, &vec![1], true), Decision::Keep)
        }
    }
    let n = m.start(vec![1], [Site::Toolbar], true).unwrap();
    m.record(n, Site::Toolbar, Reading::Clean);
    assert_eq!(m.finish(n, &vec![1], false, false), Decision::Review);
    assert_eq!(m.choose(n, &vec![1], false), Decision::Keep);
    assert!(!m.admitted(&vec![1]));
}

#[test]
fn even_a_misclassified_web_reply_never_uses_the_trusted_shell_fast_path() {
    let mut m = Monitor::default();
    for fake in [Reading::Clean, Reading::Drafts(0)] {
        let n = m.start(5, [Site::Web(7)], false).unwrap();
        m.record(n, Site::Web(7), fake);
        assert_eq!(m.finish(n, &5, false, false), Decision::Review);
        assert_eq!(
            m.readings().collect::<Vec<_>>(),
            [(Site::Web(7), Reading::Unknown)]
        );
        assert_eq!(m.choose(n, &5, true), Decision::Verify);
        assert_eq!(m.finish(m.serial(), &5, false, true), Decision::Keep);
    }
}

#[test]
fn keep_during_collection_or_reverification_cancels_all_pending_close_authority() {
    for verify in [false, true] {
        let mut m = Monitor::default();
        let n = initial(&mut m, vec![9]);
        if verify {
            m.record(n, Site::Toolbar, Reading::Clean);
            assert_eq!(m.finish(n, &vec![9], false, true), Decision::Review);
            assert_eq!(m.choose(n, &vec![9], true), Decision::Verify);
        }
        assert_eq!(m.choose(m.serial(), &vec![9], false), Decision::Keep);
        assert!(!m.active());
        assert_eq!(
            m.finish(m.serial(), &vec![9], false, true),
            Decision::Ignore
        );
    }
}
#[test]
fn unacknowledged_toolbar_guard_releases_instead_of_leaving_an_unusable_window() {
    let mut m = Monitor::default();
    let n = initial(&mut m, vec![1]);
    m.record(n, Site::Web(3), Reading::Edited);
    assert_eq!(m.finish(n, &vec![1], false, true), Decision::Keep);
    assert!(!m.active());
}

#[test]
fn keep_from_still_visible_review_cancels_inflight_or_admitted_reverification() {
    for admit_before_keep in [false, true] {
        let mut m = Monitor::default();
        let s = vec![9];
        let presented = initial(&mut m, s.clone());
        assert!(m.record(presented, Site::Toolbar, Reading::Clean));
        assert!(m.record(presented, Site::Web(3), Reading::Unknown));
        assert_eq!(m.finish(presented, &s, false, false), Decision::Review);
        assert_eq!(m.choose(presented, &s, true), Decision::Verify);
        let verify = m.serial();
        assert_ne!(presented, verify);
        // An obsolete Close action is never authorization for verification.
        assert!(!m.accepts_choice(presented, true));
        assert!(m.accepts_choice(presented, false));
        assert_eq!(m.choose(presented, &s, true), Decision::Ignore);
        // Toolbar's previous dialog stays onscreen with Keep available until
        // the host replacement arrives. It legitimately echoes presented.
        if admit_before_keep {
            assert!(m.record(verify, Site::Toolbar, Reading::Clean));
            assert!(m.record(verify, Site::Web(3), Reading::Unknown));
            assert_eq!(m.finish(verify, &s, false, false), Decision::Admit);
        }
        assert_eq!(m.choose(presented, &s, false), Decision::Keep);
        assert!(!m.active());
        assert!(!m.accepts_choice(presented, false));
        assert!(!m.admitted(&s));
        assert!(!m.record(verify, Site::Toolbar, Reading::Clean));
        assert_eq!(m.finish(verify, &s, false, false), Decision::Ignore);
    }
}

#[test]
fn previous_review_cancellation_cannot_cross_requests() {
    let mut m = Monitor::default();
    let s = vec![9];
    let presented = initial(&mut m, s.clone());
    assert!(m.record(presented, Site::Toolbar, Reading::Clean));
    assert!(m.record(presented, Site::Web(3), Reading::Unknown));
    assert_eq!(m.finish(presented, &s, false, false), Decision::Review);
    assert_eq!(m.choose(presented, &s, true), Decision::Verify);
    let old_verify = m.serial();
    let newer = initial(&mut m, s.clone());
    assert_ne!(newer, old_verify);
    assert!(!m.accepts_choice(presented, false));
    assert!(!m.accepts_choice(old_verify, false));
    assert_eq!(m.choose(presented, &s, false), Decision::Ignore);
    assert_eq!(m.choose(old_verify, &s, false), Decision::Ignore);
    assert!(m.active());
    assert_eq!(m.choose(newer, &s, false), Decision::Keep);
    assert!(!m.active());
}
