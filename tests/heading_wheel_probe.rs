#[path = "../examples/heading_wheel/model.rs"]
mod model;
use model::{admit, exact_match, unchanged, Native, Sample};

#[test]
fn a_device_wheel_has_no_route_without_one_owned_focused_hit() {
    let n = Native {
        owner: true,
        focus: Some(0),
        hit: Some(0),
        modified: false,
        lines: -1.0,
    };
    assert_eq!(admit(n), Some((0, 1)));
    for bad in [
        Native { owner: false, ..n },
        Native { focus: None, ..n },
        Native { hit: None, ..n },
        Native {
            focus: Some(1),
            ..n
        },
        Native { hit: Some(1), ..n },
        Native {
            modified: true,
            ..n
        },
        Native { lines: 0.0, ..n },
        Native {
            lines: f32::NAN,
            ..n
        },
        Native { lines: -50.0, ..n },
        Native {
            focus: Some(2),
            hit: Some(2),
            ..n
        },
    ] {
        assert_eq!(admit(bad), None);
    }
    assert_eq!(
        admit(Native {
            focus: Some(1),
            hit: Some(1),
            lines: 1.0,
            ..n
        }),
        Some((1, -1))
    );
}

#[test]
fn admitted_wheel_and_actual_same_pane_motion_are_both_required() {
    let before = Sample {
        trusted: 0,
        rejected: 0,
        y: 0,
        direction: 0,
    };
    let moved = Sample {
        trusted: 1,
        rejected: 0,
        y: 120,
        direction: 1,
    };
    assert!(exact_match(&[before; 2], &[moved, before], (0, 1)));
    assert!(exact_match(&[before; 2], &[before, moved], (1, 1)));
    for after in [
        [before; 2],
        [Sample { y: 120, ..before }, before],
        [Sample { y: 0, ..moved }, before],
        [
            Sample {
                rejected: 1,
                ..moved
            },
            before,
        ],
        [
            Sample {
                trusted: 2,
                ..moved
            },
            before,
        ],
        [
            Sample {
                direction: -1,
                ..moved
            },
            before,
        ],
        [moved, moved],
        [before, moved],
    ] {
        assert!(!exact_match(&[before; 2], &after, (0, 1)));
    }
    assert!(!exact_match(&[before; 2], &[moved, before], (2, 1)));
    assert!(unchanged(&[before; 2], &[before; 2]));
    assert!(!unchanged(&[before; 2], &[moved, before]));
}

#[test]
fn frame_stamp_diagnostics_preserve_exact_original_acceptance() {
    use serde_json::{json, Value};
    // Exact C8s predicate, retained here only as a differential oracle.
    fn before(v: &Value, url: &str) -> Option<(String, String)> {
        let t = v.get("frameTree")?;
        if t.get("childFrames")
            .is_some_and(|x| !x.as_array().is_some_and(Vec::is_empty))
        {
            return None;
        }
        let f = t.get("frame")?;
        if f.get("url")?.as_str()? != url || f.get("parentId").is_some() {
            return None;
        }
        let id = |k| {
            let s = f.get(k)?.as_str()?;
            (!s.is_empty()
                && s.len() <= 256
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
            .then(|| s.to_owned())
        };
        Some((id("id")?, id("loaderId")?))
    }

    let url = "http://127.0.0.1:43100/left";
    let good = json!({"frameTree":{"frame":{"url":url,"id":"root_1","loaderId":"loader-1"}}});
    let good_stamp = model::stamp(&good, url);
    assert_eq!(good_stamp, Ok(("root_1".into(), "loader-1".into())));
    let cases = [
        ("/frameTree", json!(null), "missing-or-invalid-frame-tree"),
        ("/frameTree", json!({}), "missing-or-invalid-root-frame"),
        (
            "/frameTree/frame/url",
            json!("about:blank"),
            "root-url-about-blank",
        ),
        (
            "/frameTree/frame/url",
            json!("chrome-error://chromewebdata/"),
            "root-url-browser-error",
        ),
        (
            "/frameTree/frame/url",
            json!("http://127.0.0.1:43100/right"),
            "root-url-other",
        ),
        (
            "/frameTree/frame/url",
            json!(null),
            "root-url-missing-or-invalid",
        ),
        (
            "/frameTree/frame/id",
            json!(""),
            "invalid-or-missing-frame-id",
        ),
        (
            "/frameTree/frame/id",
            json!("private/raw-id"),
            "invalid-or-missing-frame-id",
        ),
        (
            "/frameTree/frame/loaderId",
            json!(null),
            "invalid-or-missing-loader-id",
        ),
        (
            "/frameTree/frame/loaderId",
            json!(""),
            "invalid-or-missing-loader-id",
        ),
        (
            "/frameTree/frame/loaderId",
            json!("a".repeat(257)),
            "invalid-or-missing-loader-id",
        ),
    ];
    for (p, value, reason) in cases {
        let mut invalid = good.clone();
        *invalid.pointer_mut(p).unwrap() = value;
        assert_eq!(model::stamp(&invalid, url), Err(reason));
        assert_eq!(model::stamp(&invalid, url).ok(), before(&invalid, url));
    }
    for (child_frames, reason) in [
        (json!(null), "invalid-child-frames"),
        (json!([{}]), "nonempty-child-frames"),
    ] {
        let mut invalid = good.clone();
        invalid["frameTree"]["childFrames"] = child_frames;
        assert_eq!(model::stamp(&invalid, url), Err(reason));
        assert_eq!(model::stamp(&invalid, url).ok(), before(&invalid, url));
    }
    let mut parent = good.clone();
    parent["frameTree"]["frame"]["parentId"] = json!(null);
    assert_eq!(model::stamp(&parent, url), Err("root-has-parent"));
    assert_eq!(model::stamp(&parent, url).ok(), before(&parent, url));
    let mut empty_children = good.clone();
    empty_children["frameTree"]["childFrames"] = json!([]);
    assert_eq!(model::stamp(&empty_children, url), good_stamp);
    // A new valid loader differs; the native owner must reject changed stamps.
    let mut changed = good.clone();
    changed["frameTree"]["frame"]["loaderId"] = json!("other");
    assert_ne!(model::stamp(&changed, url), good_stamp);
    assert_eq!(model::stamp(&changed, url).ok(), before(&changed, url));
    assert_eq!(
        model::url_kind(Some("https://unrelated.invalid/private"), url),
        "other"
    );
    assert_eq!(model::url_kind(Some(url), url), "expected");
    assert_eq!(model::url_kind(None, url), "missing-or-invalid");
}
