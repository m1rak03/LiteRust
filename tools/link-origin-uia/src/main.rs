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
// Physical coordinates come exclusively from the literal UIA title bounds
// nested in the exact source tab. The text must have a nondegenerate interior
// entirely within its button (the sibling Close affordance is not a target).
#[cfg(any(windows, test))]
fn source_click_point(tab: [i32; 4], title: [i32; 4]) -> Option<[i32; 2]> {
    let [l, t, r, b] = title.map(i64::from);
    if l < i64::from(tab[0])
        || t < i64::from(tab[1])
        || r > i64::from(tab[2])
        || b > i64::from(tab[3])
        || r - l < 3
        || b - t < 3
    {
        return None;
    }
    Some([(l + (r - l) / 2) as i32, (t + (b - t) / 2) as i32])
}
#[cfg(any(windows, test))]
fn source_hit_ok(
    exact_win32_root: bool,
    same_point: bool,
    hit_button: bool,
    hit_title: bool,
) -> bool {
    exact_win32_root && same_point && (hit_button || hit_title)
}
#[test]
fn source_point_is_derived_from_exact_title_and_only_owned_hit_is_admissible() {
    let tab = [10, 20, 150, 51];
    let title = [30, 26, 95, 43];
    assert_eq!(source_click_point(tab, title), Some([62, 34]));
    for wrong in [
        [100, 26, 99, 43],
        [30, 26, 32, 43],
        [30, 26, 95, 26],
        [2, 26, 95, 43],
        [30, 26, 151, 43],
        [30, 26, 95, 55],
    ] {
        assert_eq!(source_click_point(tab, wrong), None);
    }
    assert_eq!(
        source_click_point(
            [i32::MIN, i32::MIN, -1, -1],
            [i32::MIN + 1, i32::MIN + 1, -2, -2]
        ),
        Some([-1073741825, -1073741825])
    );
    // Even a real named result at an unexpected point (close/icon/neighbor)
    // or any changed root/identity must not arm a click.
    assert!(source_hit_ok(true, true, true, false));
    assert!(source_hit_ok(true, true, false, true));
    for (scope, point, button, text) in [
        (false, true, true, false),
        (true, false, true, false),
        (true, true, false, false),
        (false, true, false, true),
        (true, false, false, true),
    ] {
        assert!(!source_hit_ok(scope, point, button, text));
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
