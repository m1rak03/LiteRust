// Portable native-owner contract: all values here are synthetic; actual
// WebView2 COM event ownership, HWND and scroll behavior are separate gates.
use literust_browser::pencil_host::{Call, Error, Gate, Host, NativeSnapshot, Progress};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
const URL: &str = "https://fixture.invalid/path";
fn native() -> NativeSnapshot {
    NativeSnapshot {
        window: 1,
        workspace: 0,
        tab: 8,
        generation: 3,
        navigation: 4,
        root: 100,
        controller: 101,
        parent: 102,
        pid: 9,
        source: URL.into(),
        current_url: URL.into(),
        view_url: URL.into(),
        left: 100,
        top: 150,
        width: 600,
        height: 400,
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
fn root() -> Value {
    json!({"frameTree":{"frame":{"id":"frame","loaderId":"loader","url":URL}}})
}
fn metrics() -> Value {
    json!({"cssLayoutViewport":{"pageX":0,"pageY":100,"clientWidth":600,"clientHeight":400},"cssVisualViewport":{"pageX":0,"pageY":100,"clientWidth":600,"clientHeight":400,"offsetX":0,"offsetY":0,"scale":1}})
}
fn sample(x: i32, y: i32) -> Value {
    json!({"result":{"type":"object","value":{"epoch":0,"visible":true,"document":true,"inner":[600,400],"client":[600,400],"scroll":[x,y],"visual":[x,y,600,400,0,0,1],"ratio":1}}})
}
fn reply(
    h: &mut Host,
    n: &NativeSnapshot,
    t: Instant,
    c: Call,
    v: Value,
) -> Result<Progress, Error> {
    h.reply(Some(n), t, c.ticket, Some(&v.to_string()))
}
fn next(h: &mut Host, n: &NativeSnapshot, t: Instant, c: Call, v: Value) -> Call {
    match reply(h, n, t, c, v).unwrap() {
        Progress::Next(c) => c,
        _ => panic!("expected next bounded call"),
    }
}
fn begin(h: &mut Host, n: &NativeSnapshot, t: Instant) -> Call {
    let c = h.begin(n, t).unwrap();
    assert_eq!(c.method, "Page.getFrameTree");
    let c = next(h, n, t, c, root());
    assert_eq!(c.method, "Page.createIsolatedWorld");
    assert_eq!(c.args["frameId"], "frame");
    assert_eq!(c.args["grantUniveralAccess"], false);
    let c = next(h, n, t, c, json!({"executionContextId":17}));
    assert_eq!(c.method, "Runtime.addBinding");
    assert_eq!(c.args["executionContextId"], 17);
    let c = next(h, n, t, c, json!({}));
    assert_eq!(c.method, "Runtime.evaluate");
    assert_eq!(c.args["contextId"], 17);
    assert_eq!(c.args["userGesture"], false);
    let c = next(
        h,
        n,
        t,
        c,
        json!({"result":{"type":"object","objectId":"object"}}),
    );
    assert_eq!(c.method, "Page.getLayoutMetrics");
    let c = next(h, n, t, c, metrics());
    assert_eq!(c.method, "Runtime.callFunctionOn");
    assert_eq!(c.args["objectId"], "object");
    assert_eq!(c.args["awaitPromise"], true);
    let c = next(h, n, t, c, sample(0, 100));
    assert_eq!(c.method, "Page.getFrameTree");
    c
}
fn ready(h: &mut Host, n: &NativeSnapshot, t: Instant) {
    let c = begin(h, n, t);
    assert!(matches!(reply(h, n, t, c, root()), Ok(Progress::Ready)));
    assert_eq!(h.owner(Some(n), t).unwrap().viewport.scroll_y, 100);
}
#[test]
fn idle_and_explicit_flight_only() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    assert!(h.poll(Some(&n), t).unwrap().is_none());
    assert!(h.owner(Some(&n), t).is_none());
    ready(&mut h, &n, t);
    assert!(h.poll(Some(&n), t).unwrap().is_none());
    assert!(h
        .poll(Some(&n), t + Duration::from_millis(250))
        .unwrap()
        .is_some());
    assert!(h
        .poll(Some(&n), t + Duration::from_millis(251))
        .unwrap()
        .is_none());
}
#[test]
fn leave_return_invalidates_permanently_and_old_callback_never_grants() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    let c = begin(&mut h, &n, t);
    let r = h.revoker().unwrap();
    assert!(r.revoke());
    assert!(!r.revoke());
    assert!(h.owner(Some(&n), t).is_none());
    let cleanup = h.take_cleanup().unwrap();
    assert_eq!(cleanup.binding_commands().len(), 3);
    h.acknowledge_cleanup(cleanup.epoch, true).unwrap();
    let fresh = h.begin(&n, t).unwrap();
    assert_ne!(c.ticket, fresh.ticket);
    assert!(matches!(
        reply(&mut h, &n, t, c, root()).unwrap(),
        Progress::Ignored
    ));
    assert!(h.owner(Some(&n), t).is_none());
    assert_eq!(
        next(&mut h, &n, t, fresh, root()).method,
        "Page.createIsolatedWorld"
    );
}
#[test]
fn rejects_ineligible_and_any_native_identity_change() {
    let t = Instant::now();
    for i in 0..16 {
        let mut bad = native();
        match i {
            0 => bad.gate.ordinary = false,
            1 => bad.gate.history_enabled = false,
            2 => bad.gate.history_verified = false,
            3 => bad.gate.foreground = false,
            4 => bad.gate.exact_native_owner = false,
            5 => bad.gate.allowed_focus = false,
            6 => bad.gate.layout_clear = false,
            7 => bad.gate.single = false,
            8 => bad.gate.not_modal = false,
            9 => bad.gate.not_closing = false,
            10 => bad.gate.not_loading = false,
            11 => bad.gate.visible = false,
            12 => bad.gate.ready = false,
            13 => bad.source = format!("{URL}?secret"),
            14 => bad.view_url = "https://fixture.invalid/other".into(),
            _ => bad.root = 0,
        }
        assert!(Host::default().begin(&bad, t).is_err());
    }
    for i in 0..14 {
        let n = native();
        let mut changed = n.clone();
        match i {
            0 => changed.window += 1,
            1 => changed.workspace += 1,
            2 => changed.tab += 1,
            3 => changed.generation += 1,
            4 => changed.navigation += 1,
            5 => changed.controller += 1,
            6 => changed.parent += 1,
            7 => changed.pid += 1,
            8 => changed.left += 1,
            9 => changed.top += 1,
            10 => changed.width += 1,
            11 => changed.dpi += 1,
            12 => changed.zoom_bp += 100,
            _ => changed.gate.not_modal = false,
        }
        let mut h = Host::default();
        ready(&mut h, &n, t);
        assert!(h.owner(Some(&changed), t).is_none());
        assert!(
            h.owner(Some(&n), t).is_none(),
            "ABA must not restore lease {i}"
        );
    }
}
#[test]
fn timeout_and_same_lease_out_of_order_are_fail_closed() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    let first = h.begin(&n, t).unwrap();
    let saved = first.clone();
    let _ = next(&mut h, &n, t, first, root());
    assert!(reply(&mut h, &n, t, saved, root()).is_err());
    assert!(h.owner(Some(&n), t).is_none());
    let cleanup = h.take_cleanup().unwrap();
    h.acknowledge_cleanup(cleanup.epoch, true).unwrap();
    let c = h.begin(&n, t).unwrap();
    assert!(reply(&mut h, &n, t + Duration::from_secs(5), c, root()).is_err());
    assert!(h.owner(Some(&n), t).is_none());
}
#[test]
fn root_or_sample_changes_refuse_even_when_native_url_equal() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    let c = begin(&mut h, &n, t);
    let mut replaced = root();
    replaced["frameTree"]["frame"]["loaderId"] = json!("new");
    assert!(reply(&mut h, &n, t, c, replaced).is_err());
    let mut h = Host::default();
    let c = h.begin(&n, t).unwrap();
    let mut child = root();
    child["frameTree"]["childFrames"] = json!([{}]);
    assert!(reply(&mut h, &n, t, c, child).is_err());
    let mut h = Host::default();
    ready(&mut h, &n, t);
    let t = t + Duration::from_millis(250);
    let c = h.poll(Some(&n), t).unwrap().unwrap();
    let c = next(&mut h, &n, t, c, root());
    let c = next(&mut h, &n, t, c, metrics());
    let mut aba = sample(0, 100);
    aba["result"]["value"]["epoch"] = json!(1);
    assert!(reply(&mut h, &n, t, c, aba).is_err());
    assert!(h.owner(Some(&n), t).is_none());
}
#[test]
fn event_binding_context_can_only_revoke_and_save_requires_fresh_one_shot_probe() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    let c = begin(&mut h, &n, t);
    let rev = h.revoker().unwrap();
    let event = json!({"name":rev.binding_name(),"payload":"1","executionContextId":17});
    assert!(!rev
        .binding_event(&json!({"name":"other","payload":"1","executionContextId":18}).to_string()));
    assert!(rev.binding_event(&event.to_string()));
    assert!(reply(&mut h, &n, t, c, root()).is_err());
    let mut h = Host::default();
    ready(&mut h, &n, t);
    assert!(h.take_save_authorization(Some(&n), t).is_none());
    let c = h.verify_save(Some(&n), t).unwrap();
    assert!(h.take_save_authorization(Some(&n), t).is_none());
    let c = next(&mut h, &n, t, c, root());
    let c = next(&mut h, &n, t, c, metrics());
    let c = next(&mut h, &n, t, c, sample(0, 100));
    assert!(matches!(
        reply(&mut h, &n, t, c, root()),
        Ok(Progress::SaveReady)
    ));
    assert!(h.take_save_authorization(Some(&n), t).is_some());
    assert!(h.take_save_authorization(Some(&n), t).is_none());
}

