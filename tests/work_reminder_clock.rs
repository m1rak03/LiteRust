// Deterministic Unix-time fixtures at the same input boundary as the desktop host.
use literust_browser::{
    work_items::{WorkData, WorkItems},
    work_reminders::{Gate, Session},
};

fn deferred(items: &mut WorkItems, at: Option<u64>) -> u64 {
    items
        .create(WorkData::Deferred {
            title: "Private task title".into(),
            url: "https://example.test/sensitive".into(),
            context: "Private context".into(),
            due_at: at,
        })
        .unwrap()
}
#[test]
fn next_deadline_coalesces_only_explicit_unfinished_items_in_foreground() {
    let mut items = WorkItems::default();
    let a = deferred(&mut items, Some(100));
    deferred(&mut items, Some(100));
    deferred(&mut items, None);
    let completed = deferred(&mut items, Some(1));
    items.set_done(completed, 1, true).unwrap();
    deferred(&mut items, Some(200));
    let mut session = Session::default();
    assert_eq!(session.view(&items, 99, Gate::Active).next(), Some(100));
    let v = session.view(&items, 100, Gate::Active);
    assert_eq!((v.count(), v.next()), (2, Some(200)));
    for gate in [Gate::Private, Gate::Inactive] {
        let hidden = session.view(&items, 101, gate);
        assert_eq!(
            (hidden.count(), hidden.next(), hidden.available()),
            (0, None, false)
        );
        assert!(!session.dismiss(&items, 101, gate, &v));
    }
    assert!(session.dismiss(&items, 110, Gate::Active, &v));
    assert_eq!(session.view(&items, 115, Gate::Active).count(), 0);
    assert!(!session.dismiss(&items, 115, Gate::Active, &v));
    // Reopen or refocus does not repeat within this browser session.
    assert_eq!(session.view(&items, 199, Gate::Active).next(), Some(200));
    assert_eq!(session.view(&items, 200, Gate::Active).count(), 1);
    assert_eq!(items.get(a).unwrap().revision, 1);
    session.set_quiet(true);
    let quiet = session.view(&items, 300, Gate::Active);
    assert!(quiet.quiet());
    assert_eq!((quiet.count(), quiet.next()), (0, None));
    assert!(!session.dismiss(&items, 300, Gate::Active, &v));
    session.set_quiet(false);
    assert_eq!(session.view(&items, 300, Gate::Active).count(), 1);
}
#[test]
fn stale_summary_cannot_hide_unseen_or_rescheduled_items() {
    let mut items = WorkItems::default();
    let id = deferred(&mut items, Some(10));
    deferred(&mut items, Some(12));
    let mut session = Session::default();
    let prev = session.view(&items, 10, Gate::Active);
    assert!(!session.dismiss(&items, 12, Gate::Active, &prev));
    assert_eq!(session.view(&items, 12, Gate::Active).count(), 2);
    let current = session.view(&items, 12, Gate::Active);
    assert!(session.dismiss(&items, 12, Gate::Active, &current));
    let mut shifted = items.get(id).unwrap().data.clone();
    let WorkData::Deferred { ref mut due_at, .. } = shifted else {
        unreachable!()
    };
    *due_at = Some(30);
    items.replace(id, 1, shifted).unwrap();
    assert_eq!(session.view(&items, 29, Gate::Active).next(), Some(30));
    assert_eq!(session.view(&items, 30, Gate::Active).count(), 1);
}

#[test]
fn wake_is_exact_at_the_next_future_saved_second_only() {
    use std::time::Duration;
    let mut items = WorkItems::default();
    deferred(&mut items, Some(100));
    deferred(&mut items, Some(200));
    let mut s = Session::default();
    let almost = Duration::from_millis(99_975);
    assert_eq!(
        s.view(&items, almost.as_secs(), Gate::Active)
            .wait_from(almost),
        Some(Duration::from_millis(25))
    );
    let exact = Duration::from_secs(100);
    assert_eq!(
        s.view(&items, exact.as_secs(), Gate::Active)
            .wait_from(exact),
        Some(Duration::from_secs(100))
    );
    assert_eq!(
        s.view(&items, exact.as_secs(), Gate::Inactive)
            .wait_from(exact),
        None
    );
    let after = Duration::from_secs(201);
    assert_eq!(
        s.view(&items, after.as_secs(), Gate::Active)
            .wait_from(after),
        None
    );
}

#[test]
fn dismissed_reminder_rearms_when_saved_due_time_changes_and_returns() {
    let mut items = WorkItems::default();
    let id = deferred(&mut items, Some(10));
    let mut session = Session::default();
    let shown = session.view(&items, 10, Gate::Active);
    assert!(session.dismiss(&items, 10, Gate::Active, &shown));
    let mut data = items.get(id).unwrap().data.clone();
    let WorkData::Deferred { ref mut due_at, .. } = data else {
        unreachable!()
    };
    *due_at = Some(30);
    items.replace(id, 1, data.clone()).unwrap();
    assert_eq!(session.view(&items, 11, Gate::Active).next(), Some(30));
    let WorkData::Deferred { ref mut due_at, .. } = data else {
        unreachable!()
    };
    *due_at = Some(10);
    items.replace(id, 2, data).unwrap();
    assert_eq!(session.view(&items, 12, Gate::Active).count(), 1);
}

#[test]
fn title_edits_and_other_window_gates_do_not_rearm_a_dismissed_appointment() {
    let mut items = WorkItems::default();
    let id = deferred(&mut items, Some(10));
    let mut session = Session::default();
    let shown = session.view(&items, 10, Gate::Active);
    assert!(session.dismiss(&items, 10, Gate::Active, &shown));

    // A private/inactive window's data cannot invalidate an ordinary dismissal.
    let other = WorkItems::default();
    for gate in [Gate::Private, Gate::Inactive] {
        assert!(!session.view(&other, 11, gate).available());
    }

    let mut data = items.get(id).unwrap().data.clone();
    let WorkData::Deferred { ref mut title, .. } = data else {
        unreachable!()
    };
    *title = "Edited title".into();
    items.replace(id, 1, data).unwrap();
    assert_eq!(session.view(&items, 12, Gate::Active).count(), 0);
}
