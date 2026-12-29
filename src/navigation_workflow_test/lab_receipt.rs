//! Test-only conversion of the owned Lab's English *display* values.
//! Neither process handles nor application settings are changed. On error the
//! native caller reports a fixed diagnostic, never the unvalidated display.
use serde::Serialize;
use serde_json::{Map, Value};

const LIMIT: u32 = 128;
const MAX_MIB: f64 = 8_589_934_592.0; // largest safe JS byte integer, rounded to UI tenths
const KEYS: [&str; 9] = [
    "private_commit_mib",
    "sum_working_set_mib",
    "cpu_percent",
    "process_count",
    "memory_coverage",
    "cpu_coverage",
    "environment",
    "frame_intervals",
    "timer_lateness",
];

#[derive(Serialize)]
pub(super) struct Receipt {
    schema: u8,
    scope: &'static str,
    build_version: Option<String>,
    runtime_version: Option<String>,
    platform: Option<&'static str>,
    private_commit_mib: Option<f64>,
    sum_working_set_mib: Option<f64>,
    cpu_percent: Option<f64>,
    process_count: Option<u32>,
    memory_coverage: Option<Coverage>,
    cpu_coverage: Option<Coverage>,
    frame_intervals: Option<Timing>,
    timer_lateness: Option<Timing>,
}
#[derive(Serialize)]
struct Coverage {
    observed: u32,
    expected: u32,
}
#[derive(Serialize)]
struct Timing {
    median_ms: f64,
    p95_ms: f64,
    n: u32,
}

fn field<'a>(map: &'a Map<String, Value>, key: &str) -> Option<Option<&'a str>> {
    match map.get(key)? {
        Value::Null => Some(None),
        Value::String(s) if s.len() <= 128 && !s.chars().any(char::is_control) => {
            Some((s != "—").then_some(s.as_str()))
        }
        _ => None,
    }
}
fn optional<T>(text: Option<&str>, parse: impl FnOnce(&str) -> Option<T>) -> Option<Option<T>> {
    Some(match text {
        None => None,
        Some(s) => Some(parse(s)?),
    })
}
fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}
fn decimal(text: &str, max: f64) -> Option<f64> {
    let (whole, fraction) = text
        .split_once('.')
        .map_or((text, None), |(a, b)| (a, Some(b)));
    let mut groups = whole.split(',');
    let first = groups.next()?;
    if !digits(first) || (first.len() > 1 && first.starts_with('0')) {
        return None;
    }
    if whole.contains(',')
        && (first.len() > 3 || first == "0" || !groups.all(|g| g.len() == 3 && digits(g)))
    {
        return None;
    }
    if fraction.is_some_and(|f| f.len() != 1 || !digits(f)) {
        return None;
    }
    let number = text.replace(',', "").parse::<f64>().ok()?;
    (number.is_finite() && (0.0..=max).contains(&number)).then_some(number)
}
fn count(text: &str) -> Option<u32> {
    if !digits(text) || (text.len() > 1 && text.starts_with('0')) {
        return None;
    }
    let n = text.parse().ok()?;
    // This report follows the complete, non-host-only fixture gate.
    (2..=LIMIT).contains(&n).then_some(n)
}
fn coverage(text: &str) -> Option<Coverage> {
    let (observed, expected) = text.split_once('/')?;
    let (observed, expected) = (count(observed)?, count(expected)?);
    (observed == expected).then_some(Coverage { observed, expected })
}
fn timing(text: &str) -> Option<Timing> {
    let (median, p95) = text.strip_prefix("median ")?.split_once(" ms · p95 ")?;
    let median_ms = decimal(median, 5000.0)?;
    let p95_ms = decimal(p95.strip_suffix(" ms · n=24")?, 5000.0)?;
    (median_ms <= p95_ms && p95_ms < 5000.0).then_some(Timing {
        median_ms,
        p95_ms,
        n: 24,
    })
}

type Environment = (Option<String>, Option<String>, Option<&'static str>);
fn environment(text: Option<&str>, expected_build: &str) -> Option<Environment> {
    let Some(text) = text else {
        return Some((None, None, None));
    };
    let parts: Vec<_> = text.split(" · ").collect();
    let [build, runtime, platform] = parts.as_slice() else {
        return None;
    };
    let build = build.strip_prefix("LiteRust ")?;
    let build = if build == "—" {
        None
    } else {
        if build != expected_build
            || build.is_empty()
            || build.len() > 64
            || !build
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        {
            return None;
        }
        Some(build.to_owned())
    };
    let runtime = runtime.strip_prefix("WebView2 ")?;
    let runtime = if runtime == "—" {
        None
    } else {
        let parts: Vec<_> = runtime.split('.').collect();
        if !(2..=4).contains(&parts.len()) || !parts.iter().all(|p| p.len() <= 10 && digits(p)) {
            return None;
        }
        Some(runtime.to_owned())
    };
    let platform = match *platform {
        "windows" => Some("windows"),
        "—" => None,
        _ => return None,
    };
    Some((build, runtime, platform))
}

pub(super) fn parse(raw: &Value, expected_build: &str) -> Option<Receipt> {
    let m = raw.as_object()?;
    if m.len() != KEYS.len() || !KEYS.iter().all(|key| m.contains_key(*key)) {
        return None;
    }
    let read = |key| field(m, key);
    let private_commit_mib = optional(read("private_commit_mib")?, |s| {
        decimal(s.strip_suffix(" MiB")?, MAX_MIB)
    })?;
    let sum_working_set_mib = optional(read("sum_working_set_mib")?, |s| {
        decimal(s.strip_suffix(" MiB")?, MAX_MIB)
    })?;
    let cpu_percent = optional(read("cpu_percent")?, |s| {
        decimal(s.strip_suffix('%')?, 100.0)
    })?;
    let process_count = optional(read("process_count")?, count)?;
    let memory_coverage = optional(read("memory_coverage")?, coverage)?;
    let cpu_coverage = optional(read("cpu_coverage")?, coverage)?;
    let known = [
        process_count,
        memory_coverage.as_ref().map(|v| v.expected),
        cpu_coverage.as_ref().map(|v| v.expected),
    ];
    if let Some(first) = known.iter().flatten().next() {
        if known.iter().flatten().any(|v| v != first) {
            return None;
        }
    }
    let (build_version, runtime_version, platform) =
        environment(read("environment")?, expected_build)?;
    Some(Receipt {
        schema: 1,
        scope: "owned-native-lab-display",
        build_version,
        runtime_version,
        platform,
        private_commit_mib,
        sum_working_set_mib,
        cpu_percent,
        process_count,
        memory_coverage,
        cpu_coverage,
        frame_intervals: optional(read("frame_intervals")?, timing)?,
        timer_lateness: optional(read("timer_lateness")?, timing)?,
    })
}
