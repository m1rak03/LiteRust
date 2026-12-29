//! Inert pencil ownership/viewport contract. This library has no browser link,
//! no listener registration, timer, file/DOM write, painting or UI command
//! authority. The Windows adapter must synchronously revoke the native child
//! BEFORE owner loss/layout effects, and wire these calls to the exact owned
//! controller (no public debug connection). A portable pass cannot enable it.
use crate::{
    page_evidence::Page,
    page_evidence_bridge,
    pencil_drawing::{Owner, Viewport},
};
use serde_json::{json, Value};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

const MAX_JSON: usize = 16 * 1024;
const MAX_ID: usize = 1024;
// CDP has no direct destroy-isolated-world operation. Even after listener
// cleanup, cap allocations across a whole window lifetime (including BFCache).
const MAX_COUNTER: u64 = 128;
/// Closed-shadow nested-scroll coverage is not proved. This inert contract is
/// not an authorization to enable or ship the drawing surface.
pub const PRODUCT_ADMISSION_READY: bool = false;
const STEP_TIMEOUT: Duration = Duration::from_millis(900);
const FLIGHT_TIMEOUT: Duration = Duration::from_secs(4);
const PROBE_INTERVAL: Duration = Duration::from_millis(250);
const MAX_AGE: Duration = Duration::from_millis(1200);
const SAVE_AGE: Duration = Duration::from_millis(50);
/// A later root response cannot make an earlier viewport read fresh.
const SAVE_SAMPLE_AGE: Duration = Duration::from_millis(250);
const OBSERVER: &str = include_str!("../ui/pencil-viewport-observer.js");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gate {
    pub ready: bool,
    /// Current ordinary nonprivate HTTP(S) document; no internal/service pane.
    pub ordinary: bool,
    pub history_enabled: bool,
    pub history_verified: bool,
    pub visible: bool,
    pub foreground: bool,
    /// Exact PID/root/selected native page controller and parent match.
    pub exact_native_owner: bool,
    /// Only exact owned page or trusted toolbar descendants, not dock/peer/dialog.
    pub allowed_focus: bool,
    /// No dock transitions/peek/suggestions or unrelated covered pixels.
    pub layout_clear: bool,
    pub not_loading: bool,
    pub not_modal: bool,
    pub single: bool,
    pub not_closing: bool,
}
impl Gate {
    fn eligible(&self) -> bool {
        self.ready
            && self.ordinary
            && self.history_enabled
            && self.history_verified
            && self.visible
            && self.foreground
            && self.exact_native_owner
            && self.allowed_focus
            && self.layout_clear
            && self.not_loading
            && self.not_modal
            && self.single
            && self.not_closing
    }
}
/// Construct only from live owned native/browser facts on every use. Do not
/// cache booleans across callbacks or substitute page-provided metadata.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeSnapshot {
    pub window: u64,
    pub workspace: u32,
    pub tab: u64,
    pub generation: u64,
    pub navigation: u64,
    pub root: u64,
    pub controller: u64,
    pub parent: u64,
    pub pid: u32,
    pub source: String,
    pub current_url: String,
    pub view_url: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub dpi: u16,
    pub zoom_bp: u32,
    pub gate: Gate,
}
impl NativeSnapshot {
    fn viewport(&self, x: i32, y: i32) -> Viewport {
        Viewport {
            left: self.left,
            top: self.top,
            width: self.width,
            height: self.height,
            dpi: self.dpi,
            zoom_bp: self.zoom_bp,
            scroll_x: x,
            scroll_y: y,
        }
    }
    fn eligible(&self) -> bool {
        self.gate.eligible()
            && [
                self.window,
                self.tab,
                self.generation,
                self.navigation,
                self.root,
                self.controller,
                self.parent,
            ]
            .iter()
            .all(|x| *x != 0)
            && self.pid != 0
            && self.source == self.current_url
            && self.source == self.view_url
            && !self.source.contains(['?', '#', '\\'])
            && crate::storage::valid_web_url(&self.source)
            && crate::security::safe_top_level_navigation(&self.source)
            && url::Url::parse(&self.source).is_ok_and(|u| u.as_str() == self.source)
            && self.viewport(0, 0).normalize(0, 0).is_some()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Busy,
    Changed,
    Invalid,
    Timeout,
    Exhausted,
    Cleanup,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    epoch: u64,
    serial: u64,
}
impl Ticket {
    pub fn epoch(self) -> u64 {
        self.epoch
    }
}
#[derive(Clone)]
pub struct Call {
    pub ticket: Ticket,
    pub method: &'static str,
    pub args: Value,
}
pub enum Progress {
    Ignored,
    Next(Call),
    Ready,
    SaveReady,
    /// An explicitly accepted Save waited behind an existing Poll. The
    /// adapter must revalidate the SAME pending request before dispatch.
    SaveAfterPoll {
        call: Call,
        request: u64,
    },
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Root,
    World,
    Bind,
    Install,
    Metrics,
    Sample,
    Verify,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Begin,
    Poll,
    Save,
}
struct Flight {
    intent: Intent,
    step: Step,
    serial: u64,
    start: Instant,
    deadline: Instant,
}

/// Share the latch with native lifecycle and event callbacks. The FIRST valid
/// revoke marks the epoch dead immediately, before queued AppEvent dispatch.
/// Caller must also synchronously hide/cancel via its native surface revoker.
/// No event message or callback can turn this flag back on.
#[derive(Clone)]
pub struct Revoker(Rc<Revocation>);
struct Revocation {
    dead: Cell<bool>,
    name: String,
    verified: Cell<Option<(Instant, Instant)>>,
}
impl Revoker {
    pub fn revoked(&self) -> bool {
        self.0.dead.get()
    }
    pub fn revoke(&self) -> bool {
        !self.0.dead.replace(true)
    }
    /// Native paint/input re-entrancy may occur before the next event-loop
    /// timer tick. Deny an expired witness directly, before local painting.
    /// Only call on an admitted (Ready) surface, NOT during initial setup.
    /// False irrevocably revokes and the caller must synchronously hide.
    pub fn paint_current(&self, now: Instant) -> bool {
        if self.revoked() {
            return false;
        }
        if self
            .0
            .verified
            .get()
            .is_none_or(|(start, end)| now < start || now >= end)
        {
            self.revoke();
            return false;
        }
        true
    }
    pub fn binding_name(&self) -> &str {
        &self.0.name
    }
    /// Only consume the owned controller's Runtime.bindingCalled receiver.
    /// Unrelated well-shaped binding names are ignored. Malformed, matching
    /// or wrong-context matching messages revoke, NEVER grant; payload need
    /// not be trusted for revocation. Never log the raw response.
    pub fn binding_event(&self, raw: &str) -> bool {
        let Some(v) = parse(raw, 1024) else {
            return self.revoke();
        };
        if v.get("name")
            .and_then(Value::as_str)
            .is_some_and(|s| s != self.binding_name())
        {
            return false;
        }
        self.revoke()
    }
}
struct Root {
    frame: String,
    loader: String,
}
#[derive(Clone, PartialEq, Eq)]
struct Metrics {
    page: [i32; 2],
    layout: [u32; 2],
    visual: [u32; 2],
}
struct DeferredSave {
    request: u64,
    accepted_at: Instant,
}
struct Lease {
    epoch: u64,
    native: NativeSnapshot,
    revoker: Revoker,
    root: Option<Root>,
    context: Option<i64>,
    object: Option<String>,
    metrics: Option<Metrics>,
    baseline: Option<Viewport>,
    baseline_metrics: Option<Metrics>,
    flight: Option<Flight>,
    serial: u64,
    last_ok: Option<Instant>,
    last_seen: Instant,
    sample_dispatched: Option<Instant>,
    save_until: Option<SaveDeadline>,
    // One accepted Save intent, deferred only behind this same lease's Poll.
    // Retained until the fresh Save proof completes, solely to bound its
    // accepted-time budget. Never holds proof, draft, or write permission.
    deferred_save: Option<DeferredSave>,
}
/// Explicit cleanup to the ORIGINAL controller only (not the current page).
/// Execute in order, wait for real completion and then acknowledge. Even if
/// install's reply is late, the unique isolated symbol identifies its listener;
/// never evaluate in the default world. Failed cleanup quarantines the host.
pub struct Cleanup {
    pub epoch: u64,
    pub native: NativeSnapshot,
    pub frame: Option<String>,
    pub loader: Option<String>,
    /// A submitted native operation may still be in flight. Stop accepting
    /// its ordinary result but await COM completion (or prove controller/
    /// original world destroyed) before draining. Never target a reused ID.
    pub outstanding: Option<Ticket>,
    pub context: Option<i64>,
    name: String,
}
impl Cleanup {
    /// Only use this plan after the adapter has proved the original isolated
    /// execution context is still alive in the original frame and loader.
    /// If that world is proved destroyed, use detach_commands instead.
    pub fn binding_commands(&self) -> Vec<(&'static str, Value)> {
        let mut out = Vec::new();
        if let Some(context) = self.context {
            let expression=format!("(()=>{{const k=Symbol.for({});const o=globalThis[k];return !o||o.dispose()===true;}})()",json!(self.name));
            out.push(("Runtime.evaluate",json!({"contextId":context,"expression":expression,"returnByValue":true,"silent":true,"userGesture":false})));
        }
        out.extend(self.detach_commands());
        out
    }
    /// Original controller only; no evaluation by raw reused context ID.
    /// Skip dispose ONLY after positive proof the original world was destroyed.
    pub fn detach_commands(&self) -> Vec<(&'static str, Value)> {
        vec![
            ("Runtime.removeBinding", json!({"name":self.name})),
            (
                "Runtime.releaseObjectGroup",
                json!({"objectGroup":self.name}),
            ),
        ]
    }
}
/// Per-window. No runtime hookup exists: only explicit begin allocates a lease.
/// Caller must subscribe the native receiver BEFORE sending addBinding, attach
/// revocation hooks before Begin, and preserve the one-call ordering.
#[derive(Default)]
pub struct Host {
    counter: u64,
    lease: Option<Lease>,
    cleaning: Option<u64>,
    quarantined: bool,
}
impl Drop for Host {
    fn drop(&mut self) {
        if let Some(l) = &self.lease {
            l.revoker.revoke();
        }
    }
}
impl Host {
    pub fn begin(&mut self, n: &NativeSnapshot, now: Instant) -> Result<Call, Error> {
        if self.quarantined || self.cleaning.is_some() {
            return Err(Error::Cleanup);
        }
        if self.lease.is_some() {
            return Err(Error::Busy);
        }
        if !n.eligible() {
            return Err(Error::Unavailable);
        }
        let epoch = self
            .counter
            .checked_add(1)
            .filter(|e| *e <= MAX_COUNTER)
            .ok_or(Error::Exhausted)?;
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).map_err(|_| Error::Unavailable)?;
        let suffix: String = nonce.iter().map(|x| format!("{x:02x}")).collect();
        let name = format!("literustPencil{epoch}_{suffix}");
        self.counter = epoch;
        let mut lease = Lease {
            epoch,
            native: n.clone(),
            revoker: Revoker(Rc::new(Revocation {
                dead: Cell::new(false),
                name,
                verified: Cell::new(None),
            })),
            root: None,
            context: None,
            object: None,
            metrics: None,
            baseline: None,
            baseline_metrics: None,
            flight: None,
            serial: 0,
            last_ok: None,
            last_seen: now,
            sample_dispatched: None,
            save_until: None,
            deferred_save: None,
        };
        let c = lease.start(Intent::Begin, now)?;
        self.lease = Some(lease);
        Ok(c)
    }
    /// Read-only fixture diagnostic: never inspects callback payloads, creates a
    /// lease, advances a flight, or supplies permission to draw.
    pub fn fixture_begin_stage(&self) -> Option<&'static str> {
        let flight = self.lease.as_ref()?.flight.as_ref()?;
        if flight.intent != Intent::Begin {
            return None;
        }
        Some(match flight.step {
            Step::Root => "draw-cdp-root",
            Step::World => "draw-cdp-world",
            Step::Bind => "draw-cdp-binding",
            Step::Install => "draw-cdp-observer",
            Step::Metrics => "draw-cdp-metrics",
            Step::Sample => "draw-cdp-sample",
            Step::Verify => "draw-cdp-verify",
        })
    }
    pub fn revoker(&self) -> Option<Revoker> {
        self.lease.as_ref().map(|x| x.revoker.clone())
    }
    pub fn revoke(&mut self) {
        if let Some(l) = &self.lease {
            l.revoker.revoke();
        }
    }
    pub fn take_cleanup(&mut self) -> Option<Cleanup> {
        if !self.lease.as_ref()?.revoker.revoked() {
            return None;
        }
        let l = self.lease.take()?;
        self.cleaning = Some(l.epoch);
        Some(Cleanup {
            epoch: l.epoch,
            native: l.native,
            name: l.revoker.binding_name().into(),
            context: l.context,
            frame: l.root.as_ref().map(|r| r.frame.clone()),
            loader: l.root.as_ref().map(|r| r.loader.clone()),
            outstanding: l.flight.as_ref().map(|f| Ticket {
                epoch: l.epoch,
                serial: f.serial,
            }),
        })
    }
    pub fn acknowledge_cleanup(&mut self, epoch: u64, ok: bool) -> Result<(), Error> {
        if self.cleaning != Some(epoch) {
            return Err(Error::Cleanup);
        }
        self.cleaning = None;
        if !ok {
            self.quarantined = true;
            return Err(Error::Cleanup);
        }
        Ok(())
    }
    fn live(&mut self, n: Option<&NativeSnapshot>, now: Instant) -> Result<&mut Lease, Error> {
        let l = self.lease.as_mut().ok_or(Error::Unavailable)?;
        let ok = if l.revoker.revoked()
            || n != Some(&l.native)
            || !l.native.eligible()
            || now < l.last_seen
        {
            Err(Error::Changed)
        } else if l
            .flight
            .as_ref()
            .is_some_and(|f| now >= f.deadline || now.duration_since(f.start) >= FLIGHT_TIMEOUT)
            || l.last_ok.is_some_and(|x| now.duration_since(x) >= MAX_AGE)
            || l.deferred_save.as_ref().is_some_and(|s| {
                now.checked_duration_since(s.accepted_at)
                    .is_none_or(|age| age >= FLIGHT_TIMEOUT)
            })
        {
            Err(Error::Timeout)
        } else {
            Ok(())
        };
        if let Err(e) = ok {
            l.revoker.revoke();
            return Err(e);
        }
        l.last_seen = now;
        Ok(l)
    }
    /// Earliest bounded wake for the one active lease; idle/cleanup has no
    /// polling deadline. A revoked lease is returned for immediate drain.
    pub fn deadline(&self) -> Option<Instant> {
        let l = self.lease.as_ref()?;
        if l.revoker.revoked() {
            return Some(l.last_seen);
        }
        let next = if let Some(f) = &l.flight {
            f.deadline.min(f.start.checked_add(FLIGHT_TIMEOUT)?)
        } else {
            l.last_ok?.checked_add(PROBE_INTERVAL)?
        };
        let next = if let Some(t) = l.last_ok {
            next.min(t.checked_add(MAX_AGE)?)
        } else {
            next
        };
        Some(if let Some(waiting) = &l.deferred_save {
            next.min(waiting.accepted_at.checked_add(FLIGHT_TIMEOUT)?)
        } else {
            next
        })
    }
    pub fn poll(
        &mut self,
        n: Option<&NativeSnapshot>,
        now: Instant,
    ) -> Result<Option<Call>, Error> {
        if self.lease.is_none() {
            return Ok(None);
        }
        let l = self.live(n, now)?;
        if l.flight.is_some() {
            return Ok(None);
        }
        if l.last_ok
            .is_some_and(|t| now.duration_since(t) >= PROBE_INTERVAL)
        {
            return l.start(Intent::Poll, now).map(Some);
        }
        Ok(None)
    }
    /// Exact callback ticket from the current controller. A callback from a
    /// retired epoch is ignored. Duplicate/out-of-sequence within this epoch
    /// invalidates, even if it purports to be a successful response.
    pub fn reply(
        &mut self,
        n: Option<&NativeSnapshot>,
        now: Instant,
        ticket: Ticket,
        raw: Option<&str>,
    ) -> Result<Progress, Error> {
        if self.lease.as_ref().is_none_or(|l| l.epoch != ticket.epoch) {
            return Ok(Progress::Ignored);
        }
        let l = self.live(n, now)?;
        let out = (|| {
            let f = l.flight.as_ref().ok_or(Error::Changed)?;
            if f.serial != ticket.serial {
                return Err(Error::Changed);
            }
            let value = raw.and_then(|r| parse(r, MAX_JSON)).ok_or(Error::Invalid)?;
            l.advance(value, now)
        })();
        if out.is_err() {
            l.revoker.revoke();
        }
        out
    }
    /// Bounded current proof plus immediate native/latch recheck; it is NOT
    /// permission to ignore a native invalidation event between sample/use.
    pub fn owner(&mut self, n: Option<&NativeSnapshot>, now: Instant) -> Option<Owner<'_>> {
        let l = self.live(n, now).ok()?;
        l.owner()
    }
    /// Caller must have entered passive Review by an authenticated trusted
    /// toolbar intent. Does not edit/persist anything. Do not block UI to wait.
    pub fn verify_save(&mut self, n: Option<&NativeSnapshot>, now: Instant) -> Result<Call, Error> {
        let l = self.live(n, now)?;
        if l.flight.is_some() {
            return Err(Error::Busy);
        }
        if l.baseline.is_none() {
            return Err(Error::Unavailable);
        }
        l.start(Intent::Save, now)
    }
    /// The adapter has accepted a unique explicit Save in passive Review.
    /// A periodic Poll may already own the sole flight; keep that one request
    /// pending until the Poll completes successfully. Never retry a failed
    /// Save, interrupt a flight, or reuse a Poll result as Save authority.
    pub fn request_explicit_save(
        &mut self,
        n: Option<&NativeSnapshot>,
        now: Instant,
        accepted_at: Instant,
        request: u64,
    ) -> Result<Option<Call>, Error> {
        let l = self.live(n, now)?;
        // Same valid JS integer range used by the accepted toolbar Command.
        if request == 0 || request >= (1u64 << 53) {
            return Err(Error::Invalid);
        }
        if accepted_at > now {
            return Err(Error::Timeout);
        }
        if l.deferred_save.is_some() {
            return Err(Error::Busy);
        }
        if let Some(f) = &l.flight {
            if f.intent != Intent::Poll || l.baseline.is_none() {
                return Err(Error::Busy);
            }
            if now.duration_since(accepted_at) >= FLIGHT_TIMEOUT {
                return Err(Error::Timeout);
            }
            l.deferred_save = Some(DeferredSave {
                request,
                accepted_at,
            });
            return Ok(None);
        }
        if l.baseline.is_none() {
            return Err(Error::Unavailable);
        }
        // Same immediate start and proof lifetime as verify_save.
        l.start(Intent::Save, now).map(Some)
    }
    /// Take the one-use save/delete lease. The proof is not a bare Copy Owner
    /// that can accidentally remain current after an asynchronous revocation.
    /// Pass the consuming authorization to the guarded sidecar transaction.
    pub fn take_save_authorization(
        &mut self,
        n: Option<&NativeSnapshot>,
        now: Instant,
    ) -> Option<SaveAuthorization<'_>> {
        let l = self.live(n, now).ok()?;
        let SaveDeadline { until, limit } = l.save_until.take()?;
        (l.flight.is_none() && now <= until).then_some(())?;
        Some(SaveAuthorization {
            owner: l.owner()?,
            native: l.native.clone(),
            revoker: l.revoker.clone(),
            until,
            limit,
            last: now,
        })
    }
}
/// Single owner/epoch authorization produced by an explicit final CDP proof.
/// The storage action consumes it and must invoke the supplied live probe at
/// transaction entry AND immediately before its atomic rename (also for a
/// no-op). The observe closure MUST freshly inspect native ownership/geometry,
/// not clone a cached admission snapshot, and must not pump the UI event loop.
/// This contract does not make an arbitrary renderer/compositor atomic with FS.
pub struct SaveAuthorization<'a> {
    owner: Owner<'a>,
    native: NativeSnapshot,
    revoker: Revoker,
    until: Instant,
    limit: SaveExpiryLimit,
    last: Instant,
}
/// Read-only fixture provenance of the already-existing minimum deadline.
/// A tie means two or more of the original caps coincided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveExpiryLimit {
    Sample,
    Verify,
    Accepted,
    Tie,
}
struct SaveDeadline {
    until: Instant,
    limit: SaveExpiryLimit,
}
impl SaveDeadline {
    fn bounded(from_sample: Instant, from_verify: Instant, from_accepted: Option<Instant>) -> Self {
        let until = from_sample.min(from_verify);
        let until = from_accepted.map_or(until, |cap| until.min(cap));
        let limit = match (
            from_sample == until,
            from_verify == until,
            from_accepted == Some(until),
        ) {
            (true, false, false) => SaveExpiryLimit::Sample,
            (false, true, false) => SaveExpiryLimit::Verify,
            (false, false, true) => SaveExpiryLimit::Accepted,
            _ => SaveExpiryLimit::Tie,
        };
        Self { until, limit }
    }
}
impl SaveExpiryLimit {
    pub fn fixture_category(self, indeterminate: bool) -> &'static str {
        match (self, indeterminate) {
            (Self::Sample, false) => "draw-save-probe-expired-sample",
            (Self::Verify, false) => "draw-save-probe-expired-verify",
            (Self::Accepted, false) => "draw-save-probe-expired-accepted",
            (Self::Tie, false) => "draw-save-probe-expired-tie",
            (Self::Sample, true) => "draw-save-indeterminate-expired-sample",
            (Self::Verify, true) => "draw-save-indeterminate-expired-verify",
            (Self::Accepted, true) => "draw-save-indeterminate-expired-accepted",
            (Self::Tie, true) => "draw-save-indeterminate-expired-tie",
        }
    }
}
/// Ordinal only: the fresh-sidecar fixture's actual writer order is entry,
/// after sealing, after staging/fsync (before CAS), after CAS (before rename),
/// after replacement. A no-op has only three probes; do not infer its phases
/// from these ordinals. No time, identifiers, content or paths are emitted.
pub fn fixture_save_probe_stage(observations: u8) -> &'static str {
    match observations {
        1 => "draw-save-probe-one",
        2 => "draw-save-probe-two",
        3 => "draw-save-probe-three",
        4 => "draw-save-probe-four",
        5 => "draw-save-probe-five",
        _ => "draw-save-probe-other",
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveProbeDenial {
    Revoked,
    OwnerChanged,
    ClockRegressed,
    Expired,
}
impl<'a> SaveAuthorization<'a> {
    pub fn fixture_expiry_limit(&self) -> SaveExpiryLimit {
        self.limit
    }
    pub fn with_probe<R>(
        self,
        observe: impl FnMut() -> (Option<NativeSnapshot>, Instant),
        action: impl FnOnce(&mut dyn FnMut() -> Option<Owner<'a>>) -> R,
    ) -> R {
        self.with_probe_report(observe, action).0
    }

    /// Same one-shot guard, plus the first categorical denial. No additional
    /// observations, retries, timestamps, owner data or authorization budget.
    pub fn with_probe_report<R>(
        mut self,
        mut observe: impl FnMut() -> (Option<NativeSnapshot>, Instant),
        action: impl FnOnce(&mut dyn FnMut() -> Option<Owner<'a>>) -> R,
    ) -> (R, Option<SaveProbeDenial>) {
        let mut denied = None;
        let mut current = || {
            if denied.is_some() {
                return None;
            }
            if self.revoker.revoked() {
                denied = Some(SaveProbeDenial::Revoked);
                return None;
            }
            let (n, now) = observe();
            let invalid = if self.revoker.revoked() {
                Some(SaveProbeDenial::Revoked)
            } else if n.as_ref() != Some(&self.native) || !self.native.eligible() {
                Some(SaveProbeDenial::OwnerChanged)
            } else if now < self.last {
                Some(SaveProbeDenial::ClockRegressed)
            } else {
                None
            };
            if invalid.is_some() {
                self.revoker.revoke();
                denied = invalid;
                return None;
            }
            if now > self.until {
                denied = Some(SaveProbeDenial::Expired);
                return None;
            }
            self.last = now;
            Some(self.owner)
        };
        let result = action(&mut current);
        (result, denied)
    }
}

fn parse(raw: &str, max: usize) -> Option<Value> {
    if raw.len() > max {
        return None;
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    if !v.is_object() || v.get("error").is_some() || v.get("exceptionDetails").is_some() {
        return None;
    }
    Some(v)
}
fn id(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    (!s.is_empty() && s.len() <= MAX_ID && s.bytes().all(|b| b.is_ascii_graphic()))
        .then(|| s.into())
}
fn root(v: &Value, url: &str) -> Option<Root> {
    let tree = v.get("frameTree")?;
    // This narrow gate does not support subframes, OOPIFs, private/missing roots.
    if tree
        .get("childFrames")
        .is_some_and(|c| c.as_array().is_none_or(|a| !a.is_empty()))
    {
        return None;
    }
    if tree
        .get("frame")?
        .get("urlFragment")
        .is_some_and(|f| f.as_str() != Some(""))
    {
        return None;
    }
    let f = page_evidence_bridge::frame(v, url)?;
    Some(Root {
        frame: id(&Value::String(f.id))?,
        loader: id(&Value::String(f.loader))?,
    })
}
fn integral(v: &Value) -> Option<i32> {
    let n = v.as_f64()?;
    (n.is_finite() && n.fract() == 0. && n.abs() <= 16_777_216.).then_some(n as i32)
}
fn point(a: &Value) -> Option<[i32; 2]> {
    let a = a.as_array()?;
    if a.len() != 2 {
        return None;
    }
    Some([integral(&a[0])?, integral(&a[1])?])
}
fn dimensions(w: &Value, h: &Value) -> Option<[u32; 2]> {
    let d = [integral(w)?, integral(h)?];
    d.iter()
        .all(|x| (2..=32768).contains(x))
        .then_some([d[0] as u32, d[1] as u32])
}
fn pair_dims(a: &Value) -> Option<[u32; 2]> {
    let a = a.as_array()?;
    if a.len() != 2 {
        return None;
    }
    dimensions(&a[0], &a[1])
}
fn metrics(v: &Value) -> Option<Metrics> {
    let l = v.get("cssLayoutViewport")?;
    let z = v.get("cssVisualViewport")?;
    let page = [integral(l.get("pageX")?)?, integral(l.get("pageY")?)?];
    if page != [integral(z.get("pageX")?)?, integral(z.get("pageY")?)?]
        || z.get("offsetX")?.as_f64() != Some(0.)
        || z.get("offsetY")?.as_f64() != Some(0.)
        || z.get("scale")?.as_f64() != Some(1.)
    {
        return None;
    }
    let layout = dimensions(l.get("clientWidth")?, l.get("clientHeight")?)?;
    let visual = dimensions(z.get("clientWidth")?, z.get("clientHeight")?)?;
    Some(Metrics {
        page,
        layout,
        visual,
    })
}
fn sampled(v: &Value, m: &Metrics, n: &NativeSnapshot) -> Option<Viewport> {
    let r = v.get("result")?;
    if r.get("type")?.as_str()? != "object" {
        return None;
    }
    let s = r.get("value")?.as_object()?;
    if s.len() != 8
        || s.get("epoch")?.as_u64() != Some(0)
        || s.get("visible")?.as_bool() != Some(true)
        || s.get("document")?.as_bool() != Some(true)
        || point(s.get("scroll")?)? != m.page
    {
        return None;
    }
    let inner = pair_dims(s.get("inner")?)?;
    let client = pair_dims(s.get("client")?)?;
    let vis = s.get("visual")?.as_array()?;
    if vis.len() != 7
        || [integral(&vis[0])?, integral(&vis[1])?] != m.page
        || dimensions(&vis[2], &vis[3])? != m.visual
        || vis[4].as_f64() != Some(0.)
        || vis[5].as_f64() != Some(0.)
        || vis[6].as_f64() != Some(1.)
        || client != m.layout
    {
        return None;
    }
    let ratio = s.get("ratio")?.as_f64()?;
    let expected = f64::from(n.dpi) * f64::from(n.zoom_bp) / 960000.;
    // No rounding native physical coordinates or inferring a scrollbar from
    // missing dimensions. Browser's CSS layout may exclude classic scrollbars.
    if !ratio.is_finite()
        || (ratio - expected).abs() > 1e-9
        || [n.width, n.height]
            .into_iter()
            .zip(inner)
            .any(|(physical, css)| (f64::from(css) * expected - f64::from(physical)).abs() > 1e-9)
        || (0..2).any(|i| {
            m.layout[i] > inner[i]
                || m.visual[i] > inner[i]
                || inner[i] - m.layout[i] > 64
                || inner[i] - m.visual[i] > 64
        })
    {
        return None;
    }
    let v = n.viewport(m.page[0], m.page[1]);
    v.normalize(0, 0)?;
    Some(v)
}
impl Lease {
    fn start(&mut self, intent: Intent, now: Instant) -> Result<Call, Error> {
        self.save_until = None;
        self.sample_dispatched = None;
        self.flight = Some(Flight {
            intent,
            step: Step::Root,
            serial: 0,
            start: now,
            deadline: now,
        });
        self.call(Step::Root, now)
    }
    fn start_deferred_save(&mut self, accepted_at: Instant, now: Instant) -> Result<Call, Error> {
        if now
            .checked_duration_since(accepted_at)
            .is_none_or(|age| age >= FLIGHT_TIMEOUT)
        {
            return Err(Error::Timeout);
        }
        let call = self.start(Intent::Save, now)?;
        // Retain the original accepted-command deadline. Individual CDP
        // dispatch/sample timestamps still come from the actual new flight.
        self.flight.as_mut().ok_or(Error::Changed)?.start = accepted_at;
        Ok(call)
    }
    fn call(&mut self, step: Step, now: Instant) -> Result<Call, Error> {
        let f = self.flight.as_mut().ok_or(Error::Changed)?;
        self.serial = self.serial.checked_add(1).ok_or(Error::Exhausted)?;
        f.serial = self.serial;
        f.step = step;
        if step == Step::Sample {
            self.sample_dispatched = Some(now)
        }
        f.deadline = now.checked_add(STEP_TIMEOUT).ok_or(Error::Exhausted)?;
        let context = self.context;
        let name = self.revoker.binding_name();
        let (method, args) = match step {
            Step::Root | Step::Verify => ("Page.getFrameTree", json!({})),
            Step::World => (
                "Page.createIsolatedWorld",
                json!({"frameId":self.root.as_ref().ok_or(Error::Changed)?.frame,"worldName":name,"grantUniveralAccess":false}),
            ),
            Step::Bind => (
                "Runtime.addBinding",
                json!({"name":name,"executionContextId":context.ok_or(Error::Changed)?}),
            ),
            Step::Install => (
                "Runtime.evaluate",
                json!({"expression":format!("{OBSERVER}({},{})",json!(name),json!(self.native.source)),"contextId":context.ok_or(Error::Changed)?,"objectGroup":name,"returnByValue":false,"silent":true,"userGesture":false}),
            ),
            Step::Metrics => ("Page.getLayoutMetrics", json!({})),
            Step::Sample => (
                "Runtime.callFunctionOn",
                json!({"objectId":self.object.as_ref().ok_or(Error::Changed)?,"functionDeclaration":"function(){return this.sample()}","returnByValue":true,"awaitPromise":true,"silent":true,"userGesture":false}),
            ),
        };
        Ok(Call {
            ticket: Ticket {
                epoch: self.epoch,
                serial: self.serial,
            },
            method,
            args,
        })
    }
    fn same_root(&self, v: &Value) -> bool {
        root(v, &self.native.source)
            .zip(self.root.as_ref())
            .is_some_and(|(a, b)| a.frame == b.frame && a.loader == b.loader)
    }
    fn advance(&mut self, v: Value, now: Instant) -> Result<Progress, Error> {
        let f = self.flight.as_ref().ok_or(Error::Changed)?;
        let (step, intent) = (f.step, f.intent);
        let next = match step {
            Step::Root if intent == Intent::Begin => {
                self.root = Some(root(&v, &self.native.source).ok_or(Error::Invalid)?);
                Step::World
            }
            Step::Root => {
                if !self.same_root(&v) {
                    return Err(Error::Changed);
                }
                Step::Metrics
            }
            Step::World => {
                let context = v
                    .get("executionContextId")
                    .and_then(Value::as_i64)
                    .filter(|x| (1..=i64::from(i32::MAX)).contains(x))
                    .ok_or(Error::Invalid)?;
                if v.as_object().is_none_or(|m| m.len() != 1) {
                    return Err(Error::Invalid);
                }
                self.context = Some(context);
                Step::Bind
            }
            Step::Bind => {
                if v.as_object().is_none_or(|m| !m.is_empty()) {
                    return Err(Error::Invalid);
                }
                Step::Install
            }
            Step::Install => {
                let r = v.get("result").ok_or(Error::Invalid)?;
                if r.get("type").and_then(Value::as_str) != Some("object") {
                    return Err(Error::Invalid);
                }
                self.object =
                    Some(id(r.get("objectId").ok_or(Error::Invalid)?).ok_or(Error::Invalid)?);
                Step::Metrics
            }
            Step::Metrics => {
                let got = metrics(&v).ok_or(Error::Invalid)?;
                if self
                    .baseline_metrics
                    .as_ref()
                    .is_some_and(|prior| prior != &got)
                {
                    return Err(Error::Changed);
                }
                if self.baseline_metrics.is_none() {
                    self.baseline_metrics = Some(got.clone())
                }
                self.metrics = Some(got);
                Step::Sample
            }
            Step::Sample => {
                let vp = sampled(
                    &v,
                    self.metrics.as_ref().ok_or(Error::Changed)?,
                    &self.native,
                )
                .ok_or(Error::Invalid)?;
                if let Some(base) = self.baseline {
                    if base != vp {
                        return Err(Error::Changed);
                    }
                } else {
                    self.baseline = Some(vp)
                }
                Step::Verify
            }
            Step::Verify => {
                if !self.same_root(&v) || self.revoker.revoked() {
                    return Err(Error::Changed);
                }
                let sampled = self.sample_dispatched.ok_or(Error::Changed)?;
                if now.duration_since(sampled) >= MAX_AGE {
                    return Err(Error::Timeout);
                }
                self.flight = None;
                self.last_ok = Some(sampled);
                let expire = sampled.checked_add(MAX_AGE).ok_or(Error::Exhausted)?;
                self.revoker.0.verified.set(Some((sampled, expire)));
                self.save_until = if intent == Intent::Save {
                    let from_sample = sampled
                        .checked_add(SAVE_SAMPLE_AGE)
                        .ok_or(Error::Exhausted)?;
                    if now >= from_sample {
                        return Err(Error::Timeout);
                    }
                    let from_verify = now.checked_add(SAVE_AGE).ok_or(Error::Exhausted)?;
                    let from_accepted = if let Some(deferred) = self.deferred_save.take() {
                        Some(
                            deferred
                                .accepted_at
                                .checked_add(FLIGHT_TIMEOUT)
                                .ok_or(Error::Exhausted)?,
                        )
                    } else {
                        None
                    };
                    Some(SaveDeadline::bounded(
                        from_sample,
                        from_verify,
                        from_accepted,
                    ))
                } else {
                    None
                };
                if let Some(waiting) = self.deferred_save.as_ref() {
                    if intent != Intent::Poll {
                        return Err(Error::Changed);
                    }
                    // First Save proof, not a retry after a Save refusal.
                    // Clearing old sample/authorization state is mandatory.
                    // Keep the deferred intent's timestamp through SaveReady
                    // so its final permission cannot outlive the accepted cap.
                    let (request, accepted_at) = (waiting.request, waiting.accepted_at);
                    let call = self.start_deferred_save(accepted_at, now)?;
                    return Ok(Progress::SaveAfterPoll { call, request });
                }
                return Ok(if intent == Intent::Save {
                    Progress::SaveReady
                } else {
                    Progress::Ready
                });
            }
        };
        self.call(next, now).map(Progress::Next)
    }
    fn owner(&self) -> Option<Owner<'_>> {
        // No owner until the first root verification is completed.
        self.last_ok?;
        let r = self.root.as_ref()?;
        let n = &self.native;
        Some(Owner {
            page: Page {
                request: self.epoch,
                window: n.window,
                workspace: n.workspace,
                tab: n.tab,
                view: n.generation,
                navigation: n.navigation,
                url: &n.source,
                eligible: true,
            },
            frame: &r.frame,
            loader: &r.loader,
            epoch: self.epoch,
            viewport: self.baseline?,
        })
    }
}

#[cfg(test)]
mod save_expiry_fixture_tests {
    use super::*;
    #[test]
    fn existing_expiry_minimum_and_category_are_exact() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        for sample in 0..=5 {
            for verify in 0..=5 {
                for accepted in [None, Some(0), Some(3), Some(5)] {
                    let prior = at(sample).min(at(verify));
                    let prior = accepted.map_or(prior, |a| prior.min(at(a)));
                    let got = SaveDeadline::bounded(at(sample), at(verify), accepted.map(at));
                    assert_eq!(got.until, prior);
                    let matches = [
                        at(sample) == prior,
                        at(verify) == prior,
                        accepted.is_some_and(|a| at(a) == prior),
                    ];
                    let expected = match matches {
                        [true, false, false] => SaveExpiryLimit::Sample,
                        [false, true, false] => SaveExpiryLimit::Verify,
                        [false, false, true] => SaveExpiryLimit::Accepted,
                        _ => SaveExpiryLimit::Tie,
                    };
                    assert_eq!(got.limit, expected);
                }
            }
        }
    }
    #[test]
    fn expiry_diagnostic_vocabulary_and_probe_ordinals_are_bounded() {
        for (limit, ordinary, indeterminate) in [
            (
                SaveExpiryLimit::Sample,
                "draw-save-probe-expired-sample",
                "draw-save-indeterminate-expired-sample",
            ),
            (
                SaveExpiryLimit::Verify,
                "draw-save-probe-expired-verify",
                "draw-save-indeterminate-expired-verify",
            ),
            (
                SaveExpiryLimit::Accepted,
                "draw-save-probe-expired-accepted",
                "draw-save-indeterminate-expired-accepted",
            ),
            (
                SaveExpiryLimit::Tie,
                "draw-save-probe-expired-tie",
                "draw-save-indeterminate-expired-tie",
            ),
        ] {
            assert_eq!(limit.fixture_category(false), ordinary);
            assert_eq!(limit.fixture_category(true), indeterminate);
        }
        for (n, label) in [
            (0, "draw-save-probe-other"),
            (1, "draw-save-probe-one"),
            (2, "draw-save-probe-two"),
            (3, "draw-save-probe-three"),
            (4, "draw-save-probe-four"),
            (5, "draw-save-probe-five"),
            (6, "draw-save-probe-other"),
            (255, "draw-save-probe-other"),
        ] {
            assert_eq!(fixture_save_probe_stage(n), label);
        }
    }
}
