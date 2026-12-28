use crate::storage::BrowserData;
use serde_json::{json, to_value};

#[test]
fn goal_session_survives_clean_profile_roundtrip_without_linking_a_neighbor() {
    let data: BrowserData = serde_json::from_value(json!({
        "work_items":{"high_water":7,"entries":[{"id":7,"revision":1,"done":false,
            "data":{"kind":"task","title":"Audit","checklist":[]}}]},
        "goal_sessions":{"0":{"revision":2,"goal":7}},
        "tabs":[{"id":8,"url":"https://site.invalid/?q=private","title":"Private",
                  "goal_mark":{"workspace":0,"goal":7}},
                 {"id":10,"url":"https://site.invalid/?q=private","title":"Private"}]
    }))
    .unwrap();
    let saved = to_value(data.clean()).unwrap();
    assert_eq!(saved["goal_sessions"]["0"]["goal"], 7);
    assert_eq!(
        saved["tabs"][0]["goal_mark"],
        json!({"workspace":0,"goal":7})
    );
    assert!(saved["tabs"][1].get("goal_mark").is_none());
}

#[test]
fn explicit_goal_actions_bind_current_space_tab_and_both_revisions() {
    use crate::{
        goal_session as g,
        storage::Tab,
        work_items::{CheckStep, WorkData},
    };
    let mut data = BrowserData::default();
    let goal = data
        .work_items
        .create(WorkData::Task {
            title: "Explicit".into(),
            checklist: vec![CheckStep {
                text: "One".into(),
                checked: true,
            }],
        })
        .unwrap();
    let space = data.workspaces.create("Work").unwrap();
    data.workspace.current = Some(space);
    data.tabs = vec![
        Tab::web("https://site.invalid/SECRET?secret#secret"),
        Tab::web("https://site.invalid/SECRET?secret#secret"),
    ];
    data.tabs[0].id = 3;
    data.tabs[1].id = 4;
    let run = |data: &mut BrowserData, private: bool, op: &str, revision: u64, tab: Option<u64>| {
        let mut wire = json!({"op":op,"goal":goal,"item_revision":1,"revision":revision});
        if let Some(id) = tab {
            wire["tab"] = json!(id);
        }
        g::apply(data, private, serde_json::from_value(wire).unwrap())
    };
    assert!(run(&mut data, true, "select", 0, None).is_err());
    run(&mut data, false, "select", 0, None).unwrap();
    for (rev, tab) in [(0, 3), (1, 4)] {
        assert!(run(&mut data, false, "link", rev, Some(tab)).is_err());
    }
    run(&mut data, false, "link", 1, Some(3)).unwrap();
    let status = to_value(g::summary(&data, false)).unwrap();
    assert_eq!(
        status,
        json!({"title":"Explicit","checked":1,"total":1,"linked":1,"marked":true})
    );
    assert_eq!(to_value(g::edit_view(&data)).unwrap()["linked"], json!([1]));
    assert!(!to_value(g::edit_view(&data))
        .unwrap()
        .to_string()
        .contains("SECRET"));
    assert!(g::summary(&data, true).is_none());
    data.workspace.current = None;
    assert_eq!(
        to_value(g::edit_view(&data)).unwrap()["other"],
        false,
        "a foreign mark is not an observable association"
    );
    assert!(g::summary(&data, false).is_none());
    assert!(run(&mut data, false, "unlink", 2, Some(3)).is_err());
    data.workspace.current = Some(space);
    data.active = 1;
    assert_eq!(to_value(g::summary(&data, false)).unwrap()["marked"], false);
    data.active = 0;
    run(&mut data, false, "unlink", 2, Some(3)).unwrap();
    run(&mut data, false, "pause", 3, None).unwrap();
    assert!(g::summary(&data, false).is_none());
    assert!(run(&mut data, false, "select", 0, None).is_err());
    run(&mut data, false, "select", 4, None).unwrap();
    data.work_items.set_done(goal, 1, true).unwrap();
    g::reconcile(&mut data);
    data.work_items.set_done(goal, 2, false).unwrap();
    assert!(g::summary(&data, false).is_none());
}

#[test]
fn malformed_goal_extensions_do_not_reset_legacy_tabs_or_expose_unknown_records() {
    let data=serde_json::from_value::<BrowserData>(json!({"goal_sessions":"damaged","tabs":[{"id":15,"url":"https://ok.invalid/","title":"Keep","goal_mark":{"workspace":"bad","extra":"Private"}}]})).unwrap().clean();
    let saved = to_value(data).unwrap();
    assert_eq!(saved["tabs"][0]["title"], "Keep");
    assert!(saved.get("goal_sessions").is_none());
    assert!(saved["tabs"][0].get("goal_mark").is_none());
}

#[test]
fn references_are_explicit_current_space_ids_not_urls_titles_or_note_contents() {
    use crate::goal_session as g;
    let mut data:BrowserData=serde_json::from_value(json!({"page_evidence":{
        "high_water":3,"entries":[
            {"id":1,"workspace":0,"kind":"quote","source":"https://a.invalid/a","literal":"q","saved_at":1},
            {"id":2,"workspace":0,"kind":"quote","source":"https://b.invalid/b","literal":"r","saved_at":2},
            {"id":3,"workspace":1,"kind":"quote","source":"https://c.invalid/c","literal":"s","saved_at":3}],
        "annotations":{"1":"explicit private note","3":"foreign space"}
    }})).unwrap();
    assert_eq!(g::annotations(&data, 0), vec![1]);
    data.page_evidence.set_annotation(0, 1, None).unwrap();
    assert!(g::annotations(&data, 0).is_empty());
}

#[test]
fn strict_save_refusal_does_not_publish_tab_mark_and_workspace_reassign_does_not_rebind_it() {
    use crate::{goal_session as g, storage::PendingHistoryClear, workspaces::TabSession};
    let live: BrowserData=serde_json::from_value(json!({
        "work_items":{"high_water":7,"entries":[{"id":7,"revision":1,"done":false,"data":{"kind":"task","title":"Goal","checklist":[]}}]},
        "goal_sessions":{"0":{"revision":1,"goal":7}},
        "tabs":[{"id":3,"url":"https://test.invalid/","title":"same"},{"id":8,"url":"https://test.invalid/","title":"same"}]
    })).unwrap();
    let mut candidate = live.clone();
    g::apply(
        &mut candidate,
        false,
        g::Edit::Link {
            goal: 7,
            revision: 1,
            item_revision: 1,
            tab: 3,
        },
    )
    .unwrap();
    let temp = std::env::temp_dir().join(format!(
        "lr-goal-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = temp.join("profile.json");
    assert!(PendingHistoryClear {
        visits: true,
        downloads: false
    }
    .save_explicit(&candidate, &path)
    .is_err());
    assert!(!path.exists());
    assert_eq!(to_value(g::summary(&live, false)).unwrap()["marked"], false);
    PendingHistoryClear::default()
        .save_explicit(&candidate, &path)
        .unwrap();
    let reopened = BrowserData::load(&path).unwrap();
    assert_eq!(
        to_value(g::summary(&reopened, false)).unwrap()["marked"],
        true
    );
    let mut session = TabSession {
        tabs: reopened.tabs.clone(),
        ..Default::default()
    };
    session.assign_ids(&mut 80);
    assert_eq!(session.tabs[0].id, 80);
    assert!(session.tabs[0].goal_mark.is_some());
    assert!(session.tabs[1].goal_mark.is_none());
    std::fs::remove_dir_all(temp).unwrap();
}
