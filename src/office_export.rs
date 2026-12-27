//! Bounded transfer of trusted Office renderer-generated ZIP bytes to a local
//! file chosen in a native dialog. This checks transport/envelope structure;
//! it does not establish Office interoperability or parse document contents.
use crate::{
    office_document::{create_without_replacing, selected_path, OfficeRevision},
    profile::unique_id,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

pub const MAX_EXPORT_BYTES: usize = 32 * 1024 * 1024;
pub const EXPORT_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExportKind {
    Docx,
    Xlsx,
}
impl ExportKind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
        }
    }

    fn main_part(self) -> &'static [u8] {
        match self {
            Self::Docx => b"word/document.xml",
            Self::Xlsx => b"xl/workbook.xml",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ExportTicket {
    pub id: String,
    pub revision: OfficeRevision,
    pub kind: ExportKind,
    pub total_bytes: usize,
    pub chunks: u32,
}

/// Keep at most one transfer for a given active host; drop it on cancellation,
/// host/context change, or failure. Never log its in-memory document bytes.
pub struct ExportTransfer {
    ticket: ExportTicket,
    bytes: Vec<u8>,
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

impl ExportTransfer {
    /// The revision must be the native current Office session (or the
    /// explicitly captured revision of the sheet model for an XLSX export).
    /// The caller, not the renderer, chooses the identity.
    pub fn start(
        kind: ExportKind,
        revision: OfficeRevision,
        total_bytes: usize,
    ) -> io::Result<Self> {
        if revision.session.len() != 32
            || !revision
                .session
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid("Invalid Office export source"));
        }
        // At least one local and central header and an end record.
        if !(98..=MAX_EXPORT_BYTES).contains(&total_bytes) {
            return Err(invalid("Invalid or oversized Office export"));
        }

        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(total_bytes)
            .map_err(|_| io::Error::other("Office export buffer unavailable"))?;
        Ok(Self {
            ticket: ExportTicket {
                id: unique_id()?,
                revision,
                kind,
                total_bytes,
                // Bound above guarantees at most 512 messages.
                chunks: total_bytes.div_ceil(EXPORT_CHUNK_BYTES) as u32,
            },
            bytes,
        })
    }

    pub fn ticket(&self) -> ExportTicket {
        self.ticket.clone()
    }

    fn matches(&self, id: &str, revision: &OfficeRevision) -> io::Result<()> {
        if self.ticket.id != id || &self.ticket.revision != revision {
            return Err(invalid(
                "Office export belongs to another source or transfer",
            ));
        }
        Ok(())
    }

    /// Accept only the next chunk, with the exact canonical padded base64
    /// length for its declared position. Rejected chunks do not mutate the
    /// transfer. The caller should drop the transfer after a protocol error.
    /// true means all declared bytes received, NOT that the ZIP is validated.
    pub fn append(
        &mut self,
        id: &str,
        revision: &OfficeRevision,
        index: u32,
        encoded: &str,
    ) -> io::Result<bool> {
        self.matches(id, revision)?;
        if self.bytes.len() == self.ticket.total_bytes
            || (self.bytes.len() / EXPORT_CHUNK_BYTES) as u32 != index
            || index >= self.ticket.chunks
        {
            return Err(invalid("Unexpected Office export chunk index"));
        }
        let expected = EXPORT_CHUNK_BYTES.min(self.ticket.total_bytes - self.bytes.len());
        if encoded.len() != 4 * expected.div_ceil(3) {
            return Err(invalid("Incorrect Office export chunk length"));
        }
        let decoded = STANDARD
            .decode(encoded)
            .map_err(|_| invalid("Invalid Office export base64"))?;
        if decoded.len() != expected {
            return Err(invalid("Incorrect decoded Office export chunk length"));
        }
        self.bytes.extend_from_slice(&decoded);
        Ok(self.bytes.len() == self.ticket.total_bytes)
    }

    /// Call before showing the destination dialog, with the current native
    /// source revision. No destination is accessed by this validation.
    pub fn ready(&self, id: &str, revision: &OfficeRevision) -> io::Result<ExportKind> {
        self.matches(id, revision)?;
        if self.bytes.len() != self.ticket.total_bytes
            || !zip_envelope(&self.bytes, self.ticket.kind)
        {
            return Err(invalid("Incomplete or malformed Office export ZIP"));
        }
        Ok(self.ticket.kind)
    }

    /// Consumes the transfer on success OR failure. Files are not touched
    /// until the complete envelope and destination choice have been confirmed.
    /// Saving a new export never replaces an existing path; use another name.
    pub fn save(self, id: &str, revision: &OfficeRevision, path: &Path) -> io::Result<()> {
        let kind = self.ready(id, revision)?;
        let path = selected_path(path)?;
        if !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(kind.extension()))
        {
            return Err(invalid("Office export filename does not match format"));
        }
        create_without_replacing(&path, &self.bytes)
    }
}

