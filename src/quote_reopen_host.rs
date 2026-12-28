//! A panel button requests ONE foreground visit to the source of a canonical,
//! workspace-local record. Nothing is scheduled when a profile or panel opens.
//! No URL, quote text or external deep-link command is accepted from the UI.
use super::{Browser, Flight, Operation};
use std::time::{Duration, Instant};

pub(super) struct Pending {
    request: u64,
    id: u64,
    workspace: u32,
    tab: u64,
    view: u64,
    pub(super) deadline: Instant,
}
impl Browser {
    fn native_first_quote_document(&self, tab: u64, url: &str) -> bool {
        #[cfg(windows)]
        {
            self.pages.get(&tab).is_some_and(|p| {
                p._history_observer.is_some()
                    && p._history_source.is_some()
                    && p.history
                        .try_borrow()
                        .is_ok_and(|r| r.verified_first_quote_source(url))
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (tab, url);
            false
        }
    }
    pub(super) fn evidence_flight_current(&self, f: &Flight) -> bool {
        self.evidence_current(&f.stamp, true)
            && (!f.reopened
                || (f.op.id().and_then(|id| {
                    self.data
                        .page_evidence
                        .reopen_quote_source(f.stamp.workspace, id)
                }) == Some(f.stamp.url.as_str())
                    && self.native_first_quote_document(f.stamp.tab, &f.stamp.url)))
    }
    pub(super) fn reopen_quote(&mut self, request: u64, id: u64) {
        if !cfg!(windows)
            || !self.ready
            || !self.window.is_visible()
            || self.page_evidence_host.reopen.is_some()
            || self.page_evidence_host.pending.is_some()
            || self.page_evidence_host.flight.is_some()
        {
            self.evidence_reply(request, "unavailable", None);
            return;
        }
        let workspace = self.workspace_id();
        let Some(url) = self
            .data
            .page_evidence
            .reopen_quote_source(workspace, id)
            .map(str::to_owned)
        else {
            self.evidence_reply(request, "route_manual", None);
            return;
        };
        // "Open and locate" is explicitly foreground, even when ordinary
        // hyperlink clicks are configured to open inactive tabs.
        let Some(tab) = self.create_tab_with_placement(Some(&url), false) else {
            self.evidence_reply(request, "route_capacity", None);
            return;
        };
        let Some(view) = self
            .pages
            .get(&tab)
            .filter(|p| self.active_id() == tab && p.workspace == workspace)
            .map(|p| p.generation)
        else {
            self.evidence_reply(request, "route_manual", None);
            return;
        };
        self.page_evidence_host.offer = None;
        self.handle(crate::UiCommand::AppearancePanel {
            open: false,
            name: None,
        });
        let _ = self.toolbar.evaluate_script("window.openPanel?.(null);");
        self.page_evidence_host.reopen = Some(Pending {
            request,
            id,
            workspace,
            tab,
            view,
            deadline: Instant::now() + Duration::from_secs(12),
        });
    }
    pub(super) fn poll_quote_reopen(&mut self) {
        let Some(r) = self.page_evidence_host.reopen.as_ref() else {
            return;
        };
        let source = self
            .data
            .page_evidence
            .reopen_quote_source(r.workspace, r.id);
        let owned = source.is_some()
            && self.ready
            && !self.private_mode
            && self.workspace_id() == r.workspace
            && self.active_id() == r.tab
            && !self.appearance_open
            && self.panel.is_none()
            && self.smart_close_foreground()
            && self.window.is_visible()
            && !self.window.is_minimized()
            && self.is_visible_tab(r.tab)
            && self
                .pages
                .get(&r.tab)
                .is_some_and(|p| p.workspace == r.workspace && p.generation == r.view)
            && Instant::now() < r.deadline;
        if owned && self.pages[&r.tab].loading {
            return;
        }
        let stamp = if owned
            && source.is_some_and(|u| {
                self.current_url() == u && self.native_first_quote_document(r.tab, u)
            }) {
            self.evidence_stamp(crate::next_print_window_instance(), true)
        } else {
            None
        };
        let r = self
            .page_evidence_host
            .reopen
            .take()
            .expect("owned pending request");
        if let Some(stamp) = stamp {
            self.start_evidence_flight(r.request, stamp, Operation::Locate { id: r.id }, true);
        } else {
            self.evidence_reply(r.request, "route_manual", None);
        }
        self.sync_page_evidence();
    }
}
