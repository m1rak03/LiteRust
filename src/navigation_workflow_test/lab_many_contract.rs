//! Portable acceptance contract for the explicitly selected test fixture only.
use literust_browser::{
    storage::{BrowserData, Language, Tab, PERFORMANCE_LAB},
    tab_resources::{BackgroundPolicy, Mode},
    workspaces::TabSession,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub(super) const HOMES: usize = 23;
pub(super) const LIVE: usize = HOMES + 1;

pub(super) fn seed(data: &mut BrowserData) {
    data.account_prompt_seen = true;
    data.account_prompt_always = false;
    data.browser_settings.language = Language::En;
    data.browser_settings.background_links = false;
    data.online_suggestions = false;
    // A missing Dashboard creates legacy Google/YouTube tiles and their
    // remote lazy favicons. Both fixture workspaces inherit this explicit
    // empty, valid local Dashboard instead. No product default is changed.
    data.home = Some(literust_browser::home::Dashboard::default());
    data.resource_mode = Some(Mode::Manual);
    data.auto_discard = false;
    data.background_policy = BackgroundPolicy::Off;
    let named = data
        .create_workspace("Fixture named")
        .expect("fixture workspace");
    data.workspace.current = Some(named);
    data.tabs = vec![Tab::new()];
    let mut tabs = vec![Tab::new(); HOMES];
    tabs.push(Tab::web(PERFORMANCE_LAB));
    data.workspace.ordinary = Some(TabSession {
        tabs,
        ..Default::default()
    });
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct PageStamp {
    pub window: u64,
    pub tab: u64,
    pub generation: u64,
    pub navigation: u64,
    pub workspace: u32,
}
pub(super) fn callback_matches(expected: PageStamp, actual: PageStamp, ready: bool) -> bool {
    expected == actual && ready
}
pub(super) fn cohort(
    parked: PageStamp,
    ordinary: &[PageStamp],
    service: u64,
    actual: &[PageStamp],
) -> bool {
    if ordinary.len() != HOMES
        || actual.len() != LIVE
        || parked.workspace == 0
        || parked.window == 0
        || service == 0
        || ordinary.iter().any(|p| p.workspace != 0)
    {
        return false;
    }
    let expected: Vec<_> = ordinary.iter().copied().chain([parked]).collect();
    let tabs: HashSet<_> = expected.iter().map(|p| p.tab).collect();
    let generations: HashSet<_> = expected.iter().map(|p| p.generation).collect();
    tabs.len() == LIVE
        && generations.len() == LIVE
        && !tabs.contains(&service)
        && expected.iter().all(|p| {
            p.window == parked.window && p.tab != 0 && p.generation != 0 && p.navigation != 0
        })
        && expected.into_iter().collect::<HashSet<_>>() == actual.iter().copied().collect()
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct TicketKey {
    pub request: u32,
    pub tab: u64,
    pub workspace: u32,
}
#[derive(Default)]
pub(super) struct Events {
    armed: Option<u64>,
    request: Option<TicketKey>,
    result: bool,
}
impl Events {
    pub(super) fn idle(&self) -> bool {
        self.armed.is_none() && self.request.is_none() && !self.result
    }
    pub(super) fn armed(&self) -> bool {
        self.armed.is_some()
    }
    pub(super) fn arm(&mut self, tab: u64) -> Result<(), &'static str> {
        if !self.idle() || tab == 0 {
            return Err("Duplicate or invalid manual Lab click grant");
        }
        self.armed = Some(tab);
        Ok(())
    }
    pub(super) fn request(&mut self, t: TicketKey) -> Result<(), &'static str> {
        if self.armed != Some(t.tab)
            || self.request.is_some()
            || self.result
            || t.request == 0
            || t.workspace != 0
        {
            return Err("Unsolicited, duplicate or wrong Lab request");
        }
        self.request = Some(t);
        Ok(())
    }
    pub(super) fn result(&mut self, t: TicketKey) -> Result<(), &'static str> {
        if self.request != Some(t) || self.result {
            return Err("Unsolicited, duplicate or wrong Lab result");
        }
        self.result = true;
        Ok(())
    }
    pub(super) fn complete(&self) -> bool {
        self.request.is_some() && self.result
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Metrics {
    pub processes: Option<usize>,
    pub memory_coverage: usize,
    pub cpu_coverage: usize,
    pub partial: bool,
    pub private_bytes: Option<u64>,
    pub working_bytes: Option<u64>,
    pub cpu: Option<f64>,
}
// Test-only oracle for nonnegative finite domain validated by complete():
// CPU <=100; memory <= (2^53-1)/2^20 MiB. Scaling the value before
// round() can round its immediate predecessor up to the half (e.g.
// 7.1499999999999995 * 10). Instead test the unscaled decimal-half
// threshold, itself the nearest binary64 to that decimal. In this
// domain lo and lo+.5 are exact (<2^37). If the scaled floor crosses an
// integer due to multiplication rounding, the nearest tenth is still
// that integer. Intl halfExpand rounds the decimal tie itself upward.
pub(super) fn rounded_tenths(actual: f64) -> u64 {
    let lo = (actual * 10.0).floor();
    lo as u64 + u64::from(actual >= (lo + 0.5) / 10.0)
}
impl Metrics {
    pub(super) fn complete(self) -> bool {
        let Some(n) = self.processes else {
            return false;
        };
        let bounded = |m: Option<u64>| m.is_some_and(|v| v <= 9_007_199_254_740_991);
        !self.partial
            && (2..=128).contains(&n)
            && self.memory_coverage == n
            && self.cpu_coverage == n
            && bounded(self.private_bytes)
            && bounded(self.working_bytes)
            && self.cpu.is_some_and(|v| {
                v.is_finite() && (0.0..=100.0).contains(&v) && !v.is_sign_negative()
            })
    }
    pub(super) fn agrees(self, display: &Value) -> bool {
        if !self.complete() {
            return false;
        }
        let n = self.processes.unwrap() as u64;
        let counts = display["process_count"].as_u64() == Some(n)
            && ["memory_coverage", "cpu_coverage"].iter().all(|k| {
                display[k]["observed"].as_u64() == Some(n)
                    && display[k]["expected"].as_u64() == Some(n)
            });
        let near = |key: &str, actual: f64| {
            // The trusted display uses Intl rounding to tenths. Require a
            // correct nonnegative decimal and nearest-tenth agreement.
            display[key].as_f64().is_some_and(|v| {
                v.is_finite() && !v.is_sign_negative() && v == rounded_tenths(actual) as f64 / 10.0
            })
        };
        counts
            && near(
                "private_commit_mib",
                self.private_bytes.unwrap() as f64 / 1048576.0,
            )
            && near(
                "sum_working_set_mib",
                self.working_bytes.unwrap() as f64 / 1048576.0,
            )
            && near("cpu_percent", self.cpu.unwrap())
    }
}
