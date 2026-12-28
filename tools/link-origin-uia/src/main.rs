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

// Diagnostic memory only. It never supplies an element, identity or permission
// to select a command. No provider text, HWND, PID, URL or profile data.
#[cfg(any(windows, test))]
#[derive(Default)]
struct MenuTrace {
    max_roots: usize,
    max_items_per_root: usize,
    disabled: bool,
    offscreen: bool,
    visible_enabled: bool,
}
#[cfg(any(windows, test))]
impl MenuTrace {
    fn roots(&mut self, count: usize) {
        self.max_roots = self.max_roots.max(count);
    }
    fn items(&mut self, count: usize) {
        self.max_items_per_root = self.max_items_per_root.max(count);
    }
    fn exact(&mut self, enabled: bool, offscreen: bool) {
        if !enabled {
            self.disabled = true;
        } else if offscreen {
            self.offscreen = true;
        } else {
            self.visible_enabled = true;
        }
    }
    fn state(&self) -> &'static str {
        match (self.visible_enabled, self.disabled, self.offscreen) {
            (true, _, _) => "exact-visible-enabled-observed",
            (_, true, true) => "exact-label-disabled-or-offscreen",
            (_, true, false) => "exact-label-disabled",
            (_, false, true) => "exact-label-offscreen",
            _ if self.max_roots == 0 => "no-owned-root-sampled",
            _ if self.max_items_per_root == 0 => "no-menu-items-under-sampled-roots",
            _ => "menu-items-present-without-exact-label",
        }
    }
}
#[test]
fn menu_timeout_distinguishes_lookup_visibility_without_upgrading_acceptance() {
    let mut t = MenuTrace::default();
    assert_eq!(t.state(), "no-owned-root-sampled");
    t.roots(1);
    assert_eq!(t.state(), "no-menu-items-under-sampled-roots");
    t.items(7);
    assert_eq!(t.state(), "menu-items-present-without-exact-label");
    t.exact(false, false);
    assert_eq!(t.state(), "exact-label-disabled");
    t.exact(true, true);
    assert_eq!(t.state(), "exact-label-disabled-or-offscreen");
    t.exact(true, false);
    assert_eq!(t.state(), "exact-visible-enabled-observed");
    t.roots(3);
    t.items(2);
    assert_eq!(t.max_roots, 3);
    assert_eq!(t.max_items_per_root, 7);
    let mut hidden = MenuTrace::default();
    hidden.roots(1);
    hidden.items(1);
    hidden.exact(true, true);
    assert_eq!(hidden.state(), "exact-label-offscreen");
}

