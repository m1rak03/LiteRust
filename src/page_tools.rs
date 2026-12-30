//! Small, explicitly invoked tools for the active page.

use url::Url;

const SELECTED_TEXT_BYTES: usize = 900;
pub const TOOL_KEYS: [&str; 9] = [
    "notes",
    "calculator",
    "print",
    "find",
    "downloads",
    "history",
    "bookmarks",
    "translate",
    "save",
];

pub fn hidden_tools(keys: Vec<String>) -> Vec<String> {
    TOOL_KEYS
        .into_iter()
        .filter(|key| keys.iter().any(|value| value == key))
        .map(str::to_owned)
        .collect()
}

const DOWNLOAD_LABEL_CHARS: usize = 240;

fn visible_filename_char(c: char) -> char {
    if c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    {
        char::REPLACEMENT_CHARACTER
    } else {
        c
    }
}

/// Additional local search text for native-length filenames that are longer
/// than the displayed caption. Never search directory names or raw URLs.
pub fn download_search_name(path: &str) -> Option<String> {
    let name = path.rsplit(['\\', '/']).next()?;
    if !(DOWNLOAD_LABEL_CHARS + 1..=255).contains(&name.chars().take(256).count())
        || name.contains([':', '?'])
        || path.contains("://")
    {
        return None;
    }
    Some(name.chars().map(visible_filename_char).collect())
}

/// Only a presentation label; never use this to choose an on-disk path.
pub fn download_label(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    if name.chars().nth(DOWNLOAD_LABEL_CHARS).is_none() {
        return name.chars().map(visible_filename_char).collect();
    }
    // Keep both recognizable leading text and the actual filename suffix.
    let mut label: String = name.chars().take(159).map(visible_filename_char).collect();
    label.push('…');
    let (tail, _) = name
        .char_indices()
        .rev()
        .nth(79)
        .expect("name exceeds 240 characters");
    label.extend(name[tail..].chars().map(visible_filename_char));
    label
}

pub fn selected_text(json: &str) -> Option<String> {
    if json.len() > 6000 {
        return None;
    }
    let text: String = serde_json::from_str(json).ok()?;
    let text = text.trim();
    let mut end = text.len().min(SELECTED_TEXT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let result = text[..end].trim_end();
    (!result.is_empty()).then(|| result.to_owned())
}

pub fn translation_address(text: &str, language: crate::storage::Language) -> Option<String> {
    if text.trim().is_empty() || text.len() > SELECTED_TEXT_BYTES {
        return None;
    }
    let mut url = Url::parse("https://translate.google.com/").ok()?;
    url.query_pairs_mut()
        .append_pair("sl", "auto")
        .append_pair("tl", language.pick("ru", "en"))
        .append_pair("text", text)
        .append_pair("op", "translate");
    Some(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Language;

    #[test]
    fn download_label_retains_the_end_of_a_long_filename() {
        let original = format!("C:\\private\\{}.txt", "x".repeat(248));
        let label = download_label(&original);
        assert!(label.ends_with(".txt"));
        assert!(label.chars().count() <= 240);
        assert!(!label.contains("private"));
        assert_eq!(download_label("reports/отчёт.txt"), "отчёт.txt");
    }

    #[test]
    fn download_search_only_expands_a_bounded_sanitized_basename() {
        let name = format!("{}отчёт\u{202e}{}.zip", "a".repeat(159), "z".repeat(82));
        let path = format!("C:\\local\\private\\{name}");
        assert!(!download_label(&path).contains("отчёт"));
        assert_eq!(
            download_search_name(&path),
            Some(name.replace('\u{202e}', "�"))
        );
        assert_eq!(download_search_name("C:\\private\\short.zip"), None);
        assert_eq!(download_search_name(&"x".repeat(240)), None);
        assert_eq!(
            download_search_name(&"x".repeat(255)),
            Some("x".repeat(255))
        );
        assert_eq!(download_search_name(&"x".repeat(256)), None);
        assert_eq!(
            download_search_name(&format!("https://example.test/{name}")),
            None
        );
        assert_eq!(download_search_name(&format!("C:{name}")), None);
    }

    #[test]
    fn download_label_marks_directional_controls_but_preserves_language() {
        assert_eq!(download_label("/local/ملف.txt"), "ملف.txt");
        for control in [
            '\u{061c}', '\u{200f}', '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}', '\n',
        ] {
            let file = format!("A{control}B.txt");
            assert_eq!(download_label(&file), "A�B.txt");
        }
    }

    #[test]
    fn selection_is_bounded_at_utf8_boundary() {
        assert!(selected_text("null").is_none());
        assert!(selected_text(r#"" ""#).is_none());
        let text = "🚀".repeat(260);
        let result = selected_text(&serde_json::to_string(&text).unwrap()).unwrap();
        assert_eq!(result.len(), SELECTED_TEXT_BYTES);
        assert_eq!(result.chars().count(), 225);
    }

    #[test]
    fn translation_uses_only_the_selected_text_on_the_known_service() {
        let text = "Texto & привет? # test";
        let address = translation_address(text, Language::En).unwrap();
        let url = Url::parse(&address).unwrap();
        assert_eq!(
            url.origin().ascii_serialization(),
            "https://translate.google.com"
        );
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(pairs["text"], text);
        assert_eq!(pairs["tl"], "en");
    }
}