#[test]
fn isolated_probe_rejects_fractional_or_unrepresentable_viewport_and_layout_drift() {
    let n = native();
    let t = Instant::now();
    for i in 0..7 {
        let mut h = Host::default();
        ready(&mut h, &n, t);
        let t = t + Duration::from_millis(250);
        let c = h.poll(Some(&n), t).unwrap().unwrap();
        let c = next(&mut h, &n, t, c, root());
        let mut m = metrics();
        match i {
            0 => m["cssLayoutViewport"]["pageY"] = json!(100.5),
            1 => m["cssVisualViewport"]["scale"] = json!(1.1),
            2 => m["cssVisualViewport"]["offsetX"] = json!(2),
            // New classic scrollbar/client geometry even though same HWND,
            // native size, top-level URL and scroll origin.
            3 => {
                m["cssLayoutViewport"]["clientWidth"] = json!(585);
                m["cssVisualViewport"]["clientWidth"] = json!(585)
            }
            _ => (),
        }
        if i < 4 {
            assert!(reply(&mut h, &n, t, c, m).is_err(), "metrics drift {i}");
            continue;
        }
        let c = next(&mut h, &n, t, c, m);
        let mut s = sample(0, 100);
        match i {
            4 => s["result"]["value"]["ratio"] = json!(1.25),
            5 => s["result"]["value"]["inner"] = json!([599, 400]),
            _ => s["result"]["value"]["extra"] = json!("wrong"),
        }
        assert!(reply(&mut h, &n, t, c, s).is_err());
        assert!(h.owner(Some(&n), t).is_none());
    }
}
#[test]
fn bounded_deadline_and_cleanup_quarantine() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    assert!(h.deadline().is_none());
    let c = h.begin(&n, t).unwrap();
    assert!(h
        .deadline()
        .is_some_and(|d| d > t && d <= t + Duration::from_secs(1)));
    let too_big = " ".repeat(20 * 1024);
    assert!(h.reply(Some(&n), t, c.ticket, Some(&too_big)).is_err());
    let cleanup = h.take_cleanup().unwrap();
    assert!(h.deadline().is_none());
    assert!(matches!(h.begin(&n, t), Err(Error::Cleanup)));
    assert!(h.acknowledge_cleanup(cleanup.epoch + 1, true).is_err());
    assert!(h.acknowledge_cleanup(cleanup.epoch, false).is_err());
    assert!(matches!(h.begin(&n, t), Err(Error::Cleanup)));
}
#[test]
fn lost_save_owner_and_wrong_binding_do_not_authorize_commit() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    ready(&mut h, &n, t);
    let rev = h.revoker().unwrap();
    let malformed = "{";
    assert!(rev.binding_event(malformed));
    assert!(h.owner(Some(&n), t).is_none());
    let mut h = Host::default();
    ready(&mut h, &n, t);
    let c = h.verify_save(Some(&n), t).unwrap();
    let c = next(&mut h, &n, t, c, root());
    let c = next(&mut h, &n, t, c, metrics());
    let c = next(&mut h, &n, t, c, sample(0, 100));
    assert!(matches!(
        reply(&mut h, &n, t, c, root()),
        Ok(Progress::SaveReady)
    ));
    assert!(h
        .take_save_authorization(Some(&n), t + Duration::from_millis(51))
        .is_none());
    assert!(h
        .take_save_authorization(Some(&n), t + Duration::from_millis(51))
        .is_none());
}

