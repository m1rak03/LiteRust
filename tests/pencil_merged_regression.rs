// Cross-foundation contract only: actual HWND/compositor, COM callbacks,
// native foreground sampling and product adapter are separate Windows gates.
use literust_browser::{
    pencil_drawing::{Color, Point, Width},
    pencil_host::{Call, Error as HostError, Gate, Host, NativeSnapshot, Progress},
    pencil_profile::{PencilSlot, Scope},
    pencil_surface_ink::{Ink, Phase, Style},
    profile::ProfileLock,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

const URL: &str = "https://fixture.invalid/drawing";
const MEMBER: &str = "pencil-drawings.json";
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).unwrap();
        let suffix: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let p = std::env::temp_dir().join(format!("literust-pencil-merged-{suffix}"));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn native() -> NativeSnapshot {
    NativeSnapshot {
        window: 1,
        workspace: 0,
        tab: 3,
        generation: 4,
        navigation: 5,
        root: 101,
        controller: 102,
        parent: 103,
        pid: 404,
        source: URL.into(),
        current_url: URL.into(),
        view_url: URL.into(),
        left: 10,
        top: 20,
        width: 800,
        height: 600,
        dpi: 96,
        zoom_bp: 10000,
        gate: Gate {
            ready: true,
            ordinary: true,
            history_enabled: true,
            history_verified: true,
            visible: true,
            foreground: true,
            exact_native_owner: true,
            allowed_focus: true,
            layout_clear: true,
            not_loading: true,
            not_modal: true,
            single: true,
            not_closing: true,
        },
    }
}
fn frame() -> Value {
    json!({"frameTree":{"frame":{"id":"top","loaderId":"doc","url":URL}}})
}
fn drive(h: &mut Host, n: &NativeSnapshot, t: Instant, mut c: Call, save: bool) {
    for _ in 0..7 {
        let v = match c.method {
            "Page.getFrameTree" => frame(),
            "Page.createIsolatedWorld" => json!({"executionContextId":17}),
            "Runtime.addBinding" => json!({}),
            "Runtime.evaluate" => json!({"result":{"type":"object","objectId":"object"}}),
            "Page.getLayoutMetrics" => {
                json!({"cssLayoutViewport":{"pageX":0,"pageY":0,"clientWidth":800,"clientHeight":600},"cssVisualViewport":{"pageX":0,"pageY":0,"clientWidth":800,"clientHeight":600,"offsetX":0,"offsetY":0,"scale":1}})
            }
            "Runtime.callFunctionOn" => {
                json!({"result":{"type":"object","value":{"epoch":0,"visible":true,"document":true,"inner":[800,600],"client":[800,600],"scroll":[0,0],"visual":[0,0,800,600,0,0,1],"ratio":1}}})
            }
            _ => panic!("Unexpected synthetic CDP command"),
        };
        match h.reply(Some(n), t, c.ticket, Some(&v.to_string())).unwrap() {
            Progress::Next(next) => c = next,
            Progress::Ready if !save => return,
            Progress::SaveReady if save => return,
            _ => panic!("wrong completion"),
        }
    }
    panic!("unbounded proof sequence");
}
fn admitted(n: &NativeSnapshot, t: Instant) -> Host {
    let mut h = Host::default();
    let c = h.begin(n, t).unwrap();
    drive(&mut h, n, t, c, false);
    h
}
fn captured() -> Ink {
    let style = Style {
        color: Color::Blue,
        width: Width::Medium,
    };
    let mut ink = Ink::new(style);
    assert!(ink.begin(Point(100, 200)));
    ink.extend(Point(500, 900));
    assert_eq!(ink.finish(Point(1400, 1000)), Some(3));
    assert!(ink.begin(Point(5000, 6000)));
    ink.extend(Point(7100, 6900));
    assert_eq!(ink.finish(Point(8000, 7200)), Some(3));
    assert!(ink.begin(Point(16, 20)));
    ink.extend(Point(28, 39));
    assert!(ink.cancel());
    assert!(ink.undo());
    assert!(ink.done());
    assert_eq!(ink.phase(), Phase::Passive);
    assert_eq!(ink.paths().len(), 1);
    ink
}
#[test]
fn done_hides_transient_child_model_then_only_fresh_explicit_save_persists() {
    let f = Fixture::new();
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let n = native();
    let t = Instant::now();
    let mut host = admitted(&n, t);
    let mut draft = slot.begin(host.owner(Some(&n), t).unwrap()).unwrap();
    let mut ink = captured();
    // Clone only completed passive paths before destroying/hiding the transient
    // child. The Host's DOCUMENT revoker remains live during local Review.
    let paths = ink.paths().to_vec();
    ink.revoke();
    assert_eq!(ink.phase(), Phase::Revoked);
    assert!(ink.paths().is_empty());
    for stroke in paths {
        draft
            .add(
                host.owner(Some(&n), t),
                stroke.style().color,
                stroke.style().width,
                stroke.points(),
            )
            .unwrap();
    }
    assert!(
        !f.0.join(MEMBER).exists(),
        "Review must not implicitly persist"
    );
    let c = host.verify_save(Some(&n), t).unwrap();
    drive(&mut host, &n, t, c, true);
    let auth = host.take_save_authorization(Some(&n), t).unwrap();
    let id = auth
        .with_probe(
            || (Some(n.clone()), t),
            |current| slot.save(&mut draft, current),
        )
        .unwrap();
    assert!(f.0.join(MEMBER).exists());
    assert!(host.take_save_authorization(Some(&n), t).is_none());
    host.revoke();
    let cleanup = host.take_cleanup().unwrap();
    assert!(host.owner(Some(&n), t).is_none());
    assert!(cleanup.native == n);
    assert_eq!(cleanup.frame.as_deref(), Some("top"));
    assert_eq!(cleanup.loader.as_deref(), Some("doc"));
    assert_eq!(cleanup.context, Some(17));
    // A successful Save only verifies committed bytes. It is NOT positive
    // evidence for the actual original execution-world cleanup or new lease.
    assert!(matches!(host.begin(&n, t), Err(HostError::Cleanup)));
    assert!(host.acknowledge_cleanup(cleanup.epoch, false).is_err());
    assert!(matches!(host.begin(&n, t), Err(HostError::Cleanup)));
    // Explicit future Open with a new document identity but exact reviewed
    // source/viewport. Never automatically reopen data on lease admission.
    let mut next = n.clone();
    next.generation += 1;
    next.navigation += 1;
    let mut h = admitted(&next, t);
    let fresh = h.owner(Some(&next), t).unwrap();
    let mut restored = slot.open(fresh, id).unwrap();
    assert_eq!(
        restored.strokes(Some(fresh)).unwrap()[0].points(),
        &[Point(100, 200), Point(500, 900), Point(1400, 1000)]
    );
    for i in 0..2 {
        let mut mismatch = fresh;
        if i == 0 {
            mismatch.page.workspace = 1
        } else {
            mismatch.viewport.scroll_y = 1
        }
        assert!(slot.open(mismatch, id).is_err());
    }
}
#[test]
fn old_owner_copy_cannot_commit_after_live_revocation_in_guarded_transaction() {
    let f = Fixture::new();
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let n = native();
    let t = Instant::now();
    let mut host = admitted(&n, t);
    let mut draft = slot.begin(host.owner(Some(&n), t).unwrap()).unwrap();
    let ink = captured();
    for s in ink.paths() {
        draft
            .add(
                host.owner(Some(&n), t),
                s.style().color,
                s.style().width,
                s.points(),
            )
            .unwrap();
    }
    let c = host.verify_save(Some(&n), t).unwrap();
    drive(&mut host, &n, t, c, true);
    let rev = host.revoker().unwrap();
    let auth = host.take_save_authorization(Some(&n), t).unwrap();
    let mut calls = 0;
    let result = auth.with_probe(
        || {
            calls += 1;
            // Deliberate independent revocation AFTER entry proof; stable equal
            // snapshots afterwards do not and cannot reauthorize.
            if calls == 3 {
                rev.revoke();
            }
            (Some(n.clone()), t)
        },
        |current| slot.save(&mut draft, current),
    );
    assert!(
        calls >= 3,
        "must perform a pre-replacement live guard, not just entry"
    );
    assert!(result.is_err());
    assert!(!f.0.join(MEMBER).exists());
    assert!(host.owner(Some(&n), t).is_none());
    assert!(draft.strokes(None).is_err());
}
#[test]
fn expired_final_sample_and_lost_owner_never_publish_or_reuse_draft() {
    let f = Fixture::new();
    let lock = ProfileLock::acquire(&f.0).unwrap();
    let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
    let n = native();
    let t = Instant::now();
    let mut host = admitted(&n, t);
    let mut draft = slot.begin(host.owner(Some(&n), t).unwrap()).unwrap();
    for path in captured().paths() {
        draft
            .add(
                host.owner(Some(&n), t),
                path.style().color,
                path.style().width,
                path.points(),
            )
            .unwrap();
    }
    let c = host.verify_save(Some(&n), t).unwrap();
    drive(&mut host, &n, t, c, true);
    let auth = host.take_save_authorization(Some(&n), t).unwrap();
    let mut calls = 0;
    let denied = auth.with_probe(
        || {
            calls += 1;
            (
                Some(n.clone()),
                if calls >= 2 {
                    t + Duration::from_millis(51)
                } else {
                    t
                },
            )
        },
        |current| slot.save(&mut draft, current),
    );
    assert!(denied.is_err());
    assert!(!f.0.join(MEMBER).exists());
    assert!(host.take_save_authorization(Some(&n), t).is_none());
    assert!(PencilSlot::new(Scope::PrivateSession).is_err());
}

