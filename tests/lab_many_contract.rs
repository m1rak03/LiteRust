#[path = "../src/navigation_workflow_test/lab_many_contract.rs"]
mod contract;
use contract::*;
use literust_browser::{
    storage::{BrowserData, NEW_TAB, PERFORMANCE_LAB},
    tab_resources::{BackgroundPolicy, Mode},
};

fn stamps() -> (PageStamp, Vec<PageStamp>) {
    let parked = PageStamp {
        window: 1,
        tab: 1,
        generation: 1,
        navigation: 1,
        workspace: 1,
    };
    let ordinary = (2..=24)
        .map(|id| PageStamp {
            window: 1,
            tab: id,
            generation: id,
            navigation: 1,
            workspace: 0,
        })
        .collect();
    (parked, ordinary)
}
#[test]
fn fixture_seed_has_only_local_named_and_twenty_three_current_homes_plus_service() {
    let mut data = BrowserData::default();
    seed(&mut data);
    let d = data.clean();
    assert_ne!(d.workspace.current, None);
    assert_eq!(d.tabs.len(), 1);
    assert_eq!(d.tabs[0].url, NEW_TAB);
    let ordinary = d.workspace.ordinary.as_ref().unwrap();
    assert_eq!(ordinary.tabs.len(), 24);
    assert_eq!(ordinary.active, 0);
    assert!(ordinary.tabs[..23].iter().all(|t| t.url == NEW_TAB));
    assert_eq!(ordinary.tabs[23].url, PERFORMANCE_LAB);
    assert!(!d.auto_discard);
    assert_eq!(d.resource_mode, Some(Mode::Manual));
    assert_eq!(d.background_policy, BackgroundPolicy::Off);
    assert!(!d.online_suggestions);
    assert!(d.additional_windows.is_empty());
}
#[test]
fn exact_live_cohort_rejects_missing_parked_extra_service_duplicate_or_stale_owners() {
    let (p, o) = stamps();
    let mut all = o.clone();
    all.push(p);
    assert!(cohort(p, &o, 25, &all));
    assert!(!cohort(p, &o, 25, &o));
    assert!(!cohort(p, &o[..22], 25, &all));
    let mut fake = all.clone();
    fake[2].tab = 25;
    assert!(!cohort(p, &o, 25, &fake));
    let mut dup = o.clone();
    dup[2].generation = dup[1].generation;
    let mut actual = dup.clone();
    actual.push(p);
    assert!(!cohort(p, &dup, 25, &actual));
    let mut stale = all.clone();
    stale[0].navigation += 1;
    assert!(!cohort(p, &o, 25, &stale));
    assert!(!callback_matches(o[0], stale[0], true));
    assert!(!callback_matches(o[0], o[0], false));
    assert!(callback_matches(o[0], o[0], true));
}
#[test]
fn exactly_one_manual_ticket_result_and_no_unsolicited_events() {
    let t = TicketKey {
        request: 1,
        tab: 25,
        workspace: 0,
    };
    let mut e = Events::default();
    assert!(e.idle());
    assert!(e.request(t).is_err());
    let mut e = Events::default();
    assert!(e.result(t).is_err());
    let mut e = Events::default();
    e.arm(25).unwrap();
    assert!(e.armed());
    assert!(e.result(t).is_err());
    let mut e = Events::default();
    e.arm(25).unwrap();
    assert!(e.request(TicketKey { request: 0, ..t }).is_err());
    let mut e = Events::default();
    e.arm(25).unwrap();
    assert!(e.request(TicketKey { workspace: 1, ..t }).is_err());
    let mut e = Events::default();
    e.arm(25).unwrap();
    assert!(e.request(TicketKey { tab: 26, ..t }).is_err());
    let mut e = Events::default();
    e.arm(25).unwrap();
    e.request(t).unwrap();
    assert!(!e.complete());
    assert!(e.request(t).is_err());
    assert!(e.result(TicketKey { request: 2, ..t }).is_err());
    e.result(t).unwrap();
    assert!(e.complete());
    assert!(e.result(t).is_err());
    assert!(e.arm(25).is_err());
}
#[test]
fn typed_sample_must_be_complete_and_agree_with_rounded_display() {
    let s = Metrics {
        processes: Some(4),
        memory_coverage: 4,
        cpu_coverage: 4,
        partial: false,
        private_bytes: Some(10 * 1048576 + 52428),
        working_bytes: Some(22 * 1048576),
        cpu: Some(2.34),
    };
    let display = serde_json::json!({"process_count":4,"memory_coverage":{"observed":4,"expected":4},"cpu_coverage":{"observed":4,"expected":4},"private_commit_mib":10.0,"sum_working_set_mib":22.0,"cpu_percent":2.3});
    assert!(s.complete());
    assert!(s.agrees(&display));
    assert!(!Metrics { partial: true, ..s }.complete());
    assert!(!Metrics {
        processes: None,
        ..s
    }
    .complete());
    assert!(!Metrics {
        processes: Some(1),
        memory_coverage: 1,
        cpu_coverage: 1,
        ..s
    }
    .complete());
    assert!(!Metrics {
        cpu_coverage: 3,
        ..s
    }
    .complete());
    assert!(!Metrics {
        cpu: Some(f64::NAN),
        ..s
    }
    .complete());
    assert!(!Metrics {
        cpu: Some(-0.0),
        ..s
    }
    .complete());
    assert!(!Metrics {
        private_bytes: None,
        ..s
    }
    .complete());
    assert!(!Metrics {
        private_bytes: Some(1 << 53),
        ..s
    }
    .complete());
    assert!(!Metrics {
        working_bytes: Some(1 << 53),
        ..s
    }
    .complete());
    assert!(!Metrics {
        cpu: Some(100.1),
        ..s
    }
    .complete());
    let mut wrong = display.clone();
    wrong["private_commit_mib"] = serde_json::json!(10.2);
    assert!(!s.agrees(&wrong));
    wrong = display.clone();
    wrong["cpu_coverage"]["observed"] = serde_json::json!(3);
    assert!(!s.agrees(&wrong));
}

