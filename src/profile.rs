//! Profile ownership and crash-resistant same-directory replacement.
use crate::storage::MAX_BROWSER_DATA_BYTES;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

pub struct ProfileLock {
    _file: File,
    // Only used by explicit sidecar operations. Failure to canonicalize does
    // not change existing profile activation; the optional sidecar is disabled.
    owned_root: Option<std::path::PathBuf>,
    pencil_transaction: std::sync::Mutex<()>,
    pencil_token: std::sync::Arc<()>,
}
impl ProfileLock {
    /// Takes ownership of an existing profile directory for maintenance.
    pub(crate) fn lock_existing(root: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("profile.lock"))?;
        file.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => io::Error::new(
                io::ErrorKind::WouldBlock,
                "Профиль открыт в другом окне LiteRust",
            ),
            fs::TryLockError::Error(error) => error,
        })?;
        Ok(Self {
            _file: file,
            owned_root: root.canonicalize().ok(),
            pencil_transaction: std::sync::Mutex::new(()),
            pencil_token: std::sync::Arc::new(()),
        })
    }

    pub(crate) fn owned_root(&self) -> Option<&Path> {
        self.owned_root.as_deref()
    }

    /// Identity of this lock instance only. A released/reacquired lock must
    /// reject old pending drafts, even when the path and file bytes match.
    pub(crate) fn pencil_token(&self) -> &std::sync::Arc<()> {
        &self.pencil_token
    }

    /// Serialize independent pencil slot callers even within one profile lock.
    pub(crate) fn pencil_transaction(&self) -> io::Result<std::sync::MutexGuard<'_, ()>> {
        self.pencil_transaction
            .lock()
            .map_err(|_| io::Error::other("pencil transaction unavailable"))
    }

    pub fn acquire(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let lock = Self::lock_existing(root)?;
        // Preserve the exact pre-migration bytes, including records beyond limits.
        let original = root.join("browser-data.json");
        if original.exists() {
            let size = fs::metadata(&original)?.len();
            if size > MAX_BROWSER_DATA_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Профиль превышает 8 MiB; исходный файл сохранён без изменений",
                ));
            }
            let archive = root.join("browser-data.pre-v09.json");
            // We already own the profile lock. Write the archive atomically
            // without a final-path placeholder that could survive a crash.
            // Recover an empty placeholder left by an earlier release while
            // the nonempty primary is still available; never replace a
            // nonempty historical archive.
            let needs_archive = match fs::symlink_metadata(&archive) {
                Ok(metadata) => metadata.is_file() && metadata.len() == 0 && size != 0,
                Err(error) if error.kind() == io::ErrorKind::NotFound => true,
                Err(error) => return Err(error),
            };
            if needs_archive {
                let bytes = read_limited(&original, MAX_BROWSER_DATA_BYTES)?;
                atomic_write(&archive, &crate::protected_data::protect_backup(&bytes)?)?;
                // This name was reserved by the old migration writer inside
                // the locked profile. Only discard it once the archive exists.
                let _ = fs::remove_file(archive.with_extension("pending"));
            }
        }
        // Encrypt historical backup copies as well; leave unrelated files alone.
        for name in ["browser-data.json.bak", "browser-data.pre-v09.json"] {
            let path = root.join(name);
            if path.exists() {
                // State loading independently verifies the primary and its backup.
                // Preserve an oversized backup for recovery without reading it at startup.
                let Ok(bytes) = read_limited(&path, MAX_BROWSER_DATA_BYTES) else {
                    continue;
                };
                let protected = crate::protected_data::protect_backup(&bytes)?;
                if protected != bytes {
                    atomic_write(&path, &protected)?;
                }
            }
        }
        Ok(lock)
    }
}

pub(crate) fn read_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Profile file exceeds size limit",
        ));
    }
    Ok(bytes)
}

/// Keep I/O failures distinct from unreadable snapshot contents. Only the
/// latter (or a missing file) justifies rolling a profile back to its backup.
pub(crate) fn decode_snapshot<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    let payload = crate::protected_data::open(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    serde_json::from_slice(&payload)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(crate) fn can_try_backup(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::NotFound
    )
}

