//! Opt-in measurements belonging to one trusted toolbar-only service tab.
//! No command can launch a benchmark executable or issue input to any page.
use super::Browser;
#[cfg(windows)]
#[path = "performance_lab_representatives.rs"]
pub(super) mod representatives;
use literust_browser::{storage, workspaces};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use wry::WebViewExtWindows;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ticket {
    request: u32,
    tab: u64,
    workspace: workspaces::Id,
}

#[cfg(windows)]
#[derive(Default)]
pub(super) struct State {
    pending: Option<(Ticket, TabCounts)>,
}

#[cfg(windows)]
#[derive(Clone, Copy, Serialize)]
struct TabCounts {
    total: usize,
    loaded: usize,
    unloaded: usize,
    service: usize,
}

impl Browser {
    fn lab_owns(&self, t: Ticket) -> bool {
        t.request != 0
            && !self.private_mode
            && self.current_url() == storage::PERFORMANCE_LAB
            && self.active_id() == t.tab
            && self.workspace_id() == t.workspace
            && self.panel.as_deref() == Some("performance-lab")
    }

    pub(super) fn lab_measure(&mut self, t: Ticket) {
        if !self.lab_owns(t) {
            return;
        }
        #[cfg(windows)]
        {
            if self.performance_lab.pending.is_some() {
                self.lab_reply(t, None);
                return;
            }
            // Count tabs at inventory time, not after the CPU interval: a background
            // controller may be discarded or loaded while the worker samples.
            let counts = self.lab_counts(t.workspace);
            // make_view supplies the stored page_environment to every later
            // page. Wry keeps that COM pointer; the native session self-test
            // checks the shared live-page identity. Keep BOTH actual UI
            // views, and the same first live page the old walk would query.
            // If the invariant is unavailable, do the original full walk.
            let Some(inventory) =
                super::performance_lab_native::capture(representatives::lab_representatives(
                    &self.toolbar,
                    &self.dock,
                    self.pages.values().map(|p| &p.view),
                    self.page_environment.is_some(),
                ))
            else {
                self.lab_unavailable(t);
                return;
            };
            let proxy = self.proxy.clone();
            if std::thread::Builder::new()
                .name("literust-lab-sample".into())
                .spawn(move || {
                    let s = inventory.sample();
                    let _ = proxy.send_event(super::AppEvent::PerformanceLabMeasured(t, s));
                })
                .is_ok()
            {
                self.performance_lab.pending = Some((t, counts));
            } else {
                self.lab_reply(t, None);
            }
        }
        #[cfg(not(windows))]
        self.lab_unavailable(t);
    }

    fn lab_emit(&self, value: serde_json::Value) {
        let payload = literust_browser::home::script_json(&value);
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.performanceLabReply?.({payload});"));
    }

    fn lab_unavailable(&self, t: Ticket) {
        self.lab_emit(
            serde_json::json!({"ok":false,"tab":t.tab,"workspace":t.workspace,"request":t.request}),
        );
    }

    #[cfg(windows)]
    pub(super) fn lab_complete(&mut self, t: Ticket, s: super::webview_resources::Sample) {
        let Some((owner, counts)) = self.performance_lab.pending else {
            return;
        };
        if owner != t {
            return;
        }
        self.performance_lab.pending = None;
        if self.lab_owns(t) {
            self.lab_reply(t, Some((counts, s)));
        }
    }

    #[cfg(windows)]
    fn lab_counts(&self, workspace: workspaces::Id) -> TabCounts {
        // Count the current workspace without querying audio or running scripts in pages.
        let total = self.data.tabs.len();
        let service = self
            .data
            .tabs
            .iter()
            .filter(|x| storage::service_panel(&x.url).is_some())
            .count();
        let loaded = self
            .data
            .tabs
            .iter()
            .filter(|x| {
                storage::service_panel(&x.url).is_none()
                    && self
                        .pages
                        .get(&x.id)
                        .is_some_and(|p| p.workspace == workspace)
            })
            .count();
        TabCounts {
            total,
            loaded,
            service,
            unloaded: total - service - loaded,
        }
    }

    #[cfg(windows)]
    fn lab_reply(
        &self,
        t: Ticket,
        measured: Option<(TabCounts, super::webview_resources::Sample)>,
    ) {
        let Some((counts, s)) = measured else {
            self.lab_unavailable(t);
            return;
        };
        // Read the active toolbar's runtime (not the newest installed runtime).
        let environment = self.toolbar.environment();
        let runtime = unsafe {
            super::history_runtime::read_native_string(128, |out| {
                environment.BrowserVersionString(out)
            })
        }
        .and_then(|v| {
            let n = v.split_ascii_whitespace().next()?;
            (n.len() <= 64 && n.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
                .then(|| n.to_owned())
        });
        self.lab_emit(serde_json::json!({"ok":true,"tab":t.tab,"workspace":t.workspace,"request":t.request,
            "environment":{"platform":"windows","build":env!("CARGO_PKG_VERSION"),"runtime":runtime},
            "tabs":counts,
            "sample":s}));
    }
}
