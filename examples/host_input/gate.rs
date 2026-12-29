//! Only fixture diagnostics, never a product input authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Motion {
    pub trusted: u32,
    pub rejected: u32,
    pub y: i32,
    pub direction: i32,
    pub age_ms: Option<u64>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Origin {
    HardwareLabel,
    Injected,
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Input {
    pub pane: Option<usize>,
    pub delta: i16,
    pub origin: Origin,
    pub age_ms: u64,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_are_exact_stable_and_at_least_138_0_3351_48() {
        assert!(!supported("131.0.2903.86"));
        assert!(!supported("138.0.3351.47"));
        assert!(supported("138.0.3351.48"));
        assert!(supported("159.0.4402.55"));
        assert!(!supported("159.0.4402.55 dev"));
        assert!(!supported("159.00.4402.55"));
        assert!(!supported("159.0.4402"));
        assert!(!supported("159.0.4402.55.1"));
    }
    fn empty() -> Motion {
        Motion {
            trusted: 0,
            rejected: 0,
            y: 0,
            direction: 0,
            age_ms: None,
        }
    }
    #[test]
    fn strict_correlation_rejects_duplicate_unknown_wrong_pane_stale_and_rejected() {
        let b = [empty(); 2];
        let a = [
            Motion {
                trusted: 1,
                y: 120,
                direction: 1,
                age_ms: Some(110),
                ..empty()
            },
            empty(),
        ];
        let i = Input {
            pane: Some(0),
            delta: -120,
            origin: Origin::Injected,
            age_ms: 100,
        };
        assert_eq!(correlates(0, &b, &a, &[i]), Some(Origin::Injected));
        assert_eq!(
            correlates(
                0,
                &b,
                &a,
                &[Input {
                    origin: Origin::HardwareLabel,
                    ..i
                }]
            ),
            Some(Origin::HardwareLabel)
        ); // label, not physical proof
        assert_eq!(correlates(0, &b, &a, &[]), None);
        assert_eq!(correlates(0, &b, &a, &[i, i]), None);
        assert_eq!(
            correlates(
                0,
                &b,
                &a,
                &[Input {
                    origin: Origin::Unknown,
                    ..i
                }]
            ),
            None
        );
        assert_eq!(correlates(0, &b, &a, &[Input { pane: Some(1), ..i }]), None);
        assert_eq!(correlates(0, &b, &a, &[Input { age_ms: 1200, ..i }]), None);
        assert_eq!(
            correlates(
                0,
                &b,
                &[
                    Motion {
                        rejected: 1,
                        ..a[0]
                    },
                    a[1]
                ],
                &[i]
            ),
            None
        );
        assert_eq!(
            correlates(0, &b, &[a[0], Motion { y: 1, ..a[1] }], &[i]),
            None
        );
        assert_eq!(
            correlates(0, &b, &[Motion { y: 0, ..a[0] }, a[1]], &[i]),
            None
        );
        assert_eq!(
            correlates(0, &b, &[Motion { trusted: 0, ..a[0] }, a[1]], &[i]),
            None
        );
    }
}

pub(crate) fn supported(s: &str) -> bool {
    let mut fields = s.split('.');
    let mut version = [0u32; 4];
    for part in &mut version {
        let Some(s) = fields.next() else { return false };
        if s.is_empty()
            || (s.len() > 1 && s.starts_with('0'))
            || !s.bytes().all(|b| b.is_ascii_digit())
        {
            return false;
        }
        let Ok(n) = s.parse() else { return false };
        *part = n;
    }
    fields.next().is_none() && version >= [138, 0, 3351, 48]
}

pub(crate) fn correlates(
    pane: usize,
    before: &[Motion; 2],
    after: &[Motion; 2],
    input: &[Input],
) -> Option<Origin> {
    let [i] = input else { return None };
    if pane > 1
        || i.pane != Some(pane)
        || i.delta != -120
        || i.origin == Origin::Unknown
        || i.age_ms > 20_000
    {
        return None;
    }
    let (b, a) = (before[pane], after[pane]);
    let peer = 1 - pane;
    let age = a.age_ms?;
    let (x, y) = (before[peer], after[peer]);
    (x.trusted == y.trusted
        && x.rejected == y.rejected
        && x.y == y.y
        && x.direction == y.direction
        && b.trusted.checked_add(1) == Some(a.trusted)
        && a.rejected == b.rejected
        && a.direction == 1
        && a.y > b.y
        && i.age_ms.abs_diff(age) <= 700)
        .then_some(i.origin)
}

// Admission is independent of COM; a Fixed mode never accepts an arbitrary
// installed runtime path or a version inferred from a directory name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ManifestEntry {
    pub path: String,
    pub length: u64,
    pub sha: String,
}

