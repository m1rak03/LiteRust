//! Local profile catalogue. Legacy data stays in place; new profiles get isolated roots.
use crate::{
    profile::{self, unique_id},
    protected_data,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

const CATALOG_LIMIT: u64 = 2_000_000;
const RECORD_LIMIT: u64 = 110_000;
const PROFILE_RECORD: &str = "profile-entry.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub avatar: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub selected: String,
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ProfileDetails {
    pub bytes: BTreeMap<String, Option<u64>>,
    pub archived: Vec<ArchivedProfile>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchivedProfile {
    pub id: String,
    pub name: String,
    pub bytes: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Primary,
    Backup,
    New,
}

fn lock_catalog(base: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(base)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(base.join("profiles.lock"))?;
    lock.try_lock()
        .map_err(|_| io::Error::other("Каталог профилей занят. Повторите действие."))?;
    Ok(lock)
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

fn real_directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !linked(&meta) => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid profile directory",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn ensure_directory(path: &Path) -> io::Result<()> {
    if !real_directory(path)? {
        fs::create_dir_all(path)?;
    }
    Ok(())
}

fn encode(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    protected_data::seal(&bytes)
}

fn read_record(dir: &Path, id: &str) -> io::Result<(Profile, Vec<u8>)> {
    let path = dir.join(PROFILE_RECORD);
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file() || linked(&meta) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid profile record file",
        ));
    }
    let bytes = profile::read_limited(&path, RECORD_LIMIT)?;
    let record: Profile = profile::decode_snapshot(&bytes)?;
    if record.id != id || !valid_profile(&record) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid profile record",
        ));
    }
    Ok((record, bytes))
}

/// The catalogue owns current name/avatar; a valid per-profile record may
/// additionally carry fields written by another release.
fn prepare_archive_record(dir: &Path, current: &Profile) -> io::Result<()> {
    let path = dir.join(PROFILE_RECORD);
    let encoded = match read_record(dir, &current.id) {
        Ok((old, bytes)) if old == *current => {
            if protected_data::is_current_format(&bytes) {
                return Ok(());
            }
            // Preserve the original document when sealing legacy plaintext.
            protected_data::seal(&bytes)?
        }
        Ok((_, bytes)) => {
            // Keep unknown JSON values opaque, including precise numbers.
            let mut fields: BTreeMap<String, Box<serde_json::value::RawValue>> =
                profile::decode_snapshot(&bytes)?;
            for (key, value) in [("name", &current.name), ("avatar", &current.avatar)] {
                fields.insert(
                    key.into(),
                    serde_json::value::to_raw_value(value).map_err(io::Error::other)?,
                );
            }
            encode(&fields)?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => encode(current)?,
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Не удалось прочитать метаданные профиля. Профиль не перемещён в архив.",
            ));
        }
        Err(error) => return Err(error),
    };
    if encoded.len() as u64 > RECORD_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Protected record exceeds size limit",
        ));
    }
    profile::atomic_write(&path, &encoded)
}

fn valid_profile(profile: &Profile) -> bool {
    valid_id(&profile.id)
        && !profile.name.trim().is_empty()
        && profile.name.chars().count() <= 60
        && valid_avatar(&profile.avatar)
}

fn directory_bytes(path: &Path, exclude_other_profiles: bool) -> io::Result<u64> {
    if !real_directory(path)? {
        return Ok(0);
    }
    let mut pending = vec![fs::read_dir(path)?];
    let mut bytes = 0u64;
    while let Some(entries) = pending.last_mut() {
        let Some(entry) = entries.next() else {
            pending.pop();
            continue;
        };
        let entry = entry?;
        if exclude_other_profiles
            && pending.len() == 1
            && ["Profiles", "ProfileTrash"]
                .iter()
                .any(|name| entry.file_name() == *name)
        {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())?;
        if linked(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            pending.push(fs::read_dir(entry.path())?);
        } else if metadata.is_file() {
            bytes = bytes.saturating_add(metadata.len());
        }
    }
    Ok(bytes)
}
impl Default for Catalog {
    fn default() -> Self {
        Self {
            selected: "main".into(),
            profiles: vec![Profile {
                id: "main".into(),
                name: "Основной профиль".into(),
                avatar: String::new(),
            }],
        }
    }
}
pub fn valid_id(id: &str) -> bool {
    id == "main"
        || (id.len() == 32
            && id
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()))
}
pub fn root(base: &Path, id: &str) -> io::Result<PathBuf> {
    if !valid_id(id) {
        return Err(io::Error::other("Некорректный профиль"));
    }
    Ok(if id == "main" {
        base.to_path_buf()
    } else {
        base.join("Profiles").join(id)
    })
}
fn valid_avatar(value: &str) -> bool {
    value.is_empty() || (value.len() <= 100_000 && crate::icons::png_bytes(value).is_some())
}
impl Catalog {
    pub fn for_ui(&self, current: &str) -> Self {
        Self {
            selected: self.selected.clone(),
            profiles: self
                .profiles
                .iter()
                .map(|p| Profile {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    avatar: if p.id == current {
                        p.avatar.clone()
                    } else {
                        String::new()
                    },
                })
                .collect(),
        }
    }

