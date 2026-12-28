//! Pure contract shared by the Windows native fixture and portable tests.
//! No file, WebView, network or event-loop behavior here.
use literust_browser::{
    page_evidence::Kind,
    storage::{BrowserData, BrowserSettings, Language, ProfileData, Tab},
};
use serde_json::Value;
use std::rc::Rc;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) const TITLE: &str = "Fixture snapshot";
pub(super) const SAVED: &str = "Книга 40 CHF & <b> 🧾";
pub(super) fn seed(url: &str) -> BrowserData {
    BrowserData {
        profile: Rc::new(ProfileData {
            account_prompt_seen: true,
            browser_settings: BrowserSettings {
                language: Language::En,
                // Native load identity is independent of history recording.
                history_enabled: false,
                ..Default::default()
            },
            ..Default::default()
        }),
        tabs: vec![Tab::web(url)],
        ..Default::default()
    }
    .clean()
}
pub(super) fn record(data: &BrowserData, url: &str) -> Result<Value> {
    let rows: Vec<_> = data.page_evidence.entries(0).collect();
    let [entry] = rows.as_slice() else {
        return Err("Expected exactly one saved snapshot".into());
    };
    let wire = serde_json::to_value(&data.page_evidence)?;
    if wire["high_water"] != 1
        || wire["entries"].as_array().map(Vec::len) != Some(1)
        || entry.id() != 1
        || entry.kind() != Kind::Snapshot
        || !entry.exact_source(url)
        || entry.literal() != SAVED
        || entry.saved_at() == 0
        || data.page_evidence.annotation(0, 1).is_some()
        || data.browser_settings.history_enabled
    {
        return Err("Unexpected saved snapshot identity, scope, literal or persistence".into());
    }
    Ok(wire)
}
pub(super) fn validate_reopen(plain: &[u8], url: &str) -> Result<()> {
    let data: BrowserData = serde_json::from_slice(plain)?;
    if serde_json::from_slice::<Value>(plain)? != serde_json::to_value(&data)? {
        return Err("Noncanonical synthetic snapshot profile".into());
    }
    record(&data, url)?;
    let [tab] = data.tabs.as_slice() else {
        return Err("Wrong synthetic snapshot tab count".into());
    };
    if tab.id == 0 || tab.url != url || tab.title != TITLE {
        return Err("Wrong synthetic snapshot startup owner".into());
    }
    // Only this exact canonical local URL, one evidence entry and normal
    // fixture defaults. No other features/data or URL can cross into startup.
    let mut expected = seed(url);
    expected.page_evidence = data.page_evidence.clone();
    expected.placement = data.placement;
    expected.tabs[0].id = tab.id;
    expected.tabs[0].title.clone_from(&tab.title);
    if serde_json::to_value(&expected)? != serde_json::to_value(&data)? {
        return Err("Unexpected data in protected snapshot restart fixture".into());
    }
    Ok(())
}
