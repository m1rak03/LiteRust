//! Structured, offline Office documents. Paths must come from a native user
//! file choice; never accept them from a document or a web page. Text is
//! literal data, not HTML. A preview must bind to a session and revision.
use crate::profile::{atomic_write, read_limited, unique_id};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

pub const MAX_TITLE_BYTES: usize = 512;
pub const MAX_DOCUMENT_BYTES: usize = 512 * 1024;
pub const MAX_BLOCKS: usize = 2048;
pub const MAX_RUNS: usize = 4096;
const MAX_FILE_BYTES: u64 = (MAX_DOCUMENT_BYTES + 4096) as u64;
const FORMAT: &str = "literust-office";
const VERSION: u32 = 1;

// All windows in this process check and commit to user-selected paths in
// sequence. Other applications are not required to cooperate with this lock.
pub(crate) static SAVE_GATE: Mutex<()> = Mutex::new(());

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}
fn bad_json(_: serde_json::Error) -> io::Error {
    invalid("Invalid Office document or unsupported fields")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WireDocument")]
pub struct OfficeDocument {
    pub title: String,
    pub blocks: Vec<OfficeBlock>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireDocument {
    title: String,
    blocks: Vec<OfficeBlock>,
}

impl TryFrom<WireDocument> for OfficeDocument {
    type Error = io::Error;
    fn try_from(wire: WireDocument) -> io::Result<Self> {
        let doc = Self {
            title: wire.title,
            blocks: wire.blocks,
        };
        doc.validate()?;
        Ok(doc)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeBlock {
    pub kind: BlockKind,
    pub runs: Vec<TextRun>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockKind {
    Paragraph,
    Heading1,
    Heading2,
    Bullet,
    Number,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextRun {
    pub text: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_bool"
    )]
    pub bold: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_bool"
    )]
    pub italic: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_bool"
    )]
    pub underline: Option<bool>,
}
fn present_bool<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<bool>, D::Error> {
    bool::deserialize(deserializer).map(Some)
}

#[derive(Default)]
struct Size(usize);
impl Write for Size {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_DOCUMENT_BYTES - self.0 {
            return Err(invalid("Office document exceeds 512 KiB"));
        }
        self.0 += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl OfficeDocument {
    /// Reject unsupported/oversized input rather than trimming or repairing it.
    pub fn validate(&self) -> io::Result<()> {
        if self.title.len() > MAX_TITLE_BYTES || self.title.contains('\0') {
            return Err(invalid("Invalid Office document title"));
        }
        if self.blocks.is_empty() || self.blocks.len() > MAX_BLOCKS {
            return Err(invalid("Invalid Office block count"));
        }
        let mut runs = 0;
        for block in &self.blocks {
            if block.runs.len() > MAX_RUNS - runs {
                return Err(invalid("Too many Office text runs"));
            }
            runs += block.runs.len();
            for run in &block.runs {
                if run.text.len() > MAX_DOCUMENT_BYTES || run.text.contains('\0') {
                    return Err(invalid("Invalid Office text run"));
                }
            }
        }
        // Count actual compact UTF-8 JSON, including escaping and style flags;
        // don't allocate a second copy of a large or unrepresentable document.
        serde_json::to_writer(Size::default(), self)
            .map_err(|_| invalid("Office document exceeds 512 KiB"))
    }

    pub fn from_json(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > MAX_DOCUMENT_BYTES {
            return Err(invalid("Office JSON exceeds 512 KiB"));
        }
        serde_json::from_slice(bytes).map_err(bad_json)
    }
}

/// A fresh session id is assigned on every open (including the same file).
/// Do not use a filename, window handle or sequence alone as a preview key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeRevision {
    pub session: String,
    pub sequence: u32,
}

#[derive(Serialize)]
struct Output<'a> {
    format: &'static str,
    version: u32,
    document: &'a OfficeDocument,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    format: String,
    version: u32,
    document: OfficeDocument,
}

struct SavedFile {
    path: PathBuf,
    bytes: Vec<u8>,
    sequence: u32,
}

pub struct OfficeSession {
    revision: OfficeRevision,
    document: OfficeDocument,
    saved: Option<SavedFile>,
}

