// A separate test executable. Never compiled into the shipped browser.
#[cfg(windows)]
mod owned;
#[cfg(any(windows, test))]
fn address(s: &str) -> Option<&str> {
    let rest = s.strip_prefix("http://127.0.0.1:")?;
    let (port, route) = rest.split_once('/')?;
    let p: u16 = port.parse().ok()?;
    let nonce = route.strip_suffix("/replacement")?;
    (p != 0
        && port == p.to_string()
        && nonce.len() == 32
        && nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(nonce)
}
// S_OK can accompany a NULL COM interface; windows-core represents that as
// Error::empty(). Reacquisition is only for a read-only element observation,
// not for control patterns, Win32 ownership, or dispatch of an action.
#[cfg(any(windows, test))]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ApiKind {
    QueryObject,
    QueryProperty,
    Strict,
}
#[cfg(any(windows, test))]
fn can_reacquire(kind: ApiKind, hresult: u32) -> bool {
    // UIA_E_ELEMENTNOTAVAILABLE: the element is no longer valid.
    matches!(
        (kind, hresult),
        (ApiKind::QueryObject, 0 | 0x80040201) | (ApiKind::QueryProperty, 0x80040201)
    )
}
#[test]
fn read_only_reacquisition_does_not_retry_failed_actions_or_scope() {
    assert!(can_reacquire(ApiKind::QueryObject, 0));
    assert!(can_reacquire(ApiKind::QueryObject, 0x80040201));
    assert!(can_reacquire(ApiKind::QueryProperty, 0x80040201));
    assert!(!can_reacquire(ApiKind::QueryProperty, 0));
    for hr in [0, 0x80040201, 0x80004005, 0x80070005, 0x800705b4] {
        assert!(!can_reacquire(ApiKind::Strict, hr));
        if hr != 0 && hr != 0x80040201 {
            assert!(!can_reacquire(ApiKind::QueryObject, hr));
            assert!(!can_reacquire(ApiKind::QueryProperty, hr));
        }
    }
}
// The real toolbar exposes a distinct ordinary button and close button.
// An exact visible title alone is insufficient; require its canonical body ID.
#[cfg(any(windows, test))]
fn tab_body_id(s: &str) -> bool {
    let Some(raw) = s.strip_prefix("tab-body-") else {
        return false;
    };
    raw.parse::<u64>()
        .is_ok_and(|n| n != 0 && raw == n.to_string())
}
#[test]
fn exact_body_id_never_admits_close_or_lookalike() {
    assert!(tab_body_id("tab-body-1"));
    assert!(tab_body_id("tab-body-18446744073709551615"));
    for wrong in [
        "tab-close-1",
        "tab-body-0",
        "tab-body-01",
        "tab-body-+1",
        "tab-body-18446744073709551616",
        "tab-body--1",
        "tab-body-1 ",
        "other-tab-body-1",
        "tab-body-１",
        "",
    ] {
        assert!(!tab_body_id(wrong));
    }
}
#[cfg(windows)]
fn main() {
    if let Err(e) = unsafe { owned::run() } {
        eprintln!("UIA gate failed: {e}");
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Real Windows/WebView2 is required");
    std::process::exit(1);
}
#[test]
fn exact_local_route_only() {
    let n = "ab".repeat(16);
    let good = format!("http://127.0.0.1:31703/{n}/replacement");
    assert_eq!(address(&good), Some(n.as_str()));
    for bad in [
        good.replace("127.0.0.1", "localhost"),
        good.replace("31703", "0"),
        good.replace("31703", "031703"),
        good.replace("31703", "65536"),
        good.replace("/replacement", "/a"),
        good.replace(&n, &n.to_uppercase()),
        format!("{good}?x"),
        format!("{good}/"),
        good.replace(&n, "a/b"),
    ] {
        assert!(address(&bad).is_none());
    }
}