pub(crate) fn unique_id() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(crate) fn preserve_damaged(path: &Path) -> io::Result<()> {
    let suffix = unique_id()?;
    match fs::rename(path, path.with_extension(format!("corrupt-{suffix}.json"))) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    atomic_write_guarded(path, bytes, || Ok(()))
}

/// Same as the regular profile writer, with a fallible local guard after
/// the newly created staging file has been fully written and synced, and
/// immediately before replacement. Nothing is published if that guard fails.
pub(crate) fn atomic_write_guarded<E: From<io::Error>>(
    path: &Path,
    bytes: &[u8],
    before_replace: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    // Reports can be exported beside arbitrary user documents. Never open
    // or unlink a pre-existing neighbor as our staging file.
    let temp = path.with_file_name(format!(".literust-{}.pending", unique_id()?));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    let result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = result
        .map_err(E::from)
        .and_then(|()| before_replace())
        .and_then(|()| fs::rename(&temp, path).map_err(E::from))
    {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        File::open(parent)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacing_report_preserves_adjacent_user_file() {
        let root = std::env::temp_dir().join(format!("literust-report-{}", unique_id().unwrap()));
        fs::create_dir(&root).unwrap();
        let report = root.join("report.json");
        let neighbor = root.join("report.pending");
        fs::write(&report, b"previous report").unwrap();
        fs::write(&neighbor, b"separate document").unwrap();

        atomic_write(&report, b"new report").unwrap();
        assert_eq!(fs::read(&report).unwrap(), b"new report");
        assert_eq!(
            fs::read(&neighbor).ok().as_deref(),
            Some(&b"separate document"[..])
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn oversized_profile_is_not_copied_or_overwritten() {
        let root = std::env::temp_dir().join(format!("literust-large-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let original = root.join("browser-data.json");
        File::create(&original)
            .unwrap()
            .set_len(MAX_BROWSER_DATA_BYTES + 1)
            .unwrap();
        assert!(ProfileLock::acquire(&root).is_err());
        assert_eq!(
            fs::metadata(&original).unwrap().len(),
            MAX_BROWSER_DATA_BYTES + 1
        );
        assert!(!root.join("browser-data.pre-v09.json").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn interrupted_archive_creation_retries_without_losing_original_bytes() {
        let root =
            std::env::temp_dir().join(format!("literust-archive-retry-{}", unique_id().unwrap()));
        fs::create_dir_all(&root).unwrap();
        let primary = root.join("browser-data.json");
        let archive = root.join("browser-data.pre-v09.json");
        let original = br#"{ "tabs": [{"url":"https://synthetic.example/","title":"Old"}], "legacy_field": "keep exact bytes" }"#;
        fs::write(&primary, original).unwrap();
        // Simulate interruption after the old create_new marker but before the
        // pending file can be renamed to the final archival path.
        File::create(&archive).unwrap();
        let pending = archive.with_extension("pending");
        fs::write(&pending, b"interrupted temporary copy").unwrap();
        let lock = ProfileLock::acquire(&root).unwrap();
        assert!(!pending.exists());
        assert_eq!(
            crate::protected_data::open(&fs::read(&archive).unwrap()).unwrap(),
            original
        );
        assert_eq!(fs::read(&primary).unwrap(), original);
        drop(lock);
        fs::write(&primary, b"{later}").unwrap();
        let second = ProfileLock::acquire(&root).unwrap();
        assert_eq!(
            crate::protected_data::open(&fs::read(&archive).unwrap()).unwrap(),
            original
        );
        drop(second);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lock_releases_and_preserves_migration_source() {
        let root = std::env::temp_dir().join(format!("literust-lock-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("browser-data.json"), b"{original}").unwrap();
        let lock = ProfileLock::acquire(&root).unwrap();
        assert!(ProfileLock::acquire(&root).is_err());
        assert_eq!(
            crate::protected_data::open(&fs::read(root.join("browser-data.pre-v09.json")).unwrap())
                .unwrap(),
            b"{original}"
        );
        drop(lock);
        let second = ProfileLock::acquire(&root).unwrap();
        drop(second);
        fs::remove_dir_all(root).unwrap();
    }
}
