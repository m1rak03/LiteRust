//! Hosted/disposable Windows feasibility test only. No product API or user paths.
use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    mem::{offset_of, size_of},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL, LocalFree,
        },
        Security::{
            Authorization::{
                ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo,
                SE_FILE_OBJECT,
            },
            DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        },
        Storage::FileSystem::*,
    },
    core::{PCWSTR, PWSTR},
};

const MOCK_OLD: &[u8] = b"fixture:opaque-sealed-prior";
const MOCK_NEW: &[u8] = b"fixture:opaque-sealed-next";
const MOCK_STREAM: &[u8] = b"fixture:target-ads";
const DEST: &str = "sidecar.mock";
const STAGE: &str = "staged.mock";
static SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
enum Target {
    Missing,
    Present,
    Busy,
    ReadOnly,
}
impl Target {
    fn category(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Present => "present",
            Self::Busy => "busy",
            Self::ReadOnly => "readonly",
        }
    }
}
fn phase(target: Target, phase: &str, result: &str) {
    // All caller phase/result strings are fixed categories or a synthetic Win32 result code.
    // No descriptor, path, object ID, user data or ciphertext enters diagnostics.
    eprintln!(
        "fixture-stage case={} phase={} result={}",
        target.category(),
        phase,
        result
    );
}