    fn read_file(path: &Path) -> io::Result<Self> {
        let bytes = profile::read_limited(path, CATALOG_LIMIT)?;
        let value: Self = profile::decode_snapshot(&bytes)?;
        value.validate()?;
        Ok(value)
    }

    fn validate(&self) -> io::Result<()> {
        let mut ids = BTreeSet::new();
        if self.profiles.len() > 16
            || !self
                .profiles
                .iter()
                .all(|p| valid_profile(p) && ids.insert(&p.id))
            || !self.profiles.iter().any(|p| p.id == self.selected)
            || !self.profiles.iter().any(|p| p.id == "main")
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Каталог профилей повреждён; исходный файл сохранён",
            ));
        }
        Ok(())
    }

    fn read_snapshot(base: &Path) -> io::Result<(Self, Source)> {
        let (mut catalog, source) = match Self::read_file(&base.join("profiles.json")) {
            Ok(data) => (data, Source::Primary),
            Err(primary) if !profile::can_try_backup(&primary) => return Err(primary),
            Err(primary) => match Self::read_file(&base.join("profiles.json.bak")) {
                Ok(data) => (data, Source::Backup),
                Err(backup)
                    if primary.kind() == io::ErrorKind::NotFound
                        && backup.kind() == io::ErrorKind::NotFound =>
                {
                    (Self::default(), Source::New)
                }
                Err(_) => return Err(primary),
            },
        };
        let trash = base.join("ProfileTrash");
        if real_directory(&trash)? {
            // An archive can be moved just before a crash or before the backup is written.
            catalog
                .profiles
                .retain(|p| p.id == "main" || !real_directory(&trash.join(&p.id)).unwrap_or(false));
        }
        if !catalog.profiles.iter().any(|p| p.id == catalog.selected) {
            catalog.selected = "main".into();
        }
        // Profile records survive a crash between moving a restored profile and saving the catalogue.
        let active = base.join("Profiles");
        if real_directory(&active)? {
            for entry in fs::read_dir(active)?.filter_map(Result::ok) {
                if catalog.profiles.len() == 16 {
                    break;
                }
                let Ok(id) = entry.file_name().into_string() else {
                    continue;
                };
                if id != "main"
                    && valid_id(&id)
                    && !catalog.profiles.iter().any(|p| p.id == id)
                    && real_directory(&entry.path()).unwrap_or(false)
                    && !real_directory(&trash.join(&id)).unwrap_or(false)
                {
                    if let Ok((record, _)) = read_record(&entry.path(), &id) {
                        catalog.profiles.push(record);
                    }
                }
            }
        }
        Ok((catalog, source))
    }

    /// Read-only lookup, also used by private windows.
    pub fn load(base: &Path) -> io::Result<Self> {
        Ok(Self::read_snapshot(base)?.0)
    }

    pub fn recover(base: &Path) -> io::Result<Self> {
        let (catalog, source) = Self::read_snapshot(base)?;
        if source != Source::Backup {
            return Ok(catalog);
        }
        let _lock = lock_catalog(base)?;
        let (catalog, source) = Self::read_snapshot(base)?;
        if source == Source::Backup {
            Self::repair(base, &catalog)?;
        }
        Ok(catalog)
    }

    fn repair(base: &Path, catalog: &Self) -> io::Result<()> {
        let primary = base.join("profiles.json");
        let encoded = encode(catalog)?;
        profile::preserve_damaged(&primary)?;
        profile::atomic_write(&primary, &encoded)
    }

    fn save(base: &Path, previous: &Self, source: Source, next: &Self) -> io::Result<()> {
        next.validate()?;
        if source == Source::Backup {
            Self::repair(base, previous)?;
        }
        if previous == next && source != Source::New {
            return Ok(());
        }
        let encoded = encode(next)?;
        profile::atomic_write(&base.join("profiles.json.bak"), &encode(previous)?)?;
        profile::atomic_write(&base.join("profiles.json"), &encoded)
    }

    pub fn edit(base: &Path, f: impl FnOnce(&mut Self) -> io::Result<()>) -> io::Result<Self> {
        let _lock = lock_catalog(base)?;
        let (previous, source) = Self::read_snapshot(base)?;
        let mut next = previous.clone();
        f(&mut next)?;
        Self::save(base, &previous, source, &next)?;
        Ok(next)
    }
    pub fn create(&mut self, name: &str) -> io::Result<String> {
        if self.profiles.len() >= 16 {
            return Err(io::Error::other("Максимум 16 профилей"));
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 60 {
            return Err(io::Error::other("Имя: от 1 до 60 символов"));
        }
        let id = unique_id()?;
        self.profiles.push(Profile {
            id: id.clone(),
            name: name.into(),
            avatar: String::new(),
        });
        Ok(id)
    }

    pub fn create_profile(base: &Path, name: &str) -> io::Result<Self> {
        let _lock = lock_catalog(base)?;
        let (previous, source) = Self::read_snapshot(base)?;
        let mut next = previous.clone();
        let id = next.create(name)?;
        ensure_directory(&base.join("Profiles"))?;
        let path = root(base, &id)?;
        let record = next.profiles.last().expect("create appends one profile");
        let encoded = encode(record)?;
        fs::create_dir(&path)?;
        let marker = path.join(PROFILE_RECORD);
        let result = profile::atomic_write(&marker, &encoded)
            .and_then(|()| Self::save(base, &previous, source, &next));
        if let Err(error) = result {
            let _ = fs::remove_file(marker);
            let _ = fs::remove_dir(&path);
            return Err(error);
        }
        Ok(next)
    }

    /// Validate membership and take the per-profile lock while the registry is locked.
    pub fn activate(base: &Path, id: &str) -> io::Result<(Self, profile::ProfileLock)> {
        let _guard = lock_catalog(base)?;
        let (previous, source) = Self::read_snapshot(base)?;
        if !previous.profiles.iter().any(|p| p.id == id) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "Профиль не найден"));
        }
        let path = root(base, id)?;
        if id != "main" {
            ensure_directory(&base.join("Profiles"))?;
        }
        ensure_directory(&path)?;
        let lock = profile::ProfileLock::acquire(&path)?;
        let mut next = previous.clone();
        next.selected = id.into();
        Self::save(base, &previous, source, &next)?;
        Ok((next, lock))
    }
    pub fn update(&mut self, id: &str, name: &str, avatar: &str) -> io::Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 60 || !valid_avatar(avatar) {
            return Err(io::Error::other(
                "Проверьте имя и изображение PNG до 100 КБ",
            ));
        }
        let p = self
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| io::Error::other("Профиль не найден"))?;
        p.name = name.into();
        p.avatar = avatar.into();
        Ok(())
    }
    pub fn delete(base: &Path, id: &str, current: &str) -> io::Result<Self> {
        if id == "main" || id == current {
            return Err(io::Error::other("Нельзя удалить открытый или основной профиль. Закройте нужный профиль и выберите другой."));
        }
        let path = root(base, id)?;
        let _catalog_lock = lock_catalog(base)?;
        let (previous, source) = Self::read_snapshot(base)?;
        let record = previous
            .profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| io::Error::other("Профиль не найден"))?;
        ensure_directory(&base.join("Profiles"))?;
        ensure_directory(&path)?;
        let profile_lock = profile::ProfileLock::lock_existing(&path)?;
        let trash = base.join("ProfileTrash");
        ensure_directory(&trash)?;
        let target = trash.join(id);
        if real_directory(&target)? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Archived profile already exists",
            ));
        }
        prepare_archive_record(&path, record)?;
        let mut next = previous.clone();
        next.profiles.retain(|p| p.id != id);
        if next.selected == id {
            next.selected = "main".into();
        }
        // The catalogue lock still prevents a new owner. Windows may reject
        // moving a directory while a handle to a file inside it is open.
        drop(profile_lock);
        move_profile(&path, &target, || {
            Self::save(base, &previous, source, &next)
        })?;
        Ok(next)
    }

    pub fn restore(base: &Path, id: &str) -> io::Result<Self> {
        let _lock = lock_catalog(base)?;
        let archived = archived_root(base, id)?;
        let (previous, source) = Self::read_snapshot(base)?;
        if previous.profiles.len() >= 16 {
            return Err(io::Error::other("Максимум 16 профилей"));
        }
        let path = root(base, id)?;
        ensure_directory(&base.join("Profiles"))?;
        if real_directory(&path)? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Active profile directory already exists",
            ));
        }
        // A missing marker is supported for older archives. A present marker
        // belongs to the profile: keep valid bytes intact, and refuse to replace
        // unreadable metadata with a synthetic name.
        let record = match read_record(&archived, id) {
            Ok((record, bytes)) => {
                // On Windows, migrate legacy plaintext, not a reserialized
                // subset of it. Existing account-bound envelopes stay identical.
                if !protected_data::is_current_format(&bytes) {
                    let sealed = protected_data::seal(&bytes)?;
                    if sealed.len() as u64 > RECORD_LIMIT {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Protected record exceeds size limit",
                        ));
                    }
                    profile::atomic_write(&archived.join(PROFILE_RECORD), &sealed)?;
                }
                record
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let record = Profile {
                    id: id.into(),
                    name: format!("Profile {}", &id[..8]),
                    avatar: String::new(),
                };
                profile::atomic_write(&archived.join(PROFILE_RECORD), &encode(&record)?)?;
                record
            }
            Err(error) => return Err(error),
        };
        let mut next = previous.clone();
        next.profiles.push(record);
        move_profile(&archived, &path, || {
            Self::save(base, &previous, source, &next)
        })?;
        Ok(next)
    }

    pub fn purge(base: &Path, id: &str) -> io::Result<()> {
        let _lock = lock_catalog(base)?;
        let archived = archived_root(base, id)?;
        let (previous, source) = Self::read_snapshot(base)?;
        // An I/O error does not establish that an old reference is absent.
        // Keep the archive intact until both catalogues can be checked.
        let references_id = |name| match Self::read_file(&base.join(name)) {
            Ok(catalog) => Ok(catalog.profiles.iter().any(|p| p.id == id)),
            Err(error) if profile::can_try_backup(&error) => Ok(false),
            Err(error) => Err(error),
        };
        let primary_has_id = references_id("profiles.json")?;
        let backup_has_id = references_id("profiles.json.bak")?;
        if primary_has_id || backup_has_id {
            // Clear older references first, or recovery could resurrect an empty profile.
            let bytes = encode(&previous)?;
            profile::atomic_write(&base.join("profiles.json.bak"), &bytes)?;
            if source == Source::Backup {
                Self::repair(base, &previous)?;
            } else {
                profile::atomic_write(&base.join("profiles.json"), &bytes)?;
            }
        }
        fs::remove_dir_all(archived)
    }

    pub fn details(&self, base: &Path) -> io::Result<ProfileDetails> {
        let bytes = self
            .profiles
            .iter()
            .map(|p| {
                let size = root(base, &p.id)
                    .and_then(|path| directory_bytes(&path, p.id == "main"))
                    .ok();
                (p.id.clone(), size)
            })
            .collect();
        let mut archived = Vec::new();
        let trash = base.join("ProfileTrash");
        if real_directory(&trash)? {
            for entry in fs::read_dir(&trash)? {
                let entry = entry?;
                let Ok(id) = entry.file_name().into_string() else {
                    continue;
                };
                if id == "main" || !valid_id(&id) || !real_directory(&entry.path()).unwrap_or(false)
                {
                    continue;
                }
                archived.push(ArchivedProfile {
                    name: read_record(&entry.path(), &id)
                        .map(|(record, _)| record.name)
                        .unwrap_or_default(),
                    bytes: directory_bytes(&entry.path(), false).ok(),
                    id,
                });
            }
        }
        archived.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Ok(ProfileDetails { bytes, archived })
    }
}

