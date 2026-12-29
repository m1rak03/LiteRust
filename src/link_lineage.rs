//! Explicit link-open lineage is transient. No URLs, titles, or page content in this store.
use crate::navigation_context::{
    opened_link, related_tabs, Document, LinkCause, OpenedLink, TabKey,
};
use std::collections::HashMap;

fn safe_web_uri(uri: &str) -> bool {
    // Reject even empty userinfo rather than silently normalizing it away.
    let Some((_, rest)) = uri.split_once("://") else {
        return false;
    };
    !rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .contains('@')
        && !uri.contains('\\')
        && crate::storage::valid_web_url(uri)
        && crate::security::safe_top_level_navigation(uri)
}

pub fn eligible_target(
    main: bool,
    editable: bool,
    has_link: bool,
    page: &str,
    current: &str,
    target: &str,
) -> bool {
    main && !editable && has_link && page == current && safe_web_uri(page) && safe_web_uri(target)
}

/// Per-controller menu identity; replacement, dismissal by a newer menu, or
/// guard drop must never let a later callback open the wrong link.
#[derive(Default)]
pub struct MenuClock(std::cell::Cell<u64>);
impl MenuClock {
    pub fn begin(&self) -> Option<u64> {
        let serial = self.0.get().saturating_add(1);
        self.0.set(serial);
        (serial != u64::MAX).then_some(serial)
    }
    pub fn current(&self, serial: u64) -> bool {
        serial != 0 && serial != u64::MAX && self.0.get() == serial
    }
    pub fn consume(&self, serial: u64) -> bool {
        if !self.current(serial) {
            return false;
        }
        self.0.set(serial + 1);
        true
    }
    pub fn detach(&self) {
        self.0.set(u64::MAX);
    }
}

#[derive(Default)]
pub struct Lineage {
    edges: HashMap<TabKey, OpenedLink>,
}

impl Lineage {
    pub fn knows(&self, key: TabKey) -> bool {
        self.edges.contains_key(&key)
    }
    pub fn is_empty(&self) -> bool {
        self.edges.is_empty()
    }
    pub fn record(&mut self, source: Document, current: Option<Document>, child: Option<TabKey>) {
        let Some(child) = child else {
            return;
        };
        if self.edges.len() < crate::storage::MAX_TABS {
            if let Some(edge) =
                opened_link(LinkCause::TopLevelUserLink, Some(source), current, child)
            {
                self.edges.entry(child).or_insert(edge);
            }
        }
    }
    pub fn clear(&mut self) {
        self.edges.clear();
    }
    pub fn retain(&mut self, strip: &[u64]) {
        self.edges.retain(|key, _| strip.contains(&key.tab));
    }
    pub fn members(&self, selected: TabKey, strip: &[u64]) -> Vec<String> {
        if self.edges.is_empty() || strip.len() > crate::storage::MAX_TABS {
            return Vec::new();
        }
        let live: Vec<_> = strip
            .iter()
            .map(|&id| {
                let key = TabKey {
                    scope: selected.scope,
                    tab: id,
                };
                (key, self.edges.get(&key).copied())
            })
            .collect();
        related_tabs(selected, &live)
            .into_iter()
            .map(|id| id.to_string())
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation_context::{Document, Scope, TabKey};
    fn doc(tab: u64) -> Document {
        Document {
            tab: TabKey {
                scope: Scope::normal(4, 0, 1, false, true).unwrap(),
                tab,
            },
            view: 9,
            navigation: 12,
        }
    }
    #[test]
    fn new_menu_or_detach_supersedes_old_callback_and_consumption_is_one_shot() {
        let clock = MenuClock::default();
        assert!(!clock.consume(0));
        let first = clock.begin().unwrap();
        let second = clock.begin().unwrap();
        assert!(!clock.consume(first));
        assert!(clock.current(second));
        assert!(clock.consume(second));
        assert!(!clock.consume(second));
        let before_drop = clock.begin().unwrap();
        clock.detach();
        assert!(!clock.consume(before_drop));
        assert!(clock.begin().is_none());
    }
    #[test]
    fn no_edge_without_actual_distinct_child_in_current_scope() {
        let mut store = Lineage::default();
        let src = doc(1);
        store.record(src, Some(src), None);
        store.record(src, Some(src), Some(src.tab));
        store.record(src, None, Some(doc(2).tab));
        store.record(
            src,
            Some(Document {
                navigation: 13,
                ..src
            }),
            Some(doc(3).tab),
        );
        assert!(store.members(src.tab, &[1, 2, 3]).is_empty());
        assert_eq!(store.edges.len(), 0);
    }
    #[test]
    fn snapshots_compare_all_members_in_strip_order_and_drop_closed_edges() {
        let mut store = Lineage::default();
        let src = doc(1);
        for id in [2, 3, 4] {
            store.record(src, Some(src), Some(doc(id).tab));
        }
        let snapshot = store.members(doc(2).tab, &[3, 1, 2]);
        assert_eq!(snapshot, ["3", "2"]); // closed 4 is absent
        assert_ne!(snapshot, store.members(doc(2).tab, &[1, 2, 3, 4]));
        store.retain(&[1, 2, 3]);
        assert_eq!(store.edges.len(), 2);
        store.clear();
        assert!(store.members(doc(2).tab, &[1, 2, 3]).is_empty());
    }
    #[test]
    fn native_target_requires_main_noneditable_link_and_exact_source() {
        let src = "https://fixture.invalid/source?q=ephemeral";
        let dst = "https://target.invalid/next";
        let okay = |main, editable, link, page: &str, uri: &str| {
            eligible_target(main, editable, link, page, src, uri)
        };
        assert!(okay(true, false, true, src, dst));
        for flags in [
            (false, false, true),
            (true, true, true),
            (true, false, false),
        ] {
            assert!(!okay(flags.0, flags.1, flags.2, src, dst));
        }
        assert!(!okay(
            true,
            false,
            true,
            "https://fixture.invalid/other",
            dst
        ));
        for bad in [
            "about:blank",
            "javascript:1",
            "file:///abc",
            "https://x:y@target.invalid/",
            "https://@target.invalid/",
            "https://target.invalid/\n",
        ] {
            assert!(!okay(true, false, true, src, bad));
        }
    }
}
