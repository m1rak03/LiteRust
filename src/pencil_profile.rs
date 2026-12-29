//! An optional account-sealed *sidecar* inside an already exclusively owned
//! profile. Never part of BrowserData/flatten, opened on navigation, copied to
//! metadata backups, or created at activation. Future hosts must call only on
//! explicit owner-approved operations and use the live profile lock retained
//! by the normal catalog activation. No network, sync or cross-profile path API.
//! Persistent drawings are limited to ordinary workspace 0 until named
//! workspace IDs have a durable non-reusable identity. Existing files stay intact.
use crate::{
    pencil_drawing::{self as model, Color, Draft, Owner, Point, Stroke, Width},
    profile::{self, ProfileLock},
    protected_data,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

const NAME: &str = "pencil-drawings.json";
// Limit sealed bytes before decryption as well as model bytes after decrypt.
// Envelope allowance is deliberately modest, independent of 8 MiB metadata.
const SEALED_MAX: u64 = (model::MAX_STORE_BYTES + 64 * 1024) as u64;

pub enum Scope<'a> {
    PrivateSession,
    Profile(&'a ProfileLock),
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Changed,
    /// The atomic writer reported failure, and the prior slot could not be
    /// proved unchanged. Do not retry this draft; require explicit reload
    /// and user disposition of the retained local drawing.
    Indeterminate,
    Storage(io::ErrorKind),
    Model(model::Error),
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Storage(e.kind())
    }
}
impl From<model::Error> for Error {
    fn from(e: model::Error) -> Self {
        Self::Model(e)
    }
}
fn is_link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.file_type().is_symlink()
    }
}
fn regular(m: &fs::Metadata) -> bool {
    m.is_file() && !is_link(m)
}

/// An ordinary profile guard, not an arbitrary caller-provided path.
/// No Clone/Copy or serialized tokens. Lifetime is bounded by the owning
/// ProfileLock. The per-lock gate serializes even simultaneous callers.
pub struct PencilSlot<'a> {
    guard: &'a ProfileLock,
}
struct Current {
    sealed: Vec<u8>,
    raw: Vec<u8>,
}
type BeforeReplace<'a> = dyn FnMut() -> Result<(), Error> + 'a;
fn ordinary(owner: Owner<'_>) -> bool {
    owner.valid() && owner.page.workspace == 0
}

/// A pending draft is bound to its exact lock instance, not just a path or
/// drawing ID. Neither the captured sealed bytes nor the inner Draft can be
/// substituted by a caller. No sidecar I/O takes place during editing.
pub struct ProfileDraft {
    lock_token: Weak<()>,
    prior: Option<Vec<u8>>,
    draft: Draft,
    uncertain: bool,
}
impl ProfileDraft {
    /// Explicit dismissal, also used after an acknowledged commit. It never
    /// deletes a saved drawing or touches any file.
    pub fn dismiss(&mut self) {
        self.draft.dismiss();
        self.prior = None;
        self.uncertain = false;
    }
    pub fn is_indeterminate(&self) -> bool {
        self.uncertain
    }
    fn check(&mut self, now: Option<Owner<'_>>) -> Result<(), Error> {
        if self.lock_token.upgrade().is_none() {
            self.dismiss();
            return Err(Error::Unavailable);
        }
        if let Err(e) = self.draft.validate(now.filter(|o| ordinary(*o))) {
            self.dismiss();
            return Err(e.into());
        }
        Ok(())
    }
    pub fn add(
        &mut self,
        now: Option<Owner<'_>>,
        color: Color,
        width: Width,
        points: &[Point],
    ) -> Result<(), Error> {
        self.check(now)?;
        if self.uncertain {
            return Err(Error::Indeterminate);
        }
        self.draft
            .add(now, color, width, points)
            .map_err(Into::into)
    }
    pub fn undo(&mut self, now: Option<Owner<'_>>) -> Result<bool, Error> {
        self.check(now)?;
        if self.uncertain {
            return Err(Error::Indeterminate);
        }
        self.draft.undo(now).map_err(Into::into)
    }
    pub fn strokes(&mut self, now: Option<Owner<'_>>) -> Result<&[Stroke], Error> {
        self.check(now)?;
        self.draft.strokes(now).map_err(Into::into)
    }
}
impl<'lock> PencilSlot<'lock> {
    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn same_fixture_lock(&self, token: &Weak<()>) -> bool {
        Weak::ptr_eq(&Arc::downgrade(self.guard.pencil_token()), token)
    }

