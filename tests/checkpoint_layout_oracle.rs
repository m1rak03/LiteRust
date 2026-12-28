//! Unit tests for the acceptance fixture's comparison logic using synthetic
//! model data. No native controller, durable DPAPI evidence or Windows claim.
#[path = "../src/navigation_layout_oracle.rs"]
mod oracle;
use literust_browser::{
    split_view::{Axis, Pane, SplitView},
    storage::{BrowserData, Tab},
    tab_groups::Color,
    task_checkpoint::CheckpointSource,
    window_session::WindowSession,
};
const BASE: &str = "http://127.0.0.1:52722/test/left";
fn session() -> WindowSession {
    let mut s = WindowSession {
        tabs: vec![
            Tab::web(BASE),
            Tab::web("http://127.0.0.1:52722/test/right"),
            Tab::new(),
        ],
        active: 1,
        ..Default::default()
    };
    for (t, id) in s.tabs.iter_mut().zip([41, 42, 43]) {
        t.id = id
    }
    for (i, t) in s.tabs.iter_mut().take(2).enumerate() {
        t.title = ["Layout left", "Layout right"][i].into();
        t.scroll_position = Some([0, [387, 659][i]])
    }
    assert!(s.tab_groups.create(
        &mut s.tabs,
        &mut s.active,
        &[41, 42],
        "Split references",
        Color::Teal
    ));
    s.split = Some(SplitView {
        panes: [41, 42],
        axis: Axis::Vertical,
        percent: 62,
        focus: Pane::Second,
    });
    s
}
fn store(s: &WindowSession, notes: &str) -> BrowserData {
    let mut d = BrowserData::default();
    d.task_checkpoints
        .save(
            CheckpointSource::from(s).in_workspace(0),
            "Compare the two drafts",
            notes,
            18,
        )
        .unwrap();
    d
}
#[test]
fn oracle_detects_wrong_order_group_split_and_active_pane() {
    let s = session();
    assert_eq!(oracle::check_session(&s, BASE).unwrap(), [41, 42, 43]);
    for i in 0..7 {
        let mut bad = s.clone();
        match i {
            0 => bad.tabs.swap(0, 1),
            1 => bad.tabs[1].group = None,
            2 => bad.tabs[2].group = bad.tabs[0].group,
            3 => bad.split.as_mut().unwrap().percent = 50,
            4 => bad.split.as_mut().unwrap().axis = Axis::Horizontal,
            5 => bad.active = 0,
            _ => bad.split = None,
        }
        assert!(
            oracle::check_session(&bad, BASE).is_err(),
            "accepted mutation {i}"
        );
    }
}
#[test]
fn card_oracle_rejects_swapped_guessed_or_missing_positions_and_wrong_notes() {
    let notes = "Keep the second pane selected.";
    let s = session();
    assert!(oracle::check_card(&store(&s, notes), BASE).is_ok());
    assert!(oracle::check_card(&store(&s, "different"), BASE).is_err());
    for i in 0..5 {
        let mut bad = s.clone();
        match i {
            0 => bad.tabs[0].scroll_position = None,
            1 => bad.tabs[1].scroll_position = bad.tabs[0].scroll_position,
            2 => bad.tabs[2].scroll_position = Some([0, 0]),
            3 => bad.tabs[0].url = "http://127.0.0.1:52722/test/other".into(),
            _ => bad.split.as_mut().unwrap().percent = 61,
        }
        assert!(
            oracle::check_card(&store(&bad, notes), BASE).is_err(),
            "accepted mutation {i}"
        );
    }
}