#[test]
fn exact_half_tenth_display_cannot_round_down() {
    let s = Metrics {
        processes: Some(2),
        memory_coverage: 2,
        cpu_coverage: 2,
        partial: false,
        private_bytes: Some(262144),
        working_bytes: Some(786432),
        cpu: Some(7.15),
    };
    let good = serde_json::json!({"process_count":2,"memory_coverage":{"observed":2,"expected":2},"cpu_coverage":{"observed":2,"expected":2},"private_commit_mib":0.3,"sum_working_set_mib":0.8,"cpu_percent":7.2});
    assert!(s.agrees(&good));
    let mut bad = good.clone();
    bad["private_commit_mib"] = serde_json::json!(0.2);
    assert!(!s.agrees(&bad));
    bad = good.clone();
    bad["cpu_percent"] = serde_json::json!(7.1);
    assert!(!s.agrees(&bad));
}

#[test]
fn adjacent_cpu_values_do_not_cross_decimal_half_before_intl() {
    for (tie, lower, upper) in [(7.15_f64, 7.1, 7.2), (0.45_f64, 0.4, 0.5)] {
        for (actual, expected, rejected) in [
            (f64::from_bits(tie.to_bits() - 1), lower, upper),
            (tie, upper, lower),
            (f64::from_bits(tie.to_bits() + 1), upper, lower),
        ] {
            let s = Metrics {
                processes: Some(2),
                memory_coverage: 2,
                cpu_coverage: 2,
                partial: false,
                private_bytes: Some(1048576),
                working_bytes: Some(2097152),
                cpu: Some(actual),
            };
            let mut display = serde_json::json!({"process_count":2,"memory_coverage":{"observed":2,"expected":2},
                "cpu_coverage":{"observed":2,"expected":2},"private_commit_mib":1,"sum_working_set_mib":2,"cpu_percent":expected});
            assert!(
                s.agrees(&display),
                "actual {actual:?}, expected Intl {expected}"
            );
            display["cpu_percent"] = serde_json::json!(rejected);
            assert!(
                !s.agrees(&display),
                "incorrect neighboring tenth at {actual:?}"
            );
        }
    }
}

#[test]
fn fixture_homes_are_explicit_empty_after_clean_in_both_workspaces() {
    let mut data = BrowserData::default();
    seed(&mut data);
    let mut named: BrowserData =
        serde_json::from_value(serde_json::to_value(data.clean()).unwrap()).unwrap();
    named = named.clean();
    assert!(named.workspace.current.is_some());
    assert!(
        named
            .active_home()
            .is_some_and(|h| h.valid() && h.tiles.is_empty()),
        "named Home must not fall back to external legacy tiles"
    );
    assert!(
        named.background.is_empty() && named.custom_icons.is_empty() && named.bookmarks.is_empty()
    );
    let ordinary = named.workspace.ordinary.take().unwrap();
    named.exchange_tab_session(ordinary);
    named.workspace.current = None;
    let ordinary = named.clean();
    assert!(
        ordinary
            .active_home()
            .is_some_and(|h| h.valid() && h.tiles.is_empty()),
        "ordinary Home must not fall back to external legacy tiles"
    );
    assert!(
        ordinary.background.is_empty()
            && ordinary.custom_icons.is_empty()
            && ordinary.bookmarks.is_empty()
    );
}

