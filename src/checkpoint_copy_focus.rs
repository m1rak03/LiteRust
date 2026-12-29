//! One-shot evidence for a new Restore frame handing keyboard focus to its own toolbar.
//! An observed deactivation cannot be repaired by later regaining foreground.
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Dormant,
    Armed,
    Credit,
    Spent,
    Revoked,
}
#[derive(Default)]
pub(crate) struct Handoff(Cell<Phase>);
impl Handoff {
    #[cfg(windows)]
    pub(crate) fn phase(&self) -> Phase {
        self.0.get()
    }
    pub(crate) fn arm(&self) -> bool {
        if self.0.get() != Phase::Dormant {
            return false;
        }
        self.0.set(Phase::Armed);
        true
    }
    pub(crate) fn watching(&self) -> bool {
        matches!(self.0.get(), Phase::Armed | Phase::Credit | Phase::Spent)
    }
    pub(crate) fn frame_regained(&self) {
        if matches!(self.0.get(), Phase::Credit | Phase::Spent) {
            self.deactivate();
        }
    }
    pub(crate) fn receipt_ready(&self) -> bool {
        matches!(self.0.get(), Phase::Armed | Phase::Spent)
    }
    pub(crate) fn native_blur(&self, exact: bool) {
        if self.watching() {
            self.0.set(if exact && self.0.get() == Phase::Armed {
                Phase::Credit
            } else {
                Phase::Revoked
            });
        }
    }
    pub(crate) fn deactivate(&self) {
        if self.watching() {
            self.0.set(Phase::Revoked);
        }
    }
    pub(crate) fn consume(&self, exact_now: bool, before_first: bool) -> bool {
        if self.0.get() == Phase::Credit && exact_now && before_first {
            self.0.set(Phase::Spent);
            return true;
        }
        self.deactivate();
        false
    }
    pub(crate) fn revoked(&self) -> bool {
        self.0.get() == Phase::Revoked
    }
}
