//! Render the actual bounded History service shell and native-sized eval batches.
use literust_browser::{
    history_page,
    history_tree::HistoryTree,
    i18n,
    storage::{HistoryEntry, HistoryViewMode, Language},
};
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let language = if args.first().map(String::as_str) == Some("en") {
        Language::En
    } else {
        Language::Ru
    };
    let mut tree = HistoryTree::default();
    let a = tree
        .record(None, "https://fixture.example/a", "Alpha", 1)
        .unwrap();
    tree.record(Some(a), "https://fixture.example/b", "Beta", 2);
    tree.record(Some(a), "https://fixture.example/c", "<i>Gamma</i>", 3);
    let make = |url: String, title: String, visited_at| HistoryEntry {
        url,
        title,
        visited_at,
    };
    let list = if args.get(1).is_some_and(|arg| arg == "large") {
        (0..1500)
            .map(|i| {
                let mut url = format!("https://fixture.example/visit-{i}?");
                if i < 720 {
                    url.push_str(&"x".repeat(8192 - url.len() - 17));
                    url.push_str("tail=exact-search");
                }
                make(url, format!("Page {i} <b>literal</b>"), i)
            })
            .collect::<Vec<_>>()
    } else if args.get(1).is_some_and(|arg| arg == "empty") {
        tree.clear();
        Vec::new()
    } else {
        vec![
            make(
                "https://fixture.example/old".into(),
                "Old list only".into(),
                0,
            ),
            make("https://fixture.example/a".into(), "Alpha".into(), 1),
        ]
    };
    if args.get(1).is_some_and(|arg| arg == "legacy") {
        tree.clear();
    }
    let token = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(u64::MAX);
    let template = i18n::template(include_str!("../ui/library.html"), language);
    let mode = if args.get(3).is_some_and(|s| s == "tree") {
        HistoryViewMode::Tree
    } else {
        HistoryViewMode::List
    };
    let shell = history_page::enhance(&template, language, token, mode)
        .replace("__TITLE__", language.pick("История", "History"))
        .replace("__LEAD__", "");
    let batches = history_page::batch_scripts(&list, tree.nodes(), token);
    print!(
        "{}",
        serde_json::json!({"shell":shell,"batches":batches,"failure":history_page::batch_failed_script(token)})
    );
}
