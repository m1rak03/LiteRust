//! Controller-local bookkeeping for the optional WebView2 memory target hint.
//! An accepted HRESULT is not a measurement of memory or of actual residency.
use std::time::{Duration, Instant};

// Use the existing release/assessment time scale, not a new periodic poll.
const NORMAL_RECOVERY_DELAY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum MemoryHintState {
    /// Newly constructed controller: keep the original Normal default.
    #[default]
    Unrequested,
    /// Last request returned success (not a native readback).
    Accepted(bool),
    /// Low did not succeed; do not retry it while the same target is eligible.
    FailedLow,
    /// Normal restoration is unconfirmed. Never request Low in this state.
    FailedNormal {
        retry_at: Option<Instant>,
        recovery_at: Option<Instant>,
        low_epoch_seen: bool,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct HintRequest {
    low: bool,
    recovery: bool,
}
impl HintRequest {
    pub(super) fn low(self) -> bool {
        self.low
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum HintPlan {
    Idle,
    Wait(Instant),
    RememberLowEpoch,
    Set(HintRequest),
}

impl MemoryHintState {
    pub(super) fn plan(self, low: bool, now: Instant) -> HintPlan {
        let set = || {
            HintPlan::Set(HintRequest {
                low,
                recovery: false,
            })
        };
        let recover = |at: Instant| {
            if now >= at {
                HintPlan::Set(HintRequest {
                    low: false,
                    recovery: true,
                })
            } else {
                HintPlan::Wait(at)
            }
        };
        match self {
            Self::Unrequested if low => set(),
            Self::Accepted(previous) if previous != low => set(),
            Self::FailedLow if !low => set(),
            Self::FailedNormal {
                retry_at: Some(at), ..
            } => recover(at),
            Self::FailedNormal {
                low_epoch_seen: false,
                ..
            } if low => HintPlan::RememberLowEpoch,
            Self::FailedNormal {
                low_epoch_seen: true,
                recovery_at: Some(at),
                ..
            } if !low => recover(at),
            _ => HintPlan::Idle,
        }
    }

    pub(super) fn remember_low_epoch(&mut self) {
        if let Self::FailedNormal {
            retry_at: None,
            low_epoch_seen,
            ..
        } = self
        {
            // This is only a desired target change, NOT an applied Low hint.
            *low_epoch_seen = true;
        }
    }

    /// Record a synchronous result for the exact controller that was called.
    /// A failed Normal attempts one bounded recovery. If that also fails,
    /// wait for a genuine desired Low -> Normal epoch before trying Normal
    /// again, with the same minimum cooldown. No periodic retry storm and no
    /// further Low request until a Normal request is accepted.
    pub(super) fn record(
        &mut self,
        request: HintRequest,
        accepted: bool,
        completed_at: Instant,
    ) -> Option<Instant> {
        if accepted {
            *self = Self::Accepted(request.low);
            return None;
        }
        if request.low {
            *self = Self::FailedLow;
            return None;
        }
        let recovery_at = completed_at.checked_add(NORMAL_RECOVERY_DELAY);
        let retry_at = if request.recovery { None } else { recovery_at };
        *self = Self::FailedNormal {
            retry_at,
            recovery_at,
            low_epoch_seen: false,
        };
        retry_at
    }
}
