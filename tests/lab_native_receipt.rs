#[path = "../src/navigation_workflow_test/lab_receipt.rs"]
mod receipt;
use serde_json::{json, Value};

fn raw() -> Value {
    json!({
        "private_commit_mib":"1,234.5 MiB",
        "sum_working_set_mib":"2,345.6 MiB",
        "cpu_percent":"7.1%",
        "process_count":"4",
        "memory_coverage":"4/4",
        "cpu_coverage":"4/4",
        "environment":"LiteRust 0.22.0 · WebView2 131.0.2903.86 · windows",
        "frame_intervals":"median 16.7 ms · p95 33.3 ms · n=24",
        "timer_lateness":"median 0 ms · p95 40 ms · n=24"
    })
}

#[test]
fn allowlisted_display_fields_are_converted_to_bounded_typed_receipt() {
    let got = serde_json::to_value(receipt::parse(&raw(), "0.22.0").unwrap()).unwrap();
    assert_eq!(
        got,
        json!({
            "schema":1, "scope":"owned-native-lab-display",
            "build_version":"0.22.0", "runtime_version":"131.0.2903.86", "platform":"windows",
            "private_commit_mib":1234.5, "sum_working_set_mib":2345.6, "cpu_percent":7.1,
            "process_count":4,
            "memory_coverage":{"observed":4,"expected":4},
            "cpu_coverage":{"observed":4,"expected":4},
            "frame_intervals":{"median_ms":16.7,"p95_ms":33.3,"n":24},
            "timer_lateness":{"median_ms":0.0,"p95_ms":40.0,"n":24}
        })
    );
}

#[test]
fn unavailable_display_is_explicit_null_never_fabricated_or_inferred() {
    let mut display = raw();
    for x in display.as_object_mut().unwrap().values_mut() {
        *x = Value::Null;
    }
    let got = serde_json::to_value(receipt::parse(&display, "0.22.0").unwrap()).unwrap();
    assert_eq!(got.as_object().unwrap().len(), 13);
    for (k, v) in got.as_object().unwrap() {
        if k != "schema" && k != "scope" {
            assert!(v.is_null(), "{k}");
        }
    }
    display["environment"] = json!("LiteRust 0.22.0 · WebView2 — · windows");
    display["private_commit_mib"] = json!("—");
    display["cpu_percent"] = json!("0%");
    display["memory_coverage"] = json!("4/4");
    let got = serde_json::to_value(receipt::parse(&display, "0.22.0").unwrap()).unwrap();
    assert_eq!(got["runtime_version"], Value::Null);
    assert_eq!(got["private_commit_mib"], Value::Null);
    assert_eq!(got["process_count"], Value::Null);
    assert_eq!(got["cpu_percent"], json!(0.0));
    assert_eq!(got["memory_coverage"], json!({"observed":4,"expected":4}));
}

#[test]
fn no_extra_fields_bad_units_versions_or_inconsistent_observations_allowed() {
    let mut extra = raw();
    extra["profile_path"] = json!("private");
    assert!(receipt::parse(&extra, "0.22.0").is_none());
    let mut missing = raw();
    missing.as_object_mut().unwrap().remove("process_count");
    assert!(receipt::parse(&missing, "0.22.0").is_none());
    for (field, bad) in [
        ("private_commit_mib", json!("1,,2 MiB")),
        ("private_commit_mib", json!("≥ 20 MiB")),
        ("private_commit_mib", json!("8,589,934,593 MiB")),
        ("sum_working_set_mib", json!("12 MB")),
        ("sum_working_set_mib", json!(12)),
        ("cpu_percent", json!("100.1%")),
        ("cpu_percent", json!("-1%")),
        ("cpu_percent", json!("1e3%")),
        ("process_count", json!("129")),
        ("process_count", json!("1")),
        ("memory_coverage", json!("3/4")),
        ("cpu_coverage", json!("5/5")),
        ("frame_intervals", json!("median 20 ms · p95 10 ms · n=24")),
        ("timer_lateness", json!("median 0 ms · p95 5000 ms · n=24")),
        ("timer_lateness", json!("median 0 ms · p95 1 ms · n=25")),
        (
            "environment",
            json!("LiteRust 0.99.0 · WebView2 131.0.1.2 · windows"),
        ),
        (
            "environment",
            json!("LiteRust 0.22.0 · WebView2 131.0...2 · windows"),
        ),
        (
            "environment",
            json!("LiteRust 0.22.0 · WebView2 https://private.example · windows"),
        ),
        (
            "environment",
            json!("LiteRust 0.22.0 · WebView2 131.0.1.2 · linux"),
        ),
    ] {
        let mut display = raw();
        display[field] = bad;
        assert!(receipt::parse(&display, "0.22.0").is_none(), "{field}");
    }
}
