//! Bounded observations and admission for independently scoped Windows fixtures.
//! Ordinary launches never arm it. No label, URL, PID, HWND or command ID is logged.
use std::{
    path::Path,
    sync::{
        atomic::{AtomicU8, Ordering},
        OnceLock,
    },
};
// Only the validated loopback fixture prefix is retained. No visited URL is stored.
static FIXTURE_BASE: OnceLock<String> = OnceLock::new();
static REMAINING: AtomicU8 = AtomicU8::new(0);
const MAX_NOTES: u8 = 24;
fn fixture_args(args: &[String], root: &Path, tmp: &Path) -> bool {
    let [profile, main, open, url, flag] = args else {
        return false;
    };
    if profile != "--profile"
        || main != "main"
        || open != "--open-url"
        || flag != "--l22-menu-evidence"
    {
        return false;
    }
    let Some((port, route)) = url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    if !port
        .parse::<u16>()
        .is_ok_and(|p| p != 0 && p.to_string() == port)
    {
        return false;
    }
    let (nonce, prefix) = if let Some(nonce) = route.strip_suffix("/replacement") {
        (nonce, "literust-l22-uia-")
    } else if let Some(nonce) = route.strip_suffix("/source") {
        (nonce, "literust-l22-")
    } else {
        return false;
    };
    if nonce.len() != 32
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return false;
    }
    let (Ok(root), Ok(tmp)) = (root.canonicalize(), tmp.canonicalize()) else {
        return false;
    };
    root.parent() == Some(&tmp)
        && root
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix(&format!("{prefix}{nonce}-")))
            .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        && root.read_dir().is_ok_and(|mut d| d.next().is_none())
}
pub(super) fn arm(args: &[String]) {
    if !args.last().is_some_and(|s| s == "--l22-menu-evidence") {
        return;
    }
    let Some(root) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    if !fixture_args(args, Path::new(&root), &std::env::temp_dir()) {
        return;
    }
    if let Some(base) = args[3]
        .strip_suffix("replacement")
        .or_else(|| args[3].strip_suffix("source"))
    {
        if FIXTURE_BASE.set(base.to_owned()).is_ok() {
            REMAINING.store(MAX_NOTES, Ordering::Relaxed);
        }
    }
}
// Stable 0.22.0 has no ordinary/native link-origin admission. The explicit
// diagnostic process may still exercise the exact owned loopback paths.
// The budget is deliberately not consulted: exhausting logs cannot alter
// a fixture's behavior or change the independent positive acceptance.
pub(super) fn fixture_enabled() -> bool {
    FIXTURE_BASE.get().is_some()
}
fn fixture_route(base: &str, url: &str, allowed: &[&str]) -> bool {
    url.strip_prefix(base)
        .is_some_and(|route| allowed.contains(&route))
}
pub(super) fn fixture_source(url: &str) -> bool {
    FIXTURE_BASE
        .get()
        .is_some_and(|base| fixture_route(base, url, &["source", "replacement"]))
}
pub(super) fn fixture_target(url: &str) -> bool {
    FIXTURE_BASE
        .get()
        .is_some_and(|base| fixture_route(base, url, &["a", "b", "dismissed", "stale-child"]))
}

