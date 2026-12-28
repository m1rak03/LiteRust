//! Standalone probe's admission oracle, never used by the browser.
#[derive(Clone, Copy, Debug)]
pub struct Native {
    pub owner: bool,
    pub focus: Option<usize>,
    pub hit: Option<usize>,
    pub modified: bool,
    pub lines: f32,
}

pub fn admit(n: Native) -> Option<(usize, i32)> {
    let i = n.focus?;
    (n.owner
        && i < 2
        && n.hit == Some(i)
        && !n.modified
        && n.lines.is_finite()
        && n.lines.abs() > 0.0
        && n.lines.abs() <= 8.0)
        .then_some((i, if n.lines < 0.0 { 1 } else { -1 }))
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub trusted: u32,
    pub rejected: u32,
    pub y: i32,
    pub direction: i32,
}

pub fn unchanged(before: &[Sample; 2], after: &[Sample; 2]) -> bool {
    before == after
}

pub fn exact_match(before: &[Sample; 2], after: &[Sample; 2], claim: (usize, i32)) -> bool {
    let (i, direction) = claim;
    if i >= 2 || !matches!(direction, -1 | 1) {
        return false;
    }
    let old = before[i];
    let new = after[i];
    before[1 - i] == after[1 - i]
        && old.trusted.checked_add(1) == Some(new.trusted)
        && old.rejected == new.rejected
        && new.direction == direction
        && (i64::from(new.y) - i64::from(old.y)).signum() == i64::from(direction)
}

// Closed diagnostic vocabulary: never print URLs or CDP identifier values.
// Keep the exact preexisting stamp acceptance conditions.
pub fn url_kind(url: Option<&str>, expected: &str) -> &'static str {
    match url {
        Some(value) if value == expected => "expected",
        Some("about:blank") => "about-blank",
        Some(value) if value.starts_with("chrome-error://") => "browser-error",
        Some(_) => "other",
        None => "missing-or-invalid",
    }
}
pub fn stamp(v: &serde_json::Value, url: &str) -> Result<(String, String), &'static str> {
    let t = v
        .get("frameTree")
        .filter(|x| x.is_object())
        .ok_or("missing-or-invalid-frame-tree")?;
    if let Some(children) = t.get("childFrames") {
        if !children
            .as_array()
            .ok_or("invalid-child-frames")?
            .is_empty()
        {
            return Err("nonempty-child-frames");
        }
    }
    let f = t
        .get("frame")
        .filter(|x| x.is_object())
        .ok_or("missing-or-invalid-root-frame")?;
    match url_kind(f.get("url").and_then(serde_json::Value::as_str), url) {
        "expected" => {}
        "about-blank" => return Err("root-url-about-blank"),
        "browser-error" => return Err("root-url-browser-error"),
        "other" => return Err("root-url-other"),
        _ => return Err("root-url-missing-or-invalid"),
    }
    if f.get("parentId").is_some() {
        return Err("root-has-parent");
    }
    let id = |key, problem| {
        let s = f
            .get(key)
            .and_then(serde_json::Value::as_str)
            .ok_or(problem)?;
        if s.is_empty()
            || s.len() > 256
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(problem);
        }
        Ok(s.to_owned())
    };
    Ok((
        id("id", "invalid-or-missing-frame-id")?,
        id("loaderId", "invalid-or-missing-loader-id")?,
    ))
}