impl OfficeSession {
    pub fn new(document: OfficeDocument) -> io::Result<Self> {
        document.validate()?;
        Ok(Self {
            revision: OfficeRevision {
                session: unique_id()?,
                sequence: 0,
            },
            document,
            saved: None,
        })
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let path = selected_path(path)?;
        let bytes = read_selected_file(&path)?;
        let input: Input = serde_json::from_slice(&bytes).map_err(bad_json)?;
        if input.format != FORMAT || input.version != VERSION {
            return Err(invalid("Not a supported LiteRust Office v1 document"));
        }
        // Input's typed deserialization already validated the complete model.
        Ok(Self {
            revision: OfficeRevision {
                session: unique_id()?,
                sequence: 0,
            },
            document: input.document,
            saved: Some(SavedFile {
                path,
                bytes,
                sequence: 0,
            }),
        })
    }

    pub fn revision(&self) -> OfficeRevision {
        self.revision.clone()
    }
    pub fn document(&self) -> &OfficeDocument {
        &self.document
    }
    pub fn document_at(&self, expected: &OfficeRevision) -> io::Result<&OfficeDocument> {
        if expected != &self.revision {
            return Err(invalid("The Office document or revision has changed"));
        }
        Ok(&self.document)
    }
    pub fn is_dirty(&self) -> bool {
        self.saved
            .as_ref()
            .is_none_or(|s| s.sequence != self.revision.sequence)
    }

    pub fn replace(
        &mut self,
        expected: &OfficeRevision,
        document: OfficeDocument,
    ) -> io::Result<OfficeRevision> {
        self.document_at(expected)?;
        document.validate()?;
        if self.document != document {
            self.revision.sequence = self
                .revision
                .sequence
                .checked_add(1)
                .ok_or_else(|| invalid("Office revision limit reached"))?;
            self.document = document;
        }
        Ok(self.revision())
    }

    /// Save to a newly chosen path, or replace the exact snapshot previously
    /// opened/saved by this session. Save As never replaces an existing
    /// unrelated file, even if the native picker confirmed that name.
    pub fn save_as(
        &mut self,
        path: &Path,
        expected: &OfficeRevision,
    ) -> io::Result<OfficeRevision> {
        self.document_at(expected)?;
        let path = selected_path(path)?;
        let _gate = SAVE_GATE
            .lock()
            .map_err(|_| io::Error::other("Office save unavailable"))?;
        let bytes = serde_json::to_vec(&Output {
            format: FORMAT,
            version: VERSION,
            document: &self.document,
        })
        .map_err(bad_json)?;
        if let Some(saved) = self.saved.as_ref().filter(|s| s.path == path) {
            if read_selected_file(&path)? != saved.bytes {
                return Err(invalid(
                    "File changed on disk; reopen it or save to a new name",
                ));
            }
            if saved.sequence == expected.sequence {
                // Preserve the exact source bytes (including whitespace).
                return Ok(self.revision());
            }
            atomic_write(&path, &bytes)?;
        } else {
            // Never even read another file in order to decide whether to
            // overwrite it. Publication itself must enforce no replacement.
            create_without_replacing(&path, &bytes)?;
        }
        self.saved = Some(SavedFile {
            path,
            bytes,
            sequence: expected.sequence,
        });
        Ok(self.revision())
    }
}

// Canonicalize only the chosen directory, not the document itself. Fail
// closed on symlinks/special files rather than reading outside the selection.
pub(crate) fn selected_path(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(invalid("Expected an absolute local file selection"));
    }
    #[cfg(windows)]
    local_drive(path)?;
    let name = path
        .file_name()
        .ok_or_else(|| invalid("A filename is required"))?;
    let parent = fs::canonicalize(
        path.parent()
            .ok_or_else(|| invalid("A directory is required"))?,
    )?;
    #[cfg(windows)]
    local_drive(&parent)?;
    Ok(parent.join(name))
}

#[cfg(windows)]
fn local_drive(path: &Path) -> io::Result<()> {
    use std::path::Prefix;
    if !matches!(path.components().next(), Some(Component::Prefix(p))
        if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    {
        return Err(invalid(
            "Select a local drive file, not a share or device path",
        ));
    }
    // A drive path can still address an alternate data stream such as
    // name:stream. A native Office file selection must name an ordinary file.
    if path
        .components()
        .any(|c| matches!(c, Component::Normal(s) if s.to_string_lossy().contains(':')))
    {
        return Err(invalid("Alternate data streams are not Office documents"));
    }
    Ok(())
}

fn read_selected_file(path: &Path) -> io::Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err(invalid("Expected a regular, bounded Office file"));
    }
    read_limited(path, MAX_FILE_BYTES)
}

