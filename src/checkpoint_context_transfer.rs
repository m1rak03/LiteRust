//! Optional #5 reviewed context copy, NOT part of ordinary restore and never
//! serialized. A future trusted host may keep one Transfer per source window
//! and one ContextSlot per newly created ordinary window. All identities,
//! revisions, ticks and restore receipts are host-issued, not page/IPC claims.
//! No DOM, profile writes, URL lookups, new windows, network or automatic copy.
use crate::task_checkpoint::{Checkpoint, TaskCheckpoints};

const REVIEW_MAX_MS: u64 = 120_000;
const RESTORE_MAX_MS: u64 = 30_000;
const WHY_MAX: usize = 512;
const NOTES_MAX: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Stale,
    NotSelected,
    Occupied,
}
/// Native-proven, eligible current top-level page in this window. The epoch
/// advances on navigation, active-tab/workspace change, remapping, controller
/// retirement, privacy/mode/context loss (including leave-and-return). The
/// source's deliberate foreground handoff to its exact new window does not,
/// by itself, invalidate its still-current document. Source approval separately
/// checks a review epoch which includes foreground/modal/panel transitions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner<'a> {
    pub profile: u64,
    pub window: u64,
    pub workspace: u32,
    pub tab: u64,
    pub controller: u64,
    pub navigation: u64,
    pub epoch: u64,
    pub url: &'a str,
    pub private: bool,
    pub eligible: bool,
}
impl Owner<'_> {
    pub(crate) fn valid(self) -> bool {
        !self.private
            && self.eligible
            && self.profile != 0
            && self.window != 0
            && self.tab != 0
            && self.controller != 0
            && self.navigation != 0
            && self.epoch != 0
            && !self.url.contains(['?', '#', '\\'])
            && crate::storage::valid_web_url(self.url)
            && url::Url::parse(self.url).is_ok_and(|u| u.as_str() == self.url)
    }
}
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub owner: Owner<'a>,
    /// Trusted revision of checkpoint catalogue/row. Includes writes, recovery,
    /// delete/recreate and write-then-revert. No inference from text/URL hashes.
    pub revision: u64,
    /// Monotonic source modal/panel/focus/selection review identity.
    pub review_epoch: u64,
    pub foreground: bool,
}
/// No default copy. Request includes exact user-reviewed fields and saved active
/// ordinal, not other surrounding tabs, HTML, snapshots, titles or cookies.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fields {
    pub why: bool,
    pub notes: bool,
}
#[derive(Clone, Copy)]
pub struct Request {
    pub nonce: u64,
    pub checkpoint: u64,
    pub ordinal: usize,
    pub fields: Fields,
}
#[derive(Clone, Copy)]
pub struct Consent {
    pub nonce: u64,
    pub fields: Fields,
}
/// The host constructs this only from its actual restore transaction, after
/// creating a new ordinary window and binding the saved active ordinal to its
/// allocated tab/controller and verified loading of that requested document.
/// Never mint it by matching an address on an unrelated existing tab.
pub struct RestoreReceipt<'a> {
    pub nonce: u64,
    pub checkpoint: u64,
    pub ordinal: usize,
    pub source_window: u64,
    pub source_workspace: u32,
    pub destination: Owner<'a>,
    pub newly_restored: bool,
    /// Includes all existing contextual-return states, not just this slot.
    pub context_empty: bool,
}
struct Stamp {
    profile: u64,
    window: u64,
    workspace: u32,
    tab: u64,
    controller: u64,
    navigation: u64,
    epoch: u64,
    url: String,
}
impl Stamp {
    fn new(o: Owner<'_>) -> Self {
        Self {
            profile: o.profile,
            window: o.window,
            workspace: o.workspace,
            tab: o.tab,
            controller: o.controller,
            navigation: o.navigation,
            epoch: o.epoch,
            url: o.url.to_owned(),
        }
    }
    fn owner(&self) -> Owner<'_> {
        Owner {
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
struct Text {
    why: Option<String>,
    notes: Option<String>,
}
impl Text {
    fn from_row(row: &Checkpoint, fields: Fields) -> Result<Self, Error> {
        if (!fields.why && !fields.notes)
            || (fields.why && (row.why.is_empty() || row.why.len() > WHY_MAX))
            || (fields.notes && (row.notes.is_empty() || row.notes.len() > NOTES_MAX))
        {
            return Err(Error::NotSelected);
        }
        Ok(Self {
            why: fields.why.then(|| row.why.clone()),
            notes: fields.notes.then(|| row.notes.clone()),
        })
    }
    fn matches(&self, row: &Checkpoint) -> bool {
        self.why.as_deref().is_none_or(|v| v == row.why)
            && self.notes.as_deref().is_none_or(|v| v == row.notes)
    }
}
struct Payload {
    source: Stamp,
    revision: u64,
    review_epoch: u64,
    request: Request,
    saved_at: u64,
    text: Text,
    reviewed_at: u64,
    preview_seen: bool,
}
fn active_row<'a>(
    store: &'a TaskCheckpoints,
    source: Owner<'_>,
    request: Request,
) -> Option<&'a Checkpoint> {
    let row = store.get(request.checkpoint)?;
    (row.active == request.ordinal
        && row.return_page(source.workspace, request.ordinal) == Some(source.url)
        && row.restored_session().is_ok())
    .then_some(row)
}
fn within(now: u64, start: u64, limit: u64) -> bool {
    now.checked_sub(start)
        .is_some_and(|elapsed| elapsed <= limit)
}
impl Payload {
    fn current(&self, store: &TaskCheckpoints, source: Option<Source<'_>>) -> bool {
        let Some(s) = source else {
            return false;
        };
        self.source.owner() == s.owner
            && self.revision == s.revision
            && active_row(store, s.owner, self.request)
                .is_some_and(|row| row.saved_at == self.saved_at && self.text.matches(row))
    }
    fn current_review(
        &self,
        store: &TaskCheckpoints,
        source: Option<Source<'_>>,
        now: u64,
    ) -> bool {
        source.is_some_and(|s| s.foreground && s.review_epoch == self.review_epoch)
            && self.current(store, source)
            && within(now, self.reviewed_at, REVIEW_MAX_MS)
    }
}
/// Render only as literal text in a trusted UI. This is not a serialized
/// command or page script. No Clone/Debug/Serialize (contains private text).
pub struct Preview<'a> {
    pub nonce: u64,
    pub source_workspace: u32,
    pub checkpoint: u64,
    pub ordinal: usize,
    pub url: &'a str,
    pub why: Option<&'a str>,
    pub notes: Option<&'a str>,
}
enum Pending {
    Review(Payload),
    Approved(Payload, u64),
}
impl Pending {
    fn nonce(&self) -> u64 {
        match self {
            Self::Review(p) | Self::Approved(p, _) => p.request.nonce,
        }
    }
}