#[cfg(test)]
mod fixed_tests {
    use super::*;
    const TEMP: &str = r"C:\Users\runner\AppData\Local\Temp";
    const ROOT: &str = r"C:\Users\runner\AppData\Local\Temp\literust-host-input-fixed-0123456789abcdef0123456789abcdef";
    const RUNTIME: &str = r"C:\Users\runner\AppData\Local\Temp\literust-host-input-fixed-0123456789abcdef0123456789abcdef\runtime";
    const VERSION: &str = "159.0.4402.78";
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const SHA2: &str = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
    #[test]
    fn rejects_unowned_or_inexact_prepared_paths_and_missing_admission() {
        assert!(fixed_request(true, TEMP, ROOT, RUNTIME, VERSION, SHA, SHA2));
        for invalid in [
            r"\\server\share\runtime",
            r"\runtime",
            r"C:runtime",
            r"C:\Windows\System32",
            r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\159.0.4402.78",
            r"C:\Users\runner\AppData\Local\Temp\runtime",
            r"C:\Users\runner\AppData\Local\Temp\literust-host-input-fixed-0123456789abcdef0123456789abcdef\..\runtime",
            r"C:\Users\runner\AppData\Local\Temp\literust-host-input-fixed-0123456789abcdef0123456789abcdef\runtime.",
            r"C:\Users\runner\AppData\Local\Temp\literust-host-input-fixed-0123456789abcdef0123456789abcdef\runtime:stream",
            r"C:\Users\runner\AppData\Local\Temp\literust-host-input-fixed-0123456789abcdef0123456789abcdef\runtime\",
        ] {
            assert!(
                !fixed_request(true, TEMP, ROOT, invalid, VERSION, SHA, SHA2),
                "{invalid}"
            );
        }
        assert!(!fixed_request(
            false, TEMP, ROOT, RUNTIME, VERSION, SHA, SHA2
        ));
        assert!(!fixed_request(
            true,
            TEMP,
            ROOT,
            RUNTIME,
            "131.0.2903.86",
            SHA,
            SHA2
        ));
        assert!(!fixed_request(true, TEMP, ROOT, RUNTIME, VERSION, "", SHA2));
        assert!(!fixed_request(
            true, TEMP, ROOT, RUNTIME, VERSION, SHA, "none"
        ));
        assert!(!fixed_request(
            true,
            r"C:\Windows",
            ROOT,
            RUNTIME,
            VERSION,
            SHA,
            SHA2
        ));
        assert!(!fixed_request(
            true,
            TEMP,
            r"C:\Users\runner\AppData\Local\Temp\literust-host-input-fixed-invalid",
            RUNTIME,
            VERSION,
            SHA,
            SHA2
        ));
    }
    #[test]
    fn manifest_covers_exact_payload_and_rejects_ambiguous_names() {
        let header = format!("LITERUST-FIXED-V1 {VERSION} x64 {SHA}\n");
        let files =
            format!("{SHA2} 123 EmbeddedBrowserWebView.dll\n{SHA2} 456 msedgewebview2.exe\n");
        let good = format!("{header}{files}");
        assert_eq!(parse_manifest(&good, VERSION, SHA).unwrap().len(), 2);
        for bad in [
            good.replace("159.0.4402.78","159.0.4402.77"),
            good.replace(" x64 "," x86 "),
            good.replace(SHA, SHA2),
            good.replace("EmbeddedBrowserWebView.dll","../EmbeddedBrowserWebView.dll"),
            good.replace("EmbeddedBrowserWebView.dll","C:/EmbeddedBrowserWebView.dll"),
            good.replace("EmbeddedBrowserWebView.dll","NUL.dll"),
            good.replace("EmbeddedBrowserWebView.dll","evil:stream"),
            good.replace("EmbeddedBrowserWebView.dll","EmbeddedBrowserWebView.dll."),
            good.replace("123 ","0123 "),
            format!("{good}{SHA2} 456 msedgewebview2.exe\n"),
            format!("{header}{SHA2} 456 MSEDGEWEBVIEW2.EXE\n{SHA2} 123 EmbeddedBrowserWebView.dll\n{SHA2} 456 msedgewebview2.exe\n"),
            format!("{header}{SHA2} 456 msedgewebview2.exe\n"),
            format!("{header}{SHA2} 456 msedgewebview2.exe\n{SHA2} 123 EmbeddedBrowserWebView.dll\n"),
        ] {assert!(parse_manifest(&bad,VERSION,SHA).is_none(),"{bad}")}
    }
}

