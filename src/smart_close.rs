//! Single-tab smart-close policy. Transient per-window state; no web content or settings.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Document {
    pub window: u64,
    pub workspace: u32,
    pub tab: u64,
    /// WebView generation and navigation serial; None for a non-live tab.
    pub view: Option<(u64, u64)>,
    /// Host bumps on context switches, including away and back.
    pub context_epoch: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    OneTab,
    AlsoWindow,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Guards {
    pub download: bool,
    pub print: bool,
    pub office: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub document: Document,
    pub scope: Scope,
    pub guards: Guards,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    document: Document,
    serial: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Only when the host verifies no live WebView and no toolbar-side draft.
    HostClean,
    Edited,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Keep,
    CloseThisTab,
}

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Outcome {
    Probe(Ticket),
    Prompt(Ticket, Form),
    CloseSingle(Document),
    Kept,
    Blocked(Guards),
    ReviewWindow,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Probe,
    Prompt,
}

/// Keep one controller for the entire lifetime of one Browser. Do not reset its
/// serial on tab/workspace switches. Never persist or log prompts or results.
#[derive(Default)]
pub struct Controller {
    next: u64,
    pending: Option<(Ticket, Phase)>,
}

impl Ticket {
    /// Encode as a decimal string across JS IPC, not a JS number.
    pub fn serial(self) -> u64 {
        self.serial
    }
}

impl Target {
    fn stop(self) -> Option<Outcome> {
        if self.guards != Guards::default() {
            Some(Outcome::Blocked(self.guards))
        } else if self.scope == Scope::AlsoWindow {
            // Not an approval: keep all tabs until a separate window flow exists.
            Some(Outcome::ReviewWindow)
        } else {
            None
        }
    }
}

impl Controller {
    /// Starting a new user action cancels the old one, even if the new action blocks.
    pub fn begin(&mut self, target: Target) -> Outcome {
        self.invalidate();
        if let Some(stop) = target.stop() {
            return stop;
        }
        let Some(serial) = self.next.checked_add(1) else {
            return Outcome::Stale;
        };
        self.next = serial;
        let ticket = Ticket {
            document: target.document,
            serial,
        };
        self.pending = Some((ticket, Phase::Probe));
        Outcome::Probe(ticket)
    }

    /// Consume *only* the matching stage. A callback for an older request or a
    /// duplicate for an earlier stage must not clear the currently displayed warning.
    fn claim(&mut self, ticket: Ticket, phase: Phase, now: Option<Target>) -> Result<(), Outcome> {
        if self.pending != Some((ticket, phase)) {
            return Err(Outcome::Stale);
        }
        self.invalidate();
        let target = now
            .filter(|t| t.document == ticket.document)
            .ok_or(Outcome::Stale)?;
        match target.stop() {
            Some(stop) => Err(stop),
            None => Ok(()),
        }
    }

    /// Failed, malformed and expired web probes are Unknown, never HostClean.
    /// The host performs CloseSingle immediately on its UI thread, exactly once,
    /// via ID (never by stored index); it must not queue a generic CloseTab command.
    pub fn assessed(&mut self, ticket: Ticket, now: Option<Target>, form: Form) -> Outcome {
        if let Err(stop) = self.claim(ticket, Phase::Probe, now) {
            return stop;
        }
        let risk = match form {
            Form::HostClean if ticket.document.view.is_none() => {
                return Outcome::CloseSingle(ticket.document);
            }
            Form::HostClean | Form::Unknown => Form::Unknown,
            Form::Edited => Form::Edited,
        };
        self.pending = Some((ticket, Phase::Prompt));
        Outcome::Prompt(ticket, risk)
    }

    /// `now` comes from the host's current state, never the prompting toolbar.
    pub fn decide(&mut self, ticket: Ticket, now: Option<Target>, choice: Choice) -> Outcome {
        if let Err(stop) = self.claim(ticket, Phase::Prompt, now) {
            return stop;
        }
        match choice {
            Choice::Keep => Outcome::Kept,
            Choice::CloseThisTab => Outcome::CloseSingle(ticket.document),
        }
    }

    /// Drop in-flight state on scope/focus change, navigation, dismiss, or close.
    pub fn invalidate(&mut self) {
        self.pending = None;
    }

    /// Lookup only on the controller belonging to the authenticated toolbar sender.
    /// Echo the *presented window instance* too, not the currently focused window.
    pub fn pending_ui_ticket(&self, window: u64, serial: u64) -> Option<Ticket> {
        let (ticket, phase) = self.pending?;
        (phase == Phase::Prompt && ticket.document.window == window && ticket.serial == serial)
            .then_some(ticket)
    }
}

