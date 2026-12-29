use crate::{
    history_tree::HistoryNode,
    storage::{HistoryEntry, HistoryViewMode, Language},
};

const VISIT_PREFIX: &str = "literust://history-visit/";
// This is the max UTF-8 *and* UTF-16 size of each individual eval script.
pub const MAX_BATCH_BYTES: usize = 256 * 1024;
const CHUNK_CONTENT: usize = MAX_BATCH_BYTES / 2 - 512;
const MAX_RECORDS: usize = 1500;
const INTERNAL: &str = "location.href==='about:blank'||location.href.startsWith('data:text/html')";

/// Serialize one snapshot into individually bounded, ordered evaluation scripts.
/// Native code owns delivery and verifies the receiving document before each
/// dispatch. JS also checks the shell's opaque token and expected sequence.
/// Neither history payload nor these batches belong in NavigateToString HTML.
pub fn batch_scripts(history: &[HistoryEntry], nodes: &[HistoryNode], token: u64) -> Vec<String> {
    use crate::{
        home::script_json,
        security::safe_top_level_navigation,
        storage::{compact_title, valid_web_url},
    };
    let valid = |url: &str| valid_web_url(url) && safe_top_level_navigation(url);
    // Legacy chronological rows need the same canonical navigation-size
    // guard as the tree: raw Unicode can fit while the escaped URL cannot.
    let list = history
        .iter()
        .rev()
        .take(MAX_RECORDS)
        .filter(|h| valid(&h.url))
        .map(|h| script_json(&serde_json::json!(["l", h.url, compact_title(&h.title)])));
    let graph = nodes
        .iter()
        .skip(nodes.len().saturating_sub(MAX_RECORDS))
        .filter(|n| valid(&n.url))
        .map(|n| {
            script_json(&serde_json::json!([
                "g",
                n.id.to_string(),
                n.parent_id.map(|id| id.to_string()),
                n.url,
                compact_title(&n.title),
                n.visited_at
            ]))
        });
    let mut batches = Vec::new();
    let mut rows = String::new();
    for row in list.chain(graph) {
        // A valid 8 KiB URL and a compact 100-character title remain well
        // below this per-batch limit even under maximum JSON escape expansion.
        assert!(row.len() <= CHUNK_CONTENT);
        if !rows.is_empty() && rows.len() + row.len() + 1 > CHUNK_CONTENT {
            batches.push(make_batch(token, batches.len(), &rows, false));
            rows.clear();
        }
        if !rows.is_empty() {
            rows.push(',');
        }
        rows.push_str(&row);
    }
    batches.push(make_batch(token, batches.len(), &rows, true));
    batches
}
fn make_batch(token: u64, sequence: usize, rows: &str, done: bool) -> String {
    let script = format!(
        r#"if({INTERNAL}){{window.historyPageAppend?.("{token}",{sequence},[{rows}],{done});}}"#
    );
    debug_assert!(
        script.len() <= MAX_BATCH_BYTES && script.encode_utf16().count() * 2 <= MAX_BATCH_BYTES
    );
    script
}
/// A native dispatch failure is visible and disables the incomplete graph.
pub fn batch_failed_script(token: u64) -> String {
    format!(r#"if({INTERNAL}){{window.historyPageFailed?.("{token}");}}"#)
}

/// Only an opaque ID leaves the app-owned page. Native code independently
/// checks the source document and resolves that ID against the current profile.
pub fn visit_id(uri: &str) -> Option<u64> {
    let id = uri.strip_prefix(VISIT_PREFIX)?;
    if id.is_empty()
        || id.len() > 16
        || id.starts_with('0')
        || !id.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    id.parse::<u64>().ok().filter(|id| *id < (1 << 53))
}

/// This route carries exactly a shell token and one fixed enum; never a query.
pub fn mode_request(uri: &str) -> Option<(u64, HistoryViewMode)> {
    let (token, mode) = uri
        .strip_prefix("literust://history-mode/")?
        .split_once('/')?;
    if token.len() > 20 {
        return None;
    }
    let id = token.parse::<u64>().ok()?;
    if id.to_string() != token {
        return None;
    }
    match mode {
        "list" => Some((id, HistoryViewMode::List)),
        "tree" => Some((id, HistoryViewMode::Tree)),
        _ => None,
    }
}

/// Insert only trusted history controls into an application-owned template.
/// Must run before untrusted list rows are inserted.
pub fn enhance(template: &str, language: Language, token: u64, mode: HistoryViewMode) -> String {
    let restore_tree = mode == HistoryViewMode::Tree;
    let list = language.pick("Список", "List");
    let tree = language.pick("Дерево", "Tree");
    let hint = language.pick(
        "Только подтверждённые переходы. Старая история остаётся в списке.",
        "Confirmed visits only. Earlier history remains in the list.",
    );
    let waiting = language.pick("Загрузка истории…", "Loading history…");
    let failed = crate::home::script_json(&language.pick(
        "Не удалось загрузить всю историю. Обновите страницу.",
        "Could not load all history. Refresh the page.",
    ));
    let empty = language.pick("Здесь пока ничего нет", "Nothing here yet");
    let lang = language.pick("ru", "en");
    let style = include_str!("../ui/history-tree.css");
    let component = include_str!("../ui/history-tree.js");
    let switch = format!(
        r#"<div class="history-mode" role="group"><button type="button" id="history-list-mode" aria-pressed="true" aria-controls="library-list-panel">{list}</button><button type="button" id="history-tree-mode" aria-pressed="false" aria-controls="history-tree-panel" disabled>{tree}</button></div><p id="history-load-status" role="status">{waiting}</p>"#
    );
    let panel = format!(
        r#"<section id="history-tree-panel" hidden><p>{hint}</p><div id="history-tree-mount"></div></section><p class="empty" id="history-list-empty" role="status" hidden>{empty}</p>"#
    );
    let script = format!(
        r#"<script>{component}</script>
<script>
(() => {{
  const token='{token}', rows=[];
  const listButton=document.getElementById('history-list-mode');
  const treeButton=document.getElementById('history-tree-mode');
  const list=document.getElementById('library-list-panel');
  const section=document.getElementById('list');
  const tree=document.getElementById('history-tree-panel');
  const status=document.getElementById('history-load-status');
  const empty=document.getElementById('history-list-empty');
  const filter=document.getElementById('filter');
  // The standard Library page keeps its original static rows. History's shell
  // starts with none and uses exactly the same list filter on appended entries.
  let mounted=false, complete=false, stopped=false, sequence=0, seen=0;
  filter.disabled=true;
  function validUrl(url) {{
    if(typeof url!=='string'||url.length>8192||/[\u0000-\u001f\u007f-\u009f]/u.test(url))return false;
    try{{const u=new URL(url);return /^https?:$/.test(u.protocol)&&!!u.hostname&&!u.username&&!u.password&&u.href.length<=8192;}}
    catch{{return false;}}
  }}
  const text=(tag,value,cls)=>{{const el=document.createElement(tag);el.textContent=value;if(cls)el.className=cls;return el;}};
  function listEntry(url,title) {{
    const a=document.createElement('a');a.className='entry';a.href=url;a.title=url;
    const span=document.createElement('span');span.className='entry-text';
    span.append(text('strong',title||url),text('small',url));a.append(span,text('span','↗','tag'));return a;
  }}
  function showTree(value) {{
    if(value&&!complete)return;
    list.hidden=value; tree.hidden=!value;empty.hidden=value||!complete||seen!==0;
    listButton.setAttribute('aria-pressed',String(!value));
    treeButton.setAttribute('aria-pressed',String(value));
    if(value&&!mounted) {{
      window.renderHistoryTree(document.getElementById('history-tree-mount'), rows, {{
          language:'{lang}', onVisit:(_url,id) => {{
            if (/^[1-9][0-9]{{0,15}}$/.test(id)) location.href='{VISIT_PREFIX}'+id;
          }}
        }});
      mounted=true;
    }}
  }}
  window.historyPageFailed=(own)=>{{
    if(own!==token||complete||stopped)return;
    stopped=true;status.textContent={failed};filter.disabled=false;filter.oninput();
  }};
  window.historyPageAppend=(own,seq,batch,done)=>{{
    if(own!==token||complete||stopped)return;
    if(seq!==sequence||!Array.isArray(batch)||typeof done!=='boolean'){{window.historyPageFailed(own);return;}}
    sequence++;
    const fragment=document.createDocumentFragment();
    for(const row of batch){{
      if(!Array.isArray(row))continue;
      if(row[0]==='l'&&row.length===3&&seen<1500&&validUrl(row[1])&&typeof row[2]==='string'){{
        const entry=listEntry(row[1],row[2]);
        entries.push([entry,entry.textContent.toLocaleLowerCase()]);
        fragment.append(entry);seen++;
      }}else if(row[0]==='g'&&row.length===6&&rows.length<1500&&validUrl(row[3])&&typeof row[4]==='string'){{
        rows.push({{id:row[1],parent_id:row[2],url:row[3],title:row[4],visited_at:row[5]}});
      }}
    }}
    section.append(fragment);
    if(done){{
      complete=true;status.hidden=true;filter.disabled=false;treeButton.disabled=false;filter.oninput();showTree({restore_tree});
    }}
  }};
  function select(event,value) {{
    showTree(value);
    // Hydration and programmatic rendering never write a preference.
    if(complete && event.isTrusted) location.href='literust://history-mode/'+token+'/'+(value?'tree':'list');
  }}
  listButton.addEventListener('click',e=>select(e,false));
  treeButton.addEventListener('click',e=>select(e,true));
}})();
</script>"#
    );
    template
        .replacen("<!-- HISTORY HEAD -->", &format!(r#"<style>{style}
.history-mode{{display:flex;gap:8px;margin-bottom:16px}}.history-mode button{{color:inherit;background:#222f3a;border:1px solid #435262;border-radius:9px;padding:9px 16px;font:inherit;cursor:pointer}}.history-mode button[aria-pressed=true]{{border-color:#8caf9f;background:#293b45}}.history-mode button:focus-visible{{outline:2px solid #9ac8bb;outline-offset:2px}}.history-mode button:disabled{{opacity:.5;cursor:default}}</style>"#), 1)
        .replacen("<!-- HISTORY SWITCH -->", &switch, 1)
        .replacen("<!-- HISTORY PANEL -->", &panel, 1)
        .replacen("<!-- HISTORY SCRIPT -->", &script, 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_tree::HistoryTree;
    const TEMPLATE: &str = include_str!("../ui/library.html");

    #[test]
    fn initial_shell_never_contains_history_payload() {
        let mut graph = HistoryTree::default();
        graph.record(None, "https://private-fixture.test/a", "Sensitive label", 7);
        let html = enhance(TEMPLATE, Language::En, u64::MAX, HistoryViewMode::List);
        assert!(
            !html.contains("private-fixture.test"),
            "private history payload must not be embedded in initial NavigateToString document"
        );
    }

    #[test]
    fn mode_route_accepts_only_the_exact_shell_token_and_view() {
        assert_eq!(
            mode_request("literust://history-mode/3/list"),
            Some((3, HistoryViewMode::List))
        );
        assert_eq!(
            mode_request("literust://history-mode/18446744073709551615/tree"),
            Some((u64::MAX, HistoryViewMode::Tree))
        );
        for invalid in [
            "literust://history-mode/03/list",
            "literust://history-mode/18446744073709551616/tree",
            "literust://history-mode/3/tree?query=anything",
            "literust://history-mode/3/other",
            "literust://history-mode/3/tree/",
        ] {
            assert_eq!(mode_request(invalid), None);
        }
    }

    #[test]
    fn opaque_visit_uri_is_canonical_and_bounded() {
        assert_eq!(visit_id("literust://history-visit/1"), Some(1));
        assert_eq!(
            visit_id("literust://history-visit/9007199254740991"),
            Some(9007199254740991)
        );
        for uri in [
            "literust://history-visit/0",
            "literust://history-visit/01",
            "literust://history-visit/9007199254740992",
            "literust://history-visit/1?url=https://outside.example/",
            "literust://history-visit/1/",
            "https://history-visit/1",
            "literust://history-visit/%31",
        ] {
            assert_eq!(visit_id(uri), None);
        }
    }

    #[test]
    fn history_has_two_modes_and_a_safely_serialized_tree_payload() {
        let mut graph = HistoryTree::default();
        let a = graph
            .record(None, "https://example.test/a", "A", 1)
            .unwrap();
        graph
            .record(
                Some(a),
                "https://example.test/b",
                "</script><script>bad()</script>",
                2,
            )
            .unwrap();
        let html = enhance(TEMPLATE, Language::En, u64::MAX, HistoryViewMode::List);
        assert!(html.contains("id=\"history-list-mode\""));
        assert!(html.contains("id=\"history-tree-mode\""));
        assert!(html.contains("id=\"history-tree-panel\""));
        assert!(html.contains("id=\"list\""));
        assert!(html.contains("id=\"filter\""));
        let batches = batch_scripts(&[], graph.nodes(), u64::MAX);
        let script = batches.join("");
        assert!(script.contains("[\"g\",\"2\",\"1\","));
        assert!(script.contains("\\u003c/script\\u003e"));
        assert!(!script.contains("</script><script>bad()"));
        assert!(!html.contains("example.test"));
        assert!(script.contains("18446744073709551615"));
        assert!(html.contains("Tree"));
        assert!(html.contains("List"));
    }
    fn unpack(scripts: &[String], token: u64) -> Vec<serde_json::Value> {
        let mut rows = Vec::new();
        for (i, script) in scripts.iter().enumerate() {
            assert!(script.len() <= MAX_BATCH_BYTES);
            assert!(script.encode_utf16().count() * 2 <= MAX_BATCH_BYTES);
            let prefix = format!(r#"if({INTERNAL}){{window.historyPageAppend?.("{token}",{i},"#);
            let suffix = format!(",{});}}", i + 1 == scripts.len());
            let records: Vec<serde_json::Value> = serde_json::from_str(
                script
                    .strip_prefix(&prefix)
                    .unwrap()
                    .strip_suffix(&suffix)
                    .unwrap(),
            )
            .unwrap();
            rows.extend(records);
        }
        rows
    }

    #[test]
    fn list_does_not_offer_urls_that_expand_past_native_navigation_limit() {
        let oversized = format!("https://fixture.test/{}", "あ".repeat(1000));
        assert!(crate::storage::valid_web_url(&oversized));
        assert!(!crate::security::safe_top_level_navigation(&oversized));
        let valid = "https://fixture.test/あ";
        let history = [
            HistoryEntry {
                url: valid.into(),
                title: "Readable".into(),
                visited_at: 1,
            },
            HistoryEntry {
                url: oversized,
                title: "Cannot be reopened".into(),
                visited_at: 2,
            },
        ];
        let scripts = batch_scripts(&history, &[], 1);
        let rows = unpack(&scripts, 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0], serde_json::json!(["l", valid, "Readable"]));
        // Hydration must not modify the persisted legacy records.
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn maximum_history_uses_bounded_scripts_and_keeps_every_list_row() {
        // Entire 1,500 × 8,192 byte synthetic input deliberately exceeds the
        // on-disk 8 MiB profile bound. Test the API independently of persistence.
        // Ampersands force the worst HTML-safe JSON escaping of accepted URLs.
        let mut list = Vec::new();
        for i in 0..MAX_RECORDS {
            let mut url = format!("https://fixture.test/{i}?");
            url.push_str(&"&".repeat(8192 - url.len()));
            list.push(HistoryEntry {
                url,
                title: format!("Страница {i} </script>"),
                visited_at: i as u64,
            });
        }
        for long_count in [720, MAX_RECORDS] {
            let mut history = list.clone();
            for (i, h) in history.iter_mut().enumerate().skip(long_count) {
                h.url = format!("https://fixture.test/{i}");
            }
            let mut graph = HistoryTree::default();
            let first = graph
                .record(None, "https://fixture.test/a", "Parent", 1)
                .unwrap();
            graph
                .record(Some(first), "https://fixture.test/b", "Child", 2)
                .unwrap();
            let html = enhance(TEMPLATE, Language::Ru, u64::MAX, HistoryViewMode::List);
            assert!(html.len() < 1024 * 1024 && html.encode_utf16().count() * 2 < 1024 * 1024);
            assert!(!html.contains("https://fixture.test/"));
            let scripts = batch_scripts(&history, graph.nodes(), u64::MAX);
            let unpacked = unpack(&scripts, u64::MAX);
            assert_eq!(unpacked.len(), 1502);
            for (i, row) in unpacked.iter().take(MAX_RECORDS).enumerate() {
                let expected = &history[MAX_RECORDS - i - 1];
                assert_eq!(row, &serde_json::json!(["l", expected.url, expected.title]));
            }
            assert_eq!(unpacked[1501][2], "1");
        }
    }
    #[test]
    fn every_retained_graph_node_is_staged_even_at_model_budget() {
        let mut graph = HistoryTree::default();
        let mut parent = None;
        for i in 0..1500 {
            let url = format!("https://fixture.test/{i}?{}", "&".repeat(120));
            parent = graph.record(parent, &url, "<><><><> &", i);
        }
        let scripts = batch_scripts(&[], graph.nodes(), 99);
        assert!(scripts.len() > 1);
        let rows = unpack(&scripts, 99);
        assert_eq!(rows.len(), graph.nodes().len());
        for (row, node) in rows.iter().zip(graph.nodes()) {
            assert_eq!(
                row,
                &serde_json::json!([
                    "g",
                    node.id.to_string(),
                    node.parent_id.map(|id| id.to_string()),
                    node.url,
                    node.title,
                    node.visited_at
                ])
            );
        }
    }
}