pub(crate) fn lower_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(crate) fn safe_part(s: &str) -> bool {
    if s.is_empty()
        || s.len() > 240
        || s == "."
        || s == ".."
        || s.ends_with(['.', ' '])
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._+-".contains(&b))
    {
        return false;
    }
    let base = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        base.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}
// Plain absolute local Windows drive path. No UNC, NT device/extended syntax,
// ADS, dot segments, alternate separators or ambiguous DOS components.
fn drive_parts(s: &str) -> Option<Vec<&str>> {
    let b = s.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return None;
    }
    let p = s[3..].split('\\').collect::<Vec<_>>();
    p.iter().all(|s| safe_part(s)).then_some(p)
}
pub(crate) fn fixed_request(
    hosted: bool,
    temp: &str,
    root: &str,
    runtime: &str,
    version: &str,
    cab_sha: &str,
    manifest_sha: &str,
) -> bool {
    if !hosted || !supported(version) || !lower_hex(cab_sha, 64) || !lower_hex(manifest_sha, 64) {
        return false;
    }
    let (Some(t), Some(r), Some(v)) = (drive_parts(temp), drive_parts(root), drive_parts(runtime))
    else {
        return false;
    };
    if t.iter().any(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "windows"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "edge"
                | "edgewebview"
                | "application"
        )
    }) {
        return false;
    }
    let Some(nonce) = r
        .last()
        .and_then(|s| s.strip_prefix("literust-host-input-fixed-"))
    else {
        return false;
    };
    lower_hex(nonce, 32)
        && root == format!("{temp}\\literust-host-input-fixed-{nonce}")
        && runtime == format!("{root}\\runtime")
        && r.len() == t.len() + 1
        && v.len() == r.len() + 1
}

pub(crate) fn parse_manifest(
    text: &str,
    version: &str,
    cab_sha: &str,
) -> Option<Vec<ManifestEntry>> {
    if text.len() > 4 * 1024 * 1024 || !supported(version) || !lower_hex(cab_sha, 64) {
        return None;
    }
    let mut lines = text.lines();
    if lines.next()? != format!("LITERUST-FIXED-V1 {version} x64 {cab_sha}") {
        return None;
    }
    let mut out = Vec::new();
    let mut prev = String::new();
    let mut total = 0u64;
    for line in lines {
        if out.len() >= 10000 {
            return None;
        }
        let mut a = line.splitn(3, ' ');
        let (sha, n, path) = (a.next()?, a.next()?, a.next()?);
        if !lower_hex(sha, 64)
            || n.is_empty()
            || !n.bytes().all(|b| b.is_ascii_digit())
            || (n.len() > 1 && n.starts_with('0'))
            || path.len() > 1024
            || !path.split('/').all(safe_part)
        {
            return None;
        }
        let key = path.to_ascii_lowercase();
        if key <= prev {
            return None;
        } // canonical sorted, no Windows case aliases
        prev = key;
        let length = n.parse::<u64>().ok()?;
        total = total.checked_add(length)?;
        if total > 4 * 1024 * 1024 * 1024 {
            return None;
        }
        out.push(ManifestEntry {
            path: path.to_owned(),
            length,
            sha: sha.to_owned(),
        });
    }
    ["EmbeddedBrowserWebView.dll", "msedgewebview2.exe"]
        .iter()
        .all(|f| out.iter().any(|e| e.path == *f && e.length > 0))
        .then_some(out)
}
