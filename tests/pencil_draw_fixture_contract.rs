#[path = "../examples/pencil_draw/model.rs"]
mod model;
use model::{Ink, QPoint, MAX_POINTS, MAX_STROKES, MAX_TOTAL};
fn pt(x: u16, y: u16) -> QPoint {
    QPoint { x, y }
}
#[test]
fn pixel_centers_normalize_and_restore_without_clamping() {
    for (w, h) in [(2, 2), (39, 27), (8192, 801)] {
        for (x, y) in [(0, 0), (w / 2, h / 3), (w - 1, h - 1)] {
            assert_eq!(QPoint::from_px(x, y, w, h).unwrap().pixel(w, h), (x, y));
        }
        for (x, y) in [(-1, 0), (w, 0), (0, h)] {
            assert!(QPoint::from_px(x, y, w, h).is_none())
        }
    }
    assert!(QPoint::from_px(0, 0, 1, 2).is_none());
}
#[test]
fn separate_paths_dedup_endpoints_undo_then_freeze() {
    let mut i = Ink::default();
    for y in [10, 20] {
        assert!(i.begin(pt(3, y)));
        i.extend(pt(3, y));
        i.extend(pt(6, y));
        assert_eq!(i.finish(pt(9, y)), Some(3));
    }
    assert_eq!(i.paths.len(), 2);
    assert!(i.undo());
    assert_eq!(i.paths[0][1], pt(6, 10));
    assert!(i.done());
    assert!(!i.begin(pt(5, 1)));
    assert!(!i.undo());
    assert!(!i.done());
}
#[test]
fn cancelled_left_button_and_taps_do_not_join_or_commit() {
    let mut i = Ink::default();
    assert!(i.begin(pt(0, 2)));
    i.extend(pt(3, 3));
    assert!(i.cancel());
    i.extend(pt(4, 4));
    assert_eq!(i.finish(pt(3, 7)), None);
    assert!(i.begin(pt(1, 1)));
    assert_eq!(i.finish(pt(1, 1)), None);
    assert!(i.paths.is_empty());
}
#[test]
fn per_stroke_overflow_discards_unfinished_path_only() {
    let mut i = Ink::default();
    assert!(i.begin(pt(0, 0)));
    i.finish(pt(1, 1));
    assert!(i.begin(pt(0, 0)));
    for x in 1..=MAX_POINTS {
        i.extend(pt(x as _, 0));
    }
    assert_eq!(i.finish(pt(5, 0)), None);
    assert_eq!(i.paths.len(), 1);
}
#[test]
fn global_point_and_stroke_caps_and_undo_reclaims_budget() {
    let mut i = Ink::default();
    for _ in 0..MAX_TOTAL / MAX_POINTS {
        assert!(i.begin(pt(0, 0)));
        for x in 1..MAX_POINTS {
            i.extend(pt(x as _, 0));
        }
        assert_eq!(i.finish(pt((MAX_POINTS - 1) as _, 0)), Some(MAX_POINTS));
    }
    assert!(!i.begin(pt(1, 1)));
    assert!(i.undo());
    assert!(i.begin(pt(1, 1)));
    i.cancel();
    let mut j = Ink::default();
    for _ in 0..MAX_STROKES {
        assert!(j.begin(pt(0, 0)));
        j.finish(pt(1, 0));
    }
    assert!(!j.begin(pt(0, 0)));
}