#[test]
fn verify_expiry_at_staging_and_after_publication_have_distinct_outcomes() {
    use literust_browser::{
        pencil_host::{SaveExpiryLimit, SaveProbeDenial},
        pencil_profile::Error as StoreError,
    };
    // A real first-time slot/atomic writer with deterministic host time.
    // The issuing Windows fixture observed case 3. This test deliberately
    // does not claim that a particular syscall consumed its clock budget.
    for (late_probe, ms, should_publish) in [(3u8, 51, false), (5, 51, true), (3, 50, true)] {
        let f = Fixture::new();
        let lock = ProfileLock::acquire(&f.0).unwrap();
        let slot = PencilSlot::new(Scope::Profile(&lock)).unwrap();
        let n = native();
        let t = Instant::now();
        let mut host = admitted(&n, t);
        let mut draft = slot.begin(host.owner(Some(&n), t).unwrap()).unwrap();
        for stroke in captured().paths() {
            draft
                .add(
                    host.owner(Some(&n), t),
                    stroke.style().color,
                    stroke.style().width,
                    stroke.points(),
                )
                .unwrap();
        }
        let c = host.verify_save(Some(&n), t).unwrap();
        drive(&mut host, &n, t, c, true);
        let auth = host.take_save_authorization(Some(&n), t).unwrap();
        assert_eq!(auth.fixture_expiry_limit(), SaveExpiryLimit::Verify);
        let mut observed = 0u8;
        let (result, denial) = auth.with_probe_report(
            || {
                observed += 1;
                // Inspect facts about the writer, not just its ordinal.
                if observed == 3 {
                    assert!(!f.0.join(MEMBER).exists());
                    assert!(fs::read_dir(&f.0).unwrap().any(|e| {
                        let name = e.unwrap().file_name();
                        let name = name.to_string_lossy();
                        name.starts_with(".literust-") && name.ends_with(".pending")
                    }));
                }
                if observed == 5 {
                    assert!(f.0.join(MEMBER).is_file());
                }
                let elapsed = if observed >= late_probe { ms } else { 0 };
                (Some(n.clone()), t + Duration::from_millis(elapsed))
            },
            |current| slot.save(&mut draft, current),
        );
        assert_eq!(f.0.join(MEMBER).is_file(), should_publish);
        assert!(!fs::read_dir(&f.0).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".pending")));
        if ms == 50 {
            assert!(result.is_ok());
            assert_eq!(denial, None);
            assert_eq!(observed, 5);
        } else {
            assert_eq!(observed, late_probe);
            assert_eq!(denial, Some(SaveProbeDenial::Expired));
            assert!(result.is_err());
            assert_eq!(result == Err(StoreError::Indeterminate), should_publish);
            assert_eq!(draft.is_indeterminate(), should_publish);
        }
        assert!(host
            .take_save_authorization(Some(&n), t + Duration::from_millis(ms))
            .is_none());
    }
}