impl Form {
    /// The web has no representation of HostClean. Match one small JSON token;
    /// no deserialization, allocation, field access, logging, or persistence.
    pub fn from_web_reply(reply: &str) -> Self {
        if reply.as_bytes() == br#""edited""# {
            Self::Edited
        } else {
            Self::Unknown
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target {
            document: Document {
                window: 42,
                workspace: 7,
                tab: 88,
                view: Some((13, 3)),
                context_epoch: 9,
            },
            scope: Scope::OneTab,
            guards: Guards::default(),
        }
    }
    fn probe(c: &mut Controller, t: Target) -> Ticket {
        let Outcome::Probe(ticket) = c.begin(t) else {
            panic!("expected a fresh single-tab assessment");
        };
        ticket
    }
    fn prompt(c: &mut Controller, t: Target, form: Form) -> Ticket {
        let ticket = probe(c, t);
        assert_eq!(
            c.assessed(ticket, Some(t), form),
            Outcome::Prompt(ticket, form)
        );
        ticket
    }
    fn changed_targets() -> Vec<Target> {
        let t = target();
        [
            Document {
                window: 43,
                ..t.document
            },
            Document {
                workspace: 0,
                ..t.document
            },
            Document {
                tab: 89,
                ..t.document
            },
            Document {
                view: Some((14, 3)),
                ..t.document
            },
            Document {
                view: Some((13, 4)),
                ..t.document
            },
            Document {
                view: None,
                ..t.document
            },
            Document {
                context_epoch: 11,
                ..t.document
            },
        ]
        .into_iter()
        .map(|document| Target { document, ..t })
        .collect()
    }

