//! Structured, offline Office documents. Paths must come from a native user
//! file choice; never accept them from a document or a web page. Text is
//! literal data, not HTML. A preview must bind to a session and revision.
use crate::{
    office_image::{validate_png, MAX_ALL_IMAGE_BYTES, MAX_IMAGES},
    profile::{atomic_write, read_limited, unique_id},
};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
};

pub const MAX_TITLE_BYTES: usize = 512;
pub const MAX_DOCUMENT_BYTES: usize = 512 * 1024;
pub const MAX_BLOCKS: usize = 2048;
pub const MAX_RUNS: usize = 4096;
pub const MAX_TABLE_ROWS: usize = 40;
pub const MAX_TABLE_COLS: usize = 8;
pub const MAX_TABLE_CELLS: usize = MAX_TABLE_ROWS * MAX_TABLE_COLS;
pub const MAX_TOTAL_TABLE_CELLS: usize = 1024;
const MAX_FILE_BYTES: u64 = (MAX_DOCUMENT_BYTES + 4096) as u64;
const FORMAT: &str = "literust-office";
const VERSION_TEXT: u32 = 1;
const VERSION_RICH: u32 = 2;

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

/// v1 text blocks retain their original JSON shape. A v2 table is a separate
/// strict variant; cells contain only inline text runs, never nested blocks.
/// Embedded images are bounded self-contained PNG data with literal alt text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OfficeBlock {
    Text(TextBlock),
    Table(TableBlock),
    Image(ImageBlock),
}

impl OfficeBlock {
    pub fn text(kind: BlockKind, runs: Vec<TextRun>) -> Self {
        Self::Text(TextBlock { kind, runs })
    }

    pub fn table(rows: Vec<Vec<TableCell>>) -> Self {
        Self::Table(TableBlock {
            kind: TableKind::Table,
            rows,
        })
    }