#[test]
fn repeated_document_attempts_are_bounded_and_epochs_never_repeat() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    let mut old = 0;
    for _ in 0..128 {
        let c = h.begin(&n, t).unwrap();
        assert!(c.ticket.epoch() > old);
        old = c.ticket.epoch();
        h.revoke();
        let cleanup = h.take_cleanup().unwrap();
        h.acknowledge_cleanup(cleanup.epoch, true).unwrap();
    }
    assert!(matches!(h.begin(&n, t), Err(Error::Exhausted)));
    assert!(h.deadline().is_none());
}

fn save_ready(h: &mut Host, n: &NativeSnapshot, t: Instant) {
    let c = h.verify_save(Some(n), t).unwrap();
    let c = next(h, n, t, c, root());
    let c = next(h, n, t, c, metrics());
    let c = next(h, n, t, c, sample(0, 100));
    assert!(matches!(reply(h, n, t, c, root()), Ok(Progress::SaveReady)));
}
#[test]
fn authorization_rechecks_real_snapshot_every_time_and_is_consumed() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    ready(&mut h, &n, t);
    save_ready(&mut h, &n, t);
    let rev = h.revoker().unwrap();
    let auth = h.take_save_authorization(Some(&n), t).unwrap();
    let mut count = 0;
    auth.with_probe(
        || {
            count += 1;
            if count == 2 {
                rev.revoke();
            }
            (Some(n.clone()), t)
        },
        |current| {
            assert!(current().is_some());
            assert!(
                current().is_none(),
                "copy of original Owner must not survive revoked latch"
            );
            assert!(current().is_none());
        },
    );
    assert_eq!(count, 2);
    assert!(h.take_save_authorization(Some(&n), t).is_none());
}
#[test]
fn current_context_and_observation_time_must_not_be_replaced_by_earlier_sample() {
    let n = native();
    let t = Instant::now();
    for i in 0..3 {
        let mut h = Host::default();
        ready(&mut h, &n, t);
        save_ready(&mut h, &n, t);
        let rev = h.revoker().unwrap();
        let auth = h.take_save_authorization(Some(&n), t).unwrap();
        let mut count = 0;
        auth.with_probe(
            || {
                count += 1;
                let mut live = n.clone();
                let mut at = t;
                if count == 2 {
                    match i {
                        0 => live.gate.ordinary = false,
                        1 => live.navigation += 1,
                        _ => at = t + Duration::from_millis(51),
                    }
                }
                (Some(live), at)
            },
            |current| {
                assert!(current().is_some());
                assert!(current().is_none());
                assert!(
                    current().is_none(),
                    "return to exact original snapshot must not rejuvenate authorization"
                );
            },
        );
        if i < 2 {
            assert!(rev.revoked());
        }
        assert!(h.take_save_authorization(Some(&n), t).is_none());
    }
}
#[test]
fn delayed_root_verify_does_not_refresh_old_viewport_sample_for_save() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    ready(&mut h, &n, t);
    let c = h.verify_save(Some(&n), t).unwrap();
    let c = next(&mut h, &n, t, c, root());
    let c = next(&mut h, &n, t, c, metrics());
    let c = next(&mut h, &n, t, c, sample(0, 100));
    // Still within the individual CDP callback timeout, but TOO OLD for a
    // final save. A fresh FrameTree result proves identity, not fresh scroll.
    let late = t + Duration::from_millis(300);
    assert!(reply(&mut h, &n, late, c, root()).is_err());
    assert!(h.take_save_authorization(Some(&n), late).is_none());
}

