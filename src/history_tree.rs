//! An observed navigation forest, independent of the existing chronological visit log.
//! A caller supplies a parent only when it knows the source visit's identity; equal
//! addresses and neighboring timestamps are never evidence of an edge.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_NODES: usize = 1500;
const MAX_TREE_BYTES: usize = 512 * 1024;
// Nodes are also consumed as JSON numbers by the WebView. Never round or wrap an ID.
const MAX_NODE_ID: u64 = (1 << 53) - 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryNode {
    pub id: u64,
    pub parent_id: Option<u64>,
    pub url: String,
    pub title: String,
    pub visited_at: u64,
}

impl HistoryNode {
    fn budget(&self) -> usize {
        // Includes key names, three u64s, punctuation and indent. For control-free
        // strings even quotes and backslashes need at most two output bytes per byte.
        216 + 2 * (self.url.len() + self.title.len())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct HistoryTree {
    // Keep the allocator across clears so stale cursors from a live tab cannot
    // refer to unrelated, newer visits. No cleared address, title or edge survives.
    high_water: u64,
    nodes: Vec<HistoryNode>,
    #[serde(skip)]
    node_bytes: usize,
}

// Profiles are already size-limited before JSON decoding. Isolate this optional
// field so a malformed tree cannot reject an otherwise usable profile/visit list.
// Value also works for ProfileData deserialized by serde through a flattened field.
impl From<serde_json::Value> for HistoryTree {
    fn from(mut stored: serde_json::Value) -> Self {
        let mut tree = Self {
            // The *absence of the whole field* on an old profile invokes Default.
            // A present field with lost allocator state is different: keep its
            // readable visits, but don't mint IDs that could alias older cursors.
            high_water: stored
                .get("high_water")
                .and_then(|x| x.as_u64())
                .unwrap_or(MAX_NODE_ID),
            ..Self::default()
        };
        if let Some(rows) = stored.get_mut("nodes").and_then(|x| x.as_array_mut()) {
            for mut row in rows.drain(..) {
                let Some(fields) = row.as_object_mut() else {
                    continue;
                };
                let Some(id) = fields.get("id").and_then(|x| x.as_u64()) else {
                    continue;
                };
                if fields
                    .get("parent_id")
                    .is_some_and(|x| x.as_u64().is_none())
                {
                    fields.remove("parent_id");
                }
                // Reserve an identifiable ID even when its visit payload was
                // damaged. normalize drops it and also removes ambiguous aliases.
                tree.nodes
                    .push(serde_json::from_value(row).unwrap_or_else(|_| HistoryNode {
                        id,
                        parent_id: None,
                        url: String::new(),
                        title: String::new(),
                        visited_at: 0,
                    }));
            }
        }
        tree.normalize();
        tree
    }
}

fn valid_url(url: &str) -> bool {
    crate::storage::valid_web_url(url) && crate::security::safe_top_level_navigation(url)
}

impl HistoryTree {
    /// Only an untouched tree may be omitted from a legacy profile snapshot.
    pub fn is_pristine(&self) -> bool {
        self.high_water == 0 && self.nodes.is_empty()
    }

    pub fn nodes(&self) -> &[HistoryNode] {
        &self.nodes
    }

    fn index(&self, id: u64) -> Option<usize> {
        self.nodes.binary_search_by_key(&id, |node| node.id).ok()
    }

    /// Record a fresh visit, even when another visit had exactly the same address.
    pub fn record(
        &mut self,
        parent: Option<u64>,
        url: &str,
        title: &str,
        visited_at: u64,
    ) -> Option<u64> {
        if !valid_url(url) || self.high_water >= MAX_NODE_ID {
            return None;
        }
        let id = self.high_water + 1;
        let node = HistoryNode {
            id,
            parent_id: parent.filter(|p| self.index(*p).is_some()),
            url: url.to_owned(),
            title: crate::storage::compact_title(title),
            visited_at,
        };
        self.node_bytes += node.budget();
        self.nodes.push(node);
        self.high_water = id;
        self.prune();
        Some(id)
    }

    /// True when this ID still exists after the size limit is enforced.
    pub fn update_title(&mut self, id: u64, title: &str) -> bool {
        let Some(i) = self.index(id) else {
            return false;
        };
        let node = &mut self.nodes[i];
        self.node_bytes -= node.budget();
        node.title = crate::storage::compact_title(title);
        self.node_bytes += node.budget();
        self.prune();
        self.index(id).is_some()
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.node_bytes = 0;
    }

    /// Validate restored nodes in their stored order, not in timestamp or URL
    /// order. Ambiguous duplicate IDs cannot identify *either* visit reliably.
    pub fn normalize(&mut self) {
        self.high_water = self.high_water.min(MAX_NODE_ID);
        let mut seen = HashSet::new();
        let mut ambiguous = HashSet::new();
        let source = std::mem::take(&mut self.nodes);
        for n in &source {
            if (1..=MAX_NODE_ID).contains(&n.id) {
                self.high_water = self.high_water.max(n.id);
                if !seen.insert(n.id) {
                    ambiguous.insert(n.id);
                }
            }
        }
        self.node_bytes = 0;
        for mut n in source {
            if !(1..=MAX_NODE_ID).contains(&n.id)
                || ambiguous.contains(&n.id)
                || self.nodes.last().is_some_and(|prev| n.id <= prev.id)
                || !valid_url(&n.url)
            {
                continue;
            }
            n.parent_id = n.parent_id.filter(|p| self.index(*p).is_some());
            n.title = crate::storage::compact_title(&n.title);
            self.node_bytes += n.budget();
            self.nodes.push(n);
        }
        self.prune();
        self.nodes.shrink_to(MAX_NODES);
    }

    /// Fit an exact serialized byte budget by dropping only the oldest prefix.
    /// Even parent IDs with fewer than four digits can grow when changed to
    /// null. Account for that change before testing the next suffix's size.
    /// The empty tree's allocator is never discarded, even if the budget is 0.
    pub(crate) fn fit_encoded_size(&mut self, target: usize) -> std::io::Result<()> {
        if self.nodes.is_empty() {
            return Ok(());
        }
        let mut bytes = serde_json::to_vec(self)
            .map_err(std::io::Error::other)?
            .len();
        if bytes <= target {
            return Ok(());
        }
        let mut sizes = self
            .nodes
            .iter()
            .map(|node| serde_json::to_vec(node).map(|b| b.len()))
            .collect::<serde_json::Result<Vec<_>>>()
            .map_err(std::io::Error::other)?;
        let count = self.nodes.len();
        let mut children = vec![Vec::new(); count];
        for (child, node) in self.nodes.iter().enumerate() {
            if let Some(parent) = node.parent_id.and_then(|id| self.index(id)) {
                children[parent].push(child);
            }
        }

        let mut remove = 0;
        while remove < count && bytes > target {
            bytes -= sizes[remove] + usize::from(remove + 1 < count);
            let parent_len = self.nodes[remove].id.to_string().len();
            self.node_bytes -= self.nodes[remove].budget();
            for &child in &children[remove] {
                sizes[child] = sizes[child] + 4 - parent_len;
                bytes = bytes + 4 - parent_len;
                self.nodes[child].parent_id = None;
            }
            remove += 1;
        }
        self.nodes.drain(..remove);
        debug_assert_eq!(
            serde_json::to_vec(self)
                .map_err(std::io::Error::other)?
                .len(),
            bytes
        );
        Ok(())
    }

    fn prune(&mut self) {
        let mut drop_count = 0;
        while self.nodes.len() - drop_count > MAX_NODES || self.node_bytes > MAX_TREE_BYTES - 128 {
            self.node_bytes -= self.nodes[drop_count].budget();
            drop_count += 1;
        }
        if drop_count != 0 {
            self.nodes.drain(..drop_count);
            if let Some(first) = self.nodes.first().map(|n| n.id) {
                for n in &mut self.nodes {
                    if n.parent_id.is_some_and(|p| p < first) {
                        n.parent_id = None;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const A: &str = "https://a.example.test/";
    const B: &str = "https://b.example.test/";
    const C: &str = "https://c.example.test/";

    fn edges(tree: &HistoryTree) -> Vec<(u64, Option<u64>)> {
        tree.nodes().iter().map(|n| (n.id, n.parent_id)).collect()
    }

    fn raw(id: u64, parent: Option<u64>, url: &str) -> serde_json::Value {
        json!({"id":id,"parent_id":parent,"url":url,"title":"Title","visited_at":1})
    }

    #[test]
    fn profile_budget_fits_first_valid_suffix_even_when_null_parents_grow() {
        let mut tree = HistoryTree::default();
        let root = tree.record(None, A, "root", 0).unwrap();
        for i in 0..90 {
            tree.record(Some(root), B, &format!("child {i}"), i)
                .unwrap();
        }
        let suffix = |n: usize| {
            let mut copy = tree.clone();
            copy.nodes.drain(..n);
            copy.normalize();
            copy
        };
        let size = |x: &HistoryTree| serde_json::to_vec(x).unwrap().len();
        // Dropping the root expands 90 one-digit parent IDs to four-byte nulls.
        assert!(size(&suffix(1)) > size(&tree));
        for target in [0, size(&tree) - 1, size(&tree), size(&suffix(45)), 1500] {
            let expected = (0..=tree.nodes().len())
                .map(suffix)
                .find(|x| size(x) <= target || x.nodes().is_empty())
                .unwrap();
            let mut actual = tree.clone();
            actual.fit_encoded_size(target).unwrap();
            assert_eq!(actual.nodes(), expected.nodes());
            assert_eq!(actual.node_bytes, expected.node_bytes);
            assert_eq!(actual.high_water, expected.high_water);
            assert!(size(&actual) <= target || actual.nodes().is_empty());
            let new_id = actual.record(Some(root), A, "new", 99).unwrap();
            assert!(new_id > tree.high_water);
        }
    }

    #[test]
    fn returning_to_a_then_opening_c_preserves_b_as_a_sibling() {
        let mut t = HistoryTree::default();
        assert!(t.nodes().is_empty());
        let a = t.record(None, A, "A", 3).unwrap();
        let b = t.record(Some(a), B, "B", 4).unwrap();
        let c = t.record(Some(a), C, "C", 5).unwrap();
        assert_eq!(edges(&t), [(a, None), (b, Some(a)), (c, Some(a))]);
        assert_eq!(t.nodes()[2].visited_at, 5);
        let opened: HistoryTree = serde_json::from_slice(&serde_json::to_vec(&t).unwrap()).unwrap();
        assert_eq!(opened.nodes(), t.nodes());
    }

    #[test]
    fn equal_urls_have_independent_identity_and_titles() {
        let mut t = HistoryTree::default();
        let first = t.record(None, A, "First", 1).unwrap();
        let second = t.record(None, A, "Second", 1).unwrap();
        assert!(second > first);
        assert!(t.update_title(first, "First revised"));
        assert!(!t.update_title(0, "wrong"));
        assert_eq!(t.nodes()[0].title, "First revised");
        assert_eq!(t.nodes()[1].title, "Second");
        assert_eq!(edges(&t), [(first, None), (second, None)]);
    }

    #[test]
    fn clear_persists_only_allocator_state_and_stale_cursors_cannot_attach() {
        let mut t = HistoryTree::default();
        let old = t.record(None, A, "forgotten title", 1).unwrap();
        t.clear();
        let bytes = serde_json::to_string(&t).unwrap();
        assert!(!bytes.contains(A));
        assert!(!bytes.contains("forgotten"));
        let mut t: HistoryTree = serde_json::from_str(&bytes).unwrap();
        let fresh = t.record(Some(old), B, "new", 3).unwrap();
        assert!(fresh > old);
        assert!(!t.update_title(old, "stale"));
        assert_eq!(edges(&t), [(fresh, None)]);
    }

    #[test]
    fn count_pruning_detaches_children_and_never_reuses_removed_ids() {
        let mut t = HistoryTree::default();
        let oldest = t.record(None, A, "victim", 1).unwrap();
        let next = t.record(Some(oldest), B, "child", 2).unwrap();
        let grandchild = t.record(Some(next), C, "grandchild", 3).unwrap();
        while t.nodes().len() < MAX_NODES {
            t.record(None, C, "other", 0).unwrap();
        }
        let newest = t.record(Some(oldest), A, "last", 8).unwrap();
        assert_eq!(t.nodes().len(), MAX_NODES);
        assert_eq!(edges(&t)[0..2], [(next, None), (grandchild, Some(next))]);
        assert_eq!(t.nodes().last().unwrap().parent_id, None);
        let after = t.record(Some(oldest), A, "later", 9).unwrap();
        assert!(after > newest);
        assert_eq!(t.nodes().last().unwrap().parent_id, None);
    }

    #[test]
    fn encoded_size_stays_bounded_after_load_record_and_title_growth() {
        let url = format!("{A}{}", "x".repeat(1200));
        let nodes: Vec<_> = (1..=MAX_NODES as u64 + 10)
            .map(|id| raw(id, id.checked_sub(1), &url))
            .collect();
        let mut t: HistoryTree =
            serde_json::from_value(json!({"high_water":MAX_NODES as u64+10,"nodes":nodes}))
                .unwrap();
        let n = t.nodes().len();
        assert!(n > 1 && n < MAX_NODES);
        assert_eq!(t.nodes()[0].parent_id, None);
        let ids: Vec<_> = t.nodes().iter().map(|n| n.id).rev().collect();
        let large = "🧭".repeat(100);
        for id in ids {
            t.update_title(id, &large);
        }
        assert!(t.nodes().len() < n);
        let fresh = t.record(None, &url, &large, 1).unwrap();
        assert!(fresh > MAX_NODES as u64 + 10);
        assert!(serde_json::to_vec_pretty(&t).unwrap().len() <= MAX_TREE_BYTES);
        let before = t.nodes().to_vec();
        t.normalize();
        assert_eq!(t.nodes(), before);
    }

    #[test]
    fn only_safe_web_urls_are_recorded_and_titles_use_existing_limits() {
        let mut t = HistoryTree::default();
        let unicode = format!("{A}{}", "я".repeat(1450));
        for bad in [
            "literust://history",
            "about:blank",
            "file:///tmp/a",
            "https://user:password@host.example/",
            "https://host.example/a\nb",
            &unicode,
        ] {
            assert_eq!(t.record(None, bad, "Sensitive", 1), None);
        }
        let title = format!("ok\n{}", "я".repeat(150));
        let fresh = t.record(Some(1234), A, &title, 1).unwrap();
        assert_eq!(edges(&t), [(fresh, None)]);
        assert_eq!(t.nodes()[0].title, format!("ok{}", "я".repeat(98)));
        assert!(t.update_title(fresh, "okay\r\nnow"));
        assert_eq!(t.nodes()[0].title, "okaynow");
    }

    #[test]
    fn normalize_drops_ambiguous_or_out_of_order_ids_and_never_invents_edges() {
        let input = json!({"high_water":1,"nodes":[
            raw(0,None,A), raw(1,Some(2),A), raw(2,Some(1),B),
            raw(3,Some(2),C), raw(2,None,A), raw(5,Some(5),A),
            raw(4,Some(3),B), raw(6,Some(4),C),raw(7,Some(3),A),
            raw(15,None,"file:///never"),raw(u64::MAX,None,B)
        ]});
        let mut t: HistoryTree = serde_json::from_value(input).unwrap();
        assert_eq!(
            edges(&t),
            [(1, None), (3, None), (5, None), (6, None), (7, Some(3))]
        );
        let next = t.record(Some(15), B, "new", 2).unwrap();
        assert!(next > 15);
        assert_eq!(t.nodes().last().unwrap().parent_id, None);
        for (ix, node) in t.nodes().iter().enumerate() {
            if let Some(p) = node.parent_id {
                assert!(p < node.id && t.nodes()[..ix].iter().any(|n| n.id == p));
            }
        }
    }

    #[test]
    fn malformed_identity_fields_are_isolated_from_other_visits() {
        let mut absent = raw(30, None, B);
        absent.as_object_mut().unwrap().remove("id");
        let mut quoted = raw(31, None, C);
        quoted["id"] = json!("31");
        let mut negative_parent = raw(8, None, B);
        negative_parent["parent_id"] = json!(-2);
        let mut malformed_parent = raw(10, None, C);
        malformed_parent["parent_id"] = json!({"bad":1});
        let input = json!({"nodes":[raw(6,None,A),absent,quoted,
            negative_parent,raw(9,Some(8),A),malformed_parent]});
        let restored: HistoryTree = serde_json::from_value(input).unwrap();
        assert_eq!(
            edges(&restored),
            [(6, None), (8, None), (9, Some(8)), (10, None)]
        );
    }

    #[test]
    fn malformed_tree_field_does_not_damage_the_flattened_profile_or_reuse_ids() {
        #[derive(Deserialize)]
        struct Outer {
            #[serde(flatten)]
            profile: Profile,
        }
        #[derive(Deserialize)]
        struct Profile {
            history: Vec<String>,
            #[serde(default)]
            tree: HistoryTree,
        }
        let parse = |value: serde_json::Value| {
            let mut raw = json!({"history":["existing visit"]});
            if value != json!("absent") {
                raw["tree"] = value;
            }
            let envelope: Outer = serde_json::from_str(&raw.to_string()).unwrap();
            assert_eq!(envelope.profile.history, ["existing visit"]);
            envelope.profile.tree
        };
        // A missing field in a pre-tree profile is a genuinely new allocator.
        assert_eq!(parse(json!("absent")).record(None, A, "valid", 1), Some(1));
        for value in [
            json!(null),
            json!(42),
            json!([]),
            json!({"nodes":[]}),
            json!({"high_water":"wrong","nodes":[raw(3,None,A)]}),
        ] {
            let mut t = parse(value);
            t.clear();
            assert_eq!(t.record(None, A, "unknown high-water", 1), None);
        }
        let mut t = parse(json!({"high_water":42,"nodes":"broken"}));
        assert!(t.nodes().is_empty());
        assert_eq!(t.record(Some(42), A, "safe new root", 1), Some(43));
        assert_eq!(edges(&t), [(43, None)]);
        let mut damaged = raw(99, None, B);
        damaged["url"] = json!({});
        let mut t =
            parse(json!({"high_water":1,"nodes":[raw(1,None,A),damaged,raw(2,Some(99),C)]}));
        assert_eq!(edges(&t), [(1, None), (2, None)]);
        assert_eq!(
            t.record(None, B, "skip observed but damaged ID", 1),
            Some(100)
        );
    }

    #[test]
    fn only_untouched_trees_can_be_omitted_from_old_profile_snapshots() {
        #[derive(Default, Serialize, Deserialize)]
        struct Envelope {
            #[serde(default, skip_serializing_if = "HistoryTree::is_pristine")]
            tree: HistoryTree,
        }
        let mut p: Envelope = serde_json::from_str("{}").unwrap();
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({}));
        let old = p.tree.record(None, A, "forgotten", 1).unwrap();
        assert!(!p.tree.is_pristine());
        p.tree.clear();
        let saved = serde_json::to_vec(&p).unwrap();
        let mut reopened: Envelope = serde_json::from_slice(&saved).unwrap();
        assert!(reopened.tree.record(Some(old), B, "new", 2).unwrap() > old);
        assert_eq!(reopened.tree.nodes()[0].parent_id, None);
    }

    #[test]
    fn exhausted_js_exact_id_space_never_wraps_or_aliases_an_existing_node() {
        let mut t: HistoryTree = serde_json::from_value(json!({
            "high_water":MAX_NODE_ID-1,"nodes":[]
        }))
        .unwrap();
        assert_eq!(t.record(None, A, "last", 1), Some(MAX_NODE_ID));
        assert_eq!(t.record(None, B, "overflow", 2), None);
        t.clear();
        assert_eq!(t.record(None, C, "still exhausted", 3), None);
    }
}