/// One in-memory candidate per owning source window. Host must cancel this on
/// unrelated restore, workspace/profile teardown, panel changes or abandoned
/// review; it must not silently retry a ticket. Old nonces cannot be reused.
#[derive(Default)]
pub struct Transfer {
    high_water: u64,
    pending: Option<Pending>,
}
impl Transfer {
    pub fn cancel(&mut self) {
        self.pending = None;
    }
    pub fn begin(
        &mut self,
        store: &TaskCheckpoints,
        source: Source<'_>,
        request: Request,
        now: u64,
    ) -> Result<(), Error> {
        if request.nonce <= self.high_water {
            return Err(Error::Stale);
        }
        self.high_water = request.nonce;
        self.cancel();
        if !source.owner.valid()
            || source.owner.workspace == 0
            || !source.foreground
            || source.revision == 0
            || source.review_epoch == 0
        {
            return Err(Error::Unavailable);
        }
        let row = active_row(store, source.owner, request).ok_or(Error::Unavailable)?;
        let text = Text::from_row(row, request.fields)?;
        self.pending = Some(Pending::Review(Payload {
            source: Stamp::new(source.owner),
            revision: source.revision,
            review_epoch: source.review_epoch,
            request,
            saved_at: row.saved_at,
            text,
            reviewed_at: now,
            preview_seen: false,
        }));
        Ok(())
    }
    pub fn preview(
        &mut self,
        store: &TaskCheckpoints,
        source: Option<Source<'_>>,
        now: u64,
    ) -> Option<Preview<'_>> {
        if let Some(Pending::Review(p)) = &self.pending {
            if !p.current_review(store, source, now) {
                self.cancel();
                return None;
            }
        }
        let Some(Pending::Review(p)) = &mut self.pending else {
            return None;
        };
        p.preview_seen = true;
        Some(Preview {
            nonce: p.request.nonce,
            source_workspace: p.source.workspace,
            checkpoint: p.request.checkpoint,
            ordinal: p.request.ordinal,
            url: &p.source.url,
            why: p.text.why.as_deref(),
            notes: p.text.notes.as_deref(),
        })
    }
    /// Require explicit consent to exactly the previewed fields and ticket. A
    /// queued old consent must not cancel a newer distinct review.
    pub fn approve(
        &mut self,
        store: &TaskCheckpoints,
        source: Option<Source<'_>>,
        consent: Consent,
        now: u64,
    ) -> Result<(), Error> {
        if self.pending.as_ref().map(Pending::nonce) != Some(consent.nonce) {
            return Err(Error::Stale);
        }
        let Some(Pending::Review(p)) = self.pending.take() else {
            return Err(Error::Stale);
        };
        if !p.preview_seen
            || !p.current_review(store, source, now)
            || p.request.fields != consent.fields
        {
            return Err(Error::Stale);
        }
        self.pending = Some(Pending::Approved(p, now));
        Ok(())
    }
    /// Consume one exact approved restore. Current owner, row, profile and
    /// receipt must all be revalidated in the event installing the card. No
    /// filesystem/DOM/native calls occur between these pure checks and install.
    pub fn deliver(
        &mut self,
        store: &TaskCheckpoints,
        source: Option<Source<'_>>,
        receipt: RestoreReceipt<'_>,
        destination: Option<Owner<'_>>,
        slot: &mut ContextSlot,
        now: u64,
    ) -> Result<(), Error> {
        if self.pending.as_ref().map(Pending::nonce) != Some(receipt.nonce) {
            return Err(Error::Stale);
        }
        let Some(Pending::Approved(p, approved_at)) = self.pending.take() else {
            return Err(Error::Stale);
        };
        if !p.current(store, source) || !within(now, approved_at, RESTORE_MAX_MS) {
            return Err(Error::Stale);
        }
        let dest = destination.ok_or(Error::Unavailable)?;
        if slot.card.is_some() || !receipt.context_empty {
            return Err(Error::Occupied);
        }
        if !receipt.newly_restored
            || receipt.checkpoint != p.request.checkpoint
            || receipt.ordinal != p.request.ordinal
            || receipt.source_window != p.source.window
            || receipt.source_workspace != p.source.workspace
            || !dest.valid()
            || dest != receipt.destination
            || dest.profile != p.source.profile
            || dest.window == p.source.window
            || dest.workspace != 0
            || dest.url != p.source.url
        {
            return Err(Error::Unavailable);
        }
        slot.card = Some(Card {
            destination: Stamp::new(dest),
            source_workspace: p.source.workspace,
            text: p.text,
        });
        Ok(())
    }
}
struct Card {
    destination: Stamp,
    source_workspace: u32,
    text: Text,
}
/// Intentionally independent runtime copy, not an ID pointing into another
/// workspace. Never serialize/auto-reopen it or use it as an address action.
#[derive(Default)]
pub struct ContextSlot {
    card: Option<Card>,
}
pub struct Context<'a> {
    pub source_workspace: u32,
    pub why: Option<&'a str>,
    pub notes: Option<&'a str>,
}
impl ContextSlot {
    pub fn discard(&mut self) {
        self.card = None;
    }
    /// A mismatching or missing active document permanently discards the copy.
    /// After deliberate transfer, the copy is local until discarded; it does
    /// not scan the source workspace or recollect updated source notes.
    pub fn view(&mut self, current: Option<Owner<'_>>) -> Option<Context<'_>> {
        if self.card.as_ref().map(|c| c.destination.owner()) != current {
            self.discard();
        }
        let c = self.card.as_ref()?;
        Some(Context {
            source_workspace: c.source_workspace,
            why: c.text.why.as_deref(),
            notes: c.text.notes.as_deref(),
        })
    }
}