fn le16(bytes: &[u8], offset: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]))
}

fn le32(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]) as usize
}

// This is a narrow validation for the JS-generated ZIP envelope, not a ZIP
// importer. Current exports are single-disk, comment-free, ordered and use
// no additional trailing records. Require the local and central names to
// match and the type-specific package entry to exist. Never decompress or
// interpret XML, paths or relationships. CRCs and Office-format semantics
// belong to the renderer's separate export tests.
fn zip_envelope(bytes: &[u8], kind: ExportKind) -> bool {
    let Some(end_offset) = bytes.len().checked_sub(22) else {
        return false;
    };
    if !bytes.starts_with(b"PK\x03\x04") {
        return false;
    }
    let end = &bytes[end_offset..];
    if !end.starts_with(b"PK\x05\x06")
        || le16(end, 4) != 0
        || le16(end, 6) != 0
        || le16(end, 20) != 0
        || le16(end, 8) == 0
        || le16(end, 8) != le16(end, 10)
    {
        return false;
    }
    let directory_start = le32(end, 16);
    let directory_size = le32(end, 12);
    if directory_start < 30 || directory_start.checked_add(directory_size) != Some(end_offset) {
        return false;
    }
    let mut directory = &bytes[directory_start..end_offset];
    let mut local_end = 0usize;
    let mut content_types = 0usize;
    let mut main_part = 0usize;
    for _ in 0..le16(end, 10) {
        if directory.len() < 46 || !directory.starts_with(b"PK\x01\x02") || le16(directory, 34) != 0
        {
            return false;
        }
        let name_len = le16(directory, 28);
        let entry_len = 46 + name_len + le16(directory, 30) + le16(directory, 32);
        if name_len == 0 || entry_len > directory.len() || le32(directory, 42) != local_end {
            return false;
        }
        let name = &directory[46..46 + name_len];
        let locals = &bytes[local_end..directory_start];
        if locals.len() < 30 || !locals.starts_with(b"PK\x03\x04") {
            return false;
        }
        let local_name_len = le16(locals, 26);
        let header_len = 30 + local_name_len + le16(locals, 28);
        // Compare actual stored lengths/CRC header fields. No descriptor-based
        // or streaming ZIP input is expected from the trusted generator.
        let compressed_size = le32(directory, 20);
        if header_len > locals.len()
            || locals.get(30..30 + local_name_len) != Some(name)
            || le32(locals, 18) != compressed_size
            || le32(locals, 22) != le32(directory, 24)
            || le32(locals, 14) != le32(directory, 16)
            || compressed_size > locals.len() - header_len
        {
            return false;
        }

        content_types += usize::from(name == b"[Content_Types].xml");
        main_part += usize::from(name == kind.main_part());
        local_end += header_len + compressed_size;
        directory = &directory[entry_len..];
    }
    directory.is_empty() && local_end == directory_start && content_types == 1 && main_part == 1
}
#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::{fs, path::PathBuf};
    fn revision(sequence: u32) -> OfficeRevision {
        OfficeRevision {
            session: "1234567890abcdef1234567890abcdef".into(),
            sequence,
        }
    }
    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "literust-export-{}",
                crate::profile::unique_id().unwrap()
            ));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
        fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn u16le(out: &mut [u8], index: usize, n: u16) {
        out[index..index + 2].copy_from_slice(&n.to_le_bytes());
    }
    fn u32le(out: &mut [u8], index: usize, n: u32) {
        out[index..index + 4].copy_from_slice(&n.to_le_bytes());
    }
    fn crc32(bytes: &[u8]) -> u32 {
        let mut n = 0xffff_ffff;
        for b in bytes {
            n ^= u32::from(*b);
            for _ in 0..8 {
                n = (n >> 1) ^ (if n & 1 != 0 { 0xedb88320 } else { 0 });
            }
        }
        !n
    }
    fn zip(kind: ExportKind, size: usize) -> Vec<u8> {
        // Deterministic store-only ZIP used to check transfer bytes, NOT Office compatibility.
        let main = match kind {
            ExportKind::Docx => b"word/document.xml".as_slice(),
            ExportKind::Xlsx => b"xl/workbook.xml".as_slice(),
        };
        let payload: Vec<u8> = (0..size).map(|i| ((i * 17) % 251) as u8).collect();
        let parts = [
            (b"[Content_Types].xml".as_slice(), b"XML".as_slice()),
            (main, payload.as_slice()),
        ];
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, data) in parts {
            let offset = out.len() as u32;
            let mut local = [0; 30];
            let crc = crc32(data);
            local[..4].copy_from_slice(b"PK\x03\x04");
            u16le(&mut local, 4, 20);
            u32le(&mut local, 14, crc);
            u32le(&mut local, 18, data.len() as u32);
            u32le(&mut local, 22, data.len() as u32);
            u16le(&mut local, 26, name.len() as u16);
            out.extend(local);
            out.extend(name);
            out.extend(data);
            let mut central = [0; 46];
            central[..4].copy_from_slice(b"PK\x01\x02");
            u16le(&mut central, 4, 20);
            u16le(&mut central, 6, 20);
            u32le(&mut central, 16, crc);
            u32le(&mut central, 20, data.len() as u32);
            u32le(&mut central, 24, data.len() as u32);
            u16le(&mut central, 28, name.len() as u16);
            u32le(&mut central, 42, offset);
            directory.extend(central);
            directory.extend(name);
        }
        let mut end = [0; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        u16le(&mut end, 8, 2);
        u16le(&mut end, 10, 2);
        u32le(&mut end, 12, directory.len() as u32);
        u32le(&mut end, 16, out.len() as u32);
        out.extend(directory);
        out.extend(end);
        out
    }

    fn complete(kind: ExportKind, bytes: &[u8]) -> (ExportTransfer, ExportTicket) {
        let mut transfer = ExportTransfer::start(kind, revision(4), bytes.len()).unwrap();
        let t = transfer.ticket();
        assert_eq!(t.revision, revision(4));
        assert_eq!(t.total_bytes, bytes.len());
        assert_eq!(t.chunks, bytes.len().div_ceil(EXPORT_CHUNK_BYTES) as u32);
        for (i, chunk) in bytes.chunks(EXPORT_CHUNK_BYTES).enumerate() {
            assert_eq!(
                transfer
                    .append(&t.id, &t.revision, i as u32, &STANDARD.encode(chunk))
                    .unwrap(),
                i + 1 == t.chunks as usize
            );
        }
        (transfer, t)
    }

    #[test]
    fn multi_chunk_docx_xlsx_binary_saved_byte_for_byte_with_crc() {
        let dir = Dir::new();
        for (kind, name) in [
            (ExportKind::Docx, "Заявление.docx"),
            (ExportKind::Xlsx, "Проверка.xlsx"),
        ] {
            let bytes = zip(kind, 2 * EXPORT_CHUNK_BYTES + 17);
            let (transfer, t) = complete(kind, &bytes);
            assert_eq!(transfer.ready(&t.id, &t.revision).unwrap(), kind);
            let path = dir.file(name);
            transfer.save(&t.id, &t.revision, &path).unwrap();
            let stored = fs::read(path).unwrap();
            assert_eq!(stored, bytes);
            assert_eq!(crc32(&stored), crc32(&bytes));
        }
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
    }
    #[test]
    fn ticket_is_native_generated_and_rejects_foreign_revision_or_transfer() {
        let bytes = zip(ExportKind::Docx, EXPORT_CHUNK_BYTES);
        let mut a = ExportTransfer::start(ExportKind::Docx, revision(4), bytes.len()).unwrap();
        let b = ExportTransfer::start(ExportKind::Docx, revision(4), bytes.len()).unwrap();
        let t = a.ticket();
        assert_ne!(t.id, b.ticket().id);
        assert_eq!(t.id.len(), 32);
        assert!(t
            .id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        let value = serde_json::to_value(&t).unwrap();
        assert_eq!(value["kind"], "docx");
        assert_eq!(serde_json::from_value::<ExportTicket>(value).unwrap(), t);
        let data = STANDARD.encode(&bytes[..EXPORT_CHUNK_BYTES]);
        assert!(a.append(&b.ticket().id, &t.revision, 0, &data).is_err());
        assert!(a.append(&t.id, &revision(5), 0, &data).is_err());
        let mut wrong = t.revision.clone();
        wrong.session = "ffffffffffffffffffffffffffffffff".into();
        assert!(a.append(&t.id, &wrong, 0, &data).is_err());
        assert!(!a.append(&t.id, &t.revision, 0, &data).unwrap());
    }
    #[test]
    fn exact_sequence_length_and_base64_errors_do_not_consume_chunk() {
        let bytes = zip(ExportKind::Xlsx, 2 * EXPORT_CHUNK_BYTES + 1);
        let mut a = ExportTransfer::start(ExportKind::Xlsx, revision(4), bytes.len()).unwrap();
        let t = a.ticket();
        let first = STANDARD.encode(&bytes[..EXPORT_CHUNK_BYTES]);
        assert!(a.append(&t.id, &t.revision, 1, &first).is_err());
        let mut invalid = first.clone();
        invalid.replace_range(4..5, "!");
        assert!(a.append(&t.id, &t.revision, 0, &invalid).is_err());
        assert!(a
            .append(
                &t.id,
                &t.revision,
                0,
                &STANDARD.encode(&bytes[..EXPORT_CHUNK_BYTES - 1])
            )
            .is_err());
        assert!(a
            .append(
                &t.id,
                &t.revision,
                0,
                &STANDARD.encode(&bytes[..EXPORT_CHUNK_BYTES + 1])
            )
            .is_err());
        assert!(!a.append(&t.id, &t.revision, 0, &first).unwrap());
        assert!(a.append(&t.id, &t.revision, 0, &first).is_err());
        assert!(a.ready(&t.id, &t.revision).is_err());
        assert!(!a
            .append(
                &t.id,
                &t.revision,
                1,
                &STANDARD.encode(&bytes[EXPORT_CHUNK_BYTES..2 * EXPORT_CHUNK_BYTES])
            )
            .unwrap());
        let final_chunk = STANDARD.encode(&bytes[2 * EXPORT_CHUNK_BYTES..]);
        assert!(a.append(&t.id, &t.revision, 2, &final_chunk).unwrap());
        assert!(a.append(&t.id, &t.revision, 3, "").is_err());
        assert_eq!(a.ready(&t.id, &t.revision).unwrap(), ExportKind::Xlsx);
    }
    #[test]
    fn oversized_or_invalid_start_rejected_and_maximum_count_bounded() {
        assert!(
            ExportTransfer::start(ExportKind::Docx, revision(0), MAX_EXPORT_BYTES + 1).is_err()
        );
        assert!(ExportTransfer::start(ExportKind::Docx, revision(0), 0).is_err());
        assert!(ExportTransfer::start(
            ExportKind::Docx,
            OfficeRevision {
                session: "invalid".into(),
                sequence: 0
            },
            200
        )
        .is_err());
        let transfer =
            ExportTransfer::start(ExportKind::Docx, revision(0), MAX_EXPORT_BYTES).unwrap();
        assert_eq!(transfer.ticket().chunks, 512);
    }
    #[test]
    fn incomplete_cancelled_or_stale_export_never_creates_file() {
        let dir = Dir::new();
        let path = dir.file("test.docx");
        let bytes = zip(ExportKind::Docx, EXPORT_CHUNK_BYTES);
        let mut a = ExportTransfer::start(ExportKind::Docx, revision(4), bytes.len()).unwrap();
        let t = a.ticket();
        a.append(
            &t.id,
            &t.revision,
            0,
            &STANDARD.encode(&bytes[..EXPORT_CHUNK_BYTES]),
        )
        .unwrap();
        let mut pending = Some(a);
        assert!(pending.take().is_some());
        assert!(pending.is_none());
        assert!(!path.exists());
        let partial = ExportTransfer::start(ExportKind::Docx, revision(4), bytes.len()).unwrap();
        let ti = partial.ticket();
        assert!(partial.save(&ti.id, &ti.revision, &path).is_err());
        assert!(!path.exists());
        let (ok, t) = complete(ExportKind::Docx, &bytes);
        assert!(ok.save(&t.id, &revision(5), &path).is_err());
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    }
    #[test]
    fn malformed_or_mislabeled_zip_requires_no_dest_picker_or_file_write() {
        let dir = Dir::new();
        let bytes = zip(ExportKind::Docx, 10);
        let mut bad = bytes.clone();
        bad[0] = 0;
        for (kind, data) in [
            (ExportKind::Docx, bad),
            (ExportKind::Xlsx, bytes.clone()),
            (ExportKind::Docx, bytes[..bytes.len() - 1].to_vec()),
        ] {
            let (x, t) = complete(kind, &data);
            assert!(x.ready(&t.id, &t.revision).is_err());
            assert!(x.save(&t.id, &t.revision, &dir.file("bad.docx")).is_err());
        }
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    }
    #[test]
    fn native_destination_must_be_absolute_matching_extension_and_new_file() {
        let dir = Dir::new();
        let bytes = zip(ExportKind::Docx, 30);
        let existing = dir.file("existing.docx");
        fs::write(&existing, b"OWNER FILE").unwrap();
        let neighbor = dir.file("existing.pending");
        fs::write(&neighbor, b"OTHER FILE").unwrap();
        let (a, t) = complete(ExportKind::Docx, &bytes);
        assert_eq!(
            a.save(&t.id, &t.revision, &existing).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&existing).unwrap(), b"OWNER FILE");
        assert_eq!(fs::read(&neighbor).unwrap(), b"OTHER FILE");
        for path in [
            PathBuf::from("relative.docx"),
            dir.file("wrong.xlsx"),
            dir.file("missing/new.docx"),
            dir.file("../escaped.docx"),
        ] {
            let (a, t) = complete(ExportKind::Docx, &bytes);
            assert!(a.save(&t.id, &t.revision, &path).is_err());
        }
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
    }
}