#[test]
fn native_admission_latch_expires_even_without_host_poll_and_never_rejuvenates() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    ready(&mut h, &n, t);
    let direct = h.revoker().unwrap();
    assert!(direct.paint_current(t + Duration::from_millis(1199)));
    // No host timer tick, e.g. the UI thread was busy in another native call.
    assert!(!direct.paint_current(t + Duration::from_millis(1200)));
    assert!(direct.revoked());
    assert!(!direct.paint_current(t + Duration::from_millis(1)));
    assert!(h.owner(Some(&n), t + Duration::from_millis(1200)).is_none());
}

#[test]
fn fixture_reports_exact_begin_step_not_a_permission_or_a_poll() {
    let mut h = Host::default();
    let n = native();
    let t = Instant::now();
    assert_eq!(h.fixture_begin_stage(), None);
    let mut c = h.begin(&n, t).unwrap();
    for (stage, payload) in [
        ("draw-cdp-root", root()),
        ("draw-cdp-world", json!({"executionContextId":17})),
        ("draw-cdp-binding", json!({})),
        (
            "draw-cdp-observer",
            json!({"result":{"type":"object","objectId":"object"}}),
        ),
        ("draw-cdp-metrics", metrics()),
        ("draw-cdp-sample", sample(0, 100)),
    ] {
        assert_eq!(h.fixture_begin_stage(), Some(stage));
        assert!(h.owner(Some(&n), t).is_none());
        c = next(&mut h, &n, t, c, payload);
    }
    assert_eq!(h.fixture_begin_stage(), Some("draw-cdp-verify"));
    assert!(matches!(
        reply(&mut h, &n, t, c, root()),
        Ok(Progress::Ready)
    ));
    assert_eq!(h.fixture_begin_stage(), None);
    let t = t + Duration::from_millis(251);
    assert!(h.poll(Some(&n), t).unwrap().is_some());
    assert_eq!(h.fixture_begin_stage(), None);
}