struct OwnedRoot(PathBuf);
impl OwnedRoot {
    fn create() -> Self {
        // Ignore by default and additionally refuse explicit local native execution.
        // This is a fixture scope guard, not a production identity/security primitive.
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        assert_eq!(
            std::env::var("GITHUB_REPOSITORY").as_deref(),
            Ok("m1rak03/LiteRust")
        );
        assert_eq!(
            std::env::var("GITHUB_REF").as_deref(),
            Ok("refs/heads/dot/pencil-save-stage-probe")
        );
        assert_eq!(std::env::var("GITHUB_EVENT_NAME").as_deref(), Ok("push"));
        let runner = PathBuf::from(std::env::var_os("RUNNER_TEMP").expect("hosted runner root"))
            .canonicalize()
            .expect("canonical runner root");
        let supplied = PathBuf::from(
            std::env::var_os("LITERUST_PENCIL_FIXTURE_ROOT").expect("owned fixture root"),
        );
        let temp = supplied.canonicalize().expect("canonical fixture root");
        let run = temp.parent().expect("fixture parent");
        assert!(run.parent() == Some(runner.as_path()));
        assert!(
            run.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("pencil-stage-only-"))
        );
        assert!(temp.file_name().and_then(|n| n.to_str()) == Some("owned-fixture-temp"));
        for p in [&supplied, run] {
            assert_eq!(
                fs::symlink_metadata(p).unwrap().file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0,
                0
            );
        }
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for _ in 0..16 {
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = temp.join(format!(
                "literust-owned-stage-{}-{epoch}-{seq}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => {
                    assert_eq!(
                        path.canonicalize().unwrap(),
                        path,
                        "unexpected fixture canonical root"
                    );
                    assert_eq!(
                        fs::symlink_metadata(&path).unwrap().file_attributes()
                            & FILE_ATTRIBUTE_REPARSE_POINT.0,
                        0
                    );
                    return Self(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create disposable fixture: {:?}", e.kind()),
            }
        }
        panic!("could not create distinct disposable fixture")
    }
    fn stage(&self) -> PathBuf {
        self.0.join(STAGE)
    }
    fn dest(&self) -> PathBuf {
        self.0.join(DEST)
    }
    fn stream(&self) -> PathBuf {
        self.0.join(format!("{DEST}:fixture-stream"))
    }
    fn marker(&self) -> PathBuf {
        self.0.join("cooperative.fixture.lock")
    }
    fn open_root(&self) -> File {
        OpenOptions::new()
            .access_mode(GENERIC_READ.0 | GENERIC_WRITE.0)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&self.0)
            .expect("retained root handle")
    }
    fn lock(&self) -> File {
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(self.marker())
            .unwrap();
        f.try_lock().unwrap();
        f
    }
    fn init(&self, target: Target) -> Option<File> {
        if matches!(target, Target::Missing) {
            return None;
        }
        fs::write(self.dest(), MOCK_OLD).unwrap();
        fs::write(self.stream(), MOCK_STREAM).expect("fixture needs named stream support");
        if matches!(target, Target::ReadOnly) {
            let mut p = fs::metadata(self.dest()).unwrap().permissions();
            p.set_readonly(true);
            fs::set_permissions(self.dest(), p).unwrap();
        }
        if matches!(target, Target::Busy) {
            return Some(
                OpenOptions::new()
                    .read(true)
                    .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
                    .open(self.dest())
                    .unwrap(),
            );
        }
        None
    }
}
impl Drop for OwnedRoot {
    fn drop(&mut self) {
        // Explicit disposable-fixture teardown only, never a product cleanup path.
        if let Ok(meta) = fs::symlink_metadata(self.dest())
            && meta.permissions().readonly()
        {
            let path = self.dest();
            let wide: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            // Clear only the readonly file attribute set in this fixture. No ACL edit.
            let attributes =
                FILE_FLAGS_AND_ATTRIBUTES(meta.file_attributes() & !FILE_ATTRIBUTE_READONLY.0);
            unsafe {
                let _ = SetFileAttributesW(PCWSTR(wide.as_ptr()), attributes);
            }
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn handle(f: &File) -> HANDLE {
    HANDLE(f.as_raw_handle())
}
fn query<T: Default>(f: &File, class: FILE_INFO_BY_HANDLE_CLASS) -> T {
    let mut val = T::default();
    // Only the specific fixed Windows POD types below are used.
    unsafe {
        GetFileInformationByHandleEx(
            handle(f),
            class,
            (&mut val as *mut T).cast::<c_void>(),
            u32::try_from(size_of::<T>()).unwrap(),
        )
        .unwrap();
    }
    val
}
fn id(f: &File) -> FILE_ID_INFO {
    let val: FILE_ID_INFO = query(f, FileIdInfo);
    assert!(
        val.VolumeSerialNumber != 0 && val.FileId.Identifier != [0u8; 16],
        "identity unavailable"
    );
    val
}
fn validate(f: &File, directory: bool) {
    let attrs: FILE_ATTRIBUTE_TAG_INFO = query(f, FileAttributeTagInfo);
    let standard: FILE_STANDARD_INFO = query(f, FileStandardInfo);
    assert_eq!(attrs.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0, 0);
    assert_eq!(attrs.ReparseTag, 0);
    assert!(!standard.DeletePending);
    assert_eq!(standard.Directory, directory);
    if !directory {
        assert_eq!(standard.NumberOfLinks, 1);
    }
}
fn security(f: &File) -> String {
    // Ordinary read of owner/DACL only. Never log descriptors or change ACLs.
    let flags = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut sd = PSECURITY_DESCRIPTOR::default();
    let mut s = PWSTR::null();
    unsafe {
        GetSecurityInfo(
            handle(f),
            SE_FILE_OBJECT,
            flags,
            None,
            None,
            None,
            None,
            Some(&mut sd),
        )
        .ok()
        .unwrap();
        let rc = ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, 1, flags, &mut s, None);
        let freed = LocalFree(Some(HLOCAL(sd.0)));
        assert!(freed.0.is_null());
        rc.unwrap();
        let result = s.to_string().unwrap();
        let freed = LocalFree(Some(HLOCAL(s.0.cast::<c_void>())));
        assert!(freed.0.is_null());
        result
    }
}
fn optional_bytes(p: &Path) -> Option<Vec<u8>> {
    match fs::read(p) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => panic!("unexpected fixture read category: {:?}", e.kind()),
    }
}
fn deny_competing_access(root: &OwnedRoot, access: u32) {
    // No actual write, delete or pathname mutation is attempted. Request the
    // conflicting access with generous share flags on a second handle, so an
    // ACL/other error is not accidentally counted as proof of exclusivity.
    let denied = match OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(root.stage())
    {
        Err(e) => e,
        Ok(_) => panic!("retained stage allowed competing access"),
    };
    assert!(
        denied.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32),
        "retained stage exclusion not proved by sharing violation"
    );
}
fn create_stage(root: &OwnedRoot) -> File {
    let mut f = OpenOptions::new()
        .write(true)
        .read(true)
        .create_new(true)
        .access_mode(GENERIC_READ.0 | GENERIC_WRITE.0 | DELETE.0)
        .share_mode(FILE_SHARE_NONE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(root.stage())
        .unwrap();
    validate(&f, false);
    f.write_all(MOCK_NEW).unwrap();
    f.sync_all().unwrap();
    f.seek(SeekFrom::Start(0)).unwrap();
    let mut observed = Vec::new();
    f.read_to_end(&mut observed).unwrap();
    assert_eq!(observed, MOCK_NEW);
    let retained_identity = id(&f);
    deny_competing_access(root, GENERIC_WRITE.0);
    deny_competing_access(root, DELETE.0);
    assert!(
        id(&f) == retained_identity,
        "retained stage identity changed"
    );
    validate(&f, false);
    f
}
fn native_relative_rename(stage: &File, dir: &File, replace: bool) -> windows::core::Result<()> {
    // A fixed filename within this disposable directory. No user input, no
    // absolute-path fallback, no POSIX or readonly-override flags.
    let name: Vec<u16> = DEST.encode_utf16().chain(std::iter::once(0)).collect();
    let offset = offset_of!(FILE_RENAME_INFO, FileName);
    let len = offset + name.len() * size_of::<u16>();
    let n = len.div_ceil(size_of::<usize>());
    let mut aligned = vec![0usize; n];
    let raw = aligned.as_mut_ptr().cast::<u8>();
    unsafe {
        let info = raw.cast::<FILE_RENAME_INFO>();
        // Initialize the variable-length Win32 structure with aligned backing.
        (*info).Anonymous.ReplaceIfExists = replace;
        (*info).RootDirectory = handle(dir);
        (*info).FileNameLength = u32::try_from((name.len() - 1) * size_of::<u16>()).unwrap();
        std::ptr::copy_nonoverlapping(name.as_ptr(), raw.add(offset).cast::<u16>(), name.len());
        SetFileInformationByHandle(
            handle(stage),
            FileRenameInfo,
            raw.cast::<c_void>(),
            u32::try_from(len).unwrap(),
        )
    }
}
fn discard_unpromoted(stage: File) {
    // Called only before any rename attempt. Exact original handle, not name.
    let mut disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    unsafe {
        SetFileInformationByHandle(
            handle(&stage),
            FileDispositionInfo,
            (&mut disposition as *mut FILE_DISPOSITION_INFO).cast::<c_void>(),
            u32::try_from(size_of::<FILE_DISPOSITION_INFO>()).unwrap(),
        )
        .unwrap();
    }
    drop(stage);
}
// Comparison is local to one disposable root: never print real owner/SID,
// ACL text or identity. Different roots have different file identities.
// This checks inherited/default owner+DACL only; distinct explicit ACLs
// need separate proof and are not installed/altered by this fixture.
#[derive(PartialEq)]
struct PriorTarget {
    identity: FILE_ID_INFO,
    owner_dacl: String,
    attrs: u32,
    bytes: Vec<u8>,
    stream: Option<Vec<u8>>,
}
fn prior_target(root: &OwnedRoot) -> Option<PriorTarget> {
    let mut f = match OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(root.dest())
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            assert!(
                optional_bytes(&root.stream()).is_none(),
                "unexpected target stream"
            );
            return None;
        }
        Err(e) => panic!("fixture target observation refused: {:?}", e.kind()),
    };
    validate(&f, false);
    let identity = id(&f);
    let owner_dacl = security(&f);
    let attrs = f.metadata().unwrap().file_attributes();
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).unwrap();
    let stream = optional_bytes(&root.stream());
    Some(PriorTarget {
        identity,
        owner_dacl,
        attrs,
        bytes,
        stream,
    })
}
fn exact_prior_bytes(root: &OwnedRoot, prior: Option<&PriorTarget>) {
    // Preserve the old cooperative exact byte/absence CAS, not an OS-level
    // conditional rename. Additional pre/post metadata checks remain only
    // in the standalone controlled test.
    assert!(
        optional_bytes(&root.dest()).as_deref() == prior.map(|p| p.bytes.as_slice()),
        "prior bytes changed"
    );
}
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    replaced: bool,
    target_bytes: Option<Vec<u8>>,
    target_stream: Option<Vec<u8>>,
    source_acl_preserved: Option<bool>,
    source_attrs_preserved: Option<bool>,
    prior_unchanged_on_error: Option<bool>,
}
fn outcome(
    root: &OwnedRoot,
    replaced: bool,
    expected_security: &str,
    expected_attrs: u32,
    prior: Option<&PriorTarget>,
) -> Outcome {
    let (acl, attrs) = if replaced {
        let f = File::open(root.dest()).unwrap();
        (
            Some(security(&f) == expected_security),
            Some(f.metadata().unwrap().file_attributes() == expected_attrs),
        )
    } else {
        (None, None)
    };
    let prior_unchanged_on_error = if replaced {
        None
    } else {
        // A common failure code/bytes is not enough: both baseline and
        // retained replacement must preserve that exact prior target,
        // including identity, inherited owner+DACL, attrs (readonly), ADS.
        let observed = prior_target(root);
        assert!(
            observed.as_ref() == prior,
            "failed rename did not prove exact prior target unchanged"
        );
        Some(true)
    };
    Outcome {
        replaced,
        target_bytes: optional_bytes(&root.dest()),
        target_stream: optional_bytes(&root.stream()),
        source_acl_preserved: acl,
        source_attrs_preserved: attrs,
        prior_unchanged_on_error,
    }
}
fn baseline(target: Target) -> Outcome {
    let root = OwnedRoot::create();
    let _lock = root.lock();
    let busy = root.init(target);
    let mut stage = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(root.stage())
        .unwrap();
    stage.write_all(MOCK_NEW).unwrap();
    stage.sync_all().unwrap();
    let acl = security(&stage);
    let attrs = stage.metadata().unwrap().file_attributes();
    let prior = prior_target(&root);
    drop(stage);
    // Replicates generic C103 synchronous replacement in the owned synthetic root.
    exact_prior_bytes(&root, prior.as_ref());
    let rename = fs::rename(root.stage(), root.dest());
    match &rename {
        Ok(()) => phase(target, "baseline-rename", "ok"),
        Err(e) => phase(
            target,
            "baseline-rename",
            &format!("error-{:08x}", e.raw_os_error().unwrap_or(-1) as u32),
        ),
    }
    let replaced = rename.is_ok();
    drop(busy);
    outcome(&root, replaced, &acl, attrs, prior.as_ref())
}
fn candidate(target: Target) -> Outcome {
    let root = OwnedRoot::create();
    let guard = root.lock();
    let guard_identity = id(&guard);
    let dir = root.open_root();
    validate(&dir, true);
    let dir_identity = id(&dir);
    let busy = root.init(target);
    let prior = prior_target(&root);
    let stage = create_stage(&root);
    let stage_identity = id(&stage);
    let acl = security(&stage);
    let attrs = stage.metadata().unwrap().file_attributes();
    // Lock, original stage identity, same directory, exact bytes/absence.
    assert_eq!(id(&guard), guard_identity);
    assert_eq!(id(&dir), dir_identity);
    assert_eq!(
        stage_identity.VolumeSerialNumber,
        dir_identity.VolumeSerialNumber
    );
    exact_prior_bytes(&root, prior.as_ref());
    validate(&stage, false);
    assert_eq!(id(&stage), stage_identity);
    // No destructive delete or retry after this invocation, even on error.
    let rename = native_relative_rename(&stage, &dir, prior.is_some());
    match &rename {
        Ok(()) => phase(target, "retained-rename", "ok"),
        Err(e) => phase(
            target,
            "retained-rename",
            &format!("error-{:08x}", e.code().0 as u32),
        ),
    }
    let replaced = rename.is_ok();
    if replaced {
        validate(&stage, false);
        assert!(
            id(&stage) == stage_identity,
            "retained stage identity changed"
        );
        // Prove the destination name refers to the retained original object
        // BEFORE giving up the exclusive data/mutation handle. Metadata-only
        // access may be unsupported; the fixture then fails without fallback.
        phase(target, "retained-destination-identity", "start");
        let metadata_only = OpenOptions::new()
            .access_mode(0)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(root.dest())
            .expect("destination metadata-only identity handle unavailable");
        assert!(
            id(&metadata_only) == stage_identity,
            "destination identity not original retained stage"
        );
        drop(metadata_only);
        phase(target, "retained-destination-identity", "ok");
    }
    drop(stage);
    drop(busy);
    if replaced {
        assert!(
            !root.stage().exists(),
            "successful stage must no longer be a separate name"
        );
        let observed = File::open(root.dest()).unwrap();
        assert_eq!(
            id(&observed),
            stage_identity,
            "renamed destination must be original stage"
        );
    }
    outcome(&root, replaced, &acl, attrs, prior.as_ref())
}

