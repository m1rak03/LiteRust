//! Single-use, window-local pre-close review. Only bounded status markers, never
//! titles, URLs, field values, raw script output or persistent state.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Site {
    Toolbar,
    Home(u64),
    Web(u64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Clean,
    Edited,
    Unknown,
    Drafts(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Ignore,
    Keep,
    Review,
    Verify,
    Admit,
}

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Probe,
    Prompt,
    Verify,
    Admitted,
}
type Signals = BTreeMap<Site, Option<Reading>>;
pub struct Monitor<S> {
    serial: u64,
    state: Option<S>,
    phase: Phase,
    readings: Signals,
    previous: Signals,
    // The toolbar may still show the review while its Verify reply is queued.
    // This serial is cancellation-only and is retired with this monitor.
    prior_review: Option<u64>,
    warn: bool,
    blocked: bool,
}
impl<S> Default for Monitor<S> {
    fn default() -> Self {
        Self {
            serial: 0,
            state: None,
            phase: Phase::Idle,
            readings: Signals::new(),
            previous: Signals::new(),
            prior_review: None,
            warn: false,
            blocked: false,
        }
    }
}
impl<S: PartialEq> Monitor<S> {
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.state = None;
        self.readings.clear();
        self.previous.clear();
        self.prior_review = None;
    }
    pub fn active(&self) -> bool {
        self.phase != Phase::Idle
    }
    pub fn serial(&self) -> u64 {
        self.serial
    }
    pub fn matches(&self, state: &S) -> bool {
        self.state.as_ref() == Some(state)
    }
    pub fn admitted(&self, state: &S) -> bool {
        self.phase == Phase::Admitted && self.matches(state)
    }
    pub fn start(
        &mut self,
        state: S,
        sites: impl IntoIterator<Item = Site>,
        warn: bool,
    ) -> Option<u64> {
        self.reset();
        self.serial = self.serial.checked_add(1)?;
        self.state = Some(state);
        self.readings = sites.into_iter().map(|site| (site, None)).collect();
        self.phase = Phase::Probe;
        self.warn = warn;
        self.blocked = false;
        Some(self.serial)
    }
    pub fn readings(&self) -> impl Iterator<Item = (Site, Reading)> + '_ {
        self.readings
            .iter()
            .map(|(&s, &r)| (s, r.unwrap_or(Reading::Unknown)))
    }
    pub fn record(&mut self, id: u64, site: Site, reading: Reading) -> bool {
        if id != self.serial || !matches!(self.phase, Phase::Probe | Phase::Verify) {
            return false;
        }
        let Some(slot) = self.readings.get_mut(&site) else {
            return false;
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(match (site, reading) {
            (Site::Web(_), Reading::Clean | Reading::Drafts(_)) => Reading::Unknown,
            (_, r) => r,
        });
        true
    }
    pub fn finish(&mut self, id: u64, state: &S, blocked: bool, timeout: bool) -> Decision {
        if id != self.serial || !matches!(self.phase, Phase::Probe | Phase::Verify) {
            return Decision::Ignore;
        }
        if !self.matches(state) {
            self.reset();
            return Decision::Keep;
        }
        if !timeout && self.readings.values().any(Option::is_none) {
            return Decision::Ignore;
        }
        for slot in self.readings.values_mut() {
            slot.get_or_insert(Reading::Unknown);
        }
        if self.readings.get(&Site::Toolbar) == Some(&Some(Reading::Unknown)) {
            self.reset();
            return Decision::Keep;
        }
        if self.phase == Phase::Verify && (timeout || blocked || self.readings != self.previous) {
            self.reset();
            return Decision::Keep;
        }
        if self.phase == Phase::Probe
            && (self.warn || blocked || self.readings().any(|(_, r)| r != Reading::Clean))
        {
            self.phase = Phase::Prompt;
            self.blocked = blocked;
            return Decision::Review;
        }
        self.phase = Phase::Admitted;
        Decision::Admit
    }
    pub fn accepts_choice(&self, id: u64, close: bool) -> bool {
        self.active() && (self.serial == id || (!close && self.prior_review == Some(id)))
    }
    pub fn choose(&mut self, id: u64, state: &S, close: bool) -> Decision {
        if !self.accepts_choice(id, close) {
            return Decision::Ignore;
        }
        if !close {
            self.reset();
            return Decision::Keep;
        }
        if self.serial != id || self.phase != Phase::Prompt {
            return Decision::Ignore;
        }
        if self.blocked || !close || !self.matches(state) || self.serial == u64::MAX {
            self.reset();
            return Decision::Keep;
        }
        self.prior_review = Some(self.serial);
        self.serial += 1;
        self.previous.clone_from(&self.readings);
        self.readings.values_mut().for_each(|r| *r = None);
        self.phase = Phase::Verify;
        Decision::Verify
    }
}