    #[test]
    fn host_clean_is_single_use_and_bound_to_original_document() {
        let (mut c, mut t) = (Controller::default(), target());
        t.document.view = None;
        let ticket = probe(&mut c, t);
        assert_eq!(
            c.assessed(ticket, Some(t), Form::HostClean),
            Outcome::CloseSingle(t.document)
        );
        assert_eq!(c.assessed(ticket, Some(t), Form::HostClean), Outcome::Stale);
        assert_eq!(
            c.decide(ticket, Some(t), Choice::CloseThisTab),
            Outcome::Stale
        );
    }
    #[test]
    fn dirty_and_unknown_require_current_explicit_consent_then_consume_it() {
        for form in [Form::Edited, Form::Unknown] {
            let (mut c, t) = (Controller::default(), target());
            let ticket = prompt(&mut c, t, form);
            assert_eq!(
                c.decide(ticket, Some(t), Choice::CloseThisTab),
                Outcome::CloseSingle(t.document)
            );
            assert_eq!(
                c.decide(ticket, Some(t), Choice::CloseThisTab),
                Outcome::Stale
            );
        }
    }
    #[test]
    fn default_keep_and_explicit_dismissal_do_not_authorize_close() {
        let (mut c, t) = (Controller::default(), target());
        let ticket = prompt(&mut c, t, Form::Unknown);
        assert_eq!(c.decide(ticket, Some(t), Choice::Keep), Outcome::Kept);
        assert_eq!(
            c.decide(ticket, Some(t), Choice::CloseThisTab),
            Outcome::Stale
        );
        let later = prompt(&mut c, t, Form::Edited);
        c.invalidate();
        assert_eq!(
            c.decide(later, Some(t), Choice::CloseThisTab),
            Outcome::Stale
        );
    }
    #[test]
    fn superseded_probe_and_prompt_do_not_consume_the_current_request() {
        let (mut c, t) = (Controller::default(), target());
        let obsolete = probe(&mut c, t);
        let older = prompt(&mut c, t, Form::Edited);
        let active = probe(&mut c, t);
        assert_ne!(active, obsolete);
        assert_ne!(active, older);
        assert_eq!(
            c.assessed(obsolete, Some(t), Form::HostClean),
            Outcome::Stale
        );
        assert_eq!(
            c.decide(older, Some(t), Choice::CloseThisTab),
            Outcome::Stale
        );
        assert_eq!(
            c.assessed(active, Some(t), Form::Unknown),
            Outcome::Prompt(active, Form::Unknown)
        );
        assert_eq!(
            c.decide(active, Some(t), Choice::CloseThisTab),
            Outcome::CloseSingle(t.document)
        );
    }
    #[test]
    fn wrong_phase_does_not_upgrade_request_or_erase_warning() {
        let (mut c, t) = (Controller::default(), target());
        let ticket = probe(&mut c, t);
        assert_eq!(
            c.decide(ticket, Some(t), Choice::CloseThisTab),
            Outcome::Stale
        );
        assert_eq!(
            c.assessed(ticket, Some(t), Form::Unknown),
            Outcome::Prompt(ticket, Form::Unknown)
        );
        assert_eq!(c.assessed(ticket, Some(t), Form::HostClean), Outcome::Stale);
        assert_eq!(c.decide(ticket, Some(t), Choice::Keep), Outcome::Kept);
    }
    #[test]
    fn rebound_removed_or_switched_document_drops_probe_and_confirmation() {
        let t = target();
        for changed in changed_targets().into_iter().map(Some).chain([None]) {
            let mut c = Controller::default();
            let first = probe(&mut c, t);
            assert_eq!(c.assessed(first, changed, Form::HostClean), Outcome::Stale);
            assert_eq!(c.assessed(first, Some(t), Form::HostClean), Outcome::Stale);
            let second = prompt(&mut c, t, Form::Edited);
            assert_eq!(
                c.decide(second, changed, Choice::CloseThisTab),
                Outcome::Stale
            );
            assert_eq!(
                c.decide(second, Some(t), Choice::CloseThisTab),
                Outcome::Stale
            );
        }
    }
    #[test]
    fn hard_guards_dominate_on_begin_probe_and_confirmation_even_if_signal_is_clean() {
        let t = target();
        for bits in 1..8 {
            let guards = Guards {
                download: bits & 1 != 0,
                print: bits & 2 != 0,
                office: bits & 4 != 0,
            };
            let busy = Target { guards, ..t };
            let mut c = Controller::default();
            assert_eq!(c.begin(busy), Outcome::Blocked(guards));
            let first = probe(&mut c, t);
            assert_eq!(
                c.assessed(first, Some(busy), Form::HostClean),
                Outcome::Blocked(guards)
            );
            let second = prompt(&mut c, t, Form::Edited);
            assert_eq!(
                c.decide(second, Some(busy), Choice::CloseThisTab),
                Outcome::Blocked(guards)
            );
            assert_eq!(
                c.decide(second, Some(t), Choice::CloseThisTab),
                Outcome::Stale
            );
        }
    }
    #[test]
    fn a_single_tab_confirmation_is_not_a_window_or_parked_workspace_confirmation() {
        let (mut c, t) = (Controller::default(), target());
        let last = Target {
            scope: Scope::AlsoWindow,
            ..t
        };
        assert_eq!(c.begin(last), Outcome::ReviewWindow);
        let first = probe(&mut c, t);
        assert_eq!(
            c.assessed(first, Some(last), Form::HostClean),
            Outcome::ReviewWindow
        );
        let second = prompt(&mut c, t, Form::Unknown);
        assert_eq!(
            c.decide(second, Some(last), Choice::CloseThisTab),
            Outcome::ReviewWindow
        );
        assert_eq!(
            c.decide(second, Some(t), Choice::CloseThisTab),
            Outcome::Stale
        );
        let guards = Guards {
            office: true,
            ..Guards::default()
        };
        assert_eq!(c.begin(Target { guards, ..last }), Outcome::Blocked(guards));
    }
    #[test]
    fn ui_can_only_resolve_the_open_warning_of_its_own_window() {
        let (mut c, t) = (Controller::default(), target());
        let ticket = probe(&mut c, t);
        let serial = ticket.serial();
        assert_eq!(c.pending_ui_ticket(t.document.window, serial), None);
        assert_eq!(
            c.assessed(ticket, Some(t), Form::Edited),
            Outcome::Prompt(ticket, Form::Edited)
        );
        assert_eq!(c.pending_ui_ticket(t.document.window + 1, serial), None);
        assert_eq!(c.pending_ui_ticket(t.document.window, serial + 1), None);
        assert_eq!(c.pending_ui_ticket(t.document.window, serial), Some(ticket));
        assert_eq!(c.decide(ticket, Some(t), Choice::Keep), Outcome::Kept);
        assert_eq!(c.pending_ui_ticket(t.document.window, serial), None);
    }
    #[test]
    fn epoch_exhaustion_does_not_recycle_an_old_ticket() {
        let (mut c, t) = (
            Controller {
                next: u64::MAX - 1,
                ..Default::default()
            },
            target(),
        );
        let old = prompt(&mut c, t, Form::Unknown);
        assert_eq!(old.serial(), u64::MAX);
        assert_eq!(c.begin(t), Outcome::Stale);
        assert_eq!(c.decide(old, Some(t), Choice::CloseThisTab), Outcome::Stale);
    }
    #[test]
    fn even_a_misrouted_host_clean_signal_cannot_silently_drop_a_live_view() {
        let (mut c, t) = (Controller::default(), target());
        let ticket = probe(&mut c, t);
        assert_eq!(
            c.assessed(ticket, Some(t), Form::HostClean),
            Outcome::Prompt(ticket, Form::Unknown)
        );
        assert_eq!(c.decide(ticket, Some(t), Choice::Keep), Outcome::Kept);
    }
    #[test]
    fn web_reports_never_authorize_silent_close_or_carry_site_data() {
        assert_eq!(Form::from_web_reply(r#""edited""#), Form::Edited);
        for input in [
            "",
            "null",
            "false",
            "true",
            r#""unknown""#,
            r#""clean""#,
            r#"{"value":"secret"}"#,
            "42",
            "{}",
        ] {
            assert_eq!(Form::from_web_reply(input), Form::Unknown);
        }
    }
}