fn archived_root(base: &Path, id: &str) -> io::Result<PathBuf> {
    if id == "main" || !valid_id(id) {
        return Err(io::Error::other("Некорректный профиль"));
    }
    let trash = base.join("ProfileTrash");
    let path = trash.join(id);
    if !real_directory(&trash)? || !real_directory(&path)? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Архив профиля не найден",
        ));
    }
    Ok(path)
}

fn move_profile(from: &Path, to: &Path, save: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    fs::rename(from, to)?;
    if let Err(error) = save() {
        fs::rename(to, from)?;
        return Err(error);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        let base = std::env::temp_dir().join(format!("literust-profiles-{}", unique_id().unwrap()));
        fs::create_dir(&base).unwrap();
        base
    }
    #[test]
    fn paths_never_escape() {
        let base = Path::new("/browser");
        assert_eq!(root(base, "main").unwrap(), base);
        for id in ["../secret", "", "MAIN", "C:\\data", "../../"] {
            assert!(root(base, id).is_err());
        }
        assert_ne!(
            root(base, "00000000000000000000000000000001").unwrap(),
            root(base, "00000000000000000000000000000002").unwrap()
        );
    }
    #[test]
    fn create_rename_and_validate() {
        let mut c = Catalog::default();
        let id = c.create("Работа").unwrap();
        assert!(valid_id(&id));
        c.update(&id, "Дом", "").unwrap();
        assert_eq!(c.profiles[1].name, "Дом");
        assert!(c.update(&id, "", "data:image/svg+xml;base64,evil").is_err());
        assert!(c.create("").is_err());
    }
    #[test]
    fn catalog_roundtrip_and_legacy_untouched() {
        let base = std::env::temp_dir().join(format!("literust-profiles-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("legacy-marker"), b"keep").unwrap();
        let c = Catalog::edit(&base, |c| {
            c.create("Second")?;
            Ok(())
        })
        .unwrap();
        let loaded = Catalog::load(&base).unwrap();
        assert_eq!(loaded.profiles.len(), c.profiles.len());
        assert_eq!(fs::read(base.join("legacy-marker")).unwrap(), b"keep");
        assert!(Catalog::delete(&base, "main", "main").is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn upgrade_from_019_keeps_profiles_isolated_across_start_and_restart() {
        use crate::storage::{BrowserData, Language};
        let base = fixture();
        let catalog = Catalog::create_profile(&base, "Secondary").unwrap();
        let second_id = &catalog.profiles[1].id;
        let main_file = base.join("browser-data.json");
        let second_root = root(&base, second_id).unwrap();
        let second_file = second_root.join("browser-data.json");
        // Serialized by BrowserData in tag v0.19.0, commit 4bd970a0. On Windows,
        // construct the account-bound envelope here rather than shipping ciphertext.
        let stable = include_bytes!("../tests/fixtures/profile-v0.19.0.json");
        let stable = protected_data::seal(stable).unwrap();
        fs::write(&main_file, &stable).unwrap();
        // Keep separate coverage of the supported plaintext format with pre-ID tabs.
        let old_json = br#"{"tabs":[{"url":"https://secondary.example/","title":"Legacy"}]}"#;
        fs::write(&second_file, old_json).unwrap();

        for resume in [false, true] {
            let (_, lock) = Catalog::activate(&base, "main").unwrap();
            let main = BrowserData::load_for_startup(&main_file, resume).unwrap();
            assert_eq!(main.tabs.len(), 2);
            assert_eq!(main.tabs[0].url, "https://left.example/");
            assert_eq!(main.tabs[0].back, ["https://previous.example/"]);
            assert_eq!(main.tabs[main.active].url, "https://right.example/");
            assert_eq!(main.split.unwrap().panes, [41, 62]);
            assert_eq!(main.split.unwrap().percent, 60);
            assert_eq!(main.browser_settings.language, Language::En);
            assert_eq!(main.browser_settings.zoom_percent, 125);
            assert!(main.bookmarked("https://marker.example/"));
            assert_eq!(fs::read(&main_file).unwrap(), stable);
            drop(lock);

            let (_, lock) = Catalog::activate(&base, second_id).unwrap();
            let second = BrowserData::load_for_startup(&second_file, resume).unwrap();
            assert_eq!(second.tabs.len(), 1);
            assert_eq!(second.tabs[0].url, "https://secondary.example/");
            assert_ne!(second.tabs[0].id, 0);
            assert!(!second.bookmarked("https://marker.example/"));
            let archive = fs::read(second_root.join("browser-data.pre-v09.json")).unwrap();
            assert_eq!(protected_data::open(&archive).unwrap(), old_json);
            assert_eq!(Catalog::load(&base).unwrap().selected, *second_id);
            drop(lock);
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn startup_does_not_replace_catalogue_directory_with_an_older_backup() {
        let base = fixture();
        let primary = base.join("profiles.json");
        let backup = base.join("profiles.json.bak");
        let previous = encode(&Catalog::default()).unwrap();
        fs::write(&backup, &previous).unwrap();
        fs::create_dir(&primary).unwrap();
        fs::write(primary.join("keep"), b"synthetic").unwrap();

        // Both normal startup discovery and activation must refuse before any repair.
        let discovered = Catalog::load(&base);
        let activated = Catalog::activate(&base, "main");
        assert!(discovered.is_err() && activated.is_err());
        assert_eq!(fs::read(primary.join("keep")).unwrap(), b"synthetic");
        assert_eq!(fs::read(backup).unwrap(), previous);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn catalogue_recovers_only_valid_backup_and_preserves_damaged_bytes() {
        let base = fixture();
        let catalog = Catalog::create_profile(&base, "Recovery fixture").unwrap();
        let ready = base.join("profiles.json");
        let backup = base.join("profiles.json.bak");
        let previous = fs::read(&backup).unwrap();
        fs::write(&ready, b"damaged").unwrap();
        let repaired = Catalog::recover(&base).unwrap();
        assert_eq!(repaired, catalog);
        assert_eq!(Catalog::read_file(&ready).unwrap(), repaired);
        assert_eq!(fs::read(&backup).unwrap(), previous);
        assert!(fs::read_dir(&base)
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("profiles.corrupt-")
                    && fs::read(entry.path()).unwrap() == b"damaged"
            }));

        let invalid = Catalog {
            selected: "missing".into(),
            ..Catalog::default()
        };
        fs::write(&backup, encode(&invalid).unwrap()).unwrap();
        fs::write(&ready, b"damaged again").unwrap();
        assert!(Catalog::recover(&base).is_err());
        assert_eq!(fs::read(ready).unwrap(), b"damaged again");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn purge_requires_readable_recovery_catalogue_before_removing_archive() {
        let base = fixture();
        let created = Catalog::create_profile(&base, "Archived fixture").unwrap();
        let id = &created.profiles[1].id;
        Catalog::delete(&base, id, "main").unwrap();
        let archive = archived_root(&base, id).unwrap();
        let marker = archive.join("synthetic-marker");
        fs::write(&marker, b"must remain available to retry").unwrap();
        let backup = base.join("profiles.json.bak");
        assert!(Catalog::read_file(&backup)
            .unwrap()
            .profiles
            .iter()
            .any(|p| &p.id == id));

        // Portable stand-in for a temporarily unreadable backup, retaining its
        // exact original bytes until it can be read again.
        let holding = base.join("fixture-held-backup");
        fs::rename(&backup, &holding).unwrap();
        fs::create_dir(&backup).unwrap();
        let first_attempt = Catalog::purge(&base, id);
        fs::remove_dir(&backup).unwrap();
        fs::rename(&holding, &backup).unwrap();

        // With the catalogue temporarily unavailable a purge must not claim
        // success, delete the payload, or leave an ID which can reappear later.
        if first_attempt.is_ok() {
            fs::write(base.join("profiles.json"), b"damaged fixture").unwrap();
            assert!(
                !Catalog::recover(&base)
                    .unwrap()
                    .profiles
                    .iter()
                    .any(|p| &p.id == id),
                "recovery resurrected a permanently purged profile without its files"
            );
        }
        assert!(first_attempt.is_err());
        assert_eq!(fs::read(marker).unwrap(), b"must remain available to retry");
        Catalog::purge(&base, id).unwrap();
        assert!(!archive.exists());
        fs::write(base.join("profiles.json"), b"damaged fixture").unwrap();
        assert!(!Catalog::recover(&base)
            .unwrap()
            .profiles
            .iter()
            .any(|p| &p.id == id));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restore_preserves_unreadable_record_and_allows_retry() {
        let base = fixture();
        let created = Catalog::create_profile(&base, "Original name").unwrap();
        let id = &created.profiles[1].id;
        Catalog::delete(&base, id, "main").unwrap();
        let archive = archived_root(&base, id).unwrap();
        let marker = archive.join(PROFILE_RECORD);
        let valid = fs::read(&marker).unwrap();
        let torn = b"interrupted profile entry";
        fs::write(&marker, torn).unwrap();
        let before = fs::read(base.join("profiles.json")).unwrap();

        assert!(
            Catalog::restore(&base, id).is_err(),
            "a damaged record must not be replaced by a generated name"
        );
        assert_eq!(fs::read(&marker).unwrap(), torn);
        assert_eq!(fs::read(base.join("profiles.json")).unwrap(), before);
        assert!(!root(&base, id).unwrap().exists());
        fs::write(&marker, valid).unwrap();
        assert_eq!(
            Catalog::restore(&base, id).unwrap().profiles[1].name,
            "Original name"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn rearchiving_an_unchanged_restored_profile_keeps_the_full_record() {
        let base = fixture();
        let created = Catalog::create_profile(&base, "Archive").unwrap();
        let id = &created.profiles[1].id;
        Catalog::delete(&base, id, "main").unwrap();
        let marker = archived_root(&base, id).unwrap().join(PROFILE_RECORD);
        let plain = serde_json::to_vec_pretty(&serde_json::json!({
            "id": id, "name": "Archive", "avatar": "", "future": {"labels":["work", "чтение"]}
        }))
        .unwrap();
        let original = protected_data::seal(&plain).unwrap();
        fs::write(&marker, &original).unwrap();

        Catalog::restore(&base, id).unwrap();
        Catalog::delete(&base, id, "main").unwrap();
        let archived = fs::read(&marker).unwrap();
        assert_eq!(
            archived, original,
            "rearchiving rewrote an unchanged profile record"
        );
        Catalog::restore(&base, id).unwrap();
        assert_eq!(
            fs::read(root(&base, id).unwrap().join(PROFILE_RECORD)).unwrap(),
            original
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn archiving_merges_renamed_profile_fields_without_dropping_extensions() {
        let base = fixture();
        let created = Catalog::create_profile(&base, "Before").unwrap();
        let id = &created.profiles[1].id;
        let marker = root(&base, id).unwrap().join(PROFILE_RECORD);
        let future = serde_json::json!({"groups":[5,6],"alias":"Дом"});
        let precise = "12345678901234567890.000000000001";
        let plain = format!(
            r#"{{"id":"{id}","name":"Before","avatar":"","future":{future},"precise":{precise}}}"#
        );
        fs::write(&marker, protected_data::seal(plain.as_bytes()).unwrap()).unwrap();

        Catalog::edit(&base, |catalog| catalog.update(id, "After", "")).unwrap();
        Catalog::delete(&base, id, "main").unwrap();
        let bytes = fs::read(archived_root(&base, id).unwrap().join(PROFILE_RECORD)).unwrap();
        let full: serde_json::Value = profile::decode_snapshot(&bytes).unwrap();
        assert_eq!(full["name"], "After");
        assert_eq!(full["future"], future);
        assert!(String::from_utf8(protected_data::open(&bytes).unwrap())
            .unwrap()
            .contains(precise));
        assert_eq!(
            Catalog::restore(&base, id).unwrap().profiles[1].name,
            "After"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn archiving_a_damaged_profile_record_preserves_files_and_can_retry() {
        let base = fixture();
        let created = Catalog::create_profile(&base, "Keepsake").unwrap();
        let id = &created.profiles[1].id;
        let path = root(&base, id).unwrap();
        let marker = path.join(PROFILE_RECORD);
        let good = fs::read(&marker).unwrap();
        let torn = b"incomplete profile metadata";
        fs::write(&marker, torn).unwrap();
        fs::write(path.join("payload"), b"fixture").unwrap();
        let old_catalog = fs::read(base.join("profiles.json")).unwrap();

        let error = Catalog::delete(&base, id, "main").err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            error.to_string(),
            "Не удалось прочитать метаданные профиля. Профиль не перемещён в архив."
        );
        assert_eq!(
            &Catalog::load(&base).unwrap().profiles[1],
            &created.profiles[1]
        );
        assert_eq!(fs::read(&marker).unwrap(), torn);
        assert_eq!(fs::read(path.join("payload")).unwrap(), b"fixture");
        assert_eq!(fs::read(base.join("profiles.json")).unwrap(), old_catalog);
        assert!(!base.join("ProfileTrash").join(id).exists());
        fs::write(&marker, good).unwrap();
        Catalog::delete(&base, id, "main").unwrap();
        assert_eq!(
            fs::read(archived_root(&base, id).unwrap().join("payload")).unwrap(),
            b"fixture"
        );
        assert_eq!(
            &Catalog::restore(&base, id).unwrap().profiles[1],
            &created.profiles[1]
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn oversized_merged_record_stays_active_and_legacy_missing_record_still_archives() {
        let base = fixture();
        let created = Catalog::create_profile(&base, "A").unwrap();
        let id = &created.profiles[1].id;
        let path = root(&base, id).unwrap();
        let marker = path.join(PROFILE_RECORD);
        let mut json = serde_json::json!({"id":id,"name":"A","avatar":"","future":""});
        let overhead = serde_json::to_vec(&json).unwrap().len();
        json["future"] = "x".repeat(RECORD_LIMIT as usize - overhead).into();
        let allowed = serde_json::to_vec(&json).unwrap();
        assert_eq!(allowed.len(), RECORD_LIMIT as usize);
        fs::write(&marker, &allowed).unwrap();
        Catalog::edit(&base, |c| c.update(id, "Longer name", "")).unwrap();
        assert!(Catalog::delete(&base, id, "main").is_err());
        assert_eq!(fs::read(&marker).unwrap(), allowed);
        assert!(!base.join("ProfileTrash").join(id).exists());

        // A legacy active profile that never had a marker can still be archived.
        fs::remove_file(&marker).unwrap();
        Catalog::delete(&base, id, "main").unwrap();
        let archived = archived_root(&base, id).unwrap();
        assert_eq!(read_record(&archived, id).unwrap().0.name, "Longer name");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restore_keeps_valid_record_bytes_with_unrecognized_fields() {
        for already_protected in [true, false] {
            let base = fixture();
            let created = Catalog::create_profile(&base, "Archive").unwrap();
            let id = &created.profiles[1].id;
            Catalog::delete(&base, id, "main").unwrap();
            let archive = archived_root(&base, id).unwrap();
            let json = serde_json::json!({"id": id, "name": "Archive", "avatar": "", "future": "preserve"});
            let plain = serde_json::to_vec_pretty(&json).unwrap();
            let bytes = if already_protected {
                protected_data::seal(&plain).unwrap()
            } else {
                plain.clone()
            };
            fs::write(archive.join(PROFILE_RECORD), &bytes).unwrap();

            assert_eq!(
                Catalog::restore(&base, id).unwrap().profiles[1].name,
                "Archive"
            );
            let restored = fs::read(root(&base, id).unwrap().join(PROFILE_RECORD)).unwrap();
            assert!(protected_data::is_current_format(&restored));
            assert_eq!(protected_data::open(&restored).unwrap(), plain);
            if already_protected {
                assert_eq!(restored, bytes);
            }
            fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn restore_accepts_legacy_archive_without_record() {
        let base = fixture();
        let created = Catalog::create_profile(&base, "Legacy").unwrap();
        let id = &created.profiles[1].id;
        Catalog::delete(&base, id, "main").unwrap();
        let archive = archived_root(&base, id).unwrap();
        fs::remove_file(archive.join(PROFILE_RECORD)).unwrap();
        fs::write(archive.join("payload"), b"legacy data").unwrap();
        let restored = Catalog::restore(&base, id).unwrap();
        assert_eq!(restored.profiles[1].id, *id);
        assert_eq!(
            fs::read(root(&base, id).unwrap().join("payload")).unwrap(),
            b"legacy data"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn archive_restore_and_purge_keep_profile_data_and_respect_the_lock() {
        let base = fixture();
        let catalog = Catalog::create_profile(&base, "Работа").unwrap();
        let id = &catalog.profiles[1].id;
        let path = root(&base, id).unwrap();
        fs::write(path.join("test-cookie-fixture"), b"synthetic").unwrap();
        let (active, lock) = Catalog::activate(&base, id).unwrap();
        assert_eq!(active.selected, *id);
        assert!(Catalog::activate(&base, id).is_err());
        assert!(Catalog::delete(&base, id, "main").is_err());
        drop(lock);

        let archived = Catalog::delete(&base, id, "main").unwrap();
        assert_eq!(archived.selected, "main");
        assert!(!path.exists());
        let details = archived.details(&base).unwrap();
        assert_eq!(details.archived[0].name, "Работа");
        assert!(details.archived[0].bytes.unwrap() >= 9);

        // A recovery must respect the on-disk archive even if the backup listed the profile.
        fs::write(base.join("profiles.json"), b"invalid").unwrap();
        assert_eq!(Catalog::recover(&base).unwrap().profiles.len(), 1);
        let restored = Catalog::restore(&base, id).unwrap();
        assert_eq!(restored.profiles[1].id, *id);
        assert_eq!(
            fs::read(path.join("test-cookie-fixture")).unwrap(),
            b"synthetic"
        );
        assert!(Catalog::purge(&base, id).is_err());

        Catalog::delete(&base, id, "main").unwrap();
        Catalog::purge(&base, id).unwrap();
        assert_eq!(Catalog::load(&base).unwrap().profiles.len(), 1);
        assert!(Catalog::restore(&base, id).is_err());
        assert!(Catalog::purge(&base, "../main").is_err());
        fs::remove_dir_all(base).unwrap();
    }
}