    pub fn image(png: String, alt: String) -> Self {
        Self::Image(ImageBlock {
            kind: ImageKind::Image,
            png,
            alt,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextBlock {
    pub kind: BlockKind,
    pub runs: Vec<TextRun>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableKind {
    Table,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableBlock {
    pub kind: TableKind,
    pub rows: Vec<Vec<TableCell>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCell {
    pub runs: Vec<TextRun>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageKind {
    Image,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageBlock {
    pub kind: ImageKind,
    pub png: String,
    pub alt: String,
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
        let mut cells = 0;
        let mut images = 0;
        let mut image_bytes = 0;
        for block in &self.blocks {
            match block {
                OfficeBlock::Text(block) => validate_runs(&block.runs, &mut runs)?,
                OfficeBlock::Table(table) => {
                    let rows = table.rows.len();
                    let cols = table.rows.first().map_or(0, Vec::len);
                    if !(1..=MAX_TABLE_ROWS).contains(&rows)
                        || !(1..=MAX_TABLE_COLS).contains(&cols)
                        || table.rows.iter().any(|row| row.len() != cols)
                    {
                        return Err(invalid(
                            "Office table dimensions must be rectangular and bounded",
                        ));
                    }
                    let count = rows * cols;
                    if count > MAX_TABLE_CELLS || count > MAX_TOTAL_TABLE_CELLS - cells {
                        return Err(invalid("Too many Office table cells"));
                    }
                    cells += count;
                    for cell in table.rows.iter().flatten() {
                        validate_runs(&cell.runs, &mut runs)?;
                    }
                }
                OfficeBlock::Image(image) => {
                    if images >= MAX_IMAGES {
                        return Err(invalid("Too many embedded Office images"));
                    }
                    images += 1;
                    let info = validate_png(&image.png, &image.alt)?;
                    if info.bytes > MAX_ALL_IMAGE_BYTES - image_bytes {
                        return Err(invalid("Embedded Office images exceed decoded byte limit"));
                    }
                    image_bytes += info.bytes;
                }
            }
        }
        // Count actual compact UTF-8 JSON, including escaping and style flags;
        // don't allocate a second copy of a large or unrepresentable document.
        serde_json::to_writer(Size::default(), self)
            .map_err(|_| invalid("Office document exceeds 512 KiB"))
    }

    pub fn has_tables(&self) -> bool {
        self.blocks
            .iter()
            .any(|block| matches!(block, OfficeBlock::Table(_)))
    }

    pub fn has_images(&self) -> bool {
        self.blocks
            .iter()
            .any(|block| matches!(block, OfficeBlock::Image(_)))
    }

    pub fn requires_v2(&self) -> bool {
        self.has_tables() || self.has_images()
    }

    pub fn from_json(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > MAX_DOCUMENT_BYTES {
            return Err(invalid("Office JSON exceeds 512 KiB"));
        }
        serde_json::from_slice(bytes).map_err(bad_json)
    }
}

fn validate_runs(values: &[TextRun], total: &mut usize) -> io::Result<()> {
    if values.len() > MAX_RUNS - *total {
        return Err(invalid("Too many Office text runs"));
    }
    *total += values.len();
    for run in values {
        if run.text.len() > MAX_DOCUMENT_BYTES || run.text.contains('\0') {
            return Err(invalid("Invalid Office text run"));
        }
    }
    Ok(())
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
    document: Arc<OfficeDocument>,
}

pub struct OfficeSession {
    revision: OfficeRevision,
    document: Arc<OfficeDocument>,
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
            document: Arc::new(document),
            saved: None,
        })
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let path = selected_path(path)?;
        let bytes = read_selected_file(&path)?;
        let input: Input = serde_json::from_slice(&bytes).map_err(bad_json)?;
        if input.format != FORMAT
            || !matches!(input.version, VERSION_TEXT | VERSION_RICH)
            || (input.version == VERSION_TEXT && input.document.requires_v2())
        {
            return Err(invalid(
                "Unsupported LiteRust Office document version or block type",
            ));
        }
        // Input's typed deserialization already validated the complete model.
        let document = Arc::new(input.document);
        Ok(Self {
            revision: OfficeRevision {
                session: unique_id()?,
                sequence: 0,
            },
            document: Arc::clone(&document),
            saved: Some(SavedFile {
                path,
                bytes,
                document,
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
            .is_none_or(|s| !Arc::ptr_eq(&s.document, &self.document))
    }

    pub fn replace(
        &mut self,
        expected: &OfficeRevision,
        document: OfficeDocument,
    ) -> io::Result<OfficeRevision> {
        self.document_at(expected)?;
        document.validate()?;
        if *self.document != document {
            self.revision.sequence = self
                .revision
                .sequence
                .checked_add(1)
                .ok_or_else(|| invalid("Office revision limit reached"))?;
            // Undo can restore the saved model, but never an old revision token.
            self.document = match &self.saved {
                Some(saved) if *saved.document == document => Arc::clone(&saved.document),
                _ => Arc::new(document),
            };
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
            version: if self.document.requires_v2() {
                VERSION_RICH
            } else {
                VERSION_TEXT
            },
            document: &self.document,
        })
        .map_err(bad_json)?;
        if let Some(saved) = self.saved.as_ref().filter(|s| s.path == path) {
            if read_selected_file(&path)? != saved.bytes {
                return Err(invalid(
                    "File changed on disk; reopen it or save to a new name",
                ));
            }
            if !self.is_dirty() {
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
            document: Arc::clone(&self.document),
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

    fn text_runs(block: &mut OfficeBlock) -> &mut Vec<TextRun> {
        match block {
            OfficeBlock::Text(block) => &mut block.runs,
            OfficeBlock::Table(_) | OfficeBlock::Image(_) => panic!("Expected text fixture block"),
        }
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
        let run = text_runs(&mut d.blocks[0])[0].clone();
        *text_runs(&mut d.blocks[0]) = vec![run.clone(); 2048];
        *text_runs(&mut d.blocks[1]) = vec![run.clone(); 2048];
        assert!(d.validate().is_ok());
        text_runs(&mut d.blocks[1]).push(run);
        assert!(d.validate().is_err());
        let mut d = doc();
        text_runs(&mut d.blocks[1])[0].text = String::new();
        let before = serde_json::to_vec(&d).unwrap().len();
        text_runs(&mut d.blocks[1])[0].text = "x".repeat(512 * 1024 - before);
        assert!(d.validate().is_ok());
        text_runs(&mut d.blocks[1])[0].text.push('x');
        assert!(d.validate().is_err());
        let mut d = doc();
        text_runs(&mut d.blocks[0])[0].text = "\n".repeat(260 * 1024);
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
            serde_json::to_vec(&json!({"format":"literust-office","version":3,"document":fixture()})).unwrap(),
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
    fn undo_to_opened_document_preserves_source_bytes_without_reviving_stale_revisions() {
        let dir = TestDir::new();
        let path = dir.path();
        let original = serde_json::to_vec_pretty(
            &json!({"format":"literust-office","version":2,"document":fixture()}),
        )
        .unwrap();
        fs::write(&path, &original).unwrap();
        let mut s = OfficeSession::open(&path).unwrap();
        let opened = s.revision();
        let mut edit = doc();
        edit.title.push('!');
        let edited = s.replace(&opened, edit).unwrap();
        assert!(s.is_dirty());
        let undone = s.replace(&edited, doc()).unwrap();
        assert!(undone.sequence > edited.sequence);
        assert!(s.document_at(&opened).is_err());
        assert!(s.save_as(&path, &edited).is_err());
        s.save_as(&path, &undone).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(OfficeSession::open(&path).unwrap().document(), &doc());
    }

    #[test]
    fn undo_is_clean_only_for_the_latest_successfully_saved_document() {
        let dir = TestDir::new();
        let path = dir.path();
        let mut s = OfficeSession::new(doc()).unwrap();
        let mut updated = doc();
        updated.title.push('!');
        s.replace(&s.revision(), updated.clone()).unwrap();
        s.replace(&s.revision(), doc()).unwrap();
        assert!(s.is_dirty(), "new documents have no saved baseline");
        s.save_as(&path, &s.revision()).unwrap();
        s.replace(&s.revision(), updated.clone()).unwrap();
        s.save_as(&path, &s.revision()).unwrap();
        s.replace(&s.revision(), doc()).unwrap();
        assert!(s.is_dirty(), "an earlier save is not the current baseline");
        let occupied = dir.0.join("occupied.lrdoc");
        fs::write(&occupied, b"unrelated").unwrap();
        assert!(s.save_as(&occupied, &s.revision()).is_err());
        s.replace(&s.revision(), updated.clone()).unwrap();
        assert!(!s.is_dirty(), "undo restored the last successful save");
        assert_eq!(OfficeSession::open(&path).unwrap().document(), &updated);
        assert_eq!(fs::read(occupied).unwrap(), b"unrelated");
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

    fn table_fixture() -> Value {
        let mut d = fixture();
        d["blocks"].as_array_mut().unwrap().insert(1,json!({"kind":"table","rows":[
            [{"runs":[{"text":"Описание","bold":true}]},{"runs":[{"text":"Количество","italic":false}]}],
            [{"runs":[{"text":"Кириллица < & 🧑‍🚀","underline":true}]},{"runs":[]}]
        ]}));
        d
    }

    fn empty_table(rows: usize, cols: usize) -> Value {
        json!({"kind":"table","rows":vec![vec![json!({"runs":[]});cols];rows]})
    }

    fn typed(value: Value) -> io::Result<OfficeDocument> {
        OfficeDocument::from_json(&serde_json::to_vec(&value).unwrap())
    }

    #[test]
    fn v2_table_roundtrip_preserves_cyrillic_markup_empty_cells_and_exact_flags() {
        let dir = TestDir::new();
        let path = dir.path();
        let input = table_fixture();
        let value = typed(input.clone()).unwrap();
        let mut s = OfficeSession::new(value).unwrap();
        let rev = s.revision();
        s.save_as(&path, &rev).unwrap();
        drop(s);
        let bytes = fs::read(&path).unwrap();
        let envelope: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            envelope,
            json!({"format":"literust-office","version":2,"document":input})
        );
        let mut opened = OfficeSession::open(&path).unwrap();
        assert_eq!(serde_json::to_value(opened.document()).unwrap(), input);
        opened.save_as(&path, &opened.revision()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn v1_rejects_table_v2_text_allowed_and_unchanged_version_bytes_preserved() {
        let dir = TestDir::new();
        let path = dir.path();
        let invalid = serde_json::to_vec_pretty(
            &json!({"format":"literust-office","version":1,"document":table_fixture()}),
        )
        .unwrap();
        fs::write(&path, &invalid).unwrap();
        assert!(OfficeSession::open(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), invalid);
        let bytes = serde_json::to_vec_pretty(
            &json!({"format":"literust-office","version":2,"document":fixture()}),
        )
        .unwrap();
        fs::write(&path, &bytes).unwrap();
        let mut s = OfficeSession::open(&path).unwrap();
        assert_eq!(s.document(), &doc());
        s.save_as(&path, &s.revision()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let new = dir.0.join("copy.lrdoc");
        s.save_as(&new, &s.revision()).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(new).unwrap()).unwrap()["version"],
            1
        );
    }

    #[test]
    fn changing_v1_to_table_then_removing_table_changes_envelope_only_when_saved() {
        let dir = TestDir::new();
        let path = dir.path();
        let before = serde_json::to_vec_pretty(
            &json!({"format":"literust-office","version":1,"document":fixture()}),
        )
        .unwrap();
        fs::write(&path, &before).unwrap();
        let mut s = OfficeSession::open(&path).unwrap();
        let initial = s.revision();
        let table = typed(table_fixture()).unwrap();
        let r = s.replace(&initial, table.clone()).unwrap();
        assert_eq!(r.sequence, initial.sequence + 1);
        assert!(s.is_dirty());
        assert!(s.document_at(&initial).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        s.save_as(&path, &r).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap()["version"],
            2
        );
        assert_eq!(OfficeSession::open(&path).unwrap().document(), &table);
        let r2 = s.replace(&r, doc()).unwrap();
        s.save_as(&path, &r2).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap()["version"],
            1
        );
        assert_eq!(OfficeSession::open(&path).unwrap().document(), &doc());
    }

    #[test]
    fn tables_strictly_rectangular_bounded_and_total_cells_limited() {
        assert!(typed(json!({"title":"", "blocks":[empty_table(40,8)]})).is_ok());
        for t in [
            empty_table(0, 1),
            empty_table(1, 0),
            empty_table(41, 1),
            empty_table(1, 9),
            json!({"kind":"table","rows":[[{"runs":[]}],[{"runs":[]},{"runs":[]}]]}),
        ] {
            assert!(typed(json!({"title":"", "blocks":[t]})).is_err());
        }
        let mut blocks = vec![
            empty_table(40, 8),
            empty_table(40, 8),
            empty_table(40, 8),
            empty_table(8, 8),
        ];
        assert!(typed(json!({"title":"", "blocks":blocks})).is_ok());
        blocks.push(empty_table(1, 1));
        assert!(typed(json!({"title":"", "blocks":blocks})).is_err());
    }

    #[test]
    fn table_and_text_share_global_run_and_canonical_json_size_limits() {
        let run = json!({"text":"я"});
        let mut blocks = vec![
            json!({"kind":"paragraph","runs":vec![run.clone();2048]}),
            json!({"kind":"table","rows":[[{"runs":vec![run.clone();2048]}]]}),
        ];
        assert!(typed(json!({"title":"", "blocks":blocks})).is_ok());
        blocks[1]["rows"][0][0]["runs"]
            .as_array_mut()
            .unwrap()
            .push(run);
        assert!(typed(json!({"title":"", "blocks":blocks})).is_err());
        let mut doc = typed(
            json!({"title":"", "blocks":[{"kind":"table","rows":[[{"runs":[{"text":""}]}]]}]}),
        )
        .unwrap();
        let before = serde_json::to_vec(&doc).unwrap().len();
        let mut value = serde_json::to_value(&doc).unwrap();
        value["blocks"][0]["rows"][0][0]["runs"][0]["text"] =
            json!("x".repeat(MAX_DOCUMENT_BYTES - before));
        doc = typed(value.clone()).unwrap();
        assert_eq!(serde_json::to_vec(&doc).unwrap().len(), MAX_DOCUMENT_BYTES);
        value["blocks"][0]["rows"][0][0]["runs"][0]["text"] =
            json!("x".repeat(MAX_DOCUMENT_BYTES - before + 1));
        assert!(typed(value).is_err());
    }

    #[test]
    fn strict_table_schema_rejects_unknown_nested_and_malformed_cells() {
        for t in [
            json!({"kind":"table","runs":[],"rows":[[{"runs":[]}]]}),
            json!({"kind":"table","rows":[[{"runs":[],"rowspan":2}]]}),
            json!({"kind":"table","rows":[[{"runs":[{"text":"bad\u{0}text"}]}]]}),
            json!({"kind":"table","rows":[[{"runs":[{"text":"ok","bold":null}]}]]}),
            json!({"kind":"table","rows":[[{"kind":"table","rows":[[{"runs":[]}]]}]]}),
            json!({"kind":"table","rows":[[{"runs":[{"kind":"paragraph","runs":[]}]}]]}),
            json!({"kind":"table","rows":[[{}]]}),
            json!({"kind":"table","rows":[["cell"]]}),
            json!({"kind":"paragraph","rows":[[{"runs":[]}]]}),
        ] {
            assert!(typed(json!({"title":"", "blocks":[t]})).is_err());
        }
        assert!(OfficeDocument::from_json(
            br#"{"title":"","blocks":[{"kind":"table","kind":"table","rows":[[{"runs":[]}]]}]}"#
        )
        .is_err());
        assert!(OfficeDocument::from_json(
            br#"{"title":"","blocks":[{"kind":"table","rows":[[{"runs":[],"runs":[]}]]}]}"#
        )
        .is_err());
    }

    #[test]
    fn invalid_table_change_or_conflicting_file_never_clobbers_saved_document() {
        let dir = TestDir::new();
        let path = dir.path();
        let table = typed(table_fixture()).unwrap();
        let mut writer = OfficeSession::new(table.clone()).unwrap();
        writer.save_as(&path, &writer.revision()).unwrap();
        let original = fs::read(&path).unwrap();
        let rev = writer.revision();
        let bad = OfficeDocument {
            title: "Invalid".into(),
            blocks: vec![OfficeBlock::table(vec![
                vec![TableCell { runs: vec![] }],
                vec![],
            ])],
        };
        assert!(writer.replace(&rev, bad).is_err());
        assert_eq!(writer.document(), &table);
        assert_eq!(writer.revision(), rev);
        assert!(!writer.is_dirty());
        assert_eq!(fs::read(&path).unwrap(), original);
        let mut peer = OfficeSession::open(&path).unwrap();
        let foreign = dir.0.join("foreign.lrdoc");
        fs::write(&foreign, b"OWNER DATA").unwrap();
        let peer_rev = peer.revision();
        assert!(peer.save_as(&foreign, &peer_rev).is_err());
        assert_eq!(fs::read(&foreign).unwrap(), b"OWNER DATA");
        let mut edited = table_fixture();
        edited["blocks"][1]["rows"][1][1]["runs"] = json!([{"text":"42"}]);
        let new = typed(edited).unwrap();
        let r = writer.replace(&writer.revision(), new.clone()).unwrap();
        writer.save_as(&path, &r).unwrap();
        let after = fs::read(&path).unwrap();
        assert_ne!(after, original);
        assert!(peer.save_as(&path, &peer_rev).is_err());
        assert_eq!(fs::read(&path).unwrap(), after);
        assert_eq!(OfficeSession::open(&path).unwrap().document(), &new);
    }

    #[test]
    fn typed_constructors_emit_the_same_strict_wire_shapes() {
        assert_eq!(
            serde_json::to_value(OfficeBlock::text(BlockKind::Paragraph, vec![])).unwrap(),
            json!({"kind":"paragraph","runs":[]})
        );
        assert_eq!(
            serde_json::to_value(OfficeBlock::table(vec![vec![TableCell { runs: vec![] }]]))
                .unwrap(),
            empty_table(1, 1)
        );
    }

    fn canvas_image() -> Value {
        json!({"kind":"image","png":include_str!("../tools/office-image-canvas.fixture.b64").trim(),"alt":"Синтетическое фото < &"})
    }

    fn image_doc() -> Value {
        let mut doc = table_fixture();
        doc["blocks"].as_array_mut().unwrap().push(canvas_image());
        doc
    }

    fn noise_png(width: u32, height: u32) -> String {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let mut state = 0x98f2_a17cu32;
        let pixels: Vec<u8> = (0..width * height * 3)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect();
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, width, height);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&pixels).unwrap();
        }
        STANDARD.encode(bytes)
    }

    #[test]
    fn canvas_png_mixed_document_preserves_v2_exact_model_and_source_bytes() {
        let dir = TestDir::new();
        let path = dir.path();
        let model = image_doc();
        let mut document = OfficeSession::new(typed(model.clone()).unwrap()).unwrap();
        let rev = document.revision();
        document.save_as(&path, &rev).unwrap();
        drop(document);
        let bytes = fs::read(&path).unwrap();
        let envelope: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            envelope,
            json!({"format":"literust-office","version":2,"document":model})
        );
        let mut opened = OfficeSession::open(&path).unwrap();
        assert_eq!(serde_json::to_value(opened.document()).unwrap(), model);
        opened.save_as(&path, &opened.revision()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let pretty = serde_json::to_vec_pretty(&envelope).unwrap();
        fs::write(&path, &pretty).unwrap();
        let mut again = OfficeSession::open(&path).unwrap();
        again.save_as(&path, &again.revision()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), pretty);
    }

    #[test]
    fn image_only_file_requires_v2_and_removing_image_writes_v1() {
        let dir = TestDir::new();
        let path = dir.path();
        let model = json!({"title":"Изображение","blocks":[canvas_image()]});
        let v1 =
            serde_json::to_vec(&json!({"format":"literust-office","version":1,"document":model}))
                .unwrap();
        fs::write(&path, &v1).unwrap();
        assert!(OfficeSession::open(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), v1);
        let output = dir.0.join("picture.lrdoc");
        let mut session = OfficeSession::new(typed(model.clone()).unwrap()).unwrap();
        session.save_as(&output, &session.revision()).unwrap();
        let envelope: Value = serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();
        assert_eq!(
            envelope,
            json!({"format":"literust-office","version":2,"document":model})
        );
        let mut opened = OfficeSession::open(&output).unwrap();
        let r = opened.replace(&opened.revision(), doc()).unwrap();
        opened.save_as(&output, &r).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(output).unwrap()).unwrap()["version"],
            1
        );
    }

    #[test]
    fn image_count_and_actual_decoded_total_share_global_bounds() {
        let image = canvas_image();
        assert!(typed(json!({"title":"","blocks":vec![image.clone();4]})).is_ok());
        assert!(typed(json!({"title":"","blocks":vec![image;5]})).is_err());
        let encoded = noise_png(180, 180);
        let info = crate::office_image::validate_png(&encoded, "").unwrap();
        assert!(info.bytes * 2 <= crate::office_image::MAX_ALL_IMAGE_BYTES);
        assert!(info.bytes * 3 > crate::office_image::MAX_ALL_IMAGE_BYTES);
        let image = json!({"kind":"image","png":encoded,"alt":""});
        assert!(typed(json!({"title":"","blocks":vec![image.clone();2]})).is_ok());
        let too_many = json!({"title":"","blocks":vec![image;3]});
        assert!(
            serde_json::to_vec(&too_many).unwrap().len() < MAX_DOCUMENT_BYTES,
            "Verify aggregate bytes, not JSON ceiling"
        );
        assert!(typed(too_many).is_err());
    }

    #[test]
    fn image_model_refuses_invalid_canonical_png_sizes_dimensions_alt_and_path_fields() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let source = canvas_image()["png"].as_str().unwrap().to_string();
        let too_large = noise_png(220, 220);
        assert!(STANDARD.decode(&too_large).unwrap().len() > crate::office_image::MAX_IMAGE_BYTES);
        let bad_size = noise_png(1025, 1);
        for png in [
            "local.png".into(),
            "file:///picture.png".into(),
            "https://example.invalid/picture.png".into(),
            format!("data:image/png;base64,{source}"),
            "!!!!".into(),
            format!("{source}\n"),
            too_large,
            bad_size,
        ] {
            assert!(
                typed(json!({"title":"","blocks":[{"kind":"image","png":png,"alt":""}]})).is_err()
            );
        }
        assert!(typed(
            json!({"title":"","blocks":[{"kind":"image","png":source,"alt":"ё".repeat(256)}]})
        )
        .is_ok());
        for value in [
            json!({"kind":"image","png":source,"alt":"ё".repeat(257)}),
            json!({"kind":"image","png":source,"alt":"x\u{0}y"}),
            json!({"kind":"image","png":source,"alt":null}),
            json!({"kind":"image","png":source}),
            json!({"kind":"image","png":source,"alt":"","path":"picture.png"}),
            json!({"kind":"image","png":source,"alt":"","src":"file:///x.png"}),
            json!({"kind":"image","png":source,"alt":"","runs":[]}),
            json!({"kind":"table","rows":[[{"runs":[],"image":canvas_image()}]]}),
        ] {
            assert!(typed(json!({"title":"","blocks":[value]})).is_err());
        }
    }

    #[test]
    fn valid_image_and_text_share_canonical_document_limit_without_truncation() {
        let model =
            json!({"title":"","blocks":[canvas_image(),{"kind":"paragraph","runs":[{"text":""}]}]});
        let mut value = serde_json::to_value(typed(model).unwrap()).unwrap();
        let overhead = serde_json::to_vec(&value).unwrap().len();
        value["blocks"][1]["runs"][0]["text"] = json!("x".repeat(MAX_DOCUMENT_BYTES - overhead));
        let parsed = typed(value.clone()).unwrap();
        assert_eq!(
            serde_json::to_vec(&parsed).unwrap().len(),
            MAX_DOCUMENT_BYTES
        );
        assert_eq!(serde_json::to_value(parsed).unwrap(), value);
        value["blocks"][1]["runs"][0]["text"] =
            json!("x".repeat(MAX_DOCUMENT_BYTES - overhead + 1));
        assert!(typed(value).is_err());
    }

    #[test]
    fn image_document_save_conflict_does_not_replace_existing_path() {
        let dir = TestDir::new();
        let path = dir.path();
        let original = b"Owner's existing file";
        fs::write(&path, original).unwrap();
        let image = typed(image_doc()).unwrap();
        let mut session = OfficeSession::new(image.clone()).unwrap();
        let rev = session.revision();
        assert_eq!(
            session.save_as(&path, &rev).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(session.is_dirty());
        assert_eq!(session.document(), &image);
        assert_eq!(session.revision(), rev);
    }

    #[test]
    fn image_constructor_wire_type_and_version_predicates_are_exact() {
        let fixture = canvas_image();
        let block = OfficeBlock::image(
            fixture["png"].as_str().unwrap().to_owned(),
            fixture["alt"].as_str().unwrap().to_owned(),
        );
        assert_eq!(serde_json::to_value(block.clone()).unwrap(), fixture);
        let d = OfficeDocument {
            title: String::new(),
            blocks: vec![block],
        };
        d.validate().unwrap();
        assert!(d.has_images());
        assert!(!d.has_tables());
        assert!(d.requires_v2());
        assert!(!doc().requires_v2());
    }
}
