//! One provider request per window at a time, keeping only the newest waiting query.
use super::{omnibox, workspaces, AppEvent, Browser, NEW_TAB};
use literust_browser::{home::script_json, navigation::SearchEngine, search_hints};

#[derive(Default)]
pub(super) struct Requests {
    running: Option<Query>,
    waiting: Option<Query>,
}

struct Query {
    text: String,
    request: u32,
    workspace: workspaces::Id,
    engine: SearchEngine,
    tab: u64,
    home: Option<(u64, u64)>,
}

impl Browser {
    fn can_suggest_online(&self, query: &Query) -> bool {
        self.data.online_suggestions
            && !self.private_mode
            && self.data.search_engine == query.engine
            && self.workspace_id() == query.workspace
            && self.active_id() == query.tab
            && (!self.vpn_vault.enabled || (self.vpn_running && self.vpn_port.is_some()))
            && search_hints::eligible(&query.text)
            && query
                .home
                .is_none_or(|document| self.home_document() == Some(document))
    }

    fn home_document(&self) -> Option<(u64, u64)> {
        let page = self.pages.get(&self.active_id())?;
        (self.current_url() == NEW_TAB && page.allow_internal_navigation.get())
            .then_some((page.generation, page.navigation_serial))
    }

    fn show_suggestions(&self, query: &Query, results: Option<Vec<String>>) {
        let mut rows =
            omnibox::suggestions(&self.data, &query.text, self.ui_language, self.private_mode);
        let target = if query.home.is_some() {
            let Some(page) = self.pages.get(&query.tab) else {
                return;
            };
            omnibox::home_rows(&mut rows);
            &page.view
        } else {
            &self.toolbar
        };
        let online = results.is_some();
        if let Some(results) = results {
            omnibox::add_completions(&mut rows, &query.text, results, self.ui_language);
        }
        let _ = target.evaluate_script(&format!(
            "window.showSuggestions?.({},{},{},{online});",
            script_json(&query.text),
            script_json(&rows),
            query.request
        ));
    }

    pub(super) fn suggest(&mut self, text: String, request: u32, home: bool) {
        let document = if home {
            let Some(key) = self.home_document() else {
                return;
            };
            Some(key)
        } else {
            None
        };
        let query = Query {
            text,
            request,
            home: document,
            tab: self.active_id(),
            workspace: self.workspace_id(),
            engine: self.data.search_engine,
        };
        self.show_suggestions(&query, None);
        self.suggestions.waiting = None;
        if self.can_suggest_online(&query) {
            if self.suggestions.running.is_some() {
                self.suggestions.waiting = Some(query);
            } else {
                self.start_suggestions(query);
            }
        }
    }

    fn start_suggestions(&mut self, query: Query) {
        let proxy = self.proxy.clone();
        let engine = query.engine;
        let text = query.text.clone();
        let port = self.vpn_port;
        if std::thread::Builder::new()
            .spawn(move || {
                let results = search_hints::fetch(engine, &text, port).unwrap_or_default();
                let _ = proxy.send_event(AppEvent::SuggestionsReady(results));
            })
            .is_ok()
        {
            self.suggestions.running = Some(query);
        }
    }

    pub(super) fn suggestions_ready(&mut self, results: Vec<String>) {
        let Some(query) = self.suggestions.running.take() else {
            return;
        };
        if let Some(next) = self.suggestions.waiting.take() {
            if self.can_suggest_online(&next) {
                self.start_suggestions(next);
            }
        } else if !results.is_empty() && self.can_suggest_online(&query) {
            self.show_suggestions(&query, Some(results));
        }
    }
}
