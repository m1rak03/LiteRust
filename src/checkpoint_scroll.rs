//! One explicit task checkpoint scroll read, bounded and detached from page data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub capture: u64,
    pub window: u64,
    pub workspace: u32,
    pub tab: u64,
    pub generation: u64,
    pub navigation: u64,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub ticket: Ticket,
    url: String,
}
impl Target {
    /// The host still has to prove native ownership, absence of a load and
    /// the exact current controller source. No query/fragment-stripped address
    /// can safely receive this document's live scroll coordinates.
    pub fn new(ticket: Ticket, url: &str) -> Option<Self> {
        if ticket.capture == 0
            || ticket.window == 0
            || ticket.tab == 0
            || !crate::storage::valid_web_url(url)
            || !crate::security::safe_top_level_navigation(url)
            || url.contains(['?', '#'])
        {
            return None;
        }
        let parsed = url::Url::parse(url).ok()?;
        (parsed.as_str() == url).then(|| Self {
            ticket,
            url: url.into(),
        })
    }
    /// Native evaluation is top-level only. The additional guard handles a
    /// source change before the asynchronous script actually executes.
    pub fn script(&self) -> String {
        let url = crate::home::script_json(&self.url);
        format!(
            r#"(() => {{
            if (window !== window.top || window.location.href !== {url}) return null;
            const x=Math.round(window.scrollX), y=Math.round(window.scrollY);
            return Number.isInteger(x)&&Number.isInteger(y)
                && x>=-2147483648&&x<=2147483647&&y>=-2147483648&&y<=2147483647 ? [x,y] : null;
        }})()"#
        )
    }
}
/// Only a bounded, exact two-element i32 JSON array leaves the callback.
pub fn position(raw: &str) -> Option<[i32; 2]> {
    crate::tab_resources::release_position(raw)
}
pub struct Batch {
    probes: Vec<(Target, Option<Option<[i32; 2]>>)>,
    stale: bool,
}
impl Batch {
    pub fn new(targets: Vec<Target>) -> Option<Self> {
        if targets.len() > crate::storage::MAX_TABS {
            return None;
        }
        if let Some(first) = targets.first() {
            for (idx, t) in targets.iter().enumerate() {
                if t.ticket.capture != first.ticket.capture
                    || t.ticket.window != first.ticket.window
                    || t.ticket.workspace != first.ticket.workspace
                    || targets[..idx]
                        .iter()
                        .any(|old| old.ticket.tab == t.ticket.tab)
                {
                    return None;
                }
            }
        }
        Some(Self {
            probes: targets.into_iter().map(|t| (t, None)).collect(),
            stale: false,
        })
    }
    pub fn complete(&self) -> bool {
        self.stale || self.probes.iter().all(|(_, v)| v.is_some())
    }
    pub fn ticket(&self, ticket: Ticket) -> Option<&Target> {
        self.probes
            .iter()
            .find(|(t, v)| t.ticket == ticket && v.is_none())
            .map(|(t, _)| t)
    }
    pub fn record(
        &mut self,
        ticket: Ticket,
        current: Option<&Target>,
        pos: Option<[i32; 2]>,
    ) -> bool {
        if self.stale {
            return false;
        }
        let Some((expected, outcome)) = self
            .probes
            .iter_mut()
            .find(|(t, v)| t.ticket == ticket && v.is_none())
        else {
            return false;
        };
        if current != Some(expected) {
            self.stale = true;
            return false;
        }
        *outcome = Some(pos);
        true
    }
    /// Recheck *all* captured document identities, including already completed
    /// results, just before creating the final task. Missing callbacks stay
    /// unknown after the owner's deadline, never become guessed coordinates.
    pub fn positions(
        &self,
        mut current: impl FnMut(&Target) -> Option<Target>,
    ) -> Option<Vec<(u64, [i32; 2])>> {
        if self.stale {
            return None;
        }
        let mut result = vec![];
        for (t, outcome) in &self.probes {
            if current(t).as_ref() != Some(t) {
                return None;
            }
            if let Some(Some(pos)) = outcome {
                result.push((t.ticket.tab, *pos))
            }
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(tab: u64) -> Target {
        Target::new(
            Ticket {
                capture: 11,
                window: 34,
                workspace: 5,
                tab,
                generation: 20,
                navigation: 7,
            },
            "https://scroll.test/document",
        )
        .unwrap()
    }
    #[test]
    fn exact_top_level_safe_source_and_strict_integer_result() {
        let t = target(8);
        for url in [
            "https://scroll.test/document?a=secret",
            "https://scroll.test/document#name",
            "https://user:pw@scroll.test/document",
            "file:///tmp/test",
            "literust://newtab",
            "https://scroll.test/\n",
            "https://scroll.test",
            "HTTPS://scroll.test/document",
        ] {
            assert!(Target::new(t.ticket, url).is_none(), "{url}");
        }
        let script = t.script();
        for allowed in [
            "window.top",
            "window.location.href",
            "window.scrollX",
            "window.scrollY",
            "https://scroll.test/document",
            "Math.round",
        ] {
            assert!(script.contains(allowed), "{allowed}");
        }
        for forbidden in [
            "document.",
            "fetch",
            "XMLHttpRequest",
            "innerHTML",
            "cookie",
            "querySelector",
            "localStorage",
            "sessionStorage",
            "postMessage",
        ] {
            // "document" in the path is only part of the serialized source, not access to DOM.
            assert!(!script.contains(forbidden));
        }
        assert_eq!(
            position("[-2147483648,2147483647]"),
            Some([i32::MIN, i32::MAX])
        );
        assert_eq!(position("[0,12]"), Some([0, 12]));
        for raw in [
            "null",
            "[1]",
            "[1,2,3]",
            "[1.0,2]",
            "[1,2147483648]",
            "[true,0]",
            "{\"scroll\":[1,2]}",
            "[0,\"secret\"]",
            "[-2147483649,0]",
            "  ".repeat(80).as_str(),
        ] {
            assert_eq!(position(raw), None, "{raw}");
        }
    }
    #[test]
    fn out_of_order_matching_results_once_and_missing_can_remain_unknown() {
        let first = target(8);
        let second = target(9);
        let missing = target(10);
        let mut b = Batch::new(vec![first.clone(), second.clone(), missing.clone()]).unwrap();
        assert!(!b.complete());
        assert!(b.record(second.ticket, Some(&second), Some([0, 888])));
        assert!(!b.record(second.ticket, Some(&second), Some([77, 77])));
        assert!(b.record(first.ticket, Some(&first), Some([-12, 345])));
        assert!(!b.complete());
        assert_eq!(
            b.positions(|t| Some(t.clone())),
            Some(vec![(8, [-12, 345]), (9, [0, 888])])
        );
        assert!(b.record(missing.ticket, Some(&missing), None));
        assert!(b.complete());
        assert_eq!(
            b.positions(|t| Some(t.clone())),
            Some(vec![(8, [-12, 345]), (9, [0, 888])])
        );
    }
    #[test]
    fn late_results_cannot_cross_capture_owner_workspace_controller_or_navigation() {
        let t = target(8);
        let mut b = Batch::new(vec![t.clone()]).unwrap();
        for wrong in [
            Ticket {
                capture: 12,
                ..t.ticket
            },
            Ticket {
                window: 35,
                ..t.ticket
            },
            Ticket {
                workspace: 6,
                ..t.ticket
            },
            Ticket { tab: 9, ..t.ticket },
            Ticket {
                generation: 21,
                ..t.ticket
            },
            Ticket {
                navigation: 8,
                ..t.ticket
            },
        ] {
            assert!(b.ticket(wrong).is_none());
            assert!(!b.record(wrong, Some(&t), Some([1, 2])));
        }
        assert!(!b.complete());
        assert!(b.record(t.ticket, Some(&t), Some([3, 4])));
        assert!(b.complete());
        for changed in [
            None,
            Target::new(
                Ticket {
                    navigation: 8,
                    ..t.ticket
                },
                &t.url,
            ),
            Target::new(t.ticket, "https://scroll.test/replaced"),
        ] {
            assert!(
                b.positions(|_| changed.clone()).is_none(),
                "all ownership rechecked immediately before commit"
            );
        }
        let mut pending = Batch::new(vec![t.clone()]).unwrap();
        let changed = Target::new(t.ticket, "https://scroll.test/replaced").unwrap();
        assert!(!pending.record(t.ticket, Some(&changed), Some([3, 4])));
        assert!(
            pending.positions(|_| Some(t.clone())).is_none(),
            "do not rescue a request after stale callback"
        );
    }
    #[test]
    fn batch_rejects_duplicate_tabs_wrong_owner_excess_count_and_allows_empty_capture() {
        let a = target(8);
        let other = Target::new(
            Ticket {
                window: 1,
                ..target(9).ticket
            },
            "https://scroll.test/document",
        )
        .unwrap();
        assert!(Batch::new(vec![a.clone(), a]).is_none());
        assert!(Batch::new(vec![target(8), other]).is_none());
        assert!(Batch::new((1..26).map(target).collect()).is_none());
        let empty = Batch::new(vec![]).unwrap();
        assert!(empty.complete());
        assert_eq!(empty.positions(|_| None), Some(vec![]))
    }
}