#[derive(Clone, Copy)]
pub(super) enum Stage {
    Armed,
    InstallStarted,
    Installed,
    ClockClosed,
    GateClosed,
    SenderMismatch,
    MissingTarget,
    UnreadableFlags,
    NotMain,
    Editable,
    NotLink,
    UnverifiedSource,
    UnreadableTargetUri,
    IneligibleTarget,
    ItemSetupFailed,
    AppendFailed,
    Appended,
}
impl Stage {
    fn line(self) -> &'static str {
        match self {
            Self::Armed => "l22.menu/armed",
            Self::InstallStarted => "l22.menu/install-started",
            Self::Installed => "l22.menu/installed",
            Self::ClockClosed => "l22.menu/clock-closed",
            Self::GateClosed => "l22.menu/gate-closed",
            Self::SenderMismatch => "l22.menu/sender-mismatch",
            Self::MissingTarget => "l22.menu/missing-target",
            Self::UnreadableFlags => "l22.menu/unreadable-flags",
            Self::NotMain => "l22.menu/not-main",
            Self::Editable => "l22.menu/editable",
            Self::NotLink => "l22.menu/not-link",
            Self::UnverifiedSource => "l22.menu/unverified-source",
            Self::UnreadableTargetUri => "l22.menu/unreadable-target-uri",
            Self::IneligibleTarget => "l22.menu/ineligible-target",
            Self::ItemSetupFailed => "l22.menu/item-setup-failed",
            Self::AppendFailed => "l22.menu/append-failed",
            Self::Appended => "l22.menu/appended",
        }
    }
}
fn take(budget: &AtomicU8) -> bool {
    // Stable on the crate's MSRV; at most MAX_NOTES successful decrements.
    let mut n = budget.load(Ordering::Relaxed);
    while n != 0 {
        match budget.compare_exchange(n, n - 1, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(current) => n = current,
        }
    }
    false
}
pub(super) fn note(stage: Stage) {
    if take(&REMAINING) {
        crate::startup_trace::note(stage.line())
    }
}
// One extra budget slot per refused native callback. The caller provides only
// WebView2 string getters; none run in an ordinary launch or when exhausted.
// This report has no return value and cannot authorize a target.
pub(super) fn observe_not_main(
    has_link: bool,
    editable: bool,
    read: impl FnOnce() -> [Option<String>; 4],
) {
    let Some(base) = FIXTURE_BASE.get().filter(|_| take(&REMAINING)) else {
        return;
    };
    let [core, page, frame, link] = read();
    crate::startup_trace::note(&frame_detail(
        base,
        core.as_deref(),
        page.as_deref(),
        frame.as_deref(),
        link.as_deref(),
        has_link,
        editable,
    ));
}
fn route_kind(base: &str, value: Option<&str>) -> &'static str {
    let Some(value) = value else {
        return "unreadable";
    };
    match value {
        "" => "empty",
        "about:blank" => "blank",
        _ => match value.strip_prefix(base) {
            Some("replacement") => "replacement",
            Some("popup") => "popup",
            Some("a") => "a",
            Some("b") => "b",
            _ => "other",
        },
    }
}
fn frame_detail(
    base: &str,
    core: Option<&str>,
    page: Option<&str>,
    frame: Option<&str>,
    link: Option<&str>,
    has_link: bool,
    editable: bool,
) -> String {
    format!(
        "l22.menu/frame-state/core={}/page={}/frame={}/link={}/editable={}",
        route_kind(base, core),
        route_kind(base, page),
        route_kind(base, frame),
        if has_link {
            route_kind(base, link)
        } else {
            "none"
        },
        if editable { "yes" } else { "no" }
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn nonmain_evidence_recognizes_only_exact_owned_routes() {
        let base = "http://127.0.0.1:52176/0123456789abcdef0123456789abcdef/";
        let source = format!("{base}replacement");
        let a = format!("{base}a");
        let b = format!("{base}b");
        let popup = format!("{base}popup");
        let evidence = |core, page, frame, link, has_link, editable| {
            frame_detail(base, core, page, frame, link, has_link, editable)
        };
        assert_eq!(evidence(Some(&source), Some(&source), Some(&source), Some(&a), true, false),
            "l22.menu/frame-state/core=replacement/page=replacement/frame=replacement/link=a/editable=no");
        assert_eq!(
            evidence(Some(&popup), Some(&b), None, None, false, true),
            "l22.menu/frame-state/core=popup/page=b/frame=unreadable/link=none/editable=yes"
        );
        let other = format!("{a}?token=hidden");
        assert_eq!(
            evidence(
                Some("https://else.invalid/"),
                Some(&other),
                Some("about:blank"),
                None,
                true,
                false
            ),
            "l22.menu/frame-state/core=other/page=other/frame=blank/link=unreadable/editable=no"
        );
        assert_eq!(
            route_kind(base, Some(&a.replacen("52176", "52177", 1))),
            "other"
        );
        assert_eq!(route_kind(base, Some("")), "empty");
        assert_eq!(
            route_kind(base, Some(&a.replacen("01234", "abcd0", 1))),
            "other"
        );
    }
    #[test]
    fn unarmed_probe_does_not_read_extra_com_properties() {
        observe_not_main(true, false, || panic!("unarmed diagnostic read"));
    }
    #[test]
    fn stable_launch_has_no_fixture_admission_and_routes_are_exact() {
        let base = "http://127.0.0.1:54001/0123456789abcdef0123456789abcdef/";
        assert!(!fixture_enabled());
        assert!(!fixture_source(&format!("{base}source")));
        assert!(!fixture_target(&format!("{base}a")));
        assert!(fixture_route(
            base,
            &format!("{base}source"),
            &["source", "replacement"]
        ));
        assert!(fixture_route(base, &format!("{base}a"), &["a", "b"]));
        for suffix in ["a?secret", "a#frag", "a/../b", "popup"] {
            assert!(!fixture_route(
                base,
                &format!("{base}{suffix}"),
                &["a", "b"]
            ));
        }
        assert!(!fixture_route(
            base,
            "https://example.invalid/a",
            &["a", "b"]
        ));
    }
    #[test]
    fn finite_diagnostics_never_resume_or_underflow() {
        let budget = AtomicU8::new(MAX_NOTES);
        assert_eq!(
            (0..usize::from(MAX_NOTES) * 3)
                .filter(|_| take(&budget))
                .count(),
            usize::from(MAX_NOTES)
        );
        assert!(!take(&budget));
    }
    #[test]
    fn exact_opt_in_nonce_and_empty_direct_temp_child_only() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let tmp = std::env::temp_dir().join(format!("lrt-probe-unit-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let root = tmp.join(format!("literust-l22-uia-{nonce}-AB03z9"));
        fs::create_dir(&root).unwrap();
        let url = format!("http://127.0.0.1:54001/{nonce}/replacement");
        let args = |url: &str| {
            [
                "--profile",
                "main",
                "--open-url",
                url,
                "--l22-menu-evidence",
            ]
            .map(str::to_owned)
        };
        let run = || {
            let good = args(&url);
            assert!(
                fixture_args(&good, &root, &tmp),
                "exact positive fixture must arm"
            );
            assert!(!fixture_args(&good[..4], &root, &tmp));
            let operator_root = tmp.join(format!("literust-l22-{nonce}-AB03z9"));
            fs::create_dir(&operator_root).unwrap();
            let operator_args = args(&url.replace("/replacement", "/source"));
            assert!(fixture_args(&operator_args, &operator_root, &tmp));
            assert!(!fixture_args(&operator_args, &root, &tmp));
            assert!(!fixture_args(&good, &operator_root, &tmp));
            assert!(!fixture_args(&operator_args[..4], &operator_root, &tmp));
            assert!(!fixture_args(
                &good,
                &root,
                root.parent().unwrap().parent().unwrap()
            ));
            assert!(!fixture_args(
                &args(&url.replace("127.0.0.1", "example.invalid")),
                &root,
                &tmp
            ));
            assert!(!fixture_args(
                &args(&url.replace("54001", "054001")),
                &root,
                &tmp
            ));
            assert!(!fixture_args(
                &args(&url.replace(nonce, &"1".repeat(32))),
                &root,
                &tmp
            ));
            assert!(!fixture_args(&args(&format!("{url}?q")), &root, &tmp));
            let mut extra = good.to_vec();
            extra.push("--private".into());
            assert!(!fixture_args(&extra, &root, &tmp));
            fs::write(root.join("sentinel"), b"x").unwrap();
            assert!(!fixture_args(&good, &root, &tmp));
        };
        let r = std::panic::catch_unwind(run);
        fs::remove_dir_all(tmp).unwrap();
        if let Err(e) = r {
            std::panic::resume_unwind(e)
        }
    }
}