    /// This constructor is inert. A private session cannot acquire a slot.
    pub fn new(scope: Scope<'lock>) -> Result<Self, Error> {
        match scope {
            Scope::PrivateSession => Err(Error::Unavailable),
            Scope::Profile(guard) => Ok(Self { guard }),
        }
    }
    fn path(&self) -> Result<PathBuf, Error> {
        let root = self.guard.owned_root().ok_or(Error::Unavailable)?;
        let meta = fs::symlink_metadata(root)?;
        if !meta.is_dir()
            || is_link(&meta)
            || root.canonicalize()? != root
            || !regular(&fs::symlink_metadata(root.join("profile.lock"))?)
        {
            return Err(Error::Unavailable);
        }
        Ok(root.join(NAME))
    }
    fn read_sealed(&self) -> Result<Option<Vec<u8>>, Error> {
        let p = self.path()?;
        match fs::symlink_metadata(&p) {
            Ok(meta) if regular(&meta) => {}
            Ok(_) => return Err(Error::Unavailable),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        Ok(Some(profile::read_limited(&p, SEALED_MAX)?))
    }
    fn read(&self) -> Result<Option<Current>, Error> {
        let Some(sealed) = self.read_sealed()? else {
            return Ok(None);
        };
        // A sidecar has no earlier plaintext Windows schema. Do not migrate
        // or silently interpret an unsealed Windows file as a valid drawing.
        if !protected_data::is_current_format(&sealed) {
            return Err(Error::Storage(io::ErrorKind::InvalidData));
        }
        let raw = protected_data::open(&sealed)?;
        if raw.len() > model::MAX_STORE_BYTES {
            return Err(model::Error::Limit.into());
        }
        Ok(Some(Current { sealed, raw }))
    }
    pub fn begin(&self, owner: Owner<'_>) -> Result<ProfileDraft, Error> {
        if !ordinary(owner) {
            return Err(Error::Unavailable);
        }
        let _serial = self.guard.pencil_transaction()?;
        let prev = self.read()?;
        let draft = Draft::begin(owner, prev.as_ref().map(|v| v.raw.as_slice()))?;
        Ok(ProfileDraft {
            lock_token: Arc::downgrade(self.guard.pencil_token()),
            uncertain: false,
            prior: prev.map(|v| v.sealed),
            draft,
        })
    }
    /// Only the explicit user-selected ID. Never called from navigation/restore.
    pub fn open(&self, owner: Owner<'_>, id: u64) -> Result<ProfileDraft, Error> {
        if !ordinary(owner) {
            return Err(Error::Unavailable);
        }
        let _serial = self.guard.pencil_transaction()?;
        let prev = self.read()?.ok_or(model::Error::NotFound)?;
        let draft = Draft::open_explicit(owner, &prev.raw, id)?;
        Ok(ProfileDraft {
            lock_token: Arc::downgrade(self.guard.pencil_token()),
            uncertain: false,
            prior: Some(prev.sealed),
            draft,
        })
    }
    fn compare(
        &self,
        d: &mut ProfileDraft,
        now: Option<Owner<'_>>,
    ) -> Result<Option<Current>, Error> {
        // Check the live owner before touching disk, including stale/expired
        // or private pages for which no eligible stamp exists.
        d.check(now)?;
        if !Weak::ptr_eq(&Arc::downgrade(self.guard.pencil_token()), &d.lock_token) {
            return Err(Error::Unavailable);
        }
        if d.uncertain {
            return Err(Error::Indeterminate);
        }
        let cur = self.read()?;
        if cur.as_ref().map(|v| v.sealed.as_slice()) != d.prior.as_deref() {
            return Err(Error::Changed);
        }
        Ok(cur)
    }
    fn matches_prior(&self, cur: Option<&Current>) -> Result<(), Error> {
        if self.read_sealed()?.as_deref() != cur.map(|v| v.sealed.as_slice()) {
            return Err(Error::Changed);
        }
        Ok(())
    }
    fn commit_with<'a>(
        &self,
        d: &mut ProfileDraft,
        raw: &[u8],
        cur: Option<Current>,
        live: &mut impl FnMut() -> Option<Owner<'a>>,
        write: impl FnOnce(&Path, &[u8], &mut BeforeReplace<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if cur.as_ref().is_some_and(|v| v.raw == raw) {
            // A no-op is still an acknowledged explicit save. Recheck both
            // bytes and ownership, rather than claiming success for a stale row.
            d.check(live())?;
            self.matches_prior(cur.as_ref())?;
            return d.check(live());
        }
        let sealed = protected_data::seal(raw)?;
        if sealed.len() as u64 > SEALED_MAX {
            return Err(model::Error::Limit.into());
        }
        d.check(live())?;
        self.matches_prior(cur.as_ref())?;
        let path = self.path()?;
        let mut checked = false;
        let mut allowed = false;
        let result = {
            let mut before_replace = || {
                if std::mem::replace(&mut checked, true) {
                    return Err(Error::Unavailable);
                }
                // The staging write and fsync have completed. No publication
                // yet. Revalidate live ownership both around the exact CAS
                // read and immediately before rename. The cooperative profile
                // transaction excludes other sidecar commits, not external
                // same-account filesystem edits or native compositor events.
                d.check(live())?;
                self.matches_prior(cur.as_ref())?;
                d.check(live())?;
                allowed = true;
                Ok(())
            };
            write(&path, &sealed, &mut before_replace)
        };
        if !allowed {
            // The guarded writer guarantees no rename before a successful
            // guard. A surprising success without the guard is indeterminate.
            return result.and(Err(Error::Indeterminate));
        }
        // A native invalidation racing the OS operation cannot be rolled
        // back by this API. Never authorize a retry or a success receipt for
        // a departed/expired owner after replacement might have happened.
        if d.check(live()).is_err() {
            return Err(Error::Indeterminate);
        }
        if let Err(error) = result {
            // Directory fsync can fail after rename. Only an exact original
            // slot justifies a determinate ordinary I/O failure.
            return match self.matches_prior(cur.as_ref()) {
                Ok(()) => Err(error),
                Err(_) => Err(Error::Indeterminate),
            };
        }
        Ok(())
    }
    fn finish(d: &mut ProfileDraft, result: Result<(), Error>) -> Result<(), Error> {
        match result {
            Ok(()) => {
                d.dismiss();
                Ok(())
            }
            Err(Error::Indeterminate) => {
                d.uncertain = true;
                Err(Error::Indeterminate)
            }
            Err(error) => Err(error),
        }
    }
    fn save_with<'a>(
        &self,
        d: &mut ProfileDraft,
        mut live: impl FnMut() -> Option<Owner<'a>>,
        write: impl FnOnce(&Path, &[u8], &mut BeforeReplace<'_>) -> Result<(), Error>,
    ) -> Result<u64, Error> {
        let _serial = self.guard.pencil_transaction()?;
        let now = live();
        let cur = self.compare(d, now)?;
        let (id, raw) = d
            .draft
            .prepare_save(now, cur.as_ref().map(|v| v.raw.as_slice()))?;
        let result = self.commit_with(d, &raw, cur, &mut live, write);
        Self::finish(d, result)?;
        Ok(id)
    }
    /// One explicit save only, with a freshly acquired live lease callback.
    /// The caller must check authoritative native identity/revocation/time on
    /// EVERY invocation; a captured Copy Owner is not a lease. The callback
    /// is synchronous under the owning profile transaction: it must not
    /// reenter this slot or run an asynchronous/queued operation.
    /// Neither this callback nor the cooperative lock is atomic with the
    /// native page/compositor. A product adapter must still prove its event/
    /// commit ordering before activation. On acknowledged success the draft
    /// is retired; determinate ordinary I/O failure permits only a fresh
    /// explicit action with exact CAS. Indeterminate outcomes prohibit retry.
    pub fn save<'a>(
        &self,
        d: &mut ProfileDraft,
        live: impl FnMut() -> Option<Owner<'a>>,
    ) -> Result<u64, Error> {
        self.save_with(d, live, |path, sealed, guard| {
            profile::atomic_write_guarded(path, sealed, guard)
        })
    }
    fn delete_with<'a>(
        &self,
        d: &mut ProfileDraft,
        mut live: impl FnMut() -> Option<Owner<'a>>,
        write: impl FnOnce(&Path, &[u8], &mut BeforeReplace<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let _serial = self.guard.pencil_transaction()?;
        let now = live();
        let cur = self.compare(d, now)?;
        let raw = d
            .draft
            .prepare_delete(now, cur.as_ref().map(|v| v.raw.as_slice()))?;
        let result = self.commit_with(d, &raw, cur, &mut live, write);
        Self::finish(d, result)
    }
    /// Explicit deletion of a selected ordinary-workspace drawing only, under
    /// the same live/guarded transaction contract as save. Never unlink the slot.
    pub fn delete<'a>(
        &self,
        d: &mut ProfileDraft,
        live: impl FnMut() -> Option<Owner<'a>>,
    ) -> Result<(), Error> {
        self.delete_with(d, live, |path, sealed, guard| {
            profile::atomic_write_guarded(path, sealed, guard)
        })
    }
}

