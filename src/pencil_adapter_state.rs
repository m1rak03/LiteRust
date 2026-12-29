//! Strict, portable toolbar/session state for an explicitly admitted pencil.
//! The state is not native authorization: the Windows adapter must establish
//! a current Host lease, actual artwork, teardown and committed persistence.
use crate::pencil_drawing::MAX_STROKES;
use serde::{Deserialize, Serialize};
const JS_MAX: u64 = (1 << 53) - 1;
const WIRE_MAX: usize = 1024;
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b":_-".contains(&c))
}
fn valid_id(n: u64) -> bool {
    (1..=JS_MAX).contains(&n)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Begin,
    Undo,
    Done,
    Save,
    Dismiss,
}
#[derive(Clone)]
pub struct Command {
    pub command: Action,
    pub request: u64,
    pub owner: String,
    pub epoch: u64,
    pub revision: u64,
}
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PencilCommand(<redacted>)")
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    action: WireTag,
    command: Action,
    request: u64,
    owner: String,
    epoch: u64,
    revision: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum WireTag {
    PencilCommand,
}
impl Command {
    fn valid(&self) -> bool {
        token(&self.owner)
            && valid_id(self.request)
            && valid_id(self.epoch)
            && self.revision <= JS_MAX
    }
}
/// Use only at the privileged toolbar receiver, never generic site/dock IPC.
pub fn parse_toolbar(raw: &str) -> Option<Command> {
    if raw.len() > WIRE_MAX {
        return None;
    }
    let Wire {
        action: WireTag::PencilCommand,
        command,
        request,
        owner,
        epoch,
        revision,
    } = serde_json::from_str(raw).ok()?;
    let cmd = Command {
        command,
        request,
        owner,
        epoch,
        revision,
    };
    cmd.valid().then_some(cmd)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Idle,
    Drawing,
    Review,
}
#[derive(Clone, Serialize)]
pub struct Model {
    pub available: bool,
    pub owner: String,
    pub epoch: u64,
    pub revision: u64,
    pub mode: Mode,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_save: bool,
}
#[derive(Serialize)]
pub struct Ack {
    pub request: u64,
    pub owner: String,
    pub epoch: u64,
    pub revision: u64,
    pub ok: bool,
    pub model: Model,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Unavailable,
    Stale,
    Busy,
    Order,
    Exhausted,
}
pub enum Completion {
    Began,
    Undone {
        remaining: usize,
    },
    Reviewed {
        remaining: usize,
        child_destroyed: bool,
    },
    Saved,
    Dismissed {
        child_destroyed: bool,
    },
    Refused,
}
pub struct State {
    owner: String,
    epoch: u64,
    revision: u64,
    last_request: u64,
    mode: Mode,
    paths: usize,
    pending: Option<Command>,
    dead: bool,
}
impl State {
    /// Availability epoch is allocated by the host independently of its CDP
    /// lease epoch. It must never be reused across a revoked UI context.
    pub fn new(owner: String, epoch: u64) -> Result<Self, Error> {
        if !token(&owner) || !valid_id(epoch) {
            return Err(Error::Unavailable);
        }
        Ok(Self {
            owner,
            epoch,
            revision: 0,
            last_request: 0,
            mode: Mode::Idle,
            paths: 0,
            pending: None,
            dead: false,
        })
    }
    pub fn retire(&mut self) {
        self.dead = true;
        self.pending = None;
        self.paths = 0;
    }
    pub fn model(&self) -> Option<Model> {
        (!self.dead).then(|| Model {
            available: true,
            owner: self.owner.clone(),
            epoch: self.epoch,
            revision: self.revision,
            mode: self.mode,
            dirty: self.paths > 0,
            can_undo: self.mode == Mode::Drawing && self.paths > 0,
            can_save: self.mode == Mode::Review && self.paths > 0,
        })
    }
    pub fn path_count(&self) -> usize {
        self.paths
    }
    pub fn pending(&self) -> Option<Action> {
        self.pending.as_ref().map(|p| p.command)
    }
    /// Only an accepted, still-pending explicit Save. A retired state or a
    /// different pending action cannot authorize continuation after a Poll.
    pub fn pending_save_request(&self) -> Option<u64> {
        if self.dead {
            return None;
        }
        self.pending
            .as_ref()
            .filter(|p| p.command == Action::Save)
            .map(|p| p.request)
    }
    fn bump(&mut self) -> Result<(), Error> {
        let Some(r) = self.revision.checked_add(1).filter(|r| *r <= JS_MAX) else {
            self.retire();
            return Err(Error::Exhausted);
        };
        self.revision = r;
        Ok(())
    }
    fn allowed(&self, a: Action) -> bool {
        match a {
            Action::Begin => self.mode == Mode::Idle,
            Action::Undo => self.mode == Mode::Drawing && self.paths > 0,
            Action::Done => self.mode == Mode::Drawing,
            Action::Save => self.mode == Mode::Review && self.paths > 0,
            Action::Dismiss => self.mode != Mode::Idle,
        }
    }
    pub fn accept(&mut self, c: Command) -> Result<Action, Error> {
        if self.dead {
            return Err(Error::Unavailable);
        }
        if !c.valid()
            || c.owner != self.owner
            || c.epoch != self.epoch
            || c.revision != self.revision
            || c.request <= self.last_request
        {
            return Err(Error::Stale);
        }
        if self.pending.is_some() {
            return Err(Error::Busy);
        }
        if !self.allowed(c.command) {
            return Err(Error::Order);
        }
        let command = c.command;
        self.last_request = c.request;
        self.pending = Some(c);
        Ok(command)
    }
    /// Clear a still-pending toolbar UI request which arrived at an older
    /// revision in the SAME live context. Never fabricate success or ACK a
    /// request while the real accepted operation is in flight.
    pub fn refuse(&self, c: &Command) -> Option<Ack> {
        if self.dead
            || self.pending.is_some()
            || !c.valid()
            || c.owner != self.owner
            || c.epoch != self.epoch
            || c.revision > self.revision
        {
            return None;
        }
        Some(Ack {
            request: c.request,
            owner: c.owner.clone(),
            epoch: c.epoch,
            revision: c.revision,
            ok: false,
            model: self.model()?,
        })
    }
    /// A recent native completed-stroke notification. No coordinates cross
    /// the toolbar boundary; actual authoritative stroke count is separately
    /// checked by the native adapter. Out-of-order native callbacks are refused.
    pub fn stroke(&mut self, count: usize) -> Result<(), Error> {
        if self.dead
            || self.mode != Mode::Drawing
            || self.pending.is_some()
            || count != self.paths + 1
            || count > MAX_STROKES
        {
            return Err(Error::Order);
        }
        self.bump()?;
        self.paths = count;
        Ok(())
    }
    /// ACK success only for the corresponding verified outcome. A caller
    /// must never use Saved on an attempted or uncertain persistence write.
    pub fn complete(&mut self, c: Completion) -> Result<Ack, Error> {
        if self.dead {
            return Err(Error::Unavailable);
        }
        let p = self.pending.as_ref().ok_or(Error::Order)?.clone();
        let next = match (&p.command, c) {
            (_, Completion::Refused) => None,
            (Action::Begin, Completion::Began) if self.mode == Mode::Idle => {
                Some((Mode::Drawing, 0))
            }
            (Action::Undo, Completion::Undone { remaining })
                if self.mode == Mode::Drawing && remaining.checked_add(1) == Some(self.paths) =>
            {
                Some((Mode::Drawing, remaining))
            }
            (
                Action::Done,
                Completion::Reviewed {
                    remaining,
                    child_destroyed: true,
                },
            ) if self.mode == Mode::Drawing && remaining > 0 && remaining == self.paths => {
                Some((Mode::Review, remaining))
            }
            (Action::Save, Completion::Saved) if self.mode == Mode::Review && self.paths > 0 => {
                Some((Mode::Idle, 0))
            }
            (
                Action::Dismiss,
                Completion::Dismissed {
                    child_destroyed: true,
                },
            ) if self.mode != Mode::Idle => Some((Mode::Idle, 0)),
            _ => return Err(Error::Order),
        };
        if let Some((mode, paths)) = next {
            self.bump()?;
            self.mode = mode;
            self.paths = paths;
        }
        self.pending = None;
        Ok(Ack {
            request: p.request,
            owner: p.owner,
            epoch: p.epoch,
            revision: p.revision,
            ok: next.is_some(),
            model: self.model().ok_or(Error::Unavailable)?,
        })
    }
}

/// Keep this exact instance for the whole Browser window lifetime, across
/// availability contexts and page generations. Unproved original-world
/// cleanup quarantines it; constructing a fresh UI state cannot reset that.
#[derive(Default)]
pub struct WindowGate {
    last: std::cell::Cell<u64>,
    active: std::cell::Cell<Option<u64>>,
    quarantined: std::cell::Cell<bool>,
}
impl WindowGate {
    pub fn claim(&self, epoch: u64) -> Result<(), Error> {
        if self.quarantined.get() {
            return Err(Error::Unavailable);
        }
        if self.active.get().is_some() {
            return Err(Error::Busy);
        }
        if !valid_id(epoch) || epoch <= self.last.get() {
            return Err(Error::Stale);
        }
        self.last.set(epoch);
        self.active.set(Some(epoch));
        Ok(())
    }
    // Old context must not unlock or quarantine a newer admitted context.
    pub fn retire(&self, epoch: u64, cleanup_unproved: bool) {
        if self.active.get() == Some(epoch) {
            self.active.set(None);
            if cleanup_unproved {
                self.quarantined.set(true);
            }
        }
    }
    pub fn current(&self, epoch: u64) -> bool {
        !self.quarantined.get() && self.active.get() == Some(epoch)
    }
}
