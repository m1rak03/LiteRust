//! Live-only, per-window models for explicit link origins and heading sync.
//! Never persist these tokens or accept identity/gesture fields from a web page.

/// The window nonce and epoch are host-issued, never reused while callbacks can
/// arrive. Renew the epoch and drop all records at a privacy/history boundary,
/// workspace detachment, tab ID remapping, or session restoration. Workspace 0
/// is the default space. No identity is inferred from a URL or title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scope {
    window: u64,
    workspace: u32,
    epoch: u64,
}
impl Scope {
    pub fn normal(
        window: u64,
        workspace: u32,
        epoch: u64,
        private: bool,
        history_enabled: bool,
    ) -> Option<Self> {
        (!private && history_enabled).then_some(Self {
            window,
            workspace,
            epoch,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabKey {
    pub scope: Scope,
    pub tab: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Document {
    pub tab: TabKey,
    pub view: u64,
    pub navigation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkCause {
    TopLevelUserLink,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenedLink {
    source: Document,
    child: TabKey,
}

/// Call only after allocating the child in this scope. `at_event` is the
/// native-confirmed top-level *link* opener, not an arbitrary popup/script
/// or iframe. Validate again on the owning event loop before attaching.
pub fn opened_link(
    cause: LinkCause,
    at_event: Option<Document>,
    current: Option<Document>,
    child: TabKey,
) -> Option<OpenedLink> {
    let source = at_event?;
    (cause == LinkCause::TopLevelUserLink
        && current == Some(source)
        && source.valid()
        && child.tab != 0
        && source.tab != child
        && source.tab.scope == child.scope)
        .then_some(OpenedLink { source, child })
}

impl Document {
    fn valid(self) -> bool {
        self.tab.tab != 0 && self.view != 0 && self.navigation != 0
    }
}

/// Preview the open siblings of the selected child. Inputs come from the
/// owner's current bounded tab strip. Unknown and closed tabs are not members.
/// Applying an ordinary tab group remains an explicit, separately confirmed UI
/// operation; derive its runtime tab IDs again at that point.
pub fn related_tabs(selected: TabKey, live_tabs: &[(TabKey, Option<OpenedLink>)]) -> Vec<u64> {
    if live_tabs.len() > crate::storage::MAX_TABS {
        return vec![];
    }
    let mut seen = std::collections::HashSet::new();
    if live_tabs.iter().any(|(key, _)| {
        !seen.insert((
            key.scope.window,
            key.scope.workspace,
            key.scope.epoch,
            key.tab,
        ))
    }) {
        return vec![];
    }
    let known = |(tab, origin): &(TabKey, Option<OpenedLink>)| {
        origin.filter(|edge| edge.child == *tab && tab.scope == selected.scope)
    };
    let Some(source) = live_tabs
        .iter()
        .find(|(t, _)| *t == selected)
        .and_then(known)
        .map(|edge| edge.source)
    else {
        return vec![];
    };
    let members: Vec<_> = live_tabs
        .iter()
        .filter_map(known)
        .filter(|edge| edge.source == source)
        .map(|edge| edge.child.tab)
        .collect();
    if members.len() < 2 {
        vec![]
    } else {
        members
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    NativeUserInput,
    ScrollNotification,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    sequence: u64,
    source: usize,
    panes: [Document; 2],
}

impl Ticket {
    /// Decimal avoids JavaScript Number rounding. This value names a retained
    /// scan only; the host must validate the full ticket and both documents.
    pub fn capture_id(self) -> String {
        self.sequence.to_string()
    }
}

/// All supported rendered headings in document order. Do not truncate to the
/// first N headings or viewport: a duplicate elsewhere must block a match.
/// Identity/ticket are native callback context, never supplied by the page.
#[derive(Clone, Copy)]
pub struct Outline<'a> {
    pub ticket: Ticket,
    pub document: Document,
    pub labels: &'a [&'a str],
    pub current: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    DocumentsChanged,
    UnsupportedOutline,
    NoMatch,
    Ambiguous,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Ignore,
    Stopped(Stop),
    Scroll { target: Document, index: usize },
}

#[derive(Default)]
pub struct HeadingSync {
    sequence: u64,
    binding: Option<(u64, [Document; 2])>,
    pending: Option<Ticket>,
}
pub const MAX_HEADINGS: usize = 128;
pub const MAX_HEADING_BYTES: usize = 192;

fn key(text: &str) -> Option<String> {
    if text.len() > MAX_HEADING_BYTES
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return None;
    }
    let key = text
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ");
    (!key.is_empty()).then_some(key)
}

fn keys(outline: Outline<'_>) -> Option<Vec<String>> {
    if outline.labels.len() > MAX_HEADINGS
        || outline.current.is_some_and(|i| i >= outline.labels.len())
    {
        return None;
    }
    outline.labels.iter().map(|s| key(s)).collect()
}

impl HeadingSync {
    pub fn disable(&mut self) {
        self.binding = None;
        self.pending = None;
    }
    /// Only the native owner's explicit enable action for two visible HTTP(S)
    /// top-level documents. Retain this controller for the lifetime of its
    /// scope. Disable on blur/hide, navigation, pane replacement or any gap.
    pub fn enable(&mut self, panes: [Document; 2]) -> Option<u64> {
        self.disable();
        if panes[0].tab.scope != panes[1].tab.scope
            || panes[0].tab == panes[1].tab
            || !panes.iter().all(|d| d.valid())
        {
            return None;
        }
        self.sequence = self.sequence.checked_add(1)?;
        self.binding = Some((self.sequence, panes));
        Some(self.sequence)
    }
    pub fn begin(
        &mut self,
        binding: u64,
        live: [Document; 2],
        source: Document,
        motion: Motion,
    ) -> Option<Ticket> {
        let (session, panes) = self.binding?;
        if session != binding {
            return None;
        }
        if panes != live {
            self.disable();
            return None;
        }
        // Scroll events can be emitted by scripts or by our own commands.
        // Only independently observed user input in the focused source pane
        // can start a capture. Unsolicited scroll never creates/cancels one.
        if motion != Motion::NativeUserInput {
            return None;
        }
        let source = panes.iter().position(|&d| d == source)?;
        self.pending = None;
        self.sequence = self.sequence.checked_add(1)?;
        let ticket = Ticket {
            sequence: self.sequence,
            source,
            panes,
        };
        self.pending = Some(ticket);
        Some(ticket)
    }
    /// Consume both scans in the owning event loop. A successful index is only
    /// for the target's retained snapshot of *this* ticket; never send source
    /// text to the other page. Recheck scope before applying synchronously and
    /// let the target adapter reject a missing/changed snapshot.
    pub fn finish(
        &mut self,
        ticket: Ticket,
        live: [Document; 2],
        from: Outline<'_>,
        to: Outline<'_>,
    ) -> Resolution {
        if self.pending != Some(ticket) {
            return Resolution::Ignore;
        }
        self.pending = None;
        let source = ticket.panes[ticket.source];
        let target = ticket.panes[1 - ticket.source];
        let decide = || {
            if ticket.panes != live
                || from.ticket != ticket
                || to.ticket != ticket
                || from.document != source
                || to.document != target
            {
                return Err(Stop::DocumentsChanged);
            }
            let a = keys(from).ok_or(Stop::UnsupportedOutline)?;
            let b = keys(to).ok_or(Stop::UnsupportedOutline)?;
            let wanted = &a[from.current.ok_or(Stop::NoMatch)?];
            if a.iter().filter(|s| *s == wanted).count() != 1 {
                return Err(Stop::Ambiguous);
            }
            let mut hits = b.iter().enumerate().filter(|(_, s)| *s == wanted);
            let (index, _) = hits.next().ok_or(Stop::NoMatch)?;
            if hits.next().is_some() {
                return Err(Stop::Ambiguous);
            }
            Ok(Resolution::Scroll { target, index })
        };
        match decide() {
            Ok(action) => action,
            Err(reason) => {
                self.disable();
                Resolution::Stopped(reason)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn doc(tab: u64) -> Document {
        Document {
            tab: TabKey {
                scope: Scope::normal(1, 0, 1, false, true).unwrap(),
                tab,
            },
            view: 1,
            navigation: 8,
        }
    }
    fn opened(a: Document, b: Document) -> Option<OpenedLink> {
        opened_link(LinkCause::TopLevelUserLink, Some(a), Some(a), b.tab)
    }
    fn outline<'a>(
        ticket: Ticket,
        d: Document,
        labels: &'a [&'a str],
        current: Option<usize>,
    ) -> Outline<'a> {
        Outline {
            ticket,
            document: d,
            labels,
            current,
        }
    }
    fn armed() -> (HeadingSync, [Document; 2], u64, Ticket) {
        let panes = [doc(1), doc(2)];
        let mut sync = HeadingSync::default();
        assert!(sync
            .begin(1, panes, panes[0], Motion::NativeUserInput)
            .is_none());
        let binding = sync.enable(panes).expect("visible distinct panes");
        let ticket = sync
            .begin(binding, panes, panes[0], Motion::NativeUserInput)
            .expect("native input");
        (sync, panes, binding, ticket)
    }
    #[test]
    fn only_known_children_of_same_actual_document_are_grouped_in_strip_order() {
        let [a, b, c, d, e] = [1, 2, 3, 4, 5].map(doc);
        let newer = Document { navigation: 9, ..a };
        let live = [
            (d.tab, opened(newer, d)),
            (e.tab, None),
            (c.tab, opened(a, c)),
            (a.tab, None),
            (b.tab, opened(a, b)),
        ];
        assert_eq!(related_tabs(b.tab, &live), [3, 2]);
        assert!(related_tabs(e.tab, &live).is_empty());
        assert!(related_tabs(d.tab, &live).is_empty());
    }
    #[test]
    fn private_history_off_cross_scope_stale_and_unknown_never_create_edges() {
        let a = doc(1);
        let b = doc(2);
        assert!(Scope::normal(1, 0, 1, true, true).is_none());
        assert!(Scope::normal(1, 0, 1, false, false).is_none());
        assert!(opened(a, b).is_some());
        for scope in [
            Scope::normal(2, 0, 1, false, true),
            Scope::normal(1, 2, 1, false, true),
            Scope::normal(1, 0, 2, false, true),
        ]
        .map(Option::unwrap)
        {
            let other = TabKey { scope, ..b.tab };
            assert!(opened_link(LinkCause::TopLevelUserLink, Some(a), Some(a), other).is_none());
        }
        for wrong in [
            None,
            Some(Document { view: 2, ..a }),
            Some(Document { navigation: 9, ..a }),
            Some(b),
        ] {
            assert!(opened_link(LinkCause::TopLevelUserLink, Some(a), wrong, b.tab).is_none());
        }
        assert!(opened_link(LinkCause::Unknown, Some(a), Some(a), b.tab).is_none());
        assert!(opened_link(LinkCause::TopLevelUserLink, None, None, b.tab).is_none());
        assert!(opened(a, a).is_none());
    }
    #[test]
    fn mismatched_membership_closed_children_and_duplicated_tab_slots_are_not_grouped() {
        let [a, b, c] = [1, 2, 3].map(doc);
        let good = [(b.tab, opened(a, b)), (c.tab, opened(a, c))];
        assert_eq!(related_tabs(c.tab, &good), [2, 3]);
        assert!(related_tabs(c.tab, &good[..1]).is_empty());
        assert!(related_tabs(b.tab, &[good[0], (c.tab, good[0].1)]).is_empty());
        assert!(related_tabs(b.tab, &[good[0], good[0], good[1]]).is_empty());
    }
    #[test]
    fn page_capture_ids_are_positive_monotone_decimal_strings_not_page_authentication() {
        let (mut s, p, b, first) = armed();
        let second = s.begin(b, p, p[1], Motion::NativeUserInput).unwrap();
        let a = first.capture_id().parse::<u64>().unwrap();
        let b = second.capture_id().parse::<u64>().unwrap();
        assert!(0 < a && a < b);
    }

    #[test]
    fn matches_case_and_whitespace_on_both_sides_never_position_or_other_heading() {
        let (mut s, p, _, t) = armed();
        let result = s.finish(
            t,
            p,
            outline(t, p[0], &["  РазДел\t2 ", "First"], Some(0)),
            outline(t, p[1], &["else", "раздел\u{a0}2"], None),
        );
        assert_eq!(
            result,
            Resolution::Scroll {
                target: p[1],
                index: 1
            }
        );
        assert_eq!(
            s.finish(
                t,
                p,
                outline(t, p[0], &["A"], Some(0)),
                outline(t, p[1], &["A"], None)
            ),
            Resolution::Ignore
        );
    }
    #[test]
    fn missing_duplicate_and_unresolved_headings_stop_and_require_explicit_reenable() {
        type Case<'a> = (&'a [&'a str], Option<usize>, &'a [&'a str], Stop);
        let cases: &[Case<'_>] = &[
            (&["A"], Some(0), &["B"], Stop::NoMatch),
            (&["A", " a "], Some(0), &["A"], Stop::Ambiguous),
            (&["A"], Some(0), &["A", "a"], Stop::Ambiguous),
            (&["A"], None, &["A"], Stop::NoMatch),
            (&["A"], Some(1), &["A"], Stop::UnsupportedOutline),
            (&["A"], Some(0), &["A", "bad\0"], Stop::UnsupportedOutline),
        ];
        for &(a, index, b, reason) in cases {
            let (mut s, p, binding, t) = armed();
            assert_eq!(
                s.finish(t, p, outline(t, p[0], a, index), outline(t, p[1], b, None)),
                Resolution::Stopped(reason)
            );
            assert!(s.begin(binding, p, p[0], Motion::NativeUserInput).is_none());
        }
    }
    #[test]
    fn stale_snapshots_do_not_scroll_and_old_gesture_cannot_cancel_new_one() {
        let (mut s, p, b, t) = armed();
        let t2 = s.begin(b, p, p[1], Motion::NativeUserInput).unwrap();
        assert_eq!(
            s.finish(
                t,
                p,
                outline(t, p[0], &["A"], Some(0)),
                outline(t, p[1], &["A"], None)
            ),
            Resolution::Ignore
        );
        let wrong = Document {
            navigation: 9,
            ..p[1]
        };
        assert_eq!(
            s.finish(
                t2,
                p,
                outline(t2, wrong, &["A"], Some(0)),
                outline(t2, p[0], &["A"], None)
            ),
            Resolution::Stopped(Stop::DocumentsChanged)
        );
        assert!(s.begin(b, p, p[1], Motion::NativeUserInput).is_none());
    }
    #[test]
    fn mismatched_capture_ticket_rejected_even_when_document_did_not_change() {
        let (mut s, p, b, t) = armed();
        let next = s.begin(b, p, p[0], Motion::NativeUserInput).unwrap();
        assert_eq!(
            s.finish(
                next,
                p,
                outline(t, p[0], &["A"], Some(0)),
                outline(next, p[1], &["A"], None)
            ),
            Resolution::Stopped(Stop::DocumentsChanged)
        );
    }
    #[test]
    fn tickets_with_equal_sequences_from_different_windows_do_not_consume_current_request() {
        let (mut ours, p, _, t) = armed();
        let scope = Scope::normal(77, 0, 1, false, true).unwrap();
        let q = p.map(|d| Document {
            tab: TabKey { scope, ..d.tab },
            ..d
        });
        let mut other = HeadingSync::default();
        let b = other.enable(q).unwrap();
        let foreign = other.begin(b, q, q[0], Motion::NativeUserInput).unwrap();
        assert_eq!(
            ours.finish(
                foreign,
                p,
                outline(foreign, q[0], &["A"], Some(0)),
                outline(foreign, q[1], &["A"], None)
            ),
            Resolution::Ignore
        );
        assert_eq!(
            ours.finish(
                t,
                p,
                outline(t, p[0], &["A"], Some(0)),
                outline(t, p[1], &["A"], None)
            ),
            Resolution::Scroll {
                target: p[1],
                index: 0
            }
        );
    }
    #[test]
    fn feedback_does_not_drive_reverse_scroll_even_after_first_delivery() {
        let (mut s, p, b, t) = armed();
        assert!(s.begin(b, p, p[1], Motion::ScrollNotification).is_none());
        assert_eq!(
            s.finish(
                t,
                p,
                outline(t, p[0], &["x"], Some(0)),
                outline(t, p[1], &["x"], None)
            ),
            Resolution::Scroll {
                target: p[1],
                index: 0
            }
        );
        assert!(s.begin(b, p, p[1], Motion::ScrollNotification).is_none());
        s.disable();
        let b2 = s.enable(p).unwrap();
        assert_ne!(b, b2);
        assert!(s.begin(b, p, p[0], Motion::NativeUserInput).is_none());
        assert!(s.begin(b2, p, p[0], Motion::NativeUserInput).is_some());
    }
    #[test]
    fn pane_change_controller_recreation_and_invalid_pairs_stop_before_capture() {
        for replacement in [
            doc(3),
            Document { view: 2, ..doc(2) },
            Document {
                navigation: 9,
                ..doc(2)
            },
        ] {
            let (mut s, p, b, _) = armed();
            assert!(s
                .begin(b, [p[0], replacement], p[0], Motion::NativeUserInput)
                .is_none());
            assert!(s.begin(b, p, p[0], Motion::NativeUserInput).is_none());
        }
        let (mut s, p, _, _) = armed();
        assert!(s.enable([p[0], Document { view: 2, ..p[0] }]).is_none());
        let scope = Scope::normal(1, 3, 1, false, true).unwrap();
        assert!(s
            .enable([
                p[0],
                Document {
                    tab: TabKey { scope, ..p[1].tab },
                    ..p[1]
                }
            ])
            .is_none());
    }
    #[test]
    fn over_budget_or_empty_outline_labels_never_make_a_partial_match() {
        for to in [
            vec!["x"; 129],
            vec!["x", ""],
            vec!["x", &"z".repeat(MAX_HEADING_BYTES + 1)],
        ] {
            let (mut s, p, _, t) = armed();
            assert_eq!(
                s.finish(
                    t,
                    p,
                    outline(t, p[0], &["x"], Some(0)),
                    outline(t, p[1], &to, None)
                ),
                Resolution::Stopped(Stop::UnsupportedOutline)
            );
        }
    }
}
