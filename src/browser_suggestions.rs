//! One provider request per window at a time, keeping only the newest waiting query.
use super::{omnibox, workspaces, AppEvent, Browser, NEW_TAB};
use literust_browser::{
    home::script_json,
    navigation::SearchEngine,
    search_hints::{self, Completion, RequestQueue, RequestSource, RequestToken},
};

#[derive(Default)]
pub(super) struct Requests {
    queue: RequestQueue<Query>,
}

struct Query {
    text: String,
    request: u32,
    workspace: workspaces::Id,
    engine: SearchEngine,
    tab: u64,
    home: Option<(u64, u64)>,
}

impl Query {
    fn token(&self) -> RequestToken {
        let source = if let Some((generation, navigation)) = self.home {
            RequestSource::Home {
                tab: self.tab,
                generation,
                navigation,
            }
        } else {
            RequestSource::Toolbar {
                workspace: self.workspace,
            }
        };
        RequestToken {
            source,
            request: self.request,
        }
    }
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

    pub(super) fn home_document(&self) -> Option<(u64, u64)> {
        let page = self.pages.get(&self.active_id())?;
        (self.current_url() == NEW_TAB && page.allow_internal_navigation.get())
            .then_some((page.generation, page.navigation_serial.get()))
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
        let next = self
            .can_suggest_online(&query)
            .then(|| (query.token(), query));
        if let Some(next) = self.suggestions.queue.replace(next) {
            self.start_suggestions(next);
        }
    }

    pub(super) fn cancel_toolbar_suggestions(&mut self, request: u32, workspace: workspaces::Id) {
        self.suggestions.queue.cancel(RequestToken {
            source: RequestSource::Toolbar { workspace },
            request,
        });
    }

    pub(super) fn cancel_home_suggestions(
        &mut self,
        request: u32,
        tab: u64,
        generation: u64,
        navigation: u64,
    ) {
        self.suggestions.queue.cancel(RequestToken {
            source: RequestSource::Home {
                tab,
                generation,
                navigation,
            },
            request,
        });
    }

    pub(super) fn cancel_all_suggestions(&mut self) {
        let _ = self.suggestions.queue.replace(None);
    }

    pub(super) fn cancel_obsolete_suggestions(&mut self) {
        let workspace = self.workspace_id();
        let tab = self.active_id();
        let home = self.home_document();
        self.suggestions.queue.invalidate_where(|query| {
            query.workspace != workspace
                || query.tab != tab
                || query.home.is_some_and(|document| Some(document) != home)
        });
    }

    pub(super) fn cancel_home_document_requests(&mut self, tab: u64) {
        self.suggestions
            .queue
            .invalidate_where(|query| query.tab == tab && query.home.is_some());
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
            self.suggestions.queue.started(query.token(), query);
        }
    }

    pub(super) fn suggestions_ready(&mut self, results: Vec<String>) {
        match self.suggestions.queue.complete() {
            Completion::Start(next) if self.can_suggest_online(&next) => {
                self.start_suggestions(next)
            }
            Completion::Show(query) if !results.is_empty() && self.can_suggest_online(&query) => {
                self.show_suggestions(&query, Some(results));
            }
            _ => {}
        }
    }
}
