//! Ephemeral cursor for one tab/controller. It does not allocate history IDs or
//! interpret WebView events. The caller owns the history tree and correlates
//! verified top-level native events before passing them to this state machine.
//!
//! URLs at this boundary must already be safe, canonical HTTP(S) URLs.
//! Native sequence numbers must be unique and increasing per controller; a
//! redirect reuses the sequence of its initial start. Use locally allocated
//! sequences if the native runtime does not guarantee numeric ordering.
//!
//! This cursor tracks a contiguous, proven suffix of the LiteRust URL stacks.
//! The caller must use issue before changing any URL stack, and break_chain
//! before applying any unobserved changes (internal page, SPA, legacy restore,
//! unexpected stack mutation). It must never recover a slot by URL alone.

const MAX_BACK: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    pub generation: u64,
    pub epoch: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    New,
    Back,
    Forward,
    Reload,
    Restore,
    Revisit(u64),
}

/// Only the authoritative history store may allocate IDs or confirm an existing
/// ID still has this exact URL. For Reuse it must return that ID, or None.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Commit<'a> {
    Create { parent: Option<u64>, url: &'a str },
    Reuse { id: u64, url: &'a str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Foreign epoch, generation, stale or duplicate completion.
    Ignored,
    /// Current event, but insufficient evidence to record/retain identity.
    Untracked,
    Created(u64),
    Reused(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Visit {
    id: u64,
    url: String,
}

#[derive(Debug)]
struct Issued {
    kind: Intent,
    target: String,
    native_new_document: bool,
}

#[derive(Debug)]
struct Flight {
    sequence: u64,
    issued: Option<Issued>,
    last_url: String,
    redirected: bool,
}

#[derive(Debug)]
pub struct Cursor {
    scope: Scope,
    latest_sequence: Option<u64>,
    current: Option<Visit>,
    back: Vec<Visit>,
    forward: Vec<Visit>,
    issued: Option<Issued>,
    flight: Option<Flight>,
    // Completion of one navigation does not prove all overlapping requests have
    // started. Once attribution is ambiguous, the adapter must explicitly
    // establish quiescence or bind a new controller before rearming.
    quarantined: bool,
}

impl Cursor {
    pub fn new(scope: Scope) -> Self {
        Self {
            scope,
            latest_sequence: None,
            current: None,
            back: Vec::new(),
            forward: Vec::new(),
            issued: None,
            flight: None,
            quarantined: false,
        }
    }

    pub fn current_id(&self) -> Option<u64> {
        // Never expose a provisional/unknown document as a verified current one.
        if self.issued.is_some() || self.flight.is_some() || self.quarantined {
            return None;
        }
        self.current.as_ref().map(|v| v.id)
    }

    pub fn pending(&self) -> bool {
        self.issued.is_some() || self.flight.is_some() || self.quarantined
    }

    fn lose_path(&mut self) {
        self.current = None;
        self.back.clear();
        self.forward.clear();
    }

    /// Abandon all URL/visit correspondence. An unresolved operation stays
    /// quarantined until the adapter can prove quiescence or replace the view.
    pub fn break_chain(&mut self) {
        self.quarantined |= self.issued.is_some() || self.flight.is_some();
        self.issued = None;
        self.flight = None;
        self.lose_path();
    }

    /// Clear / disable / enable / generation replacement. Every queued event
    /// must carry its originating scope, never the scope at dispatch time.
    pub fn invalidate(&mut self, scope: Scope) {
        if self.scope.generation != scope.generation {
            *self = Self::new(scope);
            return;
        }
        self.break_chain();
        self.scope = scope;
        // Keep the sequence watermark throughout the lifetime of a controller.
    }

    /// ONLY call when the native adapter has positive evidence that all previous
    /// issued requests have either finished or cannot start (or owns a fresh
    /// controller). The latest completion or a timer alone is not such proof.
    /// This never restores discarded slots.
    pub fn confirm_idle(&mut self, scope: Scope) {
        if scope == self.scope && self.pending() {
            self.break_chain();
            self.quarantined = false;
        }
    }

    /// Record one provisional intent before the shell changes stacks or requests
    /// navigation. A later overlapping issue cannot replace the first intent.
    pub fn issue(&mut self, scope: Scope, kind: Intent, target: &str) {
        if scope != self.scope {
            return;
        }
        if self.pending() {
            self.break_chain();
            self.quarantined = true;
            return;
        }
        self.issued = Some(Issued {
            kind,
            target: target.to_owned(),
            native_new_document: false,
        });
    }

    /// Opt-in for a genuinely identified native new-document transition with a
    /// verified previous document. If that document has no tracked visit ID
    /// (e.g. restored legacy session), begin a root rather than reconstruct it.
    /// NOT for unknown HistoryChanged/SourceChanged, native back/forward,
    /// internal HTML, reload, or inferred URL equality. An overlap cannot
    /// invent a source.
    pub fn observed_started(&mut self, scope: Scope, sequence: u64, target: &str) {
        if scope == self.scope && self.latest_sequence.is_none_or(|last| sequence > last) {
            if self.pending() {
                // The adapter identified a native-initiated operation, not a
                // response to the outstanding command.
                self.break_chain();
            } else {
                self.issued = Some(Issued {
                    kind: Intent::New,
                    target: target.to_owned(),
                    native_new_document: true,
                });
            }
        }
        self.started(scope, sequence, target, false);
    }

    /// Process an evidenced top-level native starting callback. A redirect is
    /// a continuation of the same sequence, never another visit.
    pub fn started(&mut self, scope: Scope, sequence: u64, url: &str, redirected: bool) {
        if scope != self.scope {
            return;
        }
        if let Some(flight) = self.flight.as_mut().filter(|f| f.sequence == sequence) {
            if redirected {
                flight.last_url = url.to_owned();
                flight.redirected = true;
            } else {
                // Duplicate/non-redirect start for a live sequence is not a
                // second proven transition.
                self.break_chain();
            }
            return;
        }
        if self.latest_sequence.is_some_and(|last| sequence <= last) {
            return;
        }
        if self.flight.is_some() {
            self.break_chain();
            self.quarantined = true;
        }
        self.latest_sequence = Some(sequence);
        let issued = self.issued.take();
        if issued
            .as_ref()
            .is_some_and(|i| redirected || i.target != url)
        {
            // A different native Start does not establish that the outstanding
            // unmatched command has been cancelled or cannot start later.
            self.quarantined = true;
        }
        let issued = issued.filter(|_| !self.quarantined);
        if issued.is_none() {
            self.lose_path();
        }
        self.flight = Some(Flight {
            sequence,
            issued,
            last_url: url.to_owned(),
            redirected,
        });
    }

    fn push_back(&mut self) {
        if let Some(visit) = self.current.take() {
            self.back.push(visit);
            if self.back.len() > MAX_BACK {
                self.back.remove(0);
            }
        }
    }

    /// Consume the matching latest completion. The source must be the verified
    /// final native source, not an address-bar value or a DOM-provided string.
    /// No callback is invoked on failure/ambiguity/foreign events.
    pub fn completed(
        &mut self,
        scope: Scope,
        sequence: u64,
        source: &str,
        success: bool,
        commit: impl FnOnce(Commit<'_>) -> Option<u64>,
    ) -> Outcome {
        if scope != self.scope || self.flight.as_ref().is_none_or(|f| f.sequence != sequence) {
            return Outcome::Ignored;
        }
        let flight = self.flight.take().expect("matching flight");
        let Some(issued) = flight
            .issued
            .filter(|_| success && !self.quarantined && source == flight.last_url)
        else {
            self.lose_path();
            return Outcome::Untracked;
        };
        let unchanged = !flight.redirected && issued.target == source;
        let known = match issued.kind {
            Intent::Restore => {
                self.lose_path();
                return Outcome::Untracked;
            }
            Intent::Reload | Intent::New
                if !issued.native_new_document
                    && unchanged
                    && self.current.as_ref().is_some_and(|v| v.url == source) =>
            {
                self.current.as_ref().map(|v| v.id)
            }
            Intent::Back if unchanged => self.back.last().filter(|v| v.url == source).map(|v| v.id),
            Intent::Forward if unchanged => self
                .forward
                .last()
                .filter(|v| v.url == source)
                .map(|v| v.id),
            Intent::Revisit(id) if unchanged => Some(id),
            _ => None,
        };

        if let Some(id) = known {
            if commit(Commit::Reuse { id, url: source }) != Some(id) {
                self.lose_path();
                return Outcome::Untracked;
            }
            match issued.kind {
                Intent::Back => {
                    if let Some(previous) = self.current.take() {
                        self.forward.push(previous);
                    }
                    self.back.pop();
                }
                Intent::Forward => {
                    self.push_back();
                    self.forward.pop();
                }
                Intent::Revisit(_) => {
                    if self
                        .current
                        .as_ref()
                        .is_some_and(|v| v.url == source && v.id != id)
                    {
                        // A different historical occurrence at the same URL
                        // changes the anchor but the shell does not push a slot.
                        self.lose_path();
                    } else if self.current.as_ref().is_some_and(|v| v.url != source) {
                        self.push_back();
                        self.forward.clear();
                    }
                }
                _ => {}
            }
            self.current = Some(Visit {
                id,
                url: source.to_owned(),
            });
            return Outcome::Reused(id);
        }

        if matches!(issued.kind, Intent::Reload | Intent::Revisit(_)) {
            // Unknown reload or redirected historical revisit is not a verified
            // visit to that selected occurrence.
            self.lose_path();
            return Outcome::Untracked;
        }
        let parent = if issued.kind == Intent::New {
            self.current.as_ref().map(|v| v.id)
        } else {
            // Missing or redirected linear-history slots cannot be resolved by
            // scanning historic URLs; begin a new independent segment.
            None
        };
        let Some(id) = commit(Commit::Create {
            parent,
            url: source,
        }) else {
            self.lose_path();
            return Outcome::Untracked;
        };
        if issued.kind == Intent::New {
            let same_native_address = issued.native_new_document
                && self.current.as_ref().is_some_and(|v| v.url == source);
            if !same_native_address {
                self.push_back();
                self.forward.clear();
            }
            // New document, same address: a new visit ID, but the shell's
            // canonical URL stack did not push or clear either slot vector.
        } else {
            self.lose_path();
        }
        self.current = Some(Visit {
            id,
            url: source.to_owned(),
        });
        Outcome::Created(id)
    }
}
// Unit tests specify the intended pure protocol before its implementation.
#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "https://example.test/a";
    const B: &str = "https://example.test/b";
    const C: &str = "https://example.test/c";
    const REDIRECT: &str = "https://example.test/redirect";
    const S: Scope = Scope {
        generation: 1,
        epoch: 1,
    };
    const N: Scope = Scope {
        generation: 2,
        epoch: 1,
    };
    const T: Scope = Scope {
        generation: 1,
        epoch: 2,
    };

    #[derive(Default)]
    struct Fixture {
        nodes: Vec<(Option<u64>, String)>,
    }

    impl Fixture {
        fn step(&mut self, action: Commit<'_>) -> Option<u64> {
            match action {
                Commit::Create { parent, url } => {
                    self.nodes.push((parent, url.to_owned()));
                    Some(self.nodes.len() as u64)
                }
                Commit::Reuse { id, url } => self
                    .nodes
                    .get(id.checked_sub(1)? as usize)
                    .filter(|(_, existing)| existing == url)
                    .map(|_| id),
            }
        }

        fn run(
            &mut self,
            cursor: &mut Cursor,
            scope: Scope,
            nav: u64,
            intent: Intent,
            url: &str,
        ) -> Outcome {
            cursor.issue(scope, intent, url);
            cursor.started(scope, nav, url, false);
            cursor.completed(scope, nav, url, true, |action| self.step(action))
        }
    }

    #[test]
    fn real_back_then_new_destination_preserves_first_branch() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        assert_eq!(f.run(&mut c, S, 1, Intent::New, A), Outcome::Created(1));
        assert_eq!(f.run(&mut c, S, 2, Intent::New, B), Outcome::Created(2));
        assert_eq!(f.run(&mut c, S, 3, Intent::Back, A), Outcome::Reused(1));
        assert_eq!(f.run(&mut c, S, 4, Intent::Forward, B), Outcome::Reused(2));
        assert_eq!(f.run(&mut c, S, 5, Intent::Back, A), Outcome::Reused(1));
        assert_eq!(f.run(&mut c, S, 6, Intent::New, C), Outcome::Created(3));
        assert_eq!(
            f.nodes,
            vec![(None, A.into()), (Some(1), B.into()), (Some(1), C.into())]
        );
    }

    #[test]
    fn repeated_url_in_different_slots_is_not_a_lookup_key() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        assert_eq!(f.run(&mut c, S, 3, Intent::New, A), Outcome::Created(3));
        assert_eq!(f.run(&mut c, S, 4, Intent::Back, B), Outcome::Reused(2));
        assert_eq!(f.run(&mut c, S, 5, Intent::Back, A), Outcome::Reused(1));
        assert_eq!(f.run(&mut c, S, 6, Intent::Forward, B), Outcome::Reused(2));
        assert_eq!(f.run(&mut c, S, 7, Intent::Forward, A), Outcome::Reused(3));
    }

    #[test]
    fn reload_and_canonically_equal_new_target_do_not_fabricate_new_branch() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        assert_eq!(f.run(&mut c, S, 3, Intent::Reload, B), Outcome::Reused(2));
        assert_eq!(f.run(&mut c, S, 4, Intent::New, B), Outcome::Reused(2));
        assert_eq!(f.run(&mut c, S, 5, Intent::Back, A), Outcome::Reused(1));
        assert_eq!(f.nodes.len(), 2);
    }

    #[test]
    fn two_commands_same_target_before_start_are_ambiguous() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.issue(S, Intent::New, B);
        c.issue(S, Intent::New, B);
        c.started(S, 2, B, false);
        c.started(S, 3, B, false);
        assert_eq!(c.completed(S, 2, B, true, |a| f.step(a)), Outcome::Ignored);
        assert_eq!(
            c.completed(S, 3, B, true, |a| f.step(a)),
            Outcome::Untracked
        );
        c.confirm_idle(S);
        assert_eq!(f.run(&mut c, S, 4, Intent::New, C), Outcome::Created(2));
        assert_eq!(f.nodes[1].0, None);
    }

    #[test]
    fn same_target_overlap_after_start_cannot_reuse_the_wrong_slot() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        c.issue(S, Intent::Back, A);
        c.started(S, 3, A, false);
        c.issue(S, Intent::New, A);
        assert_eq!(c.completed(S, 3, A, true, |a| f.step(a)), Outcome::Ignored);
        c.started(S, 4, A, false);
        assert_eq!(
            c.completed(S, 4, A, true, |a| f.step(a)),
            Outcome::Untracked
        );
        assert_eq!(f.nodes.len(), 2);
    }

    #[test]
    fn redirect_only_records_confirmed_final_url_and_not_a_phantom_intermediate() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.issue(S, Intent::New, REDIRECT);
        c.started(S, 2, REDIRECT, false);
        c.started(S, 2, B, true);
        assert_eq!(
            c.completed(S, 2, B, true, |a| f.step(a)),
            Outcome::Created(2)
        );
        assert_eq!(f.nodes, vec![(None, A.into()), (Some(1), B.into())]);
    }

    #[test]
    fn redirect_during_back_is_never_reused_as_old_document() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        c.issue(S, Intent::Back, A);
        c.started(S, 3, A, false);
        c.started(S, 3, C, true);
        assert_eq!(
            c.completed(S, 3, C, true, |a| f.step(a)),
            Outcome::Created(3)
        );
        assert_eq!(f.nodes[2], (None, C.into()));
    }

    #[test]
    fn failed_or_mismatched_completion_never_commits() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.issue(S, Intent::New, B);
        c.started(S, 2, B, false);
        assert_eq!(
            c.completed(S, 2, B, false, |_| panic!("failed navigation committed")),
            Outcome::Untracked
        );
        c.issue(S, Intent::New, B);
        c.started(S, 3, B, false);
        assert_eq!(
            c.completed(S, 3, C, true, |_| panic!("mismatched source committed")),
            Outcome::Untracked
        );
        assert_eq!(f.run(&mut c, S, 4, Intent::New, C), Outcome::Created(2));
        assert_eq!(f.nodes[1].0, None);
    }

    #[test]
    fn invalidation_disallows_old_started_and_completed_even_with_same_url() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.issue(S, Intent::New, B);
        c.started(S, 2, B, false);
        c.invalidate(T);
        c.started(S, 3, B, false);
        assert_eq!(
            c.completed(S, 2, B, true, |_| panic!("old epoch committed")),
            Outcome::Ignored
        );
        c.started(T, 2, B, false);
        assert_eq!(
            c.completed(T, 2, B, true, |_| panic!("epoch has no intent")),
            Outcome::Ignored
        );
        c.confirm_idle(T);
        assert_eq!(f.run(&mut c, T, 4, Intent::New, C), Outcome::Created(2));
        assert_eq!(f.nodes[1].0, None);
    }

    #[test]
    fn invalidation_drops_identity_on_controller_generation_change() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.invalidate(N);
        assert_eq!(f.run(&mut c, N, 1, Intent::Restore, A), Outcome::Untracked);
        assert_eq!(f.run(&mut c, N, 2, Intent::New, B), Outcome::Created(2));
        assert_eq!(f.nodes[1].0, None);
        assert_eq!(
            c.completed(S, 2, B, true, |_| panic!("old controller")),
            Outcome::Ignored
        );
    }

    #[test]
    fn explicit_revisit_requires_existing_identifier_matching_exact_url() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        assert_eq!(
            f.run(&mut c, S, 3, Intent::Revisit(1), A),
            Outcome::Reused(1)
        );
        assert_eq!(f.run(&mut c, S, 4, Intent::New, C), Outcome::Created(3));
        assert_eq!(f.nodes[2].0, Some(1));
        assert_eq!(
            f.run(&mut c, S, 5, Intent::Revisit(1), B),
            Outcome::Untracked
        );
        assert_eq!(
            f.run(&mut c, S, 6, Intent::Revisit(99), A),
            Outcome::Untracked
        );
        assert_eq!(f.nodes.len(), 3);
    }

    #[test]
    fn unknown_and_same_document_changes_break_the_chain_without_guessing() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.break_chain();
        c.started(S, 2, A, false);
        assert_eq!(
            c.completed(S, 2, A, true, |_| panic!("unowned navigation")),
            Outcome::Untracked
        );
        assert_eq!(f.run(&mut c, S, 3, Intent::New, B), Outcome::Created(2));
        assert_eq!(f.nodes[1].0, None);
    }

    #[test]
    fn independent_tabs_do_not_share_ids_even_with_equal_urls() {
        let mut c = Cursor::new(S);
        let mut other = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut other, S, 1, Intent::New, A);
        assert_eq!(f.run(&mut c, S, 2, Intent::New, B), Outcome::Created(3));
        assert_eq!(f.run(&mut other, S, 2, Intent::New, C), Outcome::Created(4));
        assert_eq!(
            f.nodes,
            vec![
                (None, A.into()),
                (None, A.into()),
                (Some(1), B.into()),
                (Some(2), C.into())
            ]
        );
    }

    #[test]
    fn quarantine_persists_until_adapter_proves_idle_or_recreates_controller() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.issue(S, Intent::New, B);
        c.issue(S, Intent::New, C);
        c.started(S, 2, C, false);
        assert_eq!(
            c.completed(S, 2, C, true, |_| panic!("ambiguous")),
            Outcome::Untracked
        );
        // Completion of the latest known request does not prove that an earlier
        // issued request has started or been cancelled.
        assert_eq!(f.run(&mut c, S, 3, Intent::New, B), Outcome::Untracked);
        c.confirm_idle(S);
        assert_eq!(f.run(&mut c, S, 4, Intent::New, C), Outcome::Created(2));
        assert_eq!(f.nodes[1].0, None);
    }

    #[test]
    fn observed_new_document_can_attach_to_a_verified_source() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.observed_started(S, 2, B);
        assert_eq!(
            c.completed(S, 2, B, true, |a| f.step(a)),
            Outcome::Created(2)
        );
        assert_eq!(f.nodes[1], (Some(1), B.into()));
        assert_eq!(f.run(&mut c, S, 3, Intent::Back, A), Outcome::Reused(1));
    }

    #[test]
    fn stale_start_sequence_never_steals_later_intent() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 11, Intent::New, A);
        c.issue(S, Intent::New, A);
        c.started(S, 11, A, false);
        assert_eq!(
            c.completed(S, 11, A, true, |_| panic!("replayed event")),
            Outcome::Ignored
        );
        c.started(S, 12, A, false);
        assert_eq!(
            c.completed(S, 12, A, true, |a| f.step(a)),
            Outcome::Reused(1)
        );
    }
    #[test]
    fn incompatible_native_start_does_not_release_unstarted_command() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.issue(S, Intent::New, B);
        c.started(S, 2, C, false);
        assert_eq!(
            c.completed(S, 2, C, true, |_| panic!("wrong request")),
            Outcome::Untracked
        );
        assert_eq!(f.run(&mut c, S, 3, Intent::New, B), Outcome::Untracked);
        c.confirm_idle(S);
        assert_eq!(f.run(&mut c, S, 4, Intent::New, C), Outcome::Created(2));
        assert_eq!(f.nodes[1].0, None);
    }

    #[test]
    fn proven_native_initiated_start_must_not_steal_pending_equal_target() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        c.issue(S, Intent::New, B);
        c.observed_started(S, 2, B);
        assert_eq!(
            c.completed(S, 2, B, true, |_| panic!("ownership ambiguous")),
            Outcome::Untracked
        );
    }

    #[test]
    fn back_redirects_that_return_to_expected_address_do_not_reuse_identity() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        c.issue(S, Intent::Back, A);
        c.started(S, 3, A, false);
        c.started(S, 3, C, true);
        c.started(S, 3, A, true);
        assert_eq!(
            c.completed(S, 3, A, true, |a| f.step(a)),
            Outcome::Created(3)
        );
        assert_eq!(f.nodes[2], (None, A.into()));
    }

    #[test]
    fn idle_confirmation_does_not_destroy_already_verified_slots() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        c.confirm_idle(S);
        assert_eq!(c.current_id(), Some(2));
        assert_eq!(f.run(&mut c, S, 3, Intent::Back, A), Outcome::Reused(1));
    }
    #[test]
    fn verified_native_links_after_restore_start_an_independent_tree() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        assert_eq!(f.run(&mut c, S, 1, Intent::Restore, A), Outcome::Untracked);
        c.observed_started(S, 2, B);
        assert_eq!(
            c.completed(S, 2, B, true, |a| f.step(a)),
            Outcome::Created(1)
        );
        c.observed_started(S, 3, C);
        assert_eq!(
            c.completed(S, 3, C, true, |a| f.step(a)),
            Outcome::Created(2)
        );
        assert_eq!(f.nodes, vec![(None, B.into()), (Some(1), C.into())]);
        assert_eq!(f.run(&mut c, S, 4, Intent::Back, B), Outcome::Reused(1));
    }

    #[test]
    fn confirmed_same_url_new_document_is_distinct_without_a_phantom_back_slot() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        c.observed_started(S, 3, B);
        assert_eq!(
            c.completed(S, 3, B, true, |a| f.step(a)),
            Outcome::Created(3)
        );
        assert_eq!(
            f.nodes,
            vec![(None, A.into()), (Some(1), B.into()), (Some(2), B.into())]
        );
        // The shell URL stack's top is A, not B1 (equal URL is a no-op).
        assert_eq!(f.run(&mut c, S, 4, Intent::Back, A), Outcome::Reused(1));
        assert_eq!(f.run(&mut c, S, 5, Intent::Forward, B), Outcome::Reused(3));
    }

    #[test]
    fn observed_same_url_new_document_does_not_drop_existing_forward_slots() {
        let mut c = Cursor::new(S);
        let mut f = Fixture::default();
        f.run(&mut c, S, 1, Intent::New, A);
        f.run(&mut c, S, 2, Intent::New, B);
        f.run(&mut c, S, 3, Intent::New, C);
        assert_eq!(f.run(&mut c, S, 4, Intent::Back, B), Outcome::Reused(2));
        c.observed_started(S, 5, B);
        assert_eq!(
            c.completed(S, 5, B, true, |a| f.step(a)),
            Outcome::Created(4)
        );
        assert_eq!(f.run(&mut c, S, 6, Intent::Forward, C), Outcome::Reused(3));
        assert_eq!(f.run(&mut c, S, 7, Intent::Back, B), Outcome::Reused(4));
    }
}
