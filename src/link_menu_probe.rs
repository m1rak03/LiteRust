//! Bounded, diagnostic-only observations in the independently scoped UIA fixture.
//! Ordinary launches never arm it. No label, URL, PID, HWND or command ID is logged.
use std::{
    path::Path,
    sync::atomic::{AtomicU8, Ordering},
};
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
    let Some(nonce) = route.strip_suffix("/replacement") else {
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
            .and_then(|s| s.strip_prefix(&format!("literust-l22-uia-{nonce}-")))
            .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        && root.read_dir().is_ok_and(|mut d| d.next().is_none())
}
pub(super) fn arm(args: &[String]) {
    if args.last().is_some_and(|s| s == "--l22-menu-evidence") {
        if let Some(root) = std::env::var_os("LOCALAPPDATA") {
            if fixture_args(args, Path::new(&root), &std::env::temp_dir()) {
                REMAINING.store(MAX_NOTES, Ordering::Relaxed);
            }
        }
    }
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
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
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
