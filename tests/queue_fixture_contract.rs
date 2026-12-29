// Exact restart contract, portable serde/model tests; no DPAPI or native UI here.
#[path = "../src/navigation_workflow_test/queue_contract.rs"]
mod contract;
use contract::Stage::*;
use serde_json::json;
const URL: &str = "http://127.0.0.1:20123/00000000000000000000000000000000/reading-twelve";
const T: u64 = 1_009_846_861;
#[test]
fn only_done_persisted_state_crosses_checkpoint() {
    for phase in [
        Initial, Due, Quiet, Renamed, Done, Restored, Reopened, Opened,
    ] {
        let data = contract::expected(URL, T, phase);
        assert!(contract::records(&data, URL, T, phase).is_ok());
        let raw = serde_json::to_vec(&data).unwrap();
        assert_eq!(
            contract::validate_reopen(&raw, URL, T).is_ok(),
            matches!(phase, Done | Restored)
        );
    }
}
#[test]
fn rejects_changed_item_identity_timing_host_state_and_local_evidence() {
    let mut d = contract::expected(URL, T, Done);
    let wire = serde_json::to_value(&d).unwrap();
    for (key, value) in [
        ("done", json!(false)),
        ("revision", json!(4)),
        ("id", json!(8)),
    ] {
        let mut changed = wire.clone();
        changed["work_items"]["entries"][1][key] = value;
        assert!(contract::validate_reopen(&serde_json::to_vec(&changed).unwrap(), URL, T).is_err());
    }
    for k in ["notes", "unknown_queue_field"] {
        let mut changed = wire.clone();
        changed[k] = json!("foreign");
        assert!(contract::validate_reopen(&serde_json::to_vec(&changed).unwrap(), URL, T).is_err());
    }
    let raw = serde_json::to_vec(&wire).unwrap();
    assert!(contract::validate_reopen(&raw, &URL.replace("20123", "20124"), T).is_err());
    assert!(contract::validate_reopen(&raw, URL, T + 60).is_err());
    let mut more = d.clone();
    more.tabs.push(literust_browser::storage::Tab::web(URL));
    assert!(contract::validate_reopen(&serde_json::to_vec(&more).unwrap(), URL, T).is_err());
    d.page_evidence
        .set_annotation(0, 1, Some("foreign"))
        .unwrap();
    assert!(contract::validate_reopen(&serde_json::to_vec(&d).unwrap(), URL, T).is_err());
}
