//! Pure validator shared by Windows DPAPI admission and portable fixture tests.
use literust_browser::{
    page_evidence::{Page, Read, Selection, SelectionKind},
    storage::{BrowserData, BrowserSettings, Language, ProfileData, NEW_TAB},
    work_items::WorkData,
};
use serde_json::Value;
use std::rc::Rc;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(super) const CTX: &str = "After fixture lunch";
pub(super) const REM: &str = "One reminder";
pub(super) const REVISED: &str = "Twelve revised";
const LOCAL_NOTE: &str = "Only the local queue annotation";
pub(super) fn route(url: &str, name: &str) -> String {
    format!("{}/{}", url.rsplit_once('/').expect("owned URL").0, name)
}
pub(super) fn reading(url: &str, idx: usize, revised: bool) -> WorkData {
    let (path, title, n) = [
        ("reading-five", "Five", 5),
        (
            "reading-twelve",
            if revised { REVISED } else { "Twelve" },
            12,
        ),
        ("reading-nine", "Nine", 9),
    ][idx];
    WorkData::Reading {
        title: title.into(),
        url: route(url, path),
        minutes: Some(n),
    }
}
pub(super) fn reminder(url: &str, t: u64) -> WorkData {
    WorkData::Deferred {
        title: REM.into(),
        url: route(url, "deferred"),
        context: CTX.into(),
        due_at: Some(t),
    }
}
pub(super) fn seed_items(d: &mut BrowserData, url: &str) {
    for i in 0..3 {
        d.work_items
            .create(reading(url, i, false))
            .expect("synthetic reading");
    }
    let source = route(url, "annotation");
    let p = Page {
        request: 1,
        window: 1,
        workspace: 0,
        tab: 1,
        view: 1,
        navigation: 1,
        url: &source,
        eligible: true,
    };
    let id = d
        .page_evidence
        .save_selection(
            Read {
                requested: p,
                current: Some(p),
            },
            SelectionKind::Quote,
            Selection::Visible("Fixture literal"),
            42,
        )
        .unwrap();
    d.page_evidence
        .set_annotation(0, id, Some(LOCAL_NOTE))
        .unwrap();
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Initial,
    Due,
    Quiet,
    Renamed,
    Done,
    Restored,
    Reopened,
    Opened,
}

pub(super) fn seed(url: &str) -> BrowserData {
    let mut d = BrowserData {
        profile: Rc::new(ProfileData {
            account_prompt_seen: true,
            browser_settings: BrowserSettings {
                language: Language::En,
                background_links: false,
                ..Default::default()
            },
            ..Default::default()
        }),
        ..Default::default()
    };
    seed_items(&mut d, url);
    d.clean()
}
pub(super) fn expected(url: &str, t: u64, s: Stage) -> BrowserData {
    use Stage::*;
    let mut d = seed(url);
    if s != Initial {
        d.work_items.create(reminder(url, t)).unwrap();
    }
    if matches!(s, Renamed | Done | Restored | Reopened | Opened) {
        d.work_items.replace(2, 1, reading(url, 1, true)).unwrap();
    }
    if matches!(s, Done | Restored | Reopened | Opened) {
        d.work_items.set_done(2, 2, true).unwrap();
    }
    if matches!(s, Reopened | Opened) {
        d.work_items.set_done(2, 3, false).unwrap();
    }
    d
}
pub(super) fn records(d: &BrowserData, url: &str, t: u64, s: Stage) -> Result<()> {
    let want = expected(url, t, s);
    if d.work_items != want.work_items
        || serde_json::to_value(&d.page_evidence)? != serde_json::to_value(&want.page_evidence)?
    {
        return Err(
            "Queue or annotation ID, revision, value, completion, source or order differs".into(),
        );
    }
    Ok(())
}
pub(super) fn validate_reopen(bytes: &[u8], url: &str, t: u64) -> Result<()> {
    let raw: Value = serde_json::from_slice(bytes)?;
    let d: BrowserData = serde_json::from_value(raw.clone())?;
    if raw != serde_json::to_value(&d)? {
        return Err("Unexpected tolerant-profile conversion".into());
    }
    records(&d, url, t, Stage::Done)?;
    let mut want = expected(url, t, Stage::Done);
    let [tab] = d.tabs.as_slice() else {
        return Err("Unexpected startup tabs".into());
    };
    if tab.id == 0
        || tab.url != NEW_TAB
        || !matches!(tab.title.as_str(), "Новая вкладка" | "New tab")
    {
        return Err("Not the synthetic local start tab".into());
    }
    want.tabs[0].id = tab.id;
    want.tabs[0].title.clone_from(&tab.title);
    want.placement = d.placement;
    if raw != serde_json::to_value(want)? {
        return Err("Not the exact minimal synthetic queue profile".into());
    }
    Ok(())
}
