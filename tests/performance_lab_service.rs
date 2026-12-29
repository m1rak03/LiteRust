use literust_browser::storage::{self, BrowserData, Tab, PERFORMANCE_LAB};

#[test]
fn lab_is_an_exact_restorable_service_not_an_ordinary_website() {
    assert_eq!(
        storage::service_panel(PERFORMANCE_LAB),
        Some("performance-lab")
    );
    assert!(storage::valid_tab_url(PERFORMANCE_LAB));
    assert!(!storage::valid_web_url(PERFORMANCE_LAB));
    for other in [
        "literust://performance-lab?x=1",
        "literust://performance-lab/",
    ] {
        assert!(!storage::valid_tab_url(other));
        assert_eq!(storage::service_panel(other), None);
    }
    let mut d = BrowserData::default();
    d.tabs.push(Tab::internal(PERFORMANCE_LAB));
    d.active = 1;
    let clean: BrowserData =
        serde_json::from_value(serde_json::to_value(d.clean()).unwrap()).unwrap();
    let clean = clean.clean();
    assert_eq!(clean.tabs[clean.active].url, PERFORMANCE_LAB);
    assert_eq!(
        clean.tabs[clean.active].title,
        "Лаборатория производительности"
    );
}
