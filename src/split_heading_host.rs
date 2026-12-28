//! Native owner-side policy for the trusted Split toolbar (not a site IPC API).
use crate::navigation_context::{Document, HeadingSync, Motion, Outline, Resolution, Stop, Ticket};
use crate::section_rail::{Direction, Gate};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleSplit {
    pub panes: [Document; 2],
    pub focused: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sender {
    Toolbar,
    Other,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Set {
        revision: String,
        enabled: bool,
    },
    Align {
        revision: String,
    },
    Rail {
        revision: String,
        enabled: bool,
    },
    Step {
        revision: String,
        direction: Direction,
    },
}
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Ignore,
    Changed,
    Capture { ticket: Ticket, source: usize },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Unavailable,
    Off,
    On,
    Changed,
    Unsupported,
    Missing,
    Ambiguous,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ToolbarState {
    pub revision: String,
    pub status: Status,
    pub rail: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Capturing,
    Ready,
    Sent,
}

#[derive(Default)]
pub struct Control {
    machine: HeadingSync,
    rail: Gate,
    live: Option<VisibleSplit>,
    active: Option<(Ticket, Phase)>,
    binding: Option<u64>,
    status: Status,
    revision: u64,
}
impl Control {
    fn bump(&mut self) -> bool {
        if let Some(next) = self.revision.checked_add(1) {
            self.revision = next;
            true
        } else {
            self.rail.enabled = false;
            self.machine.disable();
            self.binding = None;
            self.active = None;
            self.live = None;
            self.status = Status::Unavailable;
            false
        }
    }
    /// Supply Some only from owner-side inspection: isolated-world execution
    /// is available, both top-level HTTP(S) native views are visible, belong
    /// to this normal/history-enabled workspace, and are not navigating.
    /// A hidden/private/service/uncertain context supplies None immediately.
    pub fn update(&mut self, current: Option<VisibleSplit>) {
        let current = current.filter(|p| {
            p.focused < 2
                && p.panes[0].tab != p.panes[1].tab
                && p.panes[0].tab.scope == p.panes[1].tab.scope
                && p.panes
                    .iter()
                    .all(|d| d.tab.tab != 0 && d.view != 0 && d.navigation != 0)
        });
        if current == self.live {
            return;
        }
        let same_pair = self
            .live
            .zip(current)
            .is_some_and(|(old, new)| old.panes == new.panes);
        let was_on = self.status == Status::On;
        self.rail.enabled = false;
        self.machine.disable();
        self.active = None;
        self.binding = None;
        if !self.bump() {
            return;
        }
        self.live = current;
        self.status = match current {
            None => Status::Unavailable,
            Some(p) if same_pair && was_on => {
                self.binding = self.machine.enable(p.panes);
                if self.binding.is_some() {
                    Status::On
                } else {
                    Status::Off
                }
            }
            Some(_) => Status::Off,
        };
    }
    pub fn state(&self) -> ToolbarState {
        ToolbarState {
            revision: self.revision.to_string(),
            status: self.status,
            rail: self.rail.enabled && self.status == Status::On,
        }
    }
    /// Only the toolbar controller receives Sender::Toolbar. Never grant it
    /// based on a document URL, page-supplied origin, or JSON field.
    pub fn command(&mut self, sender: Sender, current: Option<VisibleSplit>, c: Command) -> Action {
        self.command_at(sender, current, c, Instant::now())
    }
    pub fn command_at(
        &mut self,
        sender: Sender,
        current: Option<VisibleSplit>,
        c: Command,
        now: Instant,
    ) -> Action {
        if sender != Sender::Toolbar {
            return Action::Ignore;
        }
        self.update(current);
        let Some(live) = self.live else {
            return Action::Ignore;
        };
        let (Command::Set { ref revision, .. }
        | Command::Align { ref revision }
        | Command::Rail { ref revision, .. }
        | Command::Step { ref revision, .. }) = c;
        if revision.len() > 20 || revision != &self.revision.to_string() {
            return Action::Ignore;
        }
        match c {
            Command::Set { enabled, .. } => {
                if enabled == (self.status == Status::On) || !self.bump() {
                    return Action::Ignore;
                }
                self.active = None;
                self.rail.enabled = false;
                self.machine.disable();
                self.binding = None;
                if enabled {
                    self.binding = self.machine.enable(live.panes);
                }
                self.status = if self.binding.is_some() {
                    Status::On
                } else {
                    Status::Off
                };
                Action::Changed
            }
            Command::Rail { enabled, .. } => {
                if self.status != Status::On || self.rail.enabled == enabled || !self.bump() {
                    return Action::Ignore;
                }
                self.active = None;
                self.machine.disable();
                self.binding = self.machine.enable(live.panes);
                self.rail.enabled = enabled && self.binding.is_some();
                if self.binding.is_none() {
                    self.status = Status::Off;
                }
                Action::Changed
            }
            Command::Align { .. } | Command::Step { .. } => {
                if matches!(c, Command::Step { .. })
                    && (self.active.is_some() || !self.rail.admit(now))
                {
                    return Action::Ignore;
                }
                let Some(bind) = self.binding else {
                    return Action::Ignore;
                };
                let from = live.panes[live.focused];
                let Some(ticket) =
                    self.machine
                        .begin(bind, live.panes, from, Motion::NativeUserInput)
                else {
                    return Action::Ignore;
                };
                if !self.bump() {
                    return Action::Ignore;
                }
                self.active = Some((ticket, Phase::Capturing));
                Action::Capture {
                    ticket,
                    source: live.focused,
                }
            }
        }
    }
    pub fn finish(
        &mut self,
        current: Option<VisibleSplit>,
        t: Ticket,
        a: Outline<'_>,
        b: Outline<'_>,
    ) -> Resolution {
        self.update(current);
        let Some(live) = self.live else {
            return Resolution::Ignore;
        };
        if self.active != Some((t, Phase::Capturing)) {
            return Resolution::Ignore;
        }
        self.active = None;
        let result = self.machine.finish(t, live.panes, a, b);
        if matches!(result, Resolution::Scroll { .. }) {
            self.active = Some((t, Phase::Ready));
        }
        if let Resolution::Stopped(reason) = result {
            self.binding = None;
            self.rail.enabled = false;
            self.status = match reason {
                Stop::DocumentsChanged => Status::Changed,
                Stop::UnsupportedOutline => Status::Unsupported,
                Stop::NoMatch => Status::Missing,
                Stop::Ambiguous => Status::Ambiguous,
            };
            self.bump();
        }
        result
    }
    pub fn edge(&mut self, current: Option<VisibleSplit>, t: Ticket) {
        self.update(current);
        if self.active == Some((t, Phase::Capturing)) {
            self.active = None;
        }
    }
    /// Revalidate and consume exactly once, immediately before sending the
    /// previous finish result to the retained target execution context.
    pub fn take_scroll(&mut self, current: Option<VisibleSplit>, t: Ticket) -> bool {
        self.update(current);
        if self.active != Some((t, Phase::Ready)) {
            return false;
        }
        self.active = Some((t, Phase::Sent));
        true
    }
    /// Only the in-flight target's positive result confirms an alignment.
    pub fn applied(&mut self, current: Option<VisibleSplit>, t: Ticket, success: bool) {
        self.update(current);
        if self.active != Some((t, Phase::Sent)) {
            return;
        }
        if success {
            self.active = None;
        } else {
            self.failed(current, t);
        }
    }
    /// A null/invalid/timeout result for the current capture is a stop, not
    /// permission to use stale labels or a positional fallback.
    pub fn failed(&mut self, current: Option<VisibleSplit>, t: Ticket) {
        self.update(current);
        if self.active.map(|(ticket, _)| ticket) != Some(t) {
            return;
        }
        self.rail.enabled = false;
        self.machine.disable();
        self.active = None;
        self.binding = None;
        self.status = Status::Unsupported;
        self.bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation_context::{Scope, TabKey};
    fn live() -> VisibleSplit {
        let scope = Scope::normal(3, 0, 2, false, true).unwrap();
        VisibleSplit {
            panes: [2, 5].map(|tab| Document {
                tab: TabKey { scope, tab },
                view: 1,
                navigation: 7,
            }),
            focused: 0,
        }
    }
    fn set(r: &str, enabled: bool) -> Command {
        Command::Set {
            revision: r.into(),
            enabled,
        }
    }
    fn align(r: &str) -> Command {
        Command::Align { revision: r.into() }
    }
    fn enabled() -> (Control, VisibleSplit) {
        let mut c = Control::default();
        let p = live();
        c.update(Some(p));
        assert_eq!(c.state().status, Status::Off);
        let rev = c.state().revision;
        assert_eq!(
            c.command(Sender::Toolbar, Some(p), set(&rev, true)),
            Action::Changed
        );
        assert_eq!(c.state().status, Status::On);
        (c, p)
    }
    #[test]
    fn cannot_request_enable_from_page_forged_epoch_or_old_same_pair_after_hide() {
        let mut c = Control::default();
        let p = live();
        c.update(Some(p));
        let r = c.state().revision;
        assert_eq!(
            c.command(Sender::Other, Some(p), set(&r, true)),
            Action::Ignore
        );
        assert_eq!(
            c.command(Sender::Toolbar, Some(p), set("bad", true)),
            Action::Ignore
        );
        c.update(None);
        c.update(Some(p));
        assert_ne!(c.state().revision, r);
        assert_eq!(
            c.command(Sender::Toolbar, Some(p), set(&r, true)),
            Action::Ignore
        );
        assert_eq!(c.state().status, Status::Off);
    }
    #[test]
    fn explicit_align_is_one_use_and_source_is_current_native_focus_not_toolbar_input() {
        let (mut c, mut p) = enabled();
        let r = c.state().revision;
        p.focused = 1;
        c.update(Some(p));
        assert_eq!(
            c.command(Sender::Toolbar, Some(p), align(&r)),
            Action::Ignore
        );
        assert_eq!(c.state().status, Status::On);
        let r = c.state().revision;
        assert!(matches!(
            c.command(Sender::Toolbar, Some(p), align(&r)),
            Action::Capture { source: 1, .. }
        ));
        assert_eq!(
            c.command(Sender::Toolbar, Some(p), align(&r)),
            Action::Ignore
        );
    }
    #[test]
    fn focus_change_before_result_invalidates_source_even_when_both_documents_unchanged() {
        let (mut c, mut p) = enabled();
        let r = c.state().revision;
        let Action::Capture { ticket, source } = c.command(Sender::Toolbar, Some(p), align(&r))
        else {
            panic!("no capture")
        };
        let src = Outline {
            ticket,
            document: p.panes[source],
            labels: &["A"],
            current: Some(0),
        };
        let dst = Outline {
            ticket,
            document: p.panes[1 - source],
            labels: &["A"],
            current: None,
        };
        p.focused = 1;
        assert_eq!(c.finish(Some(p), ticket, src, dst), Resolution::Ignore);
    }
    #[test]
    fn stale_document_missing_unique_heading_and_disabled_state_update_toolbar() {
        let (mut c, p) = enabled();
        let r = c.state().revision;
        let Action::Capture { ticket, source } = c.command(Sender::Toolbar, Some(p), align(&r))
        else {
            panic!("no capture")
        };
        assert_eq!(
            c.finish(
                Some(p),
                ticket,
                Outline {
                    ticket,
                    document: p.panes[source],
                    labels: &["x"],
                    current: Some(0)
                },
                Outline {
                    ticket,
                    document: p.panes[1 - source],
                    labels: &["y"],
                    current: None
                }
            ),
            Resolution::Stopped(Stop::NoMatch)
        );
        assert_eq!(c.state().status, Status::Missing);
        let mut q = p;
        q.panes[1].navigation += 1;
        assert_eq!(
            c.command(Sender::Toolbar, Some(q), set(&c.state().revision, true)),
            Action::Ignore
        );
        assert_eq!(c.state().status, Status::Off);
        c.update(None);
        assert_eq!(c.state().status, Status::Unavailable);
    }
    #[test]
    fn foreign_timeout_cannot_cancel_latest_capture() {
        let (mut c, p) = enabled();
        let r = c.state().revision;
        let Action::Capture { ticket: t, .. } = c.command(Sender::Toolbar, Some(p), align(&r))
        else {
            panic!()
        };
        let r = c.state().revision;
        let Action::Capture { ticket: u, .. } = c.command(Sender::Toolbar, Some(p), align(&r))
        else {
            panic!()
        };
        c.failed(Some(p), t);
        assert_eq!(c.state().status, Status::On);
        c.failed(Some(p), u);
        assert_eq!(c.state().status, Status::Unsupported);
    }
    fn plan(c: &mut Control, p: VisibleSplit) -> Ticket {
        let r = c.state().revision;
        let Action::Capture { ticket: t, source } = c.command(Sender::Toolbar, Some(p), align(&r))
        else {
            panic!()
        };
        let src = Outline {
            ticket: t,
            document: p.panes[source],
            labels: &["A"],
            current: Some(0),
        };
        let dst = Outline {
            ticket: t,
            document: p.panes[1 - source],
            labels: &["A"],
            current: None,
        };
        assert!(matches!(
            c.finish(Some(p), t, src, dst),
            Resolution::Scroll { .. }
        ));
        t
    }
    #[test]
    fn actuation_is_bound_to_latest_pair_one_use_and_real_target_acknowledgement() {
        let (mut c, p) = enabled();
        let old = plan(&mut c, p);
        let now = plan(&mut c, p);
        assert!(!c.take_scroll(Some(p), old));
        assert!(c.take_scroll(Some(p), now));
        assert!(!c.take_scroll(Some(p), now));
        c.applied(Some(p), old, false);
        assert_eq!(c.state().status, Status::On);
        c.applied(Some(p), now, false);
        assert_eq!(c.state().status, Status::Unsupported);
    }
    #[test]
    fn disabled_or_changed_focus_between_match_and_scroll_refuses_actuation() {
        let (mut c, mut p) = enabled();
        let old = plan(&mut c, p);
        p.focused = 1;
        assert!(!c.take_scroll(Some(p), old));
        let next = plan(&mut c, p);
        let r = c.state().revision;
        assert_eq!(
            c.command(Sender::Toolbar, Some(p), set(&r, false)),
            Action::Changed
        );
        assert!(!c.take_scroll(Some(p), next));
        assert_eq!(c.state().status, Status::Off);
    }
    #[test]
    fn malformed_hidden_or_duplicate_pair_never_advertises_control() {
        let mut c = Control::default();
        let p = live();
        for bad in [
            VisibleSplit { focused: 2, ..p },
            VisibleSplit {
                panes: [p.panes[0]; 2],
                ..p
            },
            VisibleSplit {
                panes: [
                    Document {
                        view: 0,
                        ..p.panes[0]
                    },
                    p.panes[1],
                ],
                ..p
            },
        ] {
            c.update(Some(bad));
            assert_eq!(c.state().status, Status::Unavailable);
        }
        c.update(Some(p));
        assert_eq!(c.state().status, Status::Off);
        for wire in [
            r#"{"kind":"align","revision":"9","source":1}"#,
            r#"{"kind":"set","revision":"2","enabled":"true"}"#,
            r#"{"kind":"open","revision":"9"}"#,
        ] {
            assert!(serde_json::from_str::<Command>(wire).is_err());
        }
    }
}