#[test]
fn save_probe_reports_first_denial_without_reobserving_or_relaxing_deadline() {
    use literust_browser::pencil_host::SaveProbeDenial as D;
    let n = native();
    let t = Instant::now();
    for (case, expected, count_expected, rev_expected) in [
        (0, None, 3, false),
        (1, Some(D::Revoked), 0, true),
        (2, Some(D::Revoked), 2, true),
        (3, Some(D::OwnerChanged), 2, true),
        (4, Some(D::OwnerChanged), 2, true),
        (5, Some(D::ClockRegressed), 2, true),
        (6, Some(D::Expired), 2, false),
        (7, None, 3, false),
    ] {
        let mut h = Host::default();
        ready(&mut h, &n, t);
        save_ready(&mut h, &n, t);
        let rev = h.revoker().unwrap();
        let auth = h.take_save_authorization(Some(&n), t).unwrap();
        if case == 1 {
            rev.revoke();
        }
        let mut observed = 0;
        let (accepted, refusal) = auth.with_probe_report(
            || {
                observed += 1;
                let mut snapshot = Some(n.clone());
                let mut time = t + Duration::from_millis(10);
                if observed == 2 {
                    match case {
                        2 => {
                            rev.revoke();
                        }
                        3 => snapshot = None,
                        4 => snapshot.as_mut().unwrap().navigation += 1,
                        5 => time = t,
                        6 => time = t + Duration::from_millis(51),
                        7 => time = t + Duration::from_millis(50),
                        _ => (),
                    }
                } else if case == 7 && observed == 3 {
                    time = t + Duration::from_millis(50);
                }
                (snapshot, time)
            },
            |current| {
                [
                    current().is_some(),
                    current().is_some(),
                    current().is_some(),
                ]
            },
        );
        assert_eq!(refusal, expected, "case {case}");
        assert_eq!(observed, count_expected, "case {case}");
        assert_eq!(rev.revoked(), rev_expected, "case {case}");
        let accepted_expected = if case == 0 || case == 7 {
            [true, true, true]
        } else if case == 1 {
            [false, false, false]
        } else {
            [true, false, false]
        };
        assert_eq!(accepted, accepted_expected, "case {case}");
    }
}

