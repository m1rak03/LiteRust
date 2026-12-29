#[path = "../src/navigation_workflow_test/cold_restore_contract.rs"]
#[allow(dead_code)]
mod cold_restore_contract;
#[path = "../src/navigation_workflow_test/cold_restore_seed.rs"]
mod cold_restore_seed;
use literust_browser::{home::Dashboard, storage::BrowserData};

#[test]
fn exact_saved_local_cohort_survives_serialization_cleaning_and_restore() {
    let mut data = BrowserData::default();
    cold_restore_seed::seed(&mut data);
    let mut restored: BrowserData =
        serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    restored = restored.clean();
    restored.apply_startup(false);
    assert!(cold_restore_seed::metadata_matches(&restored));
    let html = literust_browser::newtab::render(&restored, false);
    let json = html
        .split_once("window.homeState=")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    let home: Dashboard = serde_json::from_str(json).unwrap();
    assert!(home.valid() && home.tiles.is_empty());
    assert!(html.contains("id=\"clock\""));
    // Missing Dashboard would recreate the legacy external sites and must
    // never silently pass. A missing background or parked tab also fails.
    let mut legacy = restored.clone();
    legacy.home = None;
    assert!(!cold_restore_seed::metadata_matches(&legacy));
    let mut missing = restored.clone();
    missing.tabs.remove(0);
    assert!(!cold_restore_seed::metadata_matches(&missing));
    restored
        .workspaces
        .get_mut(cold_restore_contract::PARKED_WORKSPACE)
        .unwrap()
        .session = None;
    assert!(!cold_restore_seed::metadata_matches(&restored));
}