#[test]
fn intl_engine_rounding_vectors() {
    const MAX: u64 = (1 << 53) - 1;
    let export = std::env::var("LITERUST_MANY_ROUNDING_VECTORS").as_deref() == Ok("1");
    let mut count = 0;
    // Every expected output uses the real contract checked against independent
    // Intl in the separate Node/Chromium runner, with a false-neighbor control.
    let mut check = |domain: &str, actual: f64, bytes: Option<u64>| {
        let tenths = rounded_tenths(actual);
        let mut s = Metrics {
            processes: Some(2),
            memory_coverage: 2,
            cpu_coverage: 2,
            partial: false,
            private_bytes: Some(1048576),
            working_bytes: Some(2097152),
            cpu: Some(0.0),
        };
        let field = if let Some(bytes) = bytes {
            s.private_bytes = Some(bytes);
            "private_commit_mib"
        } else {
            s.cpu = Some(actual);
            "cpu_percent"
        };
        let mut d = serde_json::json!({"process_count":2,"memory_coverage":{"observed":2,"expected":2},"cpu_coverage":{"observed":2,"expected":2},
            "private_commit_mib":1,"sum_working_set_mib":2,"cpu_percent":0});
        d[field] = serde_json::json!(tenths as f64 / 10.0);
        assert!(
            s.agrees(&d),
            "{domain} actual {actual:?}, candidate {tenths}"
        );
        if tenths > 0 {
            d[field] = serde_json::json!((tenths - 1) as f64 / 10.0);
            assert!(!s.agrees(&d), "wrong lower neighbor for {actual:?}");
        }
        d[field] = serde_json::json!((tenths + 1) as f64 / 10.0);
        assert!(!s.agrees(&d), "wrong upper neighbor for {actual:?}");
        if export {
            println!("ROUND_MANY {domain} {:016x} {tenths}", actual.to_bits());
        }
        count += 1;
    };
    // Every decimal CPU half across the entire accepted range, plus three
    // exact adjacent representable doubles on each side.
    for i in 0..1000 {
        let tie: f64 = format!("{}.{}5", i / 10, i % 10).parse().unwrap();
        for step in -3_i64..=3 {
            check(
                "cpu",
                f64::from_bits(tie.to_bits().wrapping_add_signed(step)),
                None,
            );
        }
    }
    for x in [
        0.0,
        f64::from_bits(1),
        f64::MIN_POSITIVE,
        100.0,
        f64::from_bits(100.0_f64.to_bits() - 1),
    ] {
        check("cpu", x, None);
    }
    // Real integer-byte values around decimal-half MiB boundaries, from
    // tiny/ordinary values all the way to the maximal safe JS byte integer.
    for whole in [0_u64, 1, 9, 99, 1048576, 4294967295, 8589934590, 8589934591] {
        for j in 0..10 {
            let floor = (20 * whole + 2 * j + 1) * 1048576 / 20;
            for step in -3_i64..=3 {
                if let Some(bytes) = floor.checked_add_signed(step).filter(|v| *v <= MAX) {
                    check("memory", bytes as f64 / 1048576.0, Some(bytes));
                }
            }
        }
    }
    for bytes in [0, 1, MAX - 1, MAX] {
        check("memory", bytes as f64 / 1048576.0, Some(bytes));
    }
    // Fixed xorshift seed, not user data or a performance workload.
    let mut state = 0x92e9f41bf280080_u64;
    for _ in 0..10_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        check(
            "cpu",
            ((state >> 11) as f64 / ((1_u64 << 53) as f64)) * 100.0,
            None,
        );
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = state & MAX;
        check("memory", bytes as f64 / 1048576.0, Some(bytes));
    }
    assert_eq!(count, 27_569);
    if export {
        println!("ROUND_MANY_END {count}");
    }
}

#[test]
fn fixture_generated_home_documents() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let mut data = BrowserData::default();
    seed(&mut data);
    let named: BrowserData =
        serde_json::from_value(serde_json::to_value(data.clean()).unwrap()).unwrap();
    let named = named.clean();
    let mut ordinary = named.clone();
    let session = ordinary.workspace.ordinary.take().unwrap();
    ordinary.exchange_tab_session(session);
    ordinary.workspace.current = None;
    let ordinary = ordinary.clean();
    // Negative control recreates the pre-fix inherited legacy Home. The
    // local Chromium runner intercepts and aborts every attempted request.
    let mut legacy = named.clone();
    legacy.home = None;
    let legacy = legacy.clean();
    assert!(legacy.active_home().is_none());
    let export = std::env::var("LITERUST_MANY_HOME_FIXTURES").as_deref() == Ok("1");
    for (label, data) in [("named", named), ("ordinary", ordinary), ("legacy", legacy)] {
        let html = literust_browser::newtab::render(&data, false);
        assert!(html.contains("id=\"clock\""));
        let raw = html
            .split_once("window.homeState=")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        let rendered: literust_browser::home::Dashboard = serde_json::from_str(raw).unwrap();
        assert!(rendered.valid());
        if label != "legacy" {
            assert!(rendered.tiles.is_empty());
        } else {
            assert_eq!(
                rendered
                    .tiles
                    .iter()
                    .map(|t| t.url.as_str())
                    .collect::<Vec<_>>(),
                ["https://www.google.com/", "https://www.youtube.com/"]
            );
        }
        if export {
            println!("MANY_HOME {label} {}", STANDARD.encode(html.as_bytes()));
        }
    }
}