#[test]
fn explicit_save_serializes_after_only_a_live_poll_and_uses_fresh_proof() {
    let n = native();
    let t = Instant::now();
    for arrival in 0..4 {
        let mut h = Host::default();
        ready(&mut h, &n, t);
        let at = t + Duration::from_millis(250);
        let mut c = h.poll(Some(&n), at).unwrap().unwrap();
        let epoch = c.ticket.epoch();
        let mut accepted = at;
        for (i, v) in [root(), metrics(), sample(0, 100), root()]
            .into_iter()
            .enumerate()
        {
            let now = at + Duration::from_millis(i as u64);
            if i == arrival {
                accepted = now;
                // Actual C101 conflict: a read-only poll owns the one flight.
                assert!(matches!(h.verify_save(Some(&n), now), Err(Error::Busy)));
                let before = h.deadline();
                assert!(matches!(
                    h.request_explicit_save(Some(&n), now, now, (1u64 << 53) - 1),
                    Ok(None)
                ));
                assert_eq!(h.deadline(), before);
                assert!(matches!(
                    h.request_explicit_save(Some(&n), now, now, 18),
                    Err(Error::Busy)
                ));
                assert!(h.take_save_authorization(Some(&n), now).is_none());
            }
            let poll_ticket = c.ticket;
            let result = reply(&mut h, &n, now, c, v).unwrap();
            if i == 3 {
                c = match result {
                    Progress::SaveAfterPoll { call, request } => {
                        assert_eq!(request, (1u64 << 53) - 1);
                        assert_eq!(call.ticket.epoch(), epoch);
                        assert_ne!(call.ticket, poll_ticket);
                        call
                    }
                    _ => panic!("original explicit Save must start once after exact Poll reply"),
                };
            } else {
                c = match result {
                    Progress::Next(call) => call,
                    _ => panic!("Poll must finish its own proof first"),
                };
            }
        }
        assert_eq!(c.method, "Page.getFrameTree");
        let now = at + Duration::from_millis(4);
        assert!(h.deadline().unwrap() <= accepted + Duration::from_secs(4));
        assert!(h.take_save_authorization(Some(&n), now).is_none());
        assert!(matches!(
            h.request_explicit_save(Some(&n), now, now, 18),
            Err(Error::Busy)
        ));
        assert!(h.poll(Some(&n), now).unwrap().is_none());
        c = next(&mut h, &n, now, c, root());
        assert_eq!(c.method, "Page.getLayoutMetrics");
        c = next(&mut h, &n, now, c, metrics());
        assert_eq!(c.method, "Runtime.callFunctionOn");
        c = next(&mut h, &n, now, c, sample(0, 100));
        assert_eq!(c.method, "Page.getFrameTree");
        assert!(h.take_save_authorization(Some(&n), now).is_none());
        assert!(matches!(
            reply(&mut h, &n, now, c, root()),
            Ok(Progress::SaveReady)
        ));
        let boundary = now + Duration::from_millis(50);
        assert!(h.take_save_authorization(Some(&n), boundary).is_some());
        assert!(h.take_save_authorization(Some(&n), boundary).is_none());
    }
}

#[test]
fn queued_explicit_save_fails_closed_on_revocation_stale_owner_timeout_wrong_ticket_and_old_epoch()
{
    let n = native();
    let t = Instant::now();
    let at = t + Duration::from_millis(250);
    for case in 0..5 {
        let mut h = Host::default();
        ready(&mut h, &n, t);
        let mut poll = h.poll(Some(&n), at).unwrap().unwrap();
        let first = poll.ticket;
        assert!(matches!(
            h.request_explicit_save(Some(&n), at, at, 17),
            Ok(None)
        ));
        match case {
            0 => {
                h.revoker().unwrap().revoke();
            }
            1 => {}
            2 => {}
            3 => poll = next(&mut h, &n, at, poll, root()),
            4 => {
                h.revoke();
                let cleanup = h.take_cleanup().unwrap();
                h.acknowledge_cleanup(cleanup.epoch, true).unwrap();
                ready(&mut h, &n, at);
                assert!(matches!(
                    h.reply(Some(&n), at, first, Some(&root().to_string())),
                    Ok(Progress::Ignored)
                ));
                assert!(h.take_save_authorization(Some(&n), at).is_none());
                continue;
            }
            _ => unreachable!(),
        }
        let mut changed = n.clone();
        changed.navigation += 1;
        let (owner, time, ticket) = match case {
            1 => (&changed, at, poll.ticket),
            2 => (&n, at + Duration::from_millis(901), poll.ticket),
            3 => (&n, at, first),
            _ => (&n, at, poll.ticket),
        };
        assert!(h
            .reply(Some(owner), time, ticket, Some(&root().to_string()))
            .is_err());
        assert!(h.take_save_authorization(Some(&n), time).is_none());
        assert!(h.poll(Some(&n), time).is_err());
    }
}

