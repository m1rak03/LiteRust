use literust_browser::{
    pencil_drawing::{Color, Point, Width, MAX_POINTS, MAX_STROKES, MAX_STROKE_POINTS},
    pencil_surface_ink::{Ink, Phase, Style},
};
fn p(x: u16, y: u16) -> Point {
    Point(x, y)
}
fn ink() -> Ink {
    Ink::new(Style {
        color: Color::Amber,
        width: Width::Thick,
    })
}
#[test]
fn independent_instances_and_phase_transition_are_one_way() {
    let (mut a, mut b) = (ink(), ink());
    assert!(a.begin(p(1, 2)));
    a.extend(p(2, 3));
    assert_eq!(a.finish(p(4, 4)), Some(3));
    assert!(b.paths().is_empty());
    assert!(a.done());
    assert_eq!(a.phase(), Phase::Passive);
    assert!(!a.begin(p(1, 2)));
    assert!(!a.undo());
    assert!(!a.done());
    a.revoke();
    assert_eq!(a.phase(), Phase::Revoked);
    assert!(a.paths().is_empty());
    assert!(!a.begin(p(1, 2)));
    assert!(b.begin(p(1, 2)));
}
#[test]
fn style_is_bound_at_begin_and_cannot_change_midstroke() {
    let mut i = ink();
    assert!(i.begin(p(1, 1)));
    assert!(!i.set_style(Style {
        color: Color::Blue,
        width: Width::Thin
    }));
    i.extend(p(2, 2));
    i.finish(p(3, 3));
    assert!(i.set_style(Style {
        color: Color::Blue,
        width: Width::Thin
    }));
    assert!(i.begin(p(2, 1)));
    i.finish(p(3, 4));
    assert!(
        i.paths()[0].style().color == Color::Amber && i.paths()[0].style().width == Width::Thick
    );
    assert!(i.paths()[1].style().color == Color::Blue && i.paths()[1].style().width == Width::Thin);
    assert!(i.undo());
    assert_eq!(i.paths().len(), 1);
}
#[test]
fn cancellation_taps_and_overlong_paths_never_commit() {
    let mut i = ink();
    assert!(i.begin(p(0, 0)));
    assert_eq!(i.finish(p(0, 0)), None);
    assert!(i.begin(p(0, 0)));
    i.extend(p(1, 1));
    assert!(i.cancel());
    assert_eq!(i.finish(p(3, 3)), None);
    assert!(i.begin(p(0, 0)));
    for x in 1..=MAX_STROKE_POINTS {
        i.extend(p(x as _, 0));
    }
    assert_eq!(i.finish(p(5, 0)), None);
    assert!(i.paths().is_empty());
    assert!(!i.done());
}
#[test]
fn cap_is_shared_with_storage_model_and_undo_reclaims_budget() {
    let mut i = ink();
    for _ in 0..MAX_POINTS / MAX_STROKE_POINTS {
        assert!(i.begin(p(0, 0)));
        for x in 1..MAX_STROKE_POINTS {
            i.extend(p(x as _, 0));
        }
        assert_eq!(
            i.finish(p((MAX_STROKE_POINTS - 1) as _, 0)),
            Some(MAX_STROKE_POINTS)
        );
    }
    assert!(!i.begin(p(1, 1)));
    assert!(i.undo());
    assert!(i.begin(p(1, 1)));
    i.cancel();
    let mut j = ink();
    for _ in 0..MAX_STROKES {
        assert!(j.begin(p(0, 0)));
        j.finish(p(1, 0));
    }
    assert!(!j.begin(p(0, 0)));
}
#[test]
fn pending_is_never_exposed_as_completed_and_revocation_clears_both() {
    let mut i = ink();
    i.begin(p(0, 0));
    i.finish(p(1, 1));
    i.begin(p(2, 2));
    i.extend(p(3, 3));
    assert_eq!(i.paths().len(), 1);
    assert_eq!(i.pending().unwrap().points().len(), 2);
    assert!(!i.done());
    assert!(!i.undo());
    i.revoke();
    assert!(i.paths().is_empty() && i.pending().is_none());
}