#[cfg(test)]
mod retry_contract {
    use super::*;
    use crate::page_evidence::Page;
    use crate::pencil_drawing::Viewport;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "literust-pencil-retry-{}",
                profile::unique_id().unwrap()
            ));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn owner() -> Owner<'static> {
        Owner {
            page: Page {
                request: 1,
                window: 2,
                workspace: 0,
                tab: 3,
                view: 4,
                navigation: 5,
                eligible: true,
                url: "https://example.invalid/drawing",
            },
            frame: "top",
            loader: "document",
            epoch: 1,
            viewport: Viewport {
                left: 0,
                top: 0,
                width: 600,
                height: 400,
                dpi: 96,
                zoom_bp: 10000,
                scroll_x: 0,
                scroll_y: 0,
            },
        }
    }
    const POINTS: [Point; 2] = [Point(0, 0), Point(200, 300)];
    fn synthetic_after_rename(
        path: &Path,
        sealed: &[u8],
        guard: &mut BeforeReplace<'_>,
    ) -> Result<(), Error> {
        profile::atomic_write_guarded(path, sealed, guard)?;
        // Deterministic simulation of failure reported *after* a rename
        // became visible. Not a claim of actual filesystem fsync failure.
        Err(io::Error::other("synthetic post-rename uncertainty").into())
    }
    fn staged(root: &Path) -> bool {
        fs::read_dir(root).unwrap().any(|v| {
            let name = v.unwrap().file_name();
            name.to_str()
                .is_some_and(|v| v.starts_with(".literust-") && v.ends_with(".pending"))
        })
    }
    #[test]
    fn stale_owner_at_replace_cannot_save() {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let o = owner();
        let mut d = slot.begin(o).unwrap();
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
        let mut seen = 0;
        let result = slot.save(&mut d, || {
            if staged(&f.0) {
                seen += 1;
                // First late lease check succeeds while real staging exists.
                // Revoke between it and the final pre-replace sample.
                if seen == 2 {
                    return None;
                }
            }
            Some(o)
        });
        assert!(
            result.is_err(),
            "stale owner published a drawing after departure"
        );
        assert_eq!(seen, 2);
        assert!(!f.0.join(NAME).exists());
        assert!(!staged(&f.0));
        assert!(
            d.strokes(Some(o)).is_err(),
            "retired exact draft cannot revive"
        );
        assert!(slot.save(&mut d, || Some(o)).is_err());
    }
    #[test]
    fn staging_guard_rejects_named_owner_and_cleans_delete_without_changing_previous() {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let o = owner();
        let mut d = slot.begin(o).unwrap();
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
        let id = slot.save(&mut d, || Some(o)).unwrap();
        let old = fs::read(f.0.join(NAME)).unwrap();
        let mut selected = slot.open(o, id).unwrap();
        let mut named = o;
        named.page.workspace = 7;
        let mut seen = false;
        assert!(slot
            .delete(&mut selected, || {
                if staged(&f.0) {
                    seen = true;
                    Some(named)
                } else {
                    Some(o)
                }
            })
            .is_err());
        assert!(seen);
        assert_eq!(fs::read(f.0.join(NAME)).unwrap(), old);
        assert!(!staged(&f.0));
        assert!(selected.strokes(Some(o)).is_err());
        assert!(slot.open(o, id).is_ok());
    }
    #[test]
    fn staged_cas_detects_changed_slot_and_leaves_independent_bytes_untouched() {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let o = owner();
        let mut d = slot.begin(o).unwrap();
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
        // Simulate another independent same-account edit arriving during the
        // staging interval. Not a claim of protection from all hostile races.
        let path = f.0.join(NAME);
        let foreign = protected_data::seal(br#"{"version":1,"revision":9,"drawings":[]}"#).unwrap();
        let mut changed = false;
        assert_eq!(
            slot.save(&mut d, || {
                if staged(&f.0) && !changed {
                    fs::write(&path, &foreign).unwrap();
                    changed = true;
                }
                Some(o)
            }),
            Err(Error::Changed)
        );
        assert!(changed);
        assert_eq!(fs::read(&path).unwrap(), foreign);
        assert!(!staged(&f.0));
        assert!(!d.is_indeterminate());
        assert_eq!(d.strokes(Some(o)).unwrap()[0].points(), &POINTS);
        assert_eq!(slot.save(&mut d, || Some(o)), Err(Error::Changed));
        assert_eq!(fs::read(&path).unwrap(), foreign);
    }
    #[test]
    fn owner_lost_after_replace_is_not_acknowledged_or_blindly_retried() {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let o = owner();
        let mut d = slot.begin(o).unwrap();
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
        let path = f.0.join(NAME);
        let mut raced = false;
        assert_eq!(
            slot.save(&mut d, || {
                if path.exists() {
                    // Replacement happened before departure was observed.
                    raced = true;
                    None
                } else {
                    Some(o)
                }
            }),
            Err(Error::Indeterminate)
        );
        assert!(raced);
        assert!(path.exists());
        assert!(slot.open(o, 1).is_ok());
        assert!(!staged(&f.0));
        assert!(d.is_indeterminate());
        assert!(slot.save(&mut d, || Some(o)).is_err());
    }
    #[test]
    fn noop_needs_fresh_authority_and_no_staging() {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let o = owner();
        let mut d = slot.begin(o).unwrap();
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
        let id = slot.save(&mut d, || Some(o)).unwrap();
        let path = f.0.join(NAME);
        let old = fs::read(&path).unwrap();
        let mut edit = slot.open(o, id).unwrap();
        let mut probes = 0;
        assert!(slot
            .save(&mut edit, || {
                assert!(!staged(&f.0));
                probes += 1;
                (probes < 3).then_some(o)
            })
            .is_err());
        assert_eq!(probes, 3);
        assert_eq!(fs::read(path).unwrap(), old);
        assert!(edit.strokes(Some(o)).is_err());
    }
    #[test]
    fn named_workspace_slot_never_opens_or_creates_persistence() {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let mut o = owner();
        o.page.workspace = 4; // A numeric workspace can be deleted/reused.
        assert!(matches!(slot.begin(o), Err(Error::Unavailable)));
        assert!(matches!(slot.open(o, 1), Err(Error::Unavailable)));
        let path = f.0.join(NAME);
        assert!(!path.exists());
        // Even malformed files must not be touched or decoded from named space.
        fs::write(&path, b"opaque existing bytes").unwrap();
        assert!(matches!(slot.begin(o), Err(Error::Unavailable)));
        assert!(matches!(slot.open(o, 1), Err(Error::Unavailable)));
        assert_eq!(fs::read(&path).unwrap(), b"opaque existing bytes");
        // A legacy named row can remain stored without becoming visible to an
        // ordinary owner or being dropped by later ordinary writes/deletion.
        let mut legacy = Draft::begin(o, None).unwrap();
        legacy
            .add(Some(o), Color::Blue, Width::Thin, &POINTS)
            .unwrap();
        let (named_id, raw) = legacy.prepare_save(Some(o), None).unwrap();
        let sealed = protected_data::seal(&raw).unwrap();
        fs::write(&path, &sealed).unwrap();
        assert!(matches!(slot.open(o, named_id), Err(Error::Unavailable)));
        assert_eq!(fs::read(&path).unwrap(), sealed);
        let ordinary = owner();
        assert!(slot.open(ordinary, named_id).is_err());
        let mut d = slot.begin(ordinary).unwrap();
        d.add(Some(ordinary), Color::Amber, Width::Medium, &POINTS)
            .unwrap();
        let id = slot.save(&mut d, || Some(ordinary)).unwrap();
        let mut selected = slot.open(ordinary, id).unwrap();
        slot.delete(&mut selected, || Some(ordinary)).unwrap();
        let read = protected_data::open(&fs::read(&path).unwrap()).unwrap();
        let before: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let after: serde_json::Value = serde_json::from_slice(&read).unwrap();
        assert_eq!(before["drawings"], after["drawings"]);
        assert!(slot.open(ordinary, named_id).is_err());
        assert!(matches!(slot.open(o, named_id), Err(Error::Unavailable)));
    }
    #[test]
    fn post_rename_failure_retains_strokes_but_blocks_any_blind_retry() {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let o = owner();
        let mut d = slot.begin(o).unwrap();
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
        assert_eq!(
            slot.save_with(&mut d, || Some(o), synthetic_after_rename),
            Err(Error::Indeterminate)
        );
        assert!(d.is_indeterminate());
        assert_eq!(d.strokes(Some(o)).unwrap()[0].points(), &POINTS);
        assert_eq!(d.undo(Some(o)), Err(Error::Indeterminate));
        assert_eq!(
            d.add(Some(o), Color::Amber, Width::Thick, &POINTS),
            Err(Error::Indeterminate)
        );
        assert!(slot.open(o, 1).is_ok(), "candidate may in fact be durable");
        // Even if the former absent state returns, this write authority is
        // permanently barred, not silently retried or rebased.
        fs::remove_file(f.0.join(NAME)).unwrap();
        assert_eq!(
            slot.save_with(&mut d, || Some(o), |_, _, _| panic!("blind save")),
            Err(Error::Indeterminate)
        );
        assert_eq!(
            slot.delete_with(&mut d, || Some(o), |_, _, _| panic!("blind delete")),
            Err(Error::Indeterminate)
        );
        let mut later = o;
        later.epoch += 2;
        assert!(d.strokes(Some(later)).is_err());
        assert!(d.strokes(Some(o)).is_err());
    }
    #[test]
    fn determinate_delete_failure_can_be_explicitly_retried_but_uncertain_delete_cannot() {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let o = owner();
        let mut d = slot.begin(o).unwrap();
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
        let id = slot.save(&mut d, || Some(o)).unwrap();
        let mut edit = slot.open(o, id).unwrap();
        let p = f.0.join(NAME);
        let old = fs::read(&p).unwrap();
        let before = |_: &Path, _: &[u8], _: &mut BeforeReplace<'_>| {
            Err(io::Error::from(io::ErrorKind::PermissionDenied).into())
        };
        assert_eq!(
            slot.delete_with(&mut edit, || Some(o), before),
            Err(Error::Storage(io::ErrorKind::PermissionDenied))
        );
        assert_eq!(fs::read(&p).unwrap(), old);
        assert!(!edit.is_indeterminate());
        assert_eq!(edit.strokes(Some(o)).unwrap()[0].points(), &POINTS);
        // Fresh explicit deletion may retry because exact original was read.
        assert_eq!(
            slot.delete_with(&mut edit, || Some(o), synthetic_after_rename),
            Err(Error::Indeterminate)
        );
        assert!(slot.open(o, id).is_err());
        assert!(edit.is_indeterminate());
        assert_eq!(edit.strokes(Some(o)).unwrap()[0].points(), &POINTS);
        fs::write(&p, old).unwrap();
        assert_eq!(
            slot.delete(&mut edit, || Some(o)),
            Err(Error::Indeterminate)
        );
        edit.dismiss();
        assert!(edit.strokes(Some(o)).is_err());
    }
}