#[test]
fn explicit_save_waits_for_poll_only_and_rejects_invalid_timestamp() {
    let n = native();
    let t = Instant::now();
    let mut h = Host::default();
    let begin_call = h.begin(&n, t).unwrap();
    assert!(matches!(
        h.request_explicit_save(Some(&n), t, t, 17),
        Err(Error::Busy)
    ));
    h.revoke();
    let cleanup = h.take_cleanup().unwrap();
    h.acknowledge_cleanup(cleanup.epoch, true).unwrap();
    ready(&mut h, &n, t);
    assert!(matches!(
        h.reply(Some(&n), t, begin_call.ticket, Some(&root().to_string())),
        Ok(Progress::Ignored)
    ));
    assert!(matches!(
        h.request_explicit_save(Some(&n), t, t + Duration::from_millis(1), 17),
        Err(Error::Timeout)
    ));
    let call = h
        .request_explicit_save(Some(&n), t, t, 17)
        .unwrap()
        .unwrap();
    assert!(matches!(
        h.request_explicit_save(Some(&n), t, t, 18),
        Err(Error::Busy)
    ));
    assert!(h.take_save_authorization(Some(&n), t).is_none());
    let call = next(&mut h, &n, t, call, root());
    let call = next(&mut h, &n, t, call, metrics());
    let call = next(&mut h, &n, t, call, sample(0, 100));
    assert!(matches!(
        reply(&mut h, &n, t, call, root()),
        Ok(Progress::SaveReady)
    ));
    assert!(h.take_save_authorization(Some(&n), t).is_some());
    assert!(h.take_save_authorization(Some(&n), t).is_none());
}

#[test]
fn waiting_for_poll_cannot_renew_original_explicit_save_deadline() {
    let n = native();
    let accepted = Instant::now();
    // Synthetic aged accepted intent; deliberately separate from the fresh
    // owner proof time, to exercise the absolute command cap.
    let ready_at = accepted + Duration::from_millis(3500);
    let at = accepted + Duration::from_millis(3750);
    let cap = accepted + Duration::from_secs(4);
    let mut h = Host::default();
    ready(&mut h, &n, ready_at);
    let poll = h.poll(Some(&n), at).unwrap().unwrap();
    assert!(matches!(
        h.request_explicit_save(Some(&n), at, accepted, 17),
        Ok(None)
    ));
    let poll = next(&mut h, &n, at, poll, root());
    let poll = next(&mut h, &n, at, poll, metrics());
    let poll = next(&mut h, &n, at, poll, sample(0, 100));
    let fresh = match reply(&mut h, &n, at, poll, root()).unwrap() {
        Progress::SaveAfterPoll { call, request } => {
            assert_eq!(request, 17);
            call
        }
        _ => panic!("expected first Save proof"),
    };
    // Fresh step (900ms) and verified age (1200ms) would permit this
    // callback if the absolute accepted-command cap had been reset.
    assert_eq!(h.deadline(), Some(cap));
    assert!(matches!(
        reply(&mut h, &n, cap, fresh, root()),
        Err(Error::Timeout)
    ));
    assert!(h.take_save_authorization(Some(&n), cap).is_none());
}

