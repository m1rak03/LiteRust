//! Read-only diagnostics for the one disposable context-copy acceptance run.
//! Only fieldless categories, never URLs, ids, notes or external data.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Queued,
    QueueRejected,
    PlanTaken,
    PlanRejected,
    AttachOwnerRejected,
    AttachAlreadyInitialized,
    AttachPlanRejected,
    AttachOccupied,
    Attached,
    PanelBoundary,
    FocusLostPending,
    FocusObservationUnavailable,
    OwnedToolbarHandoff,
    NativeFocusRevoked,
    FocusLostCard,
    ControllerRejected,
    ControllerBound,
    SourceMissing,
    SourceNotLive,
    SourceMismatch,
    TransferExpired,
    TransferLost,
    DestinationMismatch,
    GenerationMismatch,
    AwaitController,
    AwaitEligiblePage,
    AwaitCommittedDocument,
    NotFirstDocument,
    NativeSourceMismatch,
    AwaitDirectFirstRestore,
    AwaitLiveOwner,
    AwaitForeground,
    AwaitObservedFocus,
    FinalMismatch,
    SlotOccupied,
    ReceiptRejected,
    Installed,
    CardInvalidated,
}

// One source and one explicitly confirmed destination in the isolated process.
// A category can appear at most once, in its first-observed order.
#[derive(Default)]
pub(super) struct Probe {
    enabled: AtomicBool,
    journal: Mutex<Vec<Stage>>,
}
impl Probe {
    pub(super) const fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            journal: Mutex::new(Vec::new()),
        }
    }
    pub(super) fn enable(&self) {
        self.enabled.store(true, Ordering::Relaxed);
    }
    pub(super) fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }
    pub(super) fn mark(&self, stage: Stage) {
        if !self.enabled() {
            return;
        }
        if let Ok(mut seen) = self.journal.lock() {
            if !seen.contains(&stage) {
                seen.push(stage);
            }
        }
    }
    pub(super) fn stages(&self) -> Vec<Stage> {
        self.journal.lock().map(|s| s.clone()).unwrap_or_default()
    }
}
