// Native event loop wiring: exercise both terminal paths as well as the
// portable transaction tests below; an unguarded spawn or Exit was the bug.
#[test]
fn exit_commit_guard_precedes_both_process_teardown_paths() {
    let host = include_str!("../src/desktop_runtime.rs");
    let tail = host.split_once("if home_changed {").unwrap().1;
    let final_close = tail.split_once("for browser in &mut windows").unwrap().0;
    let barrier = final_close.find("!writeback.permits_exit(private_mode, &pending_clear)");
    let restart = final_close.find("Command::new(exe)").unwrap();
    let exit = final_close.find("ControlFlow::Exit").unwrap();
    assert!(
        barrier.is_some_and(|n| n < restart && n < exit),
        "last close and restart can tear down the process after a failed profile write"
    );
    assert!(
        final_close.contains("} else if restart {")
            && final_close.contains("} else if last_window_close {")
    );
}

#[test]
fn refusing_a_close_after_office_preflight_releases_its_already_consumed_freeze() {
    let host = include_str!("../src/desktop_runtime.rs");
    let rejection = host
        .split_once("!writeback.permits_exit(private_mode, &pending_clear) {")
        .expect("durable exit gate")
        .1
        .split_once("} else if restart {")
        .unwrap()
        .0;
    assert!(rejection.contains("window_close_dismiss()") && rejection.contains("window.officeUnfreeze?.()"),
        "native preflight already consumed the Office allow token; explicitly thaw on write failure");
}

use literust_browser::storage::{BrowserData, PendingHistoryClear, ProfileWriteback};
use std::{fs, path::PathBuf};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        Self::at_tick(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        )
    }

    fn at_tick(tick: u128) -> Self {
        // A timestamp is not unique across test threads. Only own a directory
        // we atomically created; never reuse or remove a colliding fixture.
        let temp = std::env::temp_dir();
        let pid = std::process::id();
        for suffix in 0..128 {
            let base = temp.join(format!("lr-exit-{pid}-{tick}-{suffix}"));
            match fs::create_dir(&base) {
                Ok(()) => return Self(base),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create profile exit fixture: {error}"),
            }
        }
        panic!("could not reserve a distinct profile exit fixture");
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn same_clock_tick_yields_distinct_owned_scratch_directories() {
    // Windows SystemTime can have the same value on two test threads.
    let first = Scratch::at_tick(u128::MAX);
    let marker = first.0.join("owned");
    fs::write(&marker, b"first").unwrap();
    let second = Scratch::at_tick(u128::MAX);
    assert_ne!(first.0, second.0);
    assert!(!second.0.join("owned").exists());
    let second_path = second.0.clone();
    drop(second);
    assert!(!second_path.exists());
    assert_eq!(fs::read(marker).unwrap(), b"first");
}

#[test]
fn failed_clear_in_either_phase_keeps_session_until_fresh_exit_retry_commits_both_files() {
    for fail_primary in [false, true] {
        let dir = Scratch::new();
        let path = dir.0.join("browser.json");
        let backup = path.with_extension("json.bak");
        let mut data: BrowserData =
            serde_json::from_str(include_str!("fixtures/profile-v0.19.0.json")).unwrap();
        data.history.push(literust_browser::storage::HistoryEntry {
            url: "https://old.invalid/".into(),
            title: "prior".into(),
            visited_at: 7,
        });
        data.save(&path).unwrap();
        let mut clear = PendingHistoryClear {
            visits: true,
            downloads: true,
        };
        let mut writeback = ProfileWriteback::default();
        data.history.clear();
        // A directory in place of the target makes atomic replacement fail on
        // Windows and Unix regardless of administrator/root privileges.
        let blocked = if fail_primary {
            fs::rename(&path, dir.0.join("old-primary")).unwrap();
            &path
        } else {
            &backup
        };
        fs::create_dir(blocked).unwrap();
        assert!(writeback.request(false, true, false));
        assert!(clear.save_fitted(&mut data, &path).is_err());
        assert!(clear.visits && clear.downloads);
        assert!(!writeback.permits_exit(false, &clear));
        assert!(
            !writeback.request(false, false, false),
            "idle events must not spin retrying a failed write"
        );
        assert!(
            writeback.request(false, false, true),
            "a fresh close/restart retries dirty state"
        );
        assert!(clear.save_fitted(&mut data, &path).is_err());
        assert!(!writeback.permits_exit(false, &clear));
        if !fail_primary {
            assert_eq!(BrowserData::load(&path).unwrap().history.len(), 1);
        }
        fs::remove_dir(blocked).unwrap();
        assert!(writeback.request(false, false, true));
        let committed = clear.save_fitted(&mut data, &path).unwrap();
        writeback.committed();
        assert!(committed.visits && committed.downloads);
        assert!(writeback.permits_exit(false, &clear));
        for file in [&path, &backup] {
            let reopened = BrowserData::load(file).unwrap();
            assert!(reopened.history.is_empty());
            assert_eq!(reopened.bookmarks[0].title, "0.19.0 fixture");
        }
    }
}

#[test]
fn ordinary_save_failure_is_not_confused_with_idle_or_private_close() {
    let dir = Scratch::new();
    let path = dir.0.join("blocked");
    fs::create_dir(&path).unwrap();
    let mut data = BrowserData::default();
    let mut clear = PendingHistoryClear::default();
    let mut writeback = ProfileWriteback::default();
    data.toggle_bookmark("https://keep.invalid/", "explicit");
    assert!(writeback.request(false, true, false));
    assert!(clear.save_fitted(&mut data, &path).is_err());
    assert!(!writeback.permits_exit(false, &clear));
    assert!(!writeback.request(false, false, false));
    assert!(!writeback.permits_exit(false, &clear));
    fs::remove_dir(&path).unwrap();
    assert!(writeback.request(false, false, true));
    clear.save_fitted(&mut data, &path).unwrap();
    writeback.committed();
    assert!(writeback.permits_exit(false, &clear));
    assert!(BrowserData::load(&path)
        .unwrap()
        .bookmarked("https://keep.invalid/"));
    assert!(!writeback.permits_exit(
        false,
        &PendingHistoryClear {
            visits: true,
            downloads: false
        }
    ));
    // A private process never requests a disk write, including at teardown.
    let mut private = ProfileWriteback::default();
    assert!(!private.request(true, true, true));
    assert!(private.permits_exit(true, &clear));
}
