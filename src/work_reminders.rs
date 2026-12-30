//! Content-free, session-only deferred-page reminders. Never opens pages or modifies saved items.
use crate::work_items::{WorkData, WorkItem, WorkItems};
use std::{collections::BTreeSet, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Active,
    Inactive,
    Private,
}

type Key = (u64, u64); // opaque record identity + explicitly saved Unix time
fn key(item: &WorkItem) -> Option<Key> {
    match item.data {
        WorkData::Deferred {
            due_at: Some(at), ..
        } if !item.done => Some((item.id, at)),
        _ => None,
    }
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct View {
    available: bool,
    quiet: bool,
    due: Vec<Key>,
    next: Option<u64>,
}
impl View {
    pub fn available(&self) -> bool {
        self.available
    }
    pub fn quiet(&self) -> bool {
        self.quiet
    }
    pub fn count(&self) -> usize {
        self.due.len()
    }
    pub fn wait_from(&self, wall: Duration) -> Option<Duration> {
        self.next
            .map(|sec| Duration::from_secs(sec).saturating_sub(wall))
    }
    pub fn next(&self) -> Option<u64> {
        self.next
    }
}

#[derive(Default)]
pub struct Session {
    quiet: bool,
    dismissed: BTreeSet<Key>,
}
impl Session {
    pub fn set_quiet(&mut self, quiet: bool) {
        self.quiet = quiet;
    }
    pub fn view(&mut self, items: &WorkItems, now: u64, gate: Gate) -> View {
        if gate != Gate::Active {
            return View::default();
        }
        // Forget dismissals as soon as the ordinary foreground model observes
        // a changed or no-longer-pending appointment. Otherwise restoring its
        // old due time inherits a stale dismissal until some unrelated reminder
        // is dismissed. A title-only edit keeps the same appointment identity.
        self.dismissed
            .retain(|k| items.get(k.0).and_then(key) == Some(*k));
        let mut out = View {
            available: true,
            quiet: self.quiet,
            ..Default::default()
        };
        if !self.quiet {
            for k in items.entries().iter().filter_map(key) {
                if self.dismissed.contains(&k) {
                    continue;
                }
                if k.1 <= now {
                    out.due.push(k);
                } else {
                    out.next = Some(out.next.map_or(k.1, |n| n.min(k.1)));
                }
            }
        }
        out
    }
    pub fn dismiss(&mut self, items: &WorkItems, now: u64, gate: Gate, shown: &View) -> bool {
        if shown.due.is_empty() || self.view(items, now, gate).due != shown.due {
            return false;
        }
        // view pruned first: the transient set never exceeds the profile limit.
        self.dismissed.extend(shown.due.iter().copied());
        true
    }
}
