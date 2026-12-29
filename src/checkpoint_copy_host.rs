//! Browser-only bridge for the opt-in #5 context copy. C91's owned Windows
//! fixture verified the full create/load/approve/identity lifecycle. The
//! release gate is Windows-only; fixture admission enables diagnostics only.
use super::{Browser, NavigationIntent};
use literust_browser::{checkpoint_context_transfer as copy, checkpoint_copy_protocol as protocol};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[path = "checkpoint_copy_stages.rs"]
mod stages;
use stages::{Probe, Stage};

// Exact C91 051900c, Windows job 161898745863 passed native conformance.
// The activated candidate must repeat the same checks on its own binary.
const RELEASE_ACTIVATION_VERIFIED: bool = true;
static OWNED_FIXTURE: Probe = Probe::new();
/// Called only by the native workflow launcher after verifying its exact
/// empty disposable LOCALAPPDATA and fixed loopback fixture phase.
#[cfg(windows)]
pub(super) fn enable_owned_fixture_diagnostics() {
    OWNED_FIXTURE.enable();
}
/// The release gate enables the authorization monitor, but never the extra
/// ancestry sampling or categorical journal on a normal profile.
#[cfg(windows)]
pub(super) fn focus_monitor() -> super::checkpoint_copy_focus_windows::Monitor {
    if OWNED_FIXTURE.enabled() {
        super::checkpoint_copy_focus_windows::Monitor::for_owned_fixture()
    } else {
        Default::default()
    }
}
pub(super) fn enabled() -> bool {
    cfg!(windows) && RELEASE_ACTIVATION_VERIFIED
}

/// Only called by the selected disposable acceptance fixture on failure.
#[cfg(windows)]
pub(super) fn fixture_report(windows: &[Browser]) -> String {
    let count = match windows.len() {
        0 => "none",
        1 => "source-only",
        2 => "source-and-peer",
        _ => "unexpected",
    };
    // Never query other applications. Only an attached destination monitor can
    // produce a report. Avoid ambiguous attribution with multiple peers.
    let evidence = if windows.len() == 2 && OWNED_FIXTURE.enabled() {
        windows[1]
            .navigation_work
            .copy
            .try_borrow()
            .ok()
            .and_then(|s| s.focus.as_ref().and_then(|monitor| monitor.report()))
    } else {
        None
    };
    format!(
        "windows={count}; stages={:?}; native_focus={}",
        OWNED_FIXTURE.stages(),
        evidence.as_deref().unwrap_or("Unavailable")
    )
}
fn origin() -> Instant {
    static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}
