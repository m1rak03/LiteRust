use literust_browser::page_evidence::EvidenceStore;
use serde_json::json;
const URL: &str = "https://news.example.invalid/story";
fn fixture(url: &str, kind: &str, short: bool) -> EvidenceStore {
    json!({"high_water":3,"entries":[{"id":3,"workspace":7,"kind":kind,"literal":"Exact words","source":url,"source_shortened":short,"saved_at":1}]}).into()
}
#[test]
fn individually_opted_in_exact_safe_live_entries_only() {
    let mut s = fixture(URL, "live_bookmark", false);
    assert_eq!(s.revisit_targets(7, URL).count(), 0);
    assert!(s.set_revisit(0, 3, false, true).is_err());
    assert!(s.set_revisit(7, 3, true, false).is_err());
    s.set_revisit(7, 3, false, true).unwrap();
    let mut s: EvidenceStore = serde_json::to_value(s).unwrap().into();
    assert_eq!(
        s.revisit_targets(7, URL)
            .map(|e| e.id())
            .collect::<Vec<_>>(),
        vec![3]
    );
    for u in [
        "https://news.example.invalid/story/",
        "https://news.example.invalid/story#",
        "https://news.example.invalid/story?x=1",
    ] {
        assert_eq!(s.revisit_targets(7, u).count(), 0);
    }
    assert_eq!(s.revisit_targets(8, URL).count(), 0);
    s.set_revisit(7, 3, true, false).unwrap();
    assert_eq!(s.revisit_targets(7, URL).count(), 0);
    for (u, kind, short) in [
        (URL, "live_bookmark", true),
        (URL, "quote", false),
        (URL, "snapshot", false),
        (
            "https://news.example.invalid/story?x=1",
            "live_bookmark",
            false,
        ),
        (
            "https://news.example.invalid/reset-password/abcdefghij",
            "live_bookmark",
            false,
        ),
        ("https://foo:bar@example.invalid/", "live_bookmark", false),
    ] {
        assert!(fixture(u, kind, short)
            .set_revisit(7, 3, false, true)
            .is_err());
    }
}
#[test]
fn cdp_status_only_no_page_text_or_offsets() {
    use literust_browser::page_evidence_bridge::revisit_marks;
    let wrap = |v| json!({"result":{"type":"object","value":v}});
    let check = json!({"status":"checked","marks":[true,false,null]});
    assert_eq!(
        revisit_marks(&wrap(check.clone()), 3),
        Some(vec![Some(true), Some(false), None])
    );
    for (v, n) in [
        (
            json!({"status":"checked","marks":[true],"text":"private"}),
            1,
        ),
        (json!({"status":"checked","marks":["false"]}), 1),
        (check.clone(), 4),
        (check.clone(), 0),
    ] {
        assert_eq!(revisit_marks(&wrap(v), n), None)
    }
    let mut err = wrap(check);
    err["exceptionDetails"] = json!({});
    assert_eq!(revisit_marks(&err, 3), None)
}
#[test]
fn persisted_opt_in_capped_per_exact_source_and_recovery_defaults_safe() {
    let rows=(1..=5).map(|id|json!({"id":id,"workspace":7,"kind":"live_bookmark","source":URL,"literal":"Exact words","saved_at":1,"revisit":true})).collect::<Vec<_>>();
    let mut s: EvidenceStore = json!({"high_water":5,"entries":rows}).into();
    assert_eq!(s.revisit_targets(7, URL).count(), 4);
    assert!(s.set_revisit(7, 5, false, true).is_err());
    s.set_revisit(7, 1, true, false).unwrap();
    s.set_revisit(7, 5, false, true).unwrap();
    assert_eq!(
        s.revisit_targets(7, URL)
            .map(|e| e.id())
            .collect::<Vec<_>>(),
        [2, 3, 4, 5]
    );
}
#[test]
fn real_navigation_budget_has_no_retry_and_no_cross_controller_credit() {
    use literust_browser::page_evidence::RevisitBudget;
    use std::time::{Duration, Instant};
    let mut b = RevisitBudget::default();
    let t = Instant::now();
    let at = |n| t + Duration::from_secs(n);
    let owners = |tab, view| (tab == 4 && view == 2) || (tab == 8 && view == 3);
    assert!(b.claim(4, 2, 1, at(0), owners));
    assert!(!b.claim(8, 3, 3, at(5), owners));
    assert!(!b.claim(8, 3, 3, at(15), owners)); // consumed, not a scheduled retry
    assert!(!b.claim(4, 2, 1, at(20), owners)); // A→B→A, same loaded document
    assert!(b.claim(4, 2, 2, at(21), owners)); // user navigated to a new document
    assert!(!b.claim(4, 3, 3, at(40), owners)); // replaced/not owned
}