// Explicit alternative diagnostic, never a fallback from a failed menu action.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuMode {
    UiAutomation,
    RightClick,
}
#[cfg(any(windows, test))]
fn menu_mode(flag: Option<&str>) -> Option<MenuMode> {
    match flag {
        None => Some(MenuMode::UiAutomation),
        Some("--owned-right-click") => Some(MenuMode::RightClick),
        _ => None,
    }
}
#[cfg(any(windows, test))]
fn hosted_right_click(value: impl Fn(&str) -> Option<String>) -> bool {
    [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("RUNNER_OS", "Windows"),
        ("GITHUB_REPOSITORY", "m1rak03/LiteRust"),
        ("L22_RIGHT_CLICK_DIAGNOSTIC", "1"),
        ("GITHUB_EVENT_NAME", "workflow_dispatch"),
        ("GITHUB_REF", "refs/heads/dot/0.22.0-navigation"),
    ]
    .iter()
    .all(|(key, expected)| value(key).as_deref() == Some(*expected))
}
#[cfg(any(windows, test))]
fn inside([x, y]: [i32; 2], [left, top, right, bottom]: [i32; 4]) -> bool {
    left < x && x < right && top < y && y < bottom
}
#[test]
fn right_click_requires_explicit_mode_and_hosted_disposable_runner() {
    const VALID: [(&str, &str); 7] = [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("RUNNER_OS", "Windows"),
        ("GITHUB_REPOSITORY", "m1rak03/LiteRust"),
        ("L22_RIGHT_CLICK_DIAGNOSTIC", "1"),
        ("GITHUB_EVENT_NAME", "workflow_dispatch"),
        ("GITHUB_REF", "refs/heads/dot/0.22.0-navigation"),
    ];
    let allowed = |missing| {
        hosted_right_click(|key| {
            VALID
                .iter()
                .find(|(name, _)| *name == key && *name != missing)
                .map(|(_, v)| v.to_string())
        })
    };
    assert!(allowed(""));
    for (key, _) in VALID {
        assert!(!allowed(key));
    }
    for branch in [
        "refs/heads/main",
        "refs/heads/dot/else",
        "refs/tags/v0.22.0",
        "refs/heads/Dot/0.22.0-navigation",
    ] {
        assert!(!hosted_right_click(|key| {
            if key == "GITHUB_REF" {
                Some(branch.to_owned())
            } else {
                VALID
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, v)| v.to_string())
            }
        }));
    }
    assert_eq!(menu_mode(None), Some(MenuMode::UiAutomation));
    assert_eq!(
        menu_mode(Some("--owned-right-click")),
        Some(MenuMode::RightClick)
    );
    for invalid in ["", "--right", "--physical", "--owned-right-click ", "--uia"] {
        assert_eq!(menu_mode(Some(invalid)), None);
    }
}
#[test]
fn clickable_point_must_be_in_strict_interior_without_integer_overflow() {
    assert!(inside([5, 5], [0, 0, 10, 10]));
    for point in [[0, 5], [5, 0], [10, 5], [5, 10], [11, 11]] {
        assert!(!inside(point, [0, 0, 10, 10]));
    }
    assert!(!inside([5, 5], [10, 10, 0, 0]));
    assert!(inside([0, 0], [i32::MIN, i32::MIN, i32::MAX, i32::MAX]));
}

// The dispatch closure still requires the final native foreground/hit/cursor
// guard. It is called at most once after two equal, successful observations.
#[cfg(any(windows, test))]
fn single_pointer_attempt<S: PartialEq>(
    mut observe: impl FnMut() -> Result<S, Box<dyn std::error::Error>>,
    place: impl FnOnce(&S) -> Result<(), Box<dyn std::error::Error>>,
    guarded_send: impl FnOnce(&S) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let first = observe()?;
    place(&first)?;
    let next = observe()?;
    if first != next {
        return Err("link geometry or native hit changed after pointer placement".into());
    }
    guarded_send(&next)
}
#[test]
fn pointer_protocol_never_dispatches_on_changed_or_failed_proof_and_never_retries() {
    use std::cell::RefCell;
    for case in 0..6 {
        let trace = RefCell::new(Vec::new());
        let mut observations = 0;
        let result = single_pointer_attempt(
            || {
                observations += 1;
                trace.borrow_mut().push("observe");
                if (case == 1 && observations == 1) || (case == 2 && observations == 2) {
                    return Err("observation failed".into());
                }
                Ok(if case == 3 && observations == 2 {
                    42
                } else {
                    41
                })
            },
            |_| {
                trace.borrow_mut().push("place");
                if case == 4 {
                    Err("placement failed".into())
                } else {
                    Ok(())
                }
            },
            |_| {
                trace.borrow_mut().push("send");
                if case == 5 {
                    Err("short dispatch".into())
                } else {
                    Ok(())
                }
            },
        );
        let expected = match case {
            0 | 5 => vec!["observe", "place", "observe", "send"],
            1 => vec!["observe"],
            2 | 3 => vec!["observe", "place", "observe"],
            4 => vec!["observe", "place"],
            _ => unreachable!(),
        };
        assert_eq!(trace.into_inner(), expected);
        assert_eq!(result.is_ok(), case == 0);
    }
}
