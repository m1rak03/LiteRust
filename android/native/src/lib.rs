//! Small Android JNI boundary around the portable LiteRust address and security policy.
//! No network, files, credentials, telemetry, or desktop UI are needed to decide a URL.
use jni::{
    objects::{JCharArray, JClass, JString},
    sys::{jboolean, jstring, JNI_FALSE, JNI_TRUE},
    JNIEnv,
};
use literust_browser::{
    navigation::{checked_destination_with_theme, SearchEngine},
    security::safe_top_level_navigation,
    storage::NEW_TAB,
};

// Independent JNI allocation limit; the shared core also checks its own final URL bound.
const MAX_INPUT_BYTES: usize = 8192;

/// Accept only explicit web URLs as-is for WebView callbacks and storage. Never
/// resolve a site-supplied string as an address-bar search. Reject ambiguous raw
/// authorities, backslashes, and whitespace instead of relying on WebView fixups.
fn safe_web(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.starts_with(['/', '?', '#'])
        && !rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .contains('@')
        && !url.contains('\\')
        && !url.chars().any(char::is_whitespace)
        && safe_top_level_navigation(url)
}

/// Android has additional URI families that can contain app data or grant
/// access to other apps. Do not hand them off, nor disclose them to search.
fn explicit_non_web(input: &str) -> bool {
    let Some((prefix, rest)) = input.split_once(':') else {
        return false;
    };
    let mut bytes = prefix.bytes();
    let is_scheme = bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    if !is_scheme {
        return false;
    }
    if prefix.eq_ignore_ascii_case("https") || prefix.eq_ignore_ascii_case("http") {
        // The URL parser can repair missing/excess slashes. Never navigate to
        // or search malformed explicit requests with a different authority.
        return !rest.starts_with("//")
            || rest.starts_with("///")
            || rest[2..]
                .split(['/', '?', '#'])
                .next()
                .unwrap_or_default()
                .contains('@');
    }
    // A bare host:port is not an Android URI scheme. Leave it to the shared
    // parser (which also rejects credentials and damaged addresses).
    let port = rest.split(['/', '?', '#']).next().unwrap_or("");
    if (prefix.contains('.') || prefix.eq_ignore_ascii_case("localhost"))
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
    {
        return port.parse::<u16>().map_or(true, |p| p == 0);
    }
    true
}

fn destination(input: &str) -> Option<String> {
    // Bound the raw text before trimming; control characters and malformed
    // UTF-16 must never become part of a search-engine request.
    if input.len() > MAX_INPUT_BYTES || input.chars().any(char::is_control) {
        return None;
    }
    let input = input.trim();
    if input.starts_with('/') || input.contains('\\') || explicit_non_web(input) {
        return None;
    }
    let url = checked_destination_with_theme(input, SearchEngine::default(), false)?;
    if url == NEW_TAB {
        return Some("about:blank".into());
    }
    safe_web(&url).then_some(url)
}

/// Do not use the JNI modified-UTF8 lossy fallback for unpaired surrogates.
/// Check length first so a huge Java String cannot cause another huge copy.
fn input_string(env: &mut JNIEnv<'_>, input: &JString<'_>) -> Option<String> {
    if input.is_null() {
        return None;
    }
    let count = env
        .call_method(input, "length", "()I", &[])
        .ok()?
        .i()
        .ok()?;
    let count = usize::try_from(count)
        .ok()
        .filter(|&n| n <= MAX_INPUT_BYTES)?;
    let chars = env
        .call_method(input, "toCharArray", "()[C", &[])
        .ok()?
        .l()
        .ok()?;
    let mut units = vec![0u16; count];
    env.get_char_array_region(JCharArray::from(chars), 0, &mut units)
        .ok()?;
    let input = String::from_utf16(&units).ok()?;
    (input.len() <= MAX_INPUT_BYTES).then_some(input)
}

#[no_mangle]
pub extern "system" fn Java_com_literust_browser_NativeNavigation_resolve(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    input: JString<'_>,
) -> jstring {
    input_string(&mut env, &input)
        .and_then(|input| destination(&input))
        .and_then(|url| env.new_string(url).ok())
        .map_or(std::ptr::null_mut(), JString::into_raw)
}

#[no_mangle]
pub extern "system" fn Java_com_literust_browser_NativeNavigation_isSafeWebUrl(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    url: JString<'_>,
) -> jboolean {
    if input_string(&mut env, &url).is_some_and(|url| safe_web(&url)) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_bar_reuses_desktop_core_and_local_blank() {
        for (input, target) in [
            ("  ", "about:blank"),
            ("EXAMPLE.org", "https://example.org/"),
            ("https://пример.рф", "https://xn--e1afmkfd.xn--p1ai/"),
            ("localhost:8080/page", "http://localhost:8080/page"),
            ("example.test:8443/test", "https://example.test:8443/test"),
        ] {
            assert_eq!(destination(input).as_deref(), Some(target));
        }
        for input in ["русский поиск", "search 🦀"] {
            assert_eq!(
                destination(input),
                Some(SearchEngine::Google.search(input, Some(false)))
            );
        }
    }
    #[test]
    fn non_web_secrets_and_invalid_authorities_never_become_searches() {
        for input in [
            "intent:#Intent;S.token=private;end",
            "CONTENT://private/items/1",
            "market:details?id=private",
            "android-app:private",
            "android.resource://private/1",
            "mailto:person@example.test",
            "geo:0,0",
            "blob:opaque",
            "VLESS://synthetic@private.test:443",
            "ss:synthetic",
            "user:secret@example.test",
            "https://user:secret@example.test",
            "https://:synthetic@example.test",
            "https://@example.test",
            "/storage/emulated/0/private/path",
            "javascript:alert(1)",
            "file:///tmp/local",
            "https:example.test",
            "https:///example.test",
            "https:\\example.test",
            "https://example.test/\n",
            "https://example.test/\0",
            "about:blank",
            "literust://newtab",
        ] {
            assert!(destination(input).is_none());
            assert!(!safe_web(input));
        }
        assert!(destination(&"x".repeat(MAX_INPUT_BYTES + 1)).is_none());
        assert!(destination(&"🦀".repeat(1000)).is_none());
    }
    #[test]
    fn only_explicit_web_urls_pass_page_or_session_gate() {
        assert!(safe_web("https://example.test/path?q=safe"));
        assert!(safe_web("http://127.0.0.1:8000/a"));
        assert!(safe_web("https://[::1]/"));
        for input in [
            "ordinary search",
            "example.test",
            "//example.test",
            " https://example.test",
            "https://example.test/a b",
            "https://\\bad",
            "https:///example.test",
            "https://?query",
            "https://#fragment",
            "https://example.test:65536",
            "https://example.test\t",
            "about:blank",
        ] {
            assert!(!safe_web(input));
        }
    }
}
