//! Typed privileged work-center actions. Inputs from the interface never supply
//! the actual address to open: it is looked up from the latest durable model.
use crate::{
    storage::Tab,
    work_items::{self, WorkData, WorkError, WorkItems},
};
use serde::Deserialize;

/// Preview for an explicit draft edit, not a navigation target or saved record.
pub struct PageSource {
    pub url: String,
    pub title: String,
    pub shortened: bool,
}

/// Derive a suggestion only from the selected tab in this ordinary window.
/// Never expose query/fragment or a title which may repeat those omitted parts.
pub fn page_source(tabs: &[Tab], active: usize) -> Option<PageSource> {
    let tab = tabs.get(active)?;
    if !work_items::web_url(&tab.url) {
        return None;
    }
    let cut = tab.url.find(['?', '#']);
    let url = tab.url[..cut.unwrap_or(tab.url.len())].to_owned();
    let title = if cut.is_some() {
        url::Url::parse(&url).ok()?.host_str()?.to_owned()
    } else {
        tab.title
            .chars()
            .filter(|c| !work_items::unsafe_char(*c))
            .take(100)
            .collect()
    };
    Some(PageSource {
        url,
        title,
        shortened: cut.is_some(),
    })
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkMutation {
    Create {
        data: WorkData,
    },
    Replace {
        id: u64,
        revision: u64,
        data: WorkData,
    },
    SetDone {
        id: u64,
        revision: u64,
        done: bool,
    },
    Remove {
        id: u64,
        revision: u64,
    },
}
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum CheckpointMutation {
    Save { why: String, notes: String },
    Remove { id: u64 },
}

pub fn apply(items: &mut WorkItems, mutation: WorkMutation) -> Result<(), WorkError> {
    match mutation {
        WorkMutation::Create { data } => items.create(data).map(|_| ()),
        WorkMutation::Replace { id, revision, data } => items.replace(id, revision, data),
        WorkMutation::SetDone { id, revision, done } => items.set_done(id, revision, done),
        WorkMutation::Remove { id, revision } => items.remove(id, revision),
    }
}
pub fn open_address(
    items: &WorkItems,
    id: u64,
    revision: u64,
    source_index: Option<usize>,
    private: bool,
) -> Option<&str> {
    if private {
        return None;
    }
    let item = items.get(id).filter(|item| item.revision == revision)?;
    let url = match (&item.data, source_index) {
        (WorkData::Deferred { url, .. } | WorkData::Reading { url, .. }, None) => url.as_str(),
        (WorkData::Decision { rows, .. }, Some(index)) => rows.get(index)?.source_url.as_deref()?,
        _ => return None,
    };
    (crate::storage::valid_web_url(url) && crate::security::safe_top_level_navigation(url))
        .then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::DecisionRow;
    #[test]
    fn ordinary_source_is_independent_of_a_noncheckpointable_neighbor() {
        use crate::{
            storage::{Tab, OFFICE},
            task_checkpoint::{CheckpointSource, TaskCheckpoints},
        };
        let mut tab = Tab::web("https://watch.invalid/video?v=OMITTED#SECTION");
        tab.title = "Title echoes OMITTED and SECTION".into();
        let tabs = [Tab::web(OFFICE), tab];
        let groups = Default::default();
        assert!(TaskCheckpoints::default()
            .save(
                CheckpointSource::new(&tabs, &groups, None, 1),
                "test",
                "",
                1
            )
            .is_err());
        let source = page_source(&tabs, 1).unwrap();
        assert_eq!(source.url, "https://watch.invalid/video");
        assert!(source.shortened);
        assert_eq!(source.title, "watch.invalid");
        assert!(page_source(&tabs, 0).is_none());
        assert!(page_source(&tabs, 2).is_none());
    }
    #[test]
    fn source_never_offers_credentials_or_routes_omitted_parts_through_the_title() {
        use crate::storage::Tab;
        for bad in [
            "file:///fixture",
            "literust://history",
            "https://user@site.invalid/path",
            "https://@site.invalid/path",
            "https://site.invalid/white space",
            "https://site.invalid/\\bad",
        ] {
            assert!(page_source(&[Tab::web(bad)], 0).is_none());
        }
        for ending in ["?q=secret", "#secret", "?", "#", "?#"] {
            let mut tab = Tab::web(&format!("https://site.invalid/path{ending}"));
            tab.title = "a secret".into();
            let source = page_source(&[tab], 0).unwrap();
            assert_eq!(source.url, "https://site.invalid/path");
            assert_eq!(source.title, "site.invalid");
            assert!(source.shortened);
        }
        let mut tab = Tab::web("https://site.invalid/part%23two");
        tab.title = "Part\u{202e} Two".into();
        let source = page_source(&[tab], 0).unwrap();
        assert_eq!(source.url, "https://site.invalid/part%23two");
        assert_eq!(source.title, "Part Two");
        assert!(!source.shortened);
    }
    #[test]
    fn explicit_authoritative_open_requires_current_revision_and_correct_source_kind() {
        let mut items = WorkItems::default();
        let id = items
            .create(WorkData::Reading {
                title: "reading".into(),
                url: "https://example.invalid/article".into(),
                minutes: None,
            })
            .unwrap();
        assert_eq!(
            open_address(&items, id, 1, None, false),
            Some("https://example.invalid/article")
        );
        assert_eq!(open_address(&items, id, 1, Some(0), false), None);
        assert_eq!(open_address(&items, id, 1, None, true), None);
        items.set_done(id, 1, true).unwrap();
        assert_eq!(open_address(&items, id, 1, None, false), None);
        let id = items
            .create(WorkData::Decision {
                title: "compare".into(),
                rows: vec![DecisionRow {
                    option: "A".into(),
                    criterion: "price".into(),
                    value: "10".into(),
                    source_url: Some("https://example.invalid/a".into()),
                }],
            })
            .unwrap();
        assert_eq!(open_address(&items, id, 1, None, false), None);
        assert_eq!(
            open_address(&items, id, 1, Some(0), false),
            Some("https://example.invalid/a")
        );
        assert_eq!(open_address(&items, id, 1, Some(1), false), None);
    }
    #[test]
    fn mutations_roundtrip_and_reject_stale_or_unknown_commands() {
        let mut items = WorkItems::default();
        let cmd=serde_json::from_value(serde_json::json!({"op":"create","data":{"kind":"task","title":"new task","checklist":[]}})).unwrap();
        apply(&mut items, cmd).unwrap();
        apply(
            &mut items,
            WorkMutation::SetDone {
                id: 1,
                revision: 1,
                done: true,
            },
        )
        .unwrap();
        assert!(matches!(
            apply(&mut items, WorkMutation::Remove { id: 1, revision: 1 }),
            Err(WorkError::Stale)
        ));
        assert!(items.get(1).unwrap().done);
        assert!(serde_json::from_value::<WorkMutation>(
            serde_json::json!({"op":"remove","id":1,"revision":2,"url":"https://evil.invalid"})
        )
        .is_err());
    }
}
