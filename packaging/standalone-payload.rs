//! Extraction shared by both standalone distributions. Each process owns only
//! the staging files it creates, even when Windows has recycled its process ID.
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

// Stream comparisons: the 205 MiB installer must never be copied into a Vec.
pub(super) fn matches(path: &Path, bytes: &[u8]) -> bool {
    use io::Read;
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
    {
        return false;
    }
    let mut chunk = [0u8; 65536];
    for expected in bytes.chunks(chunk.len()) {
        if file.read_exact(&mut chunk[..expected.len()]).is_err()
            || &chunk[..expected.len()] != expected
        {
            return false;
        }
    }
    true
}

pub(super) fn install(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if matches(path, bytes) {
        return Ok(());
    }
    let pid = std::process::id();
    for index in 0..64 {
        let temp = if index == 0 {
            path.with_extension(format!("{pid}.tmp"))
        } else {
            path.with_extension(format!("{pid}.{index}.tmp"))
        };
        let mut file = match fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let written = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file); // Windows must be able to rename or remove it.
        if let Err(e) = written {
            let _ = fs::remove_file(temp);
            return Err(e);
        }
        return match fs::rename(&temp, path) {
            Ok(()) => Ok(()), // The former staging name is no longer ours.
            Err(e) => {
                let _ = fs::remove_file(temp);
                if matches(path, bytes) {
                    Ok(())
                } else {
                    Err(e)
                }
            }
        };
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No free payload staging file",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preexisting_staging_file_is_preserved_and_extraction_still_succeeds() {
        let root = std::env::temp_dir().join(format!(
            "literust-{}-collision-{}",
            module_path!().replace("::", "-"),
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("payload.bin");
        let taken = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&taken, b"prior work").unwrap();
        let result = install(&path, b"expected payload");
        assert_eq!(fs::read(&taken).ok().as_deref(), Some(&b"prior work"[..]));
        result.unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"expected payload");
        fs::remove_dir_all(root).unwrap();
    }
}
