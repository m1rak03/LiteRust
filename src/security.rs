//! Simple URL hygiene, not a Google Safe Browsing or anti-phishing database.
use crate::storage::MAX_URL_LEN;
use url::Url;

pub fn safe_top_level_navigation(input: &str) -> bool {
    if input.len() > MAX_URL_LEN || input.chars().any(char::is_control) {
        return false;
    }
    if input == "about:blank" {
        return true;
    }
    let Ok(url) = Url::parse(input) else {
        return false;
    };
    if !matches!(url.scheme(), "https" | "http") || url.as_str().len() > MAX_URL_LEN {
        return false;
    }
    if url.host_str().is_none() {
        return false;
    }
    // Username/password within a URL makes a seemingly trusted domain misleading:
    // https://accounts.google.com@phishing.example/ actually goes to phishing.example.
    url.username().is_empty() && url.password().is_none()
}

pub fn hostname_warning(input: &str) -> Option<&'static str> {
    let url = Url::parse(input).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    let hostname = url.host_str()?.to_ascii_lowercase();
    if hostname.split('.').any(|label| label.starts_with("xn--")) {
        return Some("Домен в Punycode (xn--): проверьте адрес перед вводом пароля. Это не означает, что сайт вредоносный.");
    }
    if url.scheme() == "http" && hostname != "localhost" && hostname != "127.0.0.1" {
        return Some("Незащищённое соединение HTTP. Не вводите пароли и платёжные данные.");
    }
    None
}

