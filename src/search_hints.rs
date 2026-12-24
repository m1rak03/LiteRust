//! Optional query completion. Never interpret a provider response as a URL or command.
use crate::{navigation::SearchEngine, security::reject_address_input};
use std::{io::Read, time::Duration};

/// The toolbar shares a request counter within its workspace. Home pages have
/// their own counters, so their identity must include the exact document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestSource {
    Toolbar {
        workspace: u32,
    },
    Home {
        tab: u64,
        generation: u64,
        navigation: u64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestToken {
    pub source: RequestSource,
    pub request: u32,
}

struct Pending<T> {
    token: RequestToken,
    value: T,
}

enum Running<T> {
    Active(Pending<T>),
    // An already-sent request cannot be recalled. Keep its worker slot until
    // completion, but do not display its results or start a cancelled waiter.
    Cancelled,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Completion<T> {
    Idle,
    Start(T),
    Show(T),
}

/// One worker per window, with a cancellable latest waiting query.
pub struct RequestQueue<T> {
    running: Option<Running<T>>,
    waiting: Option<Pending<T>>,
}

impl<T> Default for RequestQueue<T> {
    fn default() -> Self {
        Self {
            running: None,
            waiting: None,
        }
    }
}

impl<T> RequestQueue<T> {
    /// A newer input supersedes both the old results and any unsent waiter.
    /// Return a request to start immediately only when there is no worker.
    pub fn replace(&mut self, next: Option<(RequestToken, T)>) -> Option<T> {
        self.waiting = None;
        if self.running.is_some() {
            self.running = Some(Running::Cancelled);
            self.waiting = next.map(|(token, value)| Pending { token, value });
            None
        } else {
            next.map(|(_, value)| value)
        }
    }

    pub fn started(&mut self, token: RequestToken, value: T) {
        debug_assert!(self.running.is_none());
        self.running = Some(Running::Active(Pending { token, value }));
    }

    pub fn cancel(&mut self, token: RequestToken) {
        self.invalidate(|pending| pending.token == token);
    }

    fn invalidate(&mut self, predicate: impl Fn(&Pending<T>) -> bool) {
        if self.waiting.as_ref().is_some_and(&predicate) {
            self.waiting = None;
        }
        if matches!(&self.running, Some(Running::Active(pending)) if predicate(pending)) {
            self.running = Some(Running::Cancelled);
        }
    }

    /// Invalidate a request whose active tab, workspace or source changed.
    pub fn invalidate_where(&mut self, predicate: impl Fn(&T) -> bool) {
        self.invalidate(|pending| predicate(&pending.value));
    }

    pub fn complete(&mut self) -> Completion<T> {
        let Some(running) = self.running.take() else {
            return Completion::Idle;
        };
        if let Some(waiting) = self.waiting.take() {
            Completion::Start(waiting.value)
        } else if let Running::Active(pending) = running {
            Completion::Show(pending.value)
        } else {
            Completion::Idle
        }
    }
}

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

    fn toolbar(request: u32, workspace: u32) -> RequestToken {
        RequestToken {
            source: RequestSource::Toolbar { workspace },
            request,
        }
    }

    fn home(request: u32, tab: u64, generation: u64, navigation: u64) -> RequestToken {
        RequestToken {
            source: RequestSource::Home {
                tab,
                generation,
                navigation,
            },
            request,
        }
    }

    #[test]
    fn dismissing_queued_request_never_starts_it_after_worker_finishes() {
        let mut queue = RequestQueue::default();
        let sent = toolbar(1, 0);
        let queued = toolbar(2, 0);
        assert_eq!(queue.replace(Some((sent, "A"))), Some("A"));
        queue.started(sent, "A");
        assert_eq!(queue.replace(Some((queued, "B"))), None);
        queue.cancel(queued);
        assert_eq!(queue.complete(), Completion::Idle);
    }

    #[test]
    fn cancelling_running_keeps_worker_slot_and_suppresses_results() {
        let mut queue = RequestQueue::default();
        let a = toolbar(1, 0);
        let b = toolbar(2, 0);
        queue.started(a, "A");
        queue.cancel(a);
        // No second worker is launched until A actually completes.
        assert_eq!(queue.replace(Some((b, "B"))), None);
        assert_eq!(queue.complete(), Completion::Start("B"));
        queue.started(b, "B");
        queue.cancel(b);
        assert_eq!(queue.complete(), Completion::Idle);
    }

    #[test]
    fn cancellation_matches_source_and_exact_home_document() {
        let mut queue = RequestQueue::default();
        let a = toolbar(1, 0);
        let b = home(2, 7, 3, 5);
        queue.started(a, "A");
        assert_eq!(queue.replace(Some((b, "B"))), None);
        queue.cancel(toolbar(2, 0));
        queue.cancel(home(2, 7, 3, 4));
        queue.cancel(home(2, 7, 4, 5));
        queue.cancel(home(2, 8, 3, 5));
        assert_eq!(queue.complete(), Completion::Start("B"));
        queue.started(b, "B");
        queue.cancel(b);
        assert_eq!(queue.complete(), Completion::Idle);

        let mut queue = RequestQueue::default();
        let b = toolbar(2, 4);
        queue.started(a, "A");
        assert_eq!(queue.replace(Some((b, "B"))), None);
        queue.cancel(toolbar(2, 3));
        assert_eq!(queue.complete(), Completion::Start("B"));
    }

    #[test]
    fn context_change_and_opt_out_discard_unsent_work() {
        let mut queue = RequestQueue::default();
        let a = toolbar(1, 0);
        let b = toolbar(2, 0);
        queue.started(a, ("A", 17));
        assert_eq!(queue.replace(Some((b, ("B", 17)))), None);
        queue.invalidate_where(|(_, tab)| *tab != 18);
        assert_eq!(queue.complete(), Completion::Idle);
        queue.started(a, ("A", 17));
        assert_eq!(queue.replace(Some((b, ("B", 17)))), None);
        assert_eq!(queue.replace(None), None);
        assert_eq!(queue.complete(), Completion::Idle);
    }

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
