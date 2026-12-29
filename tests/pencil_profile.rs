//! Sidecar seam only. Real profile locks/codec, no UI or BrowserData changes.
use literust_browser::{
    local_profiles::{self, Catalog},
    page_evidence::Page,
    pencil_drawing::{Color, Owner, Point, Viewport, Width},
    pencil_profile::{PencilSlot, Scope},
    profile::ProfileLock,
    protected_data,
};
use std::{fs, path::PathBuf};
const FILE: &str = "pencil-drawings.json";

fn owner() -> Owner<'static> {
    Owner {
        page: Page {
            request: 8,
            window: 7,
            workspace: 0,
            tab: 6,
            view: 5,
            navigation: 4,
            eligible: true,
            url: "https://example.invalid/scene",
        },
        frame: "top",
        loader: "stable",
        epoch: 2,
        viewport: Viewport {
            left: 0,
            top: 0,
            width: 800,
            height: 600,
            dpi: 96,
            zoom_bp: 10000,
            scroll_x: 0,
            scroll_y: 0,
        },
    }
}
const POINTS: [Point; 2] = [Point(0, 0), Point(65535, 65535)];
struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!(
            "literust-pencil-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
#[test]
fn lock_bound_explicit_save_never_writes_browsing_metadata_or_on_access() {
    let f = Fixture::new("untouched");
    let meta = f.0.join("browser-data.json");
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let raw = protected_data::seal(br#"{"notes":"keep"}"#).unwrap();
    fs::write(&meta, &raw).unwrap();
    let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let path = f.0.join(FILE);
    assert!(!path.exists());
    assert!(PencilSlot::new(Scope::PrivateSession).is_err());
    let o = owner();
    let mut bad = o;
    bad.page.eligible = false;
    assert!(slot.begin(bad).is_err());
    let mut draft = slot.begin(o).unwrap();
    draft
        .add(Some(o), Color::Blue, Width::Thin, &POINTS)
        .unwrap();
    assert!(!path.exists());
    assert_eq!(fs::read(&meta).unwrap(), raw);
    let id = slot.save(&mut draft, || Some(o)).unwrap();
    let saved = fs::read(&path).unwrap();
    assert_eq!(fs::read(&meta).unwrap(), raw);
    assert!(id > 0);
    let clear = protected_data::open(&saved).unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&clear).unwrap();
    assert_eq!(parsed["drawings"][0]["id"], id);
    #[cfg(windows)]
    assert_ne!(saved, clear);
    let mut empty = slot.begin(o).unwrap();
    assert!(slot.save(&mut empty, || Some(o)).is_err());
    let mut again = slot.open(o, id).unwrap();
    assert_eq!(again.strokes(Some(o)).unwrap()[0].points(), &POINTS);
    // Exact no-op must not reseal or change committed bytes.
    assert_eq!(slot.save(&mut again, || Some(o)).unwrap(), id);
    assert_eq!(fs::read(&path).unwrap(), saved);
    let mut d = slot.open(o, id).unwrap();
    slot.delete(&mut d, || Some(o)).unwrap();
    assert!(path.exists(), "watermark is retained");
    assert!(slot.open(o, id).is_err());
    assert_eq!(fs::read(&meta).unwrap(), raw);
}
#[test]
fn two_live_locks_and_stale_writes_cannot_cross_or_overwrite_slot() {
    let a = Fixture::new("a");
    let b = Fixture::new("b");
    let la = ProfileLock::acquire(&a.0).unwrap();
    let lb = ProfileLock::acquire(&b.0).unwrap();
    let sa = PencilSlot::new(Scope::Profile(&la)).unwrap();
    let sb = PencilSlot::new(Scope::Profile(&lb)).unwrap();
    let o = owner();
    let mut d = sa.begin(o).unwrap();
    d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
    assert!(
        sb.save(&mut d, || Some(o)).is_err(),
        "must be bound to the creating lock"
    );
    assert!(!b.0.join(FILE).exists());
    let mut d1 = sa.begin(o).unwrap();
    let mut d2 = sa.begin(o).unwrap();
    for d in [&mut d1, &mut d2] {
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
    }
    let id = sa.save(&mut d1, || Some(o)).unwrap();
    let path = a.0.join(FILE);
    let bytes = fs::read(&path).unwrap();
    assert!(sa.save(&mut d2, || Some(o)).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let mut d = sa.open(o, id).unwrap();
    let mut changed = o;
    changed.epoch += 1;
    assert!(sa.delete(&mut d, || Some(changed)).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(sb.open(o, id).is_err());
}
#[test]
fn unsupported_corrupt_and_missing_current_bytes_are_never_replaced() {
    let f = Fixture::new("malformed");
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let s = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let path = f.0.join(FILE);
    let o = owner();
    let mut first = s.begin(o).unwrap();
    first
        .add(Some(o), Color::Blue, Width::Thin, &POINTS)
        .unwrap();
    let id = s.save(&mut first, || Some(o)).unwrap();
    let mut stale = s.open(o, id).unwrap();
    stale
        .add(Some(o), Color::Amber, Width::Thick, &POINTS)
        .unwrap();
    let huge = format!("\"{}\"", "x".repeat(256 * 1024 + 1));
    for raw in [r#"{"version":2,"future": 1}"#, "null", "{", "[ 1 ]", &huge] {
        let sealed = protected_data::seal(raw.as_bytes()).unwrap();
        fs::write(&path, &sealed).unwrap();
        assert!(s.begin(o).is_err());
        assert!(s.open(o, id).is_err());
        assert_eq!(fs::read(&path).unwrap(), sealed);
    }
    let malformed = fs::read(&path).unwrap();
    assert!(s.save(&mut stale, || Some(o)).is_err());
    assert_eq!(fs::read(&path).unwrap(), malformed);
    // Failed write after a draft captured an absent path must not overwrite a directory.
    fs::remove_file(&path).unwrap();
    let mut d = s.begin(o).unwrap();
    d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
    fs::create_dir(&path).unwrap();
    fs::write(path.join("keep"), b"data").unwrap();
    assert!(s.save(&mut d, || Some(o)).is_err());
    assert_eq!(fs::read(path.join("keep")).unwrap(), b"data");
}
#[cfg(unix)]
#[test]
fn refuses_link_in_slot_instead_of_reading_or_replacing_target() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new("links");
    let other = Fixture::new("outside");
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let s = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let o = owner();
    let p = f.0.join(FILE);
    let target = other.0.join("user-file");
    fs::write(&target, b"unrelated").unwrap();
    let mut d = s.begin(o).unwrap();
    d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
    symlink(&target, &p).unwrap();
    assert!(s.begin(o).is_err());
    assert!(s.save(&mut d, || Some(o)).is_err());
    assert_eq!(fs::read_link(&p).unwrap(), target);
    assert_eq!(fs::read(&target).unwrap(), b"unrelated");
}
#[test]
fn real_catalog_rename_archive_restore_retains_local_marks_without_browser_profile_migration() {
    let f = Fixture::new("archive");
    let c = Catalog::create_profile(&f.0, "Proof").unwrap();
    let id = c
        .profiles
        .iter()
        .find(|p| p.name == "Proof")
        .unwrap()
        .id
        .clone();
    let p = local_profiles::root(&f.0, &id).unwrap();
    let (_, lock) = Catalog::activate(&f.0, &id).unwrap();
    let s = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let o = owner();
    let mut d = s.begin(o).unwrap();
    d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
    let drawing = s.save(&mut d, || Some(o)).unwrap();
    let bytes = fs::read(p.join(FILE)).unwrap();
    Catalog::edit(&f.0, |catalog| catalog.update(&id, "Renamed Proof", "")).unwrap();
    assert_eq!(fs::read(p.join(FILE)).unwrap(), bytes);
    assert!(s.open(o, drawing).is_ok());
    // Even a catalogue caller naming another current profile cannot archive
    // a profile while this guard is in use.
    assert!(Catalog::delete(&f.0, &id, "main").is_err());
    assert_eq!(fs::read(p.join(FILE)).unwrap(), bytes);
    drop(lock);
    let (_, main) = Catalog::activate(&f.0, "main").unwrap();
    drop(main);
    Catalog::delete(&f.0, &id, "main").unwrap();
    assert!(!p.exists());
    Catalog::restore(&f.0, &id).unwrap();
    assert_eq!(fs::read(p.join(FILE)).unwrap(), bytes);
    let (catalog, restored) = Catalog::activate(&f.0, &id).unwrap();
    assert_eq!(
        catalog.profiles.iter().find(|p| p.id == id).unwrap().name,
        "Renamed Proof"
    );
    let s = PencilSlot::new(Scope::Profile(&restored)).unwrap();
    assert!(s.open(o, drawing).is_ok());
}

#[test]
fn same_lock_concurrent_commits_are_serialized_not_blind_replacements() {
    // Two simultaneous future call sites can hold a shared reference to the
    // *same* ProfileLock. The slot, not a caller timing assumption, must
    // serialize the compare-and-commit on that instance.
    let f = Fixture::new("race");
    let lock = ProfileLock::acquire(&f.0).unwrap();
    for _ in 0..25 {
        let ready = std::sync::Barrier::new(2);
        let (a, b) = std::thread::scope(|scope| {
            let run = || {
                let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
                let o = owner();
                let mut d = slot.begin(o).unwrap();
                d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
                ready.wait();
                slot.save(&mut d, || Some(o))
            };
            let first = scope.spawn(run);
            let second = scope.spawn(run);
            (first.join().unwrap(), second.join().unwrap())
        });
        assert_eq!(
            usize::from(a.is_ok()) + usize::from(b.is_ok()),
            1,
            "both live writes passed CAS"
        );
    }
}

#[cfg(unix)]
#[test]
fn staging_write_failure_keeps_existing_sidecar_byte_exact() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new("write-fail");
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let s = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let o = owner();
    let p = f.0.join(FILE);
    let mut d = s.begin(o).unwrap();
    d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
    let id = s.save(&mut d, || Some(o)).unwrap();
    let before = fs::read(&p).unwrap();
    let mut edit = s.open(o, id).unwrap();
    edit.add(Some(o), Color::Amber, Width::Medium, &POINTS)
        .unwrap();
    fs::set_permissions(&f.0, fs::Permissions::from_mode(0o500)).unwrap();
    let result = s.save(&mut edit, || Some(o));
    fs::set_permissions(&f.0, fs::Permissions::from_mode(0o700)).unwrap();
    // In a privileged root process the mode is advisory; use a real user to
    // claim the failure scenario, never pretend elevated writes were denied.
    assert!(result.is_err(), "test requires ordinary non-root process");
    assert_eq!(fs::read(&p).unwrap(), before);
    assert!(!edit.is_indeterminate());
    assert_eq!(edit.strokes(Some(o)).unwrap().len(), 2);
    assert_eq!(s.save(&mut edit, || Some(o)).unwrap(), id);
    assert!(edit.strokes(Some(o)).is_err());
}

#[test]
fn owned_pending_draft_cannot_be_rebound_after_same_profile_lock_is_reacquired() {
    let f = Fixture::new("lock-aba");
    let o = owner();
    let mut d = {
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let mut d = {
            let url = o.page.url.to_owned();
            let mut borrowed = o;
            borrowed.page.url = &url;
            slot.begin(borrowed).unwrap()
        };
        d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
        d
    };
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    assert!(slot.save(&mut d, || Some(o)).is_err());
    assert!(d.strokes(Some(o)).is_err());
    assert!(!f.0.join(FILE).exists());
}

#[test]
fn successful_save_consumes_authority_not_failed_draft_and_stale_owner_stays_dead() {
    let f = Fixture::new("retained");
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let s = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let o = owner();
    let mut d = s.begin(o).unwrap();
    d.add(Some(o), Color::Blue, Width::Thin, &POINTS).unwrap();
    let p = f.0.join(FILE);
    fs::create_dir(&p).unwrap();
    assert!(s.save(&mut d, || Some(o)).is_err());
    assert_eq!(d.strokes(Some(o)).unwrap()[0].points(), &POINTS);
    fs::remove_dir(&p).unwrap();
    let id = s.save(&mut d, || Some(o)).unwrap();
    assert!(
        d.strokes(Some(o)).is_err(),
        "successful commit retires the draft"
    );
    let mut edit = s.open(o, id).unwrap();
    let mut changed = o;
    changed.epoch += 2;
    assert!(s.delete(&mut edit, || Some(changed)).is_err());
    assert!(edit.strokes(Some(o)).is_err());
}