/// Reject unsafe address-bar input instead of sending credentials to a search engine.
pub fn reject_address_input(input: &str) -> bool {
    let input = input.trim();
    if input.len() > MAX_URL_LEN || input.chars().any(char::is_control) {
        return true;
    }
    // Reject forbidden schemes even when a malformed address does not parse.
    if input.split_once(':').is_some_and(|(scheme, _)| {
        ["javascript", "data", "file", "vbscript"]
            .iter()
            .any(|forbidden| scheme.eq_ignore_ascii_case(forbidden))
    }) {
        return true;
    }
    let parsed = Url::parse(input);
    if let Ok(url) = &parsed {
        if !url.username().is_empty() || url.password().is_some() {
            // Never disclose userinfo to search, even on an unsupported scheme.
            return true;
        }
        if matches!(url.scheme(), "http" | "https") && !safe_top_level_navigation(input) {
            return true;
        }
    } else if let Some((scheme, tail)) = input.split_once("://") {
        // A lexical absolute URI at the start is not an ordinary search phrase.
        // A broken HTTP(S) URL or a broken authority with userinfo must not be
        // forwarded to a search provider simply because URL parsing failed.
        let mut bytes = scheme.bytes();
        let explicit = bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
            && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'));
        let authority = tail.split(['/', '?', '#', '\\']).next().unwrap_or_default();
        if explicit
            && (scheme.eq_ignore_ascii_case("http")
                || scheme.eq_ignore_ascii_case("https")
                || authority.contains('@'))
        {
            return true;
        }
    }
    if !input.chars().any(char::is_whitespace)
        && input.contains('@')
        && Url::parse(&format!("https://{input}"))
            .is_ok_and(|u| !u.username().is_empty() || u.password().is_some())
    {
        return true;
    }
    // Reuse the bare-host heuristic before length validation. Adding a scheme
    // or canonicalizing the URL can cross the limit even when raw input fits.
    crate::navigation::bare_address_candidate(input).is_some_and(|candidate| {
        Url::parse(&candidate).is_ok_and(|url| {
            url.host_str().is_some()
                && (candidate.len() > MAX_URL_LEN || url.as_str().len() > MAX_URL_LEN)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_input_never_sends_credentials_to_search() {
        for input in [
            "https://google.com@evil.example/",
            "name:secret@example.org",
            ":synthetic@example.test",
            "https://:synthetic@example.test",
            "file:///C:/x",
            "javascript:alert(1)",
            "https://exam\nple.org",
        ] {
            assert!(reject_address_input(input), "{input}");
        }
        assert!(reject_address_input(&"x".repeat(8193)));
        assert!(!reject_address_input("пример.рф"));
        assert!(!reject_address_input("обычный поиск"));
    }
    #[test]
    fn explicit_credentials_and_malformed_addresses_never_fall_back_to_search() {
        use crate::navigation::{checked_destination_with_theme, SearchEngine};
        let unsafe_inputs = [
            "https://user:synthetic@bad host/",
            "ftp://user:synthetic@example.test/",
            "FTP://user:synthetic@bad host/",
            "https://bad host/private-path",
            "file://bad host/private-path",
        ];
        let fallback = unsafe_inputs
            .iter()
            .filter(|input| {
                checked_destination_with_theme(input, SearchEngine::Google, false).is_some()
            })
            .collect::<Vec<_>>();
        assert!(
            fallback.is_empty(),
            "Address-like inputs fell back to search: {fallback:?}"
        );
        for query in ["what is https://example.test", "rust docs", "обычный поиск"] {
            assert!(checked_destination_with_theme(query, SearchEngine::Google, false).is_some());
        }
    }

    #[test]
    fn rejects_addresses_that_expand_past_the_normalized_url_limit() {
        let path = "あ".repeat(1000);
        let explicit = format!("https://example.test/{path}");
        assert!(!safe_top_level_navigation(&explicit));
        for input in [
            explicit,
            format!("example.test/{path}"),
            format!("example.test/@{path}"),
        ] {
            assert!(input.len() <= MAX_URL_LEN);
            let normalized = crate::navigation::typed_address(&input).unwrap();
            assert!(normalized.len() > MAX_URL_LEN);
            assert!(reject_address_input(&input));
        }
        let prefix = "example.test/";
        let at_limit = format!(
            "{prefix}{}",
            "a".repeat(MAX_URL_LEN - "https://".len() - prefix.len())
        );
        assert_eq!(
            crate::navigation::typed_address(&at_limit).unwrap().len(),
            MAX_URL_LEN
        );
        assert!(!reject_address_input(&at_limit));
        for raw_length in [8185, 8190, MAX_URL_LEN] {
            let too_long = format!("{prefix}{}", "a".repeat(raw_length - prefix.len()));
            assert_eq!(too_long.len(), raw_length);
            assert!(crate::navigation::typed_address(&too_long).is_none());
            assert!(reject_address_input(&too_long));
        }
        assert!(!reject_address_input("пример.рф"));
        assert!(!reject_address_input("обычный поиск"));
        assert!(!reject_address_input("example.test/@name"));
        assert!(safe_top_level_navigation("https://example.test/こんにちは"));
    }

    #[test]
    fn prevents_url_userinfo_deception() {
        assert!(!safe_top_level_navigation(
            "https://google.com@evil.example/path"
        ));
        assert!(!safe_top_level_navigation(
            "https://name:password@site.example/"
        ));
        assert!(!safe_top_level_navigation("javascript:alert(1)"));
        assert!(!safe_top_level_navigation("file:///C:/passwords.txt"));
        assert!(safe_top_level_navigation("https://accounts.google.com/"));
    }
    #[test]
    fn warns_about_punycode_but_does_not_block_international_domains() {
        assert!(hostname_warning("https://xn--e1afmkfd.xn--p1ai").is_some());
        assert!(safe_top_level_navigation("https://xn--e1afmkfd.xn--p1ai/"));
        assert!(hostname_warning("http://example.org").is_some());
        assert!(hostname_warning("https://example.org").is_none());
    }
}

/// Only call with compile-time control templates, before inserting user data.
/// Random nonces allow our scripts but block inline handlers and injected scripts.
pub fn control_document(template: &str) -> std::io::Result<String> {
    use base64::Engine;
    let mut random = [0u8; 24];
    getrandom::getrandom(&mut random)
        .map_err(|_| std::io::Error::other("Secure random unavailable"))?;
    let nonce = base64::engine::general_purpose::STANDARD.encode(random);
    Ok(template
        .replace(
            "script-src 'unsafe-inline'",
            &format!("script-src 'nonce-{nonce}'"),
        )
        .replace("<script>", &format!("<script nonce=\"{nonce}\">")))
}

#[cfg(test)]
mod control_tests {
    #[test]
    fn controls_use_fresh_nonces_and_no_inline_script_permission() {
        let html = include_str!("../ui/toolbar.html");
        let first = super::control_document(html).unwrap();
        assert!(!first.contains("script-src 'unsafe-inline'"));
        assert!(!first.contains("<script>"));
        assert!(first.contains("<script nonce="));
        assert_ne!(first, super::control_document(html).unwrap());
    }
}

/// Resolve Windows utilities without searching the current directory, PATH or
/// caller-controlled environment variables. Callers only pass fixed paths.
#[cfg(windows)]
pub fn windows_system_binary(relative: &str) -> std::io::Result<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buffer = vec![0u16; 32768];
    let size = unsafe {
        windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buffer))
    } as usize;
    if size == 0 || size >= buffer.len() {
        return Err(std::io::Error::other(
            "Windows system directory unavailable",
        ));
    }
    Ok(std::path::PathBuf::from(std::ffi::OsString::from_wide(&buffer[..size])).join(relative))
}
