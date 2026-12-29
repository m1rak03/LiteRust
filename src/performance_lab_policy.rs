//! Conservative membership contract for the opt-in lab, independent of Win32.
use std::{collections::BTreeSet, time::Duration};

pub(crate) const LIMIT: usize = 128;

#[derive(Default)]
pub(crate) struct Inventory {
    pub ids: BTreeSet<u32>,
    pub incomplete: bool,
    pub valid_environments: usize,
}

impl Inventory {
    pub fn observe(&mut self, expected_browser: Option<u32>, raw: Option<Vec<u32>>, host: u32) {
        let Some((browser, ids)) = expected_browser.zip(raw) else {
            self.incomplete = true;
            return;
        };
        if ids.is_empty()
            || ids.len() > LIMIT
            || browser == 0
            || browser == host
            || !ids.contains(&browser)
        {
            self.incomplete = true;
            return;
        }
        self.valid_environments += 1;
        for id in ids {
            if id == 0 || id == host {
                self.incomplete = true;
            } else {
                self.ids.insert(id);
            }
        }
    }
}

pub fn birth_allowed(birth: u64, cutoff: u64) -> bool {
    // A process born in the same reported clock tick is ambiguous too.
    birth > 0 && birth < cutoff
}

pub fn clock_consistent(start: u64, end: u64, elapsed: Duration) -> bool {
    // A clock reading is an additional rejection gate, not owner evidence.
    // Ownership also requires the *same live handle* across enumeration #2.
    let Some(wall) = end.checked_sub(start) else {
        return false;
    };
    let steady = elapsed.as_nanos() / 100;
    start > 0
        && wall > 0
        && elapsed <= Duration::from_secs(2)
        && (wall as u128).abs_diff(steady) <= 100_000 // 10 ms scheduling/clock tolerance
}

pub struct Cohort {
    pub expected: BTreeSet<u32>,
    pub stable: BTreeSet<u32>,
    pub partial: bool,
}

pub fn reconcile(a: Inventory, b: Inventory, host: u32) -> Option<Cohort> {
    if host == 0 {
        return None;
    }
    let mut expected: BTreeSet<_> = a.ids.union(&b.ids).copied().collect();
    let mut stable: BTreeSet<_> = a.ids.intersection(&b.ids).copied().collect();
    let partial = a.incomplete
        || b.incomplete
        || a.valid_environments == 0
        || a.valid_environments != b.valid_environments
        || a.ids != b.ids
        || stable.is_empty();
    expected.insert(host);
    stable.insert(host); // This running LiteRust process, not a WebView2 child.
    (expected.len() <= LIMIT).then_some(Cohort {
        expected,
        stable,
        partial,
    })
}

/// Accept a metric only if the same process object is known live before and
/// after its acquisition. A failed/ambiguous native wait is not evidence.
pub fn live_read<T>(
    mut alive: impl FnMut() -> bool,
    read: impl FnOnce() -> Option<T>,
) -> Option<T> {
    if !alive() {
        return None;
    }
    let value = read()?;
    alive().then_some(value)
}
