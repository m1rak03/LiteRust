use literust_browser::page_evidence::*;
use serde_json::json;
fn store(url: &str, shortened: bool) -> EvidenceStore {
    let mut e = json!({"id":7,"workspace":4,"kind":"quote","source":url,"literal":"A saved quotation","saved_at":1});
    if shortened {
        e["source_shortened"] = true.into()
    }
    json!({"high_water":9,"entries":[e,{"id":9,"workspace":4,"kind":"snapshot","source":"https://quote.invalid/","literal":"same","saved_at":1}]}).into()
}
#[test]
fn only_current_exact_workspace_quote_reopens_by_canonical_id() {
    let url = "https://quote.invalid/story";
    let s = store(url, false);
    assert_eq!(s.reopen_quote_source(4, 7), Some(url));
    for (space, id) in [(0, 7), (3, 7), (4, 8), (4, 9), (4, 0)] {
        assert_eq!(s.reopen_quote_source(space, id), None)
    }
    for url in [
        "https://quote.invalid/a?item=1",
        "https://quote.invalid/a#pass",
        "https://quote.invalid/a?token=foo",
        "https://de:mo@quote.invalid/a",
        "file:///fixture",
        "javascript:void(0)",
        "literust://history",
    ] {
        assert_eq!(store(url, false).reopen_quote_source(4, 7), None)
    }
    let shortened = store(url, true);
    assert_eq!(
        shortened.entries(4).count(),
        2,
        "keep the literal for the manual fallback"
    );
    assert_eq!(shortened.reopen_quote_source(4, 7), None);
    assert_eq!(
        serde_json::to_value(&shortened).unwrap()["entries"][0]["source_shortened"],
        true
    );
    let mut s = s;
    assert!(s.remove(4, 7));
    assert_eq!(s.reopen_quote_source(4, 7), None);
}

#[test]
fn suggestion_is_only_a_unique_short_piece_of_the_saved_words() {
    let original = "Синие каменные башни над рекой";
    assert_eq!(
        manual_quote_fragment(original, "Вчера: Синие каменные башни у реки"),
        Some("Синие каменные башни")
    );
    assert_eq!(manual_quote_fragment(original, original), None);
    assert_eq!(
        manual_quote_fragment(original, "Синие каменные башни и Синие каменные башни"),
        None
    );
    assert_eq!(manual_quote_fragment(original, "Совсем другой текст"), None);
    assert_eq!(manual_quote_fragment("один", "Вот один"), None);
}
