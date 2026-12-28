// Portable verification of the exact snapshot restart admission logic used
// by the native fixture. Windows DPAPI and native acceptance are separate.
#[path = "../src/navigation_workflow_test/snapshot_contract.rs"]
mod contract;
use literust_browser::{
    page_evidence::{Page, Read, VisiblePage},
    storage::Tab,
};
use serde_json::json;

const URL: &str = "http://127.0.0.1:17831/0123456789abcdef0123456789abcdef/snapshot";
fn valid() -> literust_browser::storage::BrowserData {
    let mut d = contract::seed(URL);
    d.tabs[0].id = 11;
    d.tabs[0].title = contract::TITLE.into();
    let p = Page {
        request: 1,
        window: 2,
        workspace: 0,
        tab: 11,
        view: 3,
        navigation: 4,
        url: URL,
        eligible: true,
    };
    d.page_evidence
        .save_snapshot(
            Read {
                requested: p,
                current: Some(p),
            },
            VisiblePage::Complete(contract::SAVED),
            1,
        )
        .unwrap();
    d
}
#[test]
fn only_canonical_exact_snapshot_seed_crosses_restart_boundary() {
    let data = valid();
    let plain = serde_json::to_vec(&data).unwrap();
    assert!(contract::validate_reopen(&plain, URL).is_ok());
    assert!(contract::validate_reopen(&plain, "http://127.0.0.1:17831/other").is_err());
    let mut extra = serde_json::to_value(&data).unwrap();
    extra["unrelated_unknown_field"] = json!("must not cross");
    assert!(contract::validate_reopen(&serde_json::to_vec(&extra).unwrap(), URL).is_err());
    let mut other = data.clone();
    other.tabs.push(Tab::web(URL));
    assert!(contract::validate_reopen(&serde_json::to_vec(&other).unwrap(), URL).is_err());
    let mut other = data.clone();
    other
        .page_evidence
        .set_annotation(0, 1, Some("unrelated"))
        .unwrap();
    assert!(contract::validate_reopen(&serde_json::to_vec(&other).unwrap(), URL).is_err());
    let mut other = data;
    other.notes = "unrelated".into();
    assert!(contract::validate_reopen(&serde_json::to_vec(&other).unwrap(), URL).is_err());
}
