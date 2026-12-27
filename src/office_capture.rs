//! Explicit local selection capture. No network, clipboard, or persistence.
use serde::Serialize;

#[derive(Clone, Serialize, PartialEq, Eq)]
pub struct Evidence {
    pub text: String,
    pub url: String,
    pub unix_seconds: u64,
}
impl std::fmt::Debug for Evidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Evidence(<local selection>)")
    }
}
impl Evidence {
    pub fn from_selection_json(json: &str, url: &str, unix_seconds: u64) -> Option<Self> {
        if json.len() > 16384
            || url.encode_utf16().count() > 2048
            || !crate::storage::valid_web_url(url)
            || unix_seconds > 253_402_300_799
        {
            return None;
        }
        let text = serde_json::from_str::<String>(json).ok()?;
        if text.trim().is_empty()
            || text.contains('\0')
            || text.encode_utf16().count() > 2048
            || text.len() > 8192
        {
            return None;
        }
        Some(Self {
            text,
            url: url.to_owned(),
            unix_seconds,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_literal_selection_and_url_are_preserved() {
        let text = "  =SUM(A1) Кириллица\n";
        let e = Evidence::from_selection_json(
            &serde_json::to_string(text).unwrap(),
            "https://example.invalid/path?query=1",
            1760000000,
        )
        .unwrap();
        assert_eq!(e.text, text);
        assert_eq!(e.url, "https://example.invalid/path?query=1");
        assert_eq!(e.unix_seconds, 1760000000);
        assert!(!format!("{e:?}").contains("SUM"));
    }
    #[test]
    fn rejects_instead_of_trimming_or_using_unsupported_source() {
        for text in ["", "  ", "a\0b", &"ё".repeat(2049)] {
            assert!(Evidence::from_selection_json(
                &serde_json::to_string(text).unwrap(),
                "https://example.invalid/",
                1
            )
            .is_none());
        }
        for url in [
            "file:///tmp/private.txt",
            "https://user:pass@example.invalid/",
            "http://example.invalid/\0",
        ] {
            assert!(Evidence::from_selection_json("\"selected\"", url, 1).is_none());
        }
        assert!(Evidence::from_selection_json("null", "https://example.invalid/", 1).is_none());
    }
}
