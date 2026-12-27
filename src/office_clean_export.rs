//! Explicit Save Copy for the text preview chosen by the local Office user.
//! The caller supplies only the result the user approved; the native dialog
//! alone supplies a destination. No original document or website is modified.
use std::{io, path::Path};
pub const MAX_CLEAN_TEXT_BYTES: usize = 512 * 1024;
pub fn save_text_copy(text: &str, path: &Path) -> io::Result<()> {
    if text.len() > MAX_CLEAN_TEXT_BYTES || text.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid or oversized export text",
        ));
    }
    let path = crate::office_document::selected_path(path)?;
    if !path
        .extension()
        .and_then(|v| v.to_str())
        .is_some_and(|v| v.eq_ignore_ascii_case("txt"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Clean export must be a .txt file",
        ));
    }
    let _gate = crate::office_document::SAVE_GATE
        .lock()
        .map_err(|_| io::Error::other("Office save unavailable"))?;
    crate::office_document::create_without_replacing(&path, text.as_bytes())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_utf8_copy_no_overwrite() {
        let dest = std::env::temp_dir().join(format!(
            "literust-clean-{}.txt",
            crate::profile::unique_id().unwrap()
        ));
        let text = "Копия\n[СКРЫТО]\n";
        save_text_copy(text, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), text.as_bytes());
        assert!(save_text_copy("different", &dest).is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), text.as_bytes());
        std::fs::remove_file(dest).unwrap();
    }
    #[test]
    fn invalid_bounds_or_extension_no_write() {
        let dir = std::env::temp_dir();
        let wrong = dir.join(format!(
            "literust-clean-{}.exe",
            crate::profile::unique_id().unwrap()
        ));
        assert!(save_text_copy("text", &wrong).is_err());
        assert!(!wrong.exists());
        let target = dir.join(format!(
            "literust-clean-{}.txt",
            crate::profile::unique_id().unwrap()
        ));
        assert!(save_text_copy("bad\0text", &target).is_err());
        assert!(save_text_copy(&"x".repeat(MAX_CLEAN_TEXT_BYTES + 1), &target).is_err());
        assert!(!target.exists());
    }
}
