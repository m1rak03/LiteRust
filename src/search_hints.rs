//! Optional query completion. Never interpret a provider response as a URL or command.
use crate::{navigation::SearchEngine, security::reject_address_input};
use std::{io::Read, time::Duration};

pub fn eligible(input: &str) -> bool {
    let text = input.trim();
    text.len() <= 256
        && text.chars().count() >= 3
        && !text.eq_ignore_ascii_case("localhost")
        && text.chars().any(char::is_alphabetic)
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '\''))
}

fn endpoint(engine: SearchEngine, input: &str) -> Option<url::Url> {
    if !eligible(input) {
        return None;
    }
    let (base, key) = match engine {
        SearchEngine::Google => (
            "https://suggestqueries.google.com/complete/search?client=firefox",
            "q",
        ),
        SearchEngine::Yandex => ("https://suggest.yandex.ru/suggest-ff.cgi", "part"),
        SearchEngine::Duckduckgo => ("https://duckduckgo.com/ac/?type=list", "q"),
        SearchEngine::Bing => ("https://api.bing.com/osjson.aspx", "query"),
        SearchEngine::Brave => ("https://search.brave.com/api/suggest", "q"),
    };
    let mut url = url::Url::parse(base).ok()?;
    url.query_pairs_mut().append_pair(key, input.trim());
    Some(url)
}

fn decode(bytes: &[u8]) -> Vec<String> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return vec![];
    };
    let Some(items) = value.get(1).and_then(|v| v.as_array()) else {
        return vec![];
    };
    items
        .iter()
        .filter_map(|v| v.as_str())
        .map(str::trim)
        .filter(|s| {
            !s.is_empty() && s.len() <= 256 && !s.starts_with('>') && !reject_address_input(s)
        })
        .take(12)
        .map(String::from)
        .collect()
}

/// Called on a worker thread with the same local proxy as WebView2, when enabled.
pub fn fetch(engine: SearchEngine, input: &str, proxy: Option<u16>) -> Option<Vec<String>> {
    let url = endpoint(engine, input)?;
    let mut client = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(3))
        .redirects(0);
    if let Some(port) = proxy {
        client = client.proxy(ureq::Proxy::new(format!("http://127.0.0.1:{port}")).ok()?);
    }
    let response = client.build().get(url.as_str()).call().ok()?;
    if response.status() != 200 {
        return None;
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(32 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(decode(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_urls_commands_and_sensitive_input() {
        for query in [
            "",
            "hi",
            "123456789",
            "> settings",
            "localhost",
            "example.org",
            "https://example.org/",
            "a@b",
            "query?key=1",
            "ab:c",
            "test\\path",
            "one\ntwo",
        ] {
            assert!(!eligible(query), "{query}");
        }
        for engine in [
            SearchEngine::Google,
            SearchEngine::Yandex,
            SearchEngine::Bing,
            SearchEngine::Brave,
            SearchEngine::Duckduckgo,
        ] {
            let url = endpoint(engine, "погода завтра").unwrap();
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.query_pairs().last().unwrap().1, "погода завтра");
        }
    }

    #[test]
    fn handles_empty_malformed_and_mixed_replies() {
        assert!(decode(b"").is_empty());
        assert!(decode(b"{}").is_empty());
        assert_eq!(decode(br#"["rust",[" rust tutorial ",null,"","> settings","javascript:bad","rust book"]]"#), ["rust tutorial","rust book"]);
    }
}