#[test]
fn waiting_and_final_authorization_both_respect_accepted_time_cap() {
    let n = native();
    let accepted = Instant::now();
    let cap = accepted + Duration::from_secs(4);
    let ready_at = accepted + Duration::from_millis(3600);
    let at = accepted + Duration::from_millis(3850);
    for finish_poll in [false, true] {
        let mut h = Host::default();
        ready(&mut h, &n, ready_at);
        let poll = h.poll(Some(&n), at).unwrap().unwrap();
        assert!(matches!(
            h.request_explicit_save(Some(&n), at, accepted, 17),
            Ok(None)
        ));
        assert_eq!(h.deadline(), Some(cap));
        if !finish_poll {
            assert!(matches!(
                reply(&mut h, &n, cap, poll, root()),
                Err(Error::Timeout)
            ));
            assert!(h.take_save_authorization(Some(&n), cap).is_none());
            continue;
        }
        let poll = next(&mut h, &n, at, poll, root());
        let poll = next(&mut h, &n, at, poll, metrics());
        let poll = next(&mut h, &n, at, poll, sample(0, 100));
        let c = match reply(&mut h, &n, at, poll, root()).unwrap() {
            Progress::SaveAfterPoll { call, request } => {
                assert_eq!(request, 17);
                call
            }
            _ => panic!("waiting Save did not start first proof"),
        };
        let proof_at = cap - Duration::from_millis(1);
        let c = next(&mut h, &n, proof_at, c, root());
        let c = next(&mut h, &n, proof_at, c, metrics());
        let c = next(&mut h, &n, proof_at, c, sample(0, 100));
        assert!(matches!(
            reply(&mut h, &n, proof_at, c, root()),
            Ok(Progress::SaveReady)
        ));
        let auth = h.take_save_authorization(Some(&n), proof_at).unwrap();
        let (accepted, reason) = auth.with_probe_report(
            || (Some(n.clone()), cap + Duration::from_millis(1)),
            |current| current().is_some(),
        );
        assert!(!accepted);
        assert_eq!(
            reason,
            Some(literust_browser::pencil_host::SaveProbeDenial::Expired)
        );
    }
}

#[test]
fn direct_save_retains_original_dispatch_relative_50_and_250ms_boundaries() {
    let n = native();
    let accepted = Instant::now();
    // Artificially aged request time makes a deferred-only deadline visible.
    // The direct path must still use the original actual dispatch timestamp.
    let at = accepted + Duration::from_millis(3800);
    for ms in [50, 51] {
        let mut h = Host::default();
        ready(&mut h, &n, at);
        let c = h
            .request_explicit_save(Some(&n), at, accepted, 17)
            .unwrap()
            .unwrap();
        let proof_at = at + Duration::from_millis(300);
        let c = next(&mut h, &n, proof_at, c, root());
        let c = next(&mut h, &n, proof_at, c, metrics());
        let c = next(&mut h, &n, proof_at, c, sample(0, 100));
        assert!(matches!(
            reply(&mut h, &n, proof_at, c, root()),
            Ok(Progress::SaveReady)
        ));
        assert_eq!(
            h.take_save_authorization(Some(&n), proof_at + Duration::from_millis(ms))
                .is_some(),
            ms == 50
        );
    }
    // All earlier deadlines are still live. The sample (dispatched at
    // sample_at), NOT the later root verification, sets this shorter cap.
    for (verify_ms, take_ms, can_take) in [(249, 250, true), (249, 251, false), (250, 250, false)] {
        let mut h = Host::default();
        ready(&mut h, &n, at);
        let sample_at = at + Duration::from_millis(300);
        let c = h
            .request_explicit_save(Some(&n), at, accepted, 17)
            .unwrap()
            .unwrap();
        let c = next(&mut h, &n, sample_at, c, root());
        let c = next(&mut h, &n, sample_at, c, metrics());
        let c = next(&mut h, &n, sample_at, c, sample(0, 100));
        let result = reply(
            &mut h,
            &n,
            sample_at + Duration::from_millis(verify_ms),
            c,
            root(),
        );
        if verify_ms == 250 {
            assert!(matches!(result, Err(Error::Timeout)));
            assert!(h.revoker().unwrap().revoked());
        } else {
            assert!(matches!(result, Ok(Progress::SaveReady)));
        }
        let auth = h.take_save_authorization(Some(&n), sample_at + Duration::from_millis(take_ms));
        assert_eq!(auth.is_some(), can_take);
        if let Some(auth) = auth {
            let mut observations = 0;
            let (granted, denial) = auth.with_probe_report(
                || {
                    observations += 1;
                    (
                        Some(n.clone()),
                        sample_at + Duration::from_millis(249 + observations),
                    )
                },
                |current| [current().is_some(), current().is_some()],
            );
            assert_eq!(granted, [true, false]);
            assert_eq!(
                denial,
                Some(literust_browser::pencil_host::SaveProbeDenial::Expired)
            );
        }
    }
}