#[test]
#[ignore = "explicit opt-in for disposable hosted Windows only"]
fn absent_and_existing_target_match_synchronous_baseline() {
    for target in [Target::Missing, Target::Present] {
        let b = baseline(target);
        let c = candidate(target);
        assert!(
            b.replaced && c.replaced,
            "handle-relative replacement not established"
        );
        assert_eq!(c, b, "ordinary native replacement semantics differ");
        assert_eq!(c.target_bytes.as_deref(), Some(MOCK_NEW));
        assert_eq!(
            c.target_stream, None,
            "target's old ADS unexpectedly remains"
        );
        assert_eq!(c.source_acl_preserved, Some(true));
        assert_eq!(c.source_attrs_preserved, Some(true));
    }
}
#[test]
#[ignore = "explicit opt-in for disposable hosted Windows only"]
fn busy_and_readonly_target_do_not_silently_change_old_semantics() {
    for target in [Target::Busy, Target::ReadOnly] {
        let b = baseline(target);
        let c = candidate(target);
        assert!(
            !b.replaced && !c.replaced,
            "expected both busy/readonly rename attempts to fail; failure matrix not qualified"
        );
        assert_eq!(
            c, b,
            "native sharing or readonly semantics differ; gate blocked"
        );
        assert_eq!(b.prior_unchanged_on_error, Some(true));
        assert_eq!(c.prior_unchanged_on_error, Some(true));
    }
}
#[test]
#[ignore = "explicit opt-in for disposable hosted Windows only"]
fn exact_handle_cleanup_before_rename_and_changed_prior_refusal() {
    for target in [Target::Missing, Target::Present] {
        let root = OwnedRoot::create();
        let guard = root.lock();
        let _ = root.init(target);
        let prior = optional_bytes(&root.dest());
        let stage = create_stage(&root);
        let stage_id = id(&stage);
        // Separate participating writer while the original preparation exists.
        // The fixture never holds a cooperative lock across an event wait.
        guard.unlock().unwrap();
        let second = OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.marker())
            .unwrap();
        assert!(id(&second) == id(&guard));
        second.try_lock().unwrap();
        assert!(matches!(
            guard.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        fs::write(root.dest(), b"fixture:other-committed-sealed").unwrap();
        second.unlock().unwrap();
        drop(second);
        guard.try_lock().unwrap();
        assert_ne!(optional_bytes(&root.dest()), prior);
        assert!(id(&stage) == stage_id);
        discard_unpromoted(stage);
        assert!(!root.stage().exists());
        assert_eq!(
            optional_bytes(&root.dest()).as_deref(),
            Some(b"fixture:other-committed-sealed".as_slice())
        );
        assert_eq!(
            optional_bytes(&root.stream()).as_deref(),
            if matches!(target, Target::Present) {
                Some(MOCK_STREAM)
            } else {
                None
            }
        );
    }
}
#[test]
#[ignore = "explicit opt-in for disposable hosted Windows only"]
fn possible_publication_after_later_proof_failure_never_deletes_committed_object() {
    let root = OwnedRoot::create();
    let _guard = root.lock();
    let _ = root.init(Target::Present);
    let dir = root.open_root();
    let stage = create_stage(&root);
    let expected = id(&stage);
    // Simulated final fresh proof accepted; real browser ownership/proofs are
    // deliberately outside this feasibility test.
    native_relative_rename(&stage, &dir, true).expect("ordinary handle rename");
    // Simulate a failed later proof. The status is indeterminate: never issue
    // disposal, retry, or rollback after the operation could have published.
    drop(stage);
    let actual = File::open(root.dest()).unwrap();
    assert!(
        id(&actual) == expected,
        "committed object identity not retained"
    );
    assert_eq!(optional_bytes(&root.dest()).as_deref(), Some(MOCK_NEW));
    assert!(!root.stage().exists());
}