fn tick() -> u64 {
    u64::try_from(origin().elapsed().as_millis()).unwrap_or(u64::MAX)
}
fn profile_instance() -> Option<u64> {
    // One active, locked profile per process. Private windows are denied
    // independently; this is not the persisted profile name or a URL hash.
    static PROFILE: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *PROFILE.get_or_init(|| {
        let mut b = [0; 8];
        getrandom::getrandom(&mut b).ok()?;
        let n = u64::from_le_bytes(b);
        (n != 0).then_some(n)
    })
}
#[derive(Clone, PartialEq, Eq)]
struct Snapshot {
    profile: u64,
    window: u64,
    workspace: u32,
    tab: u64,
    controller: u64,
    navigation: u64,
    epoch: u64,
    url: String,
}
impl Snapshot {
    fn owner(&self) -> copy::Owner<'_> {
        copy::Owner {
            profile: self.profile,
            window: self.window,
            workspace: self.workspace,
            tab: self.tab,
            controller: self.controller,
            navigation: self.navigation,
            epoch: self.epoch,
            url: &self.url,
            private: false,
            eligible: true,
        }
    }
}
struct SourceSnapshot {
    owner: Snapshot,
    revision: u64,
    review_epoch: u64,
    foreground: bool,
}
impl SourceSnapshot {
    fn source(&self) -> copy::Source<'_> {
        copy::Source {
            owner: self.owner.owner(),
            revision: self.revision,
            review_epoch: self.review_epoch,
            foreground: self.foreground,
        }
    }
    fn context(&self) -> protocol::Context<'_> {
        protocol::Context {
            source: self.source(),
            profile_id: super::current_profile_id(),
        }
    }
}
#[derive(Clone)]
struct Incoming {
    plan: protocol::Plan,
    window: u64,
    tab: u64,
    initial_usage: u64,
    first: Option<(u64, u64)>,
    focus_seen: bool,
    deadline_ms: u64,
}
pub(super) struct State {
    #[cfg(windows)]
    pub(super) focus: Option<std::rc::Rc<super::checkpoint_copy_focus_windows::Monitor>>,
    host: protocol::Host,
    review_epoch: u64,
    incoming: Option<Incoming>,
    slot: copy::ContextSlot,
    has_copy: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            focus: None,
            host: Default::default(),
            review_epoch: 1,
            incoming: None,
            slot: Default::default(),
            has_copy: false,
        }
    }
}
impl State {
    fn native_receipt_ready(&self) -> bool {
        #[cfg(windows)]
        {
            self.focus.as_ref().is_some_and(|m| m.receipt_ready())
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    fn native_focus_revoked(&self) -> bool {
        #[cfg(windows)]
        {
            self.focus.as_ref().is_none_or(|m| m.revoked())
        }
        #[cfg(not(windows))]
        {
            true
        }
    }
    fn review_boundary(&mut self) {
        if self.review_epoch != 0 {
            self.review_epoch = self.review_epoch.checked_add(1).unwrap_or(0);
        }
        self.host.review_boundary();
    }
    fn discard_card(&mut self) {
        self.slot.discard();
        self.has_copy = false;
    }
}

#[cfg(windows)]
fn cached_owner(b: &Browser, first_restore: bool) -> Option<Snapshot> {
    if !enabled()
        || b.private_mode
        || b.close_requested
        || b.restart_requested
        || b.office.blocked()
        || b.usage_clock == 0
        || b.usage_clock == u64::MAX
    {
        return None;
    }
    let id = b.active_id();
    let p = b.pages.get(&id)?;
    let url = b.current_url();
    if !p.foreground
        || p.workspace != b.workspace_id()
        || p.loading
        || p.busy()
        || p.allow_internal_navigation.get()
        || p.pending_html_navigation.get()
        || p._history_source.is_none()
        || p._history_observer.is_none()
        || !literust_browser::storage::valid_web_url(url)
        || url.contains(['?', '#', '\\'])
        || url::Url::parse(url).ok()?.as_str() != url
    {
        if first_restore {
            OWNED_FIXTURE.mark(Stage::AwaitEligiblePage);
        }
        return None;
    }
    let runtime = p.history.try_borrow().ok()?;
    let Some(navigation) = runtime.copy_document_sequence(url) else {
        if first_restore {
            OWNED_FIXTURE.mark(Stage::AwaitCommittedDocument);
        }
        return None;
    };
    if first_restore && !runtime.verified_first_restore_source(url) {
        OWNED_FIXTURE.mark(if navigation == 1 {
            Stage::AwaitDirectFirstRestore
        } else {
            Stage::NotFirstDocument
        });
        return None;
    }
    Some(Snapshot {
        profile: profile_instance()?,
        window: b.print_window_instance,
        workspace: b.workspace_id(),
        tab: id,
        controller: p.generation,
        navigation,
        epoch: b.usage_clock,
        url: url.into(),
    })
}
#[cfg(not(windows))]
fn cached_owner(_b: &Browser, _first_restore: bool) -> Option<Snapshot> {
    None
}

fn live_owner(b: &Browser, first_restore: bool) -> Option<Snapshot> {
    let before = cached_owner(b, first_restore)?;
    // COM/native source check. Read all pure identity again after this getter.
    if b.pages.get(&before.tab)?.view.url().ok()? != before.url {
        if first_restore {
            OWNED_FIXTURE.mark(Stage::NativeSourceMismatch);
        }
        return None;
    }
    (cached_owner(b, first_restore).as_ref() == Some(&before)).then_some(before)
}
fn source_snapshot(b: &Browser, review: bool) -> Option<SourceSnapshot> {
    if !b.work_available() || !b.appearance_open {
        return None;
    }
    let owner = live_owner(b, false)?;
    let revision = b.data.task_checkpoints.copy_revision()?;
    let review_epoch = b.navigation_work.copy.borrow().review_epoch;
    let foreground = b.smart_close_foreground();
    if review_epoch == 0 || (review && !foreground) {
        return None;
    }
    Some(SourceSnapshot {
        owner,
        revision,
        review_epoch,
        foreground,
    })
}
/// Scope/epoch/snapshot compare without any native getter after the last COM
/// call. No page operation is executed between this and pure install.
fn still_source(b: &Browser, s: &SourceSnapshot) -> bool {
    b.work_available()
        && b.appearance_open
        && cached_owner(b, false).as_ref() == Some(&s.owner)
        && b.data.task_checkpoints.copy_revision() == Some(s.revision)
}
impl Browser {
    pub(super) fn copy_enrich(&self, payload: &mut Value) -> Option<u64> {
        if !enabled() {
            return None;
        }
        let source = source_snapshot(self, true);
        self.navigation_work.copy.borrow_mut().host.enrich(
            payload,
            &self.data.task_checkpoints,
            source.as_ref().map(SourceSnapshot::context),
            tick(),
        )
    }
    pub(super) fn copy_published(&self, nonce: u64) {
        self.navigation_work.copy.borrow_mut().host.published(nonce);
    }
    pub(super) fn copy_command(&mut self, c: protocol::Command) {
        if !enabled() {
            return;
        }
        let source = source_snapshot(self, true);
        let outcome = self.navigation_work.copy.borrow_mut().host.handle(
            &self.data.task_checkpoints,
            source.as_ref().map(SourceSnapshot::context),
            c,
            tick(),
        );
        if let protocol::Outcome::Queue {
            checkpoint,
            context,
        } = outcome
        {
            if !self.queue_copy_restore(checkpoint, context) {
                OWNED_FIXTURE.mark(Stage::QueueRejected);
                self.navigation_work.copy.borrow_mut().host.cancel();
            } else {
                OWNED_FIXTURE.mark(Stage::Queued);
            }
        }
        self.sync_work_center();
    }
    pub(super) fn take_copy_plan(&self, checkpoint: u64) -> Result<protocol::Plan, copy::Error> {
        let source = source_snapshot(self, true);
        let plan = self.navigation_work.copy.borrow_mut().host.take_plan(
            &self.data.task_checkpoints,
            source.as_ref().map(SourceSnapshot::context),
            checkpoint,
            tick(),
        );
        OWNED_FIXTURE.mark(if plan.is_ok() {
            Stage::PlanTaken
        } else {
            Stage::PlanRejected
        });
        plan
    }
    pub(super) fn cancel_copy_transfer(&self) {
        self.navigation_work.copy.borrow_mut().host.cancel();
    }
    pub(super) fn copy_panel_boundary(&self) {
        if !enabled() {
            return;
        }
        let mut state = self.navigation_work.copy.borrow_mut();
        state.review_boundary();
        state.host.cancel();
        if state.incoming.is_some() {
            OWNED_FIXTURE.mark(Stage::PanelBoundary);
        }
        state.incoming = None;
    }
    pub(super) fn copy_focus_gained(&self) {
        if enabled() {
            if let Some(seed) = &mut self.navigation_work.copy.borrow_mut().incoming {
                seed.focus_seen = true;
            }
        }
    }
    pub(super) fn copy_focus_boundary(&self) {
        if !enabled() {
            return;
        }
        let had_copy = {
            let mut state = self.navigation_work.copy.borrow_mut();
            state.review_boundary();
            if let Some(seed) = state.incoming.as_ref().filter(|v| v.focus_seen) {
                #[cfg(windows)]
                let keep = {
                    use tao::platform::windows::WindowExtWindows;
                    state.focus.as_ref().is_some_and(|m| {
                        m.consume(
                            windows::Win32::Foundation::HWND(self.window.hwnd() as _),
                            seed.first.is_none(),
                        )
                    })
                };
                #[cfg(not(windows))]
                let keep = {
                    let _ = seed;
                    false
                };
                if keep {
                    OWNED_FIXTURE.mark(Stage::OwnedToolbarHandoff);
                } else {
                    OWNED_FIXTURE.mark(Stage::FocusLostPending);
                    state.incoming = None;
                }
            }
            let had = state.has_copy;
            state.discard_card();
            had
        };
        if had_copy {
            OWNED_FIXTURE.mark(Stage::FocusLostCard);
            self.sync_toolbar();
        }
    }
    /// Observe the actual allocation in the first initial-page restore,
    /// not a guessed controller generation from a URL or saved ordinal.
    pub(super) fn copy_controller_created(
        &self,
        id: u64,
        generation: u64,
        intent: NavigationIntent,
    ) {
        if !enabled() {
            return;
        }
        let mut state = self.navigation_work.copy.borrow_mut();
        let Some(seed) = &mut state.incoming else {
            return;
        };
        if id != seed.tab {
            return;
        }
        if seed.first.is_some()
            || id != self.active_id()
            || intent != NavigationIntent::Restore
            || seed.initial_usage.checked_add(1) != Some(self.usage_clock)
            || generation == 0
        {
            OWNED_FIXTURE.mark(Stage::ControllerRejected);
            state.incoming = None;
            return;
        }
        seed.first = Some((generation, self.usage_clock));
        OWNED_FIXTURE.mark(Stage::ControllerBound);
    }
    pub(super) fn copy_deadline(&self) -> Option<Instant> {
        if !enabled() {
            return None;
        }
        let state = self.navigation_work.copy.borrow();
        [
            state.host.deadline_ms(),
            state.incoming.as_ref().map(|v| v.deadline_ms),
        ]
        .into_iter()
        .flatten()
        .min()
        .and_then(|ms| origin().checked_add(Duration::from_millis(ms)))
    }
    pub(super) fn copied_context_payload(&self) -> Option<Value> {
        if !enabled() || !self.navigation_work.copy.borrow().has_copy {
            return None;
        }
        if self.checkpoint_return_occupied() {
            OWNED_FIXTURE.mark(Stage::SlotOccupied);
            self.navigation_work.copy.borrow_mut().discard_card();
            return None;
        }
        let current = live_owner(self, false);
        let mut state = self.navigation_work.copy.borrow_mut();
        if state.native_focus_revoked() {
            OWNED_FIXTURE.mark(Stage::FocusLostCard);
            state.discard_card();
            return None;
        }
        let result=state.slot.view(current.as_ref().map(Snapshot::owner)).map(|v|{
            let o=current.as_ref().expect("matching live owner");
            json!({"key":format!("copy:{}:{}:{}:{}:{}",o.profile,o.window,o.tab,o.controller,o.navigation),
                "source_workspace":v.source_workspace,"why":v.why,"notes":v.notes})
        });
        if result.is_none() {
            OWNED_FIXTURE.mark(Stage::CardInvalidated);
            state.discard_card();
        }
        result
    }
}

/// Called only by the actual separate-window creation arm. Capture the
/// destination's real window and assigned selected tab, before it has a page.
pub(super) fn attached(source: &Browser, destination: &Browser, plan: protocol::Plan) {
    let denial = if !enabled()
        || destination.workspace_id() != 0
        || destination.private_mode
        || destination.print_window_instance == plan.source_window
    {
        Some(Stage::AttachOwnerRejected)
    } else if destination.ready || !destination.pages.is_empty() {
        Some(Stage::AttachAlreadyInitialized)
    } else if destination.data.active != plan.ordinal
        || destination.current_url() != plan.url
        || !source.navigation_work.copy.borrow().host.in_flight(&plan)
        || profile_instance() != Some(plan.profile)
    {
        Some(Stage::AttachPlanRejected)
    } else {
        None
    };
    if let Some(reason) = denial {
        OWNED_FIXTURE.mark(reason);
        source.cancel_copy_transfer();
        return;
    }
    let mut state = destination.navigation_work.copy.borrow_mut();
    if state.incoming.is_some() || state.has_copy {
        OWNED_FIXTURE.mark(Stage::AttachOccupied);
        source.cancel_copy_transfer();
        return;
    }
    #[cfg(windows)]
    let observed = {
        use tao::platform::windows::WindowExtWindows;
        use wry::WebViewExtWindows;
        state.focus.as_ref().is_some_and(|m| {
            m.arm(
                windows::Win32::Foundation::HWND(destination.window.hwnd() as _),
                destination.toolbar.hwnd(),
            )
        })
    };
    #[cfg(not(windows))]
    let observed = false;
    if !observed {
        OWNED_FIXTURE.mark(Stage::FocusObservationUnavailable);
        source.cancel_copy_transfer();
        return;
    }
    OWNED_FIXTURE.mark(Stage::Attached);
    state.incoming = Some(Incoming {
        plan,
        window: destination.print_window_instance,
        tab: destination.active_id(),
        initial_usage: destination.usage_clock,
        first: None,
        focus_seen: false,
        deadline_ms: tick().saturating_add(30_000),
    });
}
fn reject(windows: &[Browser], dest: usize, source: Option<usize>, plan: &protocol::Plan) {
    windows[dest].navigation_work.copy.borrow_mut().incoming = None;
    if let Some(s) = source {
        let mut state = windows[s].navigation_work.copy.borrow_mut();
        if state.host.in_flight(plan) {
            state.host.cancel();
        }
    }
}
/// Called in the normal owning event loop after native callbacks and explicit
/// profile writes. Never issue native navigation or poll a website to verify.
pub(super) fn process(windows: &[Browser]) {
    if !enabled() {
        return;
    }
    let now = tick();
    for b in windows {
        let lost_card = {
            let mut state = b.navigation_work.copy.borrow_mut();
            let lost = state.has_copy && state.native_focus_revoked();
            if lost {
                state.discard_card();
            }
            lost
        };
        if lost_card {
            OWNED_FIXTURE.mark(Stage::FocusLostCard);
            b.sync_toolbar();
        }
        let changed = b.navigation_work.copy.borrow_mut().host.expire(now);
        if changed {
            OWNED_FIXTURE.mark(Stage::TransferExpired);
        }
        if changed && b.work_available() {
            b.sync_work_center();
        }
    }
    for (i, b) in windows.iter().enumerate() {
        let Some(seed) = b.navigation_work.copy.borrow().incoming.clone() else {
            continue;
        };
        let source_idx = windows
            .iter()
            .position(|s| s.print_window_instance == seed.plan.source_window);
        let Some(j) = source_idx.filter(|j| *j != i) else {
            OWNED_FIXTURE.mark(Stage::SourceMissing);
            reject(windows, i, source_idx, &seed.plan);
            continue;
        };
        if b.navigation_work.copy.borrow().native_focus_revoked() {
            OWNED_FIXTURE.mark(Stage::NativeFocusRevoked);
            reject(windows, i, Some(j), &seed.plan);
            continue;
        }
        let source = &windows[j];
        let Some(s) = source_snapshot(source, false) else {
            OWNED_FIXTURE.mark(Stage::SourceNotLive);
            reject(windows, i, Some(j), &seed.plan);
            continue;
        };
        if !seed.plan.matches_source(s.source()) {
            OWNED_FIXTURE.mark(Stage::SourceMismatch);
            reject(windows, i, Some(j), &seed.plan);
            continue;
        }
        if !source
            .navigation_work
            .copy
            .borrow()
            .host
            .in_flight(&seed.plan)
        {
            OWNED_FIXTURE.mark(Stage::TransferLost);
            reject(windows, i, Some(j), &seed.plan);
            continue;
        }
        if now >= seed.deadline_ms {
            OWNED_FIXTURE.mark(Stage::TransferExpired);
            reject(windows, i, Some(j), &seed.plan);
            continue;
        }
        if b.print_window_instance != seed.window
            || b.active_id() != seed.tab
            || b.workspace_id() != 0
            || b.private_mode
            || b.close_requested
            || b.restart_requested
            || b.current_url() != seed.plan.url
        {
            OWNED_FIXTURE.mark(Stage::DestinationMismatch);
            reject(windows, i, Some(j), &seed.plan);
            continue;
        }
        let Some((generation, epoch)) = seed.first else {
            OWNED_FIXTURE.mark(Stage::AwaitController);
            continue;
        };
        if b.usage_clock != epoch
            || b.pages
                .get(&seed.tab)
                .is_none_or(|p| p.generation != generation)
        {
            OWNED_FIXTURE.mark(Stage::GenerationMismatch);
            reject(windows, i, Some(j), &seed.plan);
            continue;
        }
        let Some(d) = live_owner(b, true) else {
            OWNED_FIXTURE.mark(Stage::AwaitLiveOwner);
            continue;
        };
        if !seed.focus_seen || !b.smart_close_foreground() {
            OWNED_FIXTURE.mark(Stage::AwaitForeground);
            continue;
        }
        // Last native getter just ran. Recheck both pure identities and the
        // active profile revision before constructing the actual receipt.
        if !still_source(source, &s)
            || cached_owner(b, true).as_ref() != Some(&d)
            || d.controller != generation
            || d.epoch != epoch
            || d.tab != seed.tab
        {
            OWNED_FIXTURE.mark(Stage::FinalMismatch);
            reject(windows, i, Some(j), &seed.plan);
            continue;
        }
        let occupied = b.checkpoint_return_occupied();
        let mut from = source.navigation_work.copy.borrow_mut();
        let mut to = b.navigation_work.copy.borrow_mut();
        // A reentrant native getter can deactivate the frame before Tao's queued event.
        if to.native_focus_revoked() {
            OWNED_FIXTURE.mark(Stage::NativeFocusRevoked);
            to.incoming = None;
            if from.host.in_flight(&seed.plan) {
                from.host.cancel();
            }
            continue;
        }
        if !to.native_receipt_ready() {
            OWNED_FIXTURE.mark(Stage::AwaitObservedFocus);
            continue;
        }
        if to.incoming.as_ref().is_none_or(|x| x.plan != seed.plan)
            || !from.host.in_flight(&seed.plan)
        {
            continue;
        }
        // Native reads and any earlier window's update can cross either deadline.
        // Use one fresh monotonic sample for the exact seed, approval and install.
        let receipt_now = tick();
        if receipt_now >= seed.deadline_ms || from.host.expire(receipt_now) {
            OWNED_FIXTURE.mark(Stage::TransferExpired);
            to.incoming = None;
            from.host.cancel(); // exact in-flight plan matched immediately above
            continue;
        }
        to.incoming = None;
        let receipt = copy::RestoreReceipt {
            nonce: seed.plan.nonce,
            checkpoint: seed.plan.checkpoint,
            ordinal: seed.plan.ordinal,
            source_window: seed.plan.source_window,
            source_workspace: seed.plan.source_workspace,
            destination: d.owner(),
            newly_restored: true,
            context_empty: !occupied && !to.has_copy,
        };
        let result = from.host.deliver(
            &source.data.task_checkpoints,
            Some(s.source()),
            receipt,
            Some(d.owner()),
            &mut to.slot,
            receipt_now,
        );
        match &result {
            Ok(()) => {
                to.has_copy = true;
                OWNED_FIXTURE.mark(Stage::Installed);
            }
            Err(copy::Error::Occupied) => OWNED_FIXTURE.mark(Stage::SlotOccupied),
            Err(_) => OWNED_FIXTURE.mark(Stage::ReceiptRejected),
        }
        drop(to);
        drop(from);
        if result.is_ok() {
            b.sync_toolbar();
        }
    }
}

#[cfg(test)]
mod activation_tests {
    use super::*;

    #[test]
    fn normal_release_gate_does_not_require_disposable_fixture() {
        assert!(!OWNED_FIXTURE.enabled());
        assert_eq!(enabled(), cfg!(windows));
    }
}