pub(crate) fn create_without_replacing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let stage = path.with_file_name(format!(".literust-{}.pending", unique_id()?));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&stage)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = written.and_then(|()| publish_new(&stage, path)) {
        let _ = fs::remove_file(&stage);
        return Err(error);
    }
    // A successful Windows move already removed our source name. Do not
    // look it up again: it no longer belongs to us.
    #[cfg(not(windows))]
    let _ = fs::remove_file(&stage);
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        fs::File::open(parent)?.sync_all()?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn publish_new(stage: &Path, path: &Path) -> io::Result<()> {
    fs::hard_link(stage, path)
}

#[cfg(windows)]
fn publish_new(stage: &Path, path: &Path) -> io::Result<()> {
    // Unlike std::fs::rename, MoveFileW refuses to replace a destination that
    // appeared after Save As. Same-directory move also works on FAT volumes.
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(existing: *const u16, new: *const u16) -> i32;
    }
    let existing: Vec<u16> = stage.as_os_str().encode_wide().chain([0]).collect();
    let new: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    if existing[..existing.len() - 1].contains(&0) || new[..new.len() - 1].contains(&0) {
        return Err(invalid("Invalid local filename"));
    }
    // SAFETY: Both inputs are valid NUL-terminated UTF-16 buffers that outlive the call.
    if unsafe { MoveFileW(existing.as_ptr(), new.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{fs, path::PathBuf};

    struct TestDir(PathBuf);
    impl TestDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "literust-office-{}",
                crate::profile::unique_id().unwrap()
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> PathBuf {
            self.0.join("Заявление.lrdoc")
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> Value {
        json!({"title":"Заявление","blocks":[
            {"kind":"heading1","runs":[{"text":"Проверка печати № 71","bold":true}]},
            {"kind":"paragraph","runs":[{"text":"Второй абзац <b>не разметка</b> 🧑‍🚀","italic":false,"underline":true}]}
        ]})
    }
    fn doc() -> OfficeDocument {
        OfficeDocument::from_json(&serde_json::to_vec(&fixture()).unwrap()).unwrap()
    }

    #[test]
    fn offline_save_close_reopen_preserves_cyrillic_markup_and_exact_flags() {
        let dir = TestDir::new();
        let path = dir.path();
        let mut s = OfficeSession::new(doc()).unwrap();
        assert!(s.is_dirty());
        let rev = s.revision();
        assert_eq!(s.save_as(&path, &rev).unwrap(), rev);
        assert!(!s.is_dirty());
        drop(s);
        let opened = OfficeSession::open(&path).unwrap();
        assert!(!opened.is_dirty());
        assert_ne!(opened.revision().session, rev.session);
        assert_eq!(serde_json::to_value(opened.document()).unwrap(), fixture());
        let envelope: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(
            envelope,
            json!({"format":"literust-office","version":1,"document":fixture()})
        );
    }

    #[test]
    fn stale_or_other_window_revision_cannot_preview_edit_or_acknowledge_save() {
        let dir = TestDir::new();
        let mut a = OfficeSession::new(doc()).unwrap();
        let b = OfficeSession::new(doc()).unwrap();
        let a0 = a.revision();
        let b0 = b.revision();
        assert_eq!(a0.sequence, 0);
        assert_ne!(a0, b0);
        assert!(a.document_at(&b0).is_err());
        assert!(a.replace(&b0, doc()).is_err());
        let mut edit = doc();
        edit.title.push('!');
        let a1 = a.replace(&a0, edit.clone()).unwrap();
        assert_eq!(a1.sequence, 1);
        assert_eq!(a1.session, a0.session);
        assert_eq!(a.replace(&a1, edit.clone()).unwrap(), a1);
        assert!(a.document_at(&a0).is_err());
        assert_eq!(a.document_at(&a1).unwrap(), &edit);
        assert!(a.save_as(&dir.path(), &a0).is_err());
        assert!(!dir.path().exists());
        assert!(a.is_dirty());
    }

    #[test]
    fn unknown_fields_invalid_types_nul_and_invalid_utf8_are_refused() {
        for (pointer, replacement) in [
            ("/blocks/0/kind", json!("raw_html")),
            ("/blocks/0/runs/0/bold", Value::Null),
            ("/title", json!("bad\u{0}title")),
            ("/blocks/0/runs/0/text", json!("x\u{0}y")),
        ] {
            let mut v = fixture();
            *v.pointer_mut(pointer).unwrap() = replacement;
            assert!(
                serde_json::from_value::<OfficeDocument>(v).is_err(),
                "{pointer}"
            );
        }
        for pointer in ["", "/blocks/0", "/blocks/0/runs/0"] {
            let mut v = fixture();
            v.pointer_mut(pointer).unwrap()["unknown"] = json!(true);
            assert!(
                serde_json::from_value::<OfficeDocument>(v).is_err(),
                "{pointer}"
            );
        }
        let mut bytes = serde_json::to_vec(&fixture()).unwrap();
        bytes[2] = 0xff;
        assert!(OfficeDocument::from_json(&bytes).is_err());
    }

    #[test]
    fn bounds_count_utf8_bytes_encoded_bytes_blocks_and_total_runs_without_truncation() {
        let mut d = doc();
        d.title = "я".repeat(256);
        assert!(d.validate().is_ok());
        d.title.push('я');
        assert!(d.validate().is_err());
        let mut d = doc();
        let blk = d.blocks[1].clone();
        d.blocks = vec![blk.clone(); 2048];
        assert!(d.validate().is_ok());
        d.blocks.push(blk);
        assert!(d.validate().is_err());
        d.blocks.clear();
        assert!(d.validate().is_err());
        let mut d = doc();
        let run = d.blocks[0].runs[0].clone();
        d.blocks[0].runs = vec![run.clone(); 2048];
        d.blocks[1].runs = vec![run.clone(); 2048];
        assert!(d.validate().is_ok());
        d.blocks[1].runs.push(run);
        assert!(d.validate().is_err());
        let mut d = doc();
        d.blocks[1].runs[0].text = String::new();
        let before = serde_json::to_vec(&d).unwrap().len();
        d.blocks[1].runs[0].text = "x".repeat(512 * 1024 - before);
        assert!(d.validate().is_ok());
        d.blocks[1].runs[0].text.push('x');
        assert!(d.validate().is_err());
        let mut d = doc();
        d.blocks[0].runs[0].text = "\n".repeat(260 * 1024);
        assert!(d.validate().is_err());
    }

    #[test]
    fn invalid_models_cannot_partially_modify_session_or_replace_existing_bytes() {
        let dir = TestDir::new();
        let path = dir.path();
        let mut s = OfficeSession::new(doc()).unwrap();
        let rev = s.revision();
        s.save_as(&path, &rev).unwrap();
        let before = fs::read(&path).unwrap();
        let mut invalid = doc();
        invalid.blocks.clear();
        assert!(s.replace(&rev, invalid).is_err());
        assert_eq!(s.revision(), rev);
        assert!(!s.is_dirty());
        assert_eq!(s.document(), &doc());
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn opening_future_format_malformed_or_oversized_never_mutates_file() {
        let dir = TestDir::new();
        let path = dir.path();
        for bytes in [
            serde_json::to_vec(&json!({"format":"other","version":1,"document":fixture()})).unwrap(),
            serde_json::to_vec(&json!({"format":"literust-office","version":2,"document":fixture()})).unwrap(),
            serde_json::to_vec(&json!({"format":"literust-office","version":1,"document":fixture(),"newFeature":42})).unwrap(),
            br#"{"format":"literust-office","version":1,"document":"#.to_vec(), vec![b' ';600*1024],
        ] {
            fs::write(&path,&bytes).unwrap(); assert!(OfficeSession::open(&path).is_err());
            assert_eq!(fs::read(&path).unwrap(),bytes);
        }
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }

    #[test]
    fn newly_selected_file_must_not_replace_foreign_file_or_neighbor() {
        let dir = TestDir::new();
        let path = dir.path();
        let neighbor = path.with_extension("pending");
        fs::write(&path, b"owner's existing data").unwrap();
        fs::write(&neighbor, b"not pending").unwrap();
        let mut s = OfficeSession::new(doc()).unwrap();
        assert_eq!(
            s.save_as(&path, &s.revision()).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(s.is_dirty());
        assert_eq!(fs::read(&path).unwrap(), b"owner's existing data");
        assert_eq!(fs::read(&neighbor).unwrap(), b"not pending");
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
    }

    #[test]
    fn second_window_cannot_overwrite_first_windows_changes_or_external_damage() {
        let dir = TestDir::new();
        let path = dir.path();
        let mut a = OfficeSession::new(doc()).unwrap();
        a.save_as(&path, &a.revision()).unwrap();
        let mut b = OfficeSession::open(&path).unwrap();
        let mut e = doc();
        e.title = "Окно А".into();
        let ar = a.replace(&a.revision(), e.clone()).unwrap();
        a.save_as(&path, &ar).unwrap();
        let written = fs::read(&path).unwrap();
        e.title = "Окно Б".into();
        let br = b.replace(&b.revision(), e).unwrap();
        assert!(b.save_as(&path, &br).is_err());
        assert!(b.is_dirty());
        assert_eq!(fs::read(&path).unwrap(), written);
        fs::write(&path, b"edited by a different application").unwrap();
        assert!(a.save_as(&path, &ar).is_err());
        assert_eq!(
            fs::read(&path).unwrap(),
            b"edited by a different application"
        );
    }

    #[test]
    fn failed_save_keeps_revision_dirty_and_does_not_create_parent_directories() {
        let dir = TestDir::new();
        let missing = dir.0.join("missing").join("work.lrdoc");
        let mut s = OfficeSession::new(doc()).unwrap();
        let rev = s.revision();
        assert!(s.save_as(&missing, &rev).is_err());
        assert!(s.is_dirty());
        assert_eq!(s.revision(), rev);
        assert!(!missing.parent().unwrap().exists());
        assert!(s.save_as(Path::new("relative.lrdoc"), &rev).is_err());
    }

    #[test]
    fn unchanged_open_preserves_exact_original_bytes_and_all_block_kinds() {
        let dir = TestDir::new();
        let path = dir.path();
        let kinds = ["paragraph", "heading1", "heading2", "bullet", "number"];
        let v = json!({"title": "", "blocks":kinds.map(|kind| json!({"kind":kind, "runs":[]}))});
        let bytes = serde_json::to_vec_pretty(
            &json!({"document":v,"version":1,"format":"literust-office"}),
        )
        .unwrap();
        fs::write(&path, &bytes).unwrap();
        let mut s = OfficeSession::open(&path).unwrap();
        assert_eq!(serde_json::to_value(s.document()).unwrap(), v);
        s.save_as(&path, &s.revision()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn simultaneous_save_as_has_one_winner_and_never_loses_the_first_document() {
        use std::sync::{Arc, Barrier};
        let dir = TestDir::new();
        let path = dir.path();
        let start = Arc::new(Barrier::new(2));
        let threads: Vec<_> = ["Один", "Два"]
            .into_iter()
            .map(|title| {
                let path = path.clone();
                let start = Arc::clone(&start);
                std::thread::spawn(move || {
                    let mut document = doc();
                    document.title = title.into();
                    let mut s = OfficeSession::new(document).unwrap();
                    start.wait();
                    (title, s.save_as(&path, &s.revision()).map_err(|e| e.kind()))
                })
            })
            .collect();
        let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        let winners: Vec<_> = results.iter().filter(|(_, r)| r.is_ok()).collect();
        assert_eq!(winners.len(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|(_, r)| matches!(r, Err(io::ErrorKind::AlreadyExists)))
                .count(),
            1
        );
        assert_eq!(
            OfficeSession::open(&path).unwrap().document().title,
            winners[0].0
        );
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn opens_neither_symlink_nor_directory_as_document() {
        let dir = TestDir::new();
        let original = dir.path();
        let mut s = OfficeSession::new(doc()).unwrap();
        s.save_as(&original, &s.revision()).unwrap();
        let link = dir.0.join("link.lrdoc");
        std::os::unix::fs::symlink(&original, &link).unwrap();
        let bytes = fs::read(&original).unwrap();
        assert!(OfficeSession::open(&link).is_err());
        assert!(OfficeSession::open(&dir.0).is_err());
        assert!(s.save_as(&link, &s.revision()).is_err());
        assert_eq!(fs::read(&original).unwrap(), bytes);
    }
}
