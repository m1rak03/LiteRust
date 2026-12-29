//! Pure data contract only; no WebView, profile I/O, network, or native drawing.
use literust_browser::{
    page_evidence::Page,
    pencil_drawing::{Color, Draft, Error, Owner, Point, Viewport, Width},
};
use serde_json::{json, Value};

fn owner() -> Owner<'static> {
    Owner {
        page: Page {
            request: 6,
            window: 5,
            workspace: 0,
            tab: 3,
            view: 2,
            navigation: 1,
            eligible: true,
            url: "https://example.invalid/doc",
        },
        frame: "main",
        loader: "doc",
        epoch: 1,
        viewport: Viewport {
            left: 4,
            top: 16,
            width: 641,
            height: 401,
            dpi: 144,
            zoom_bp: 12500,
            scroll_x: -20,
            scroll_y: 700,
        },
    }
}
fn line() -> [Point; 2] {
    [Point(0, 0), Point(65535, 65535)]
}
fn save(o: Owner<'_>, prior: Option<&[u8]>) -> (u64, Vec<u8>) {
    let mut d = Draft::begin(o, prior).unwrap();
    d.add(Some(o), Color::Blue, Width::Thin, &line()).unwrap();
    d.prepare_save(Some(o), prior).unwrap()
}
#[test]
fn physical_coordinates_round_trip_and_reject_off_surface() {
    let v = owner().viewport;
    for (x, y) in [(0, 0), (640, 400), (320, 200), (23, 99)] {
        let p = v.normalize(x, y).unwrap();
        assert_eq!(v.pixel(p), Some((x, y)));
    }
    assert_eq!(v.normalize(640, 400), Some(Point(65535, 65535)));
    assert_eq!(v.normalize(-1, 0), None);
    assert_eq!(v.normalize(641, 400), None);
    let mut v = v;
    v.width = 1;
    assert_eq!(v.normalize(0, 0), None);
}
#[test]
fn explicit_only_roundtrip_exact_workspace_and_geometry() {
    let o = owner();
    let (id, bytes) = save(o, None);
    assert_eq!(id, 1);
    let mut empty = Draft::begin(o, Some(&bytes)).unwrap();
    assert_eq!(
        empty.prepare_save(Some(o), Some(&bytes)),
        Err(Error::Invalid)
    );
    let mut d = Draft::open_explicit(o, &bytes, id).unwrap();
    assert_eq!(d.strokes(Some(o)).unwrap()[0].points(), &line());
    assert!(d.undo(Some(o)).unwrap());
    assert_eq!(d.strokes(Some(o)).unwrap().len(), 0);
    assert!(!d.undo(Some(o)).unwrap());
    assert!(Draft::open_explicit(o, &bytes, 100).is_err());
    for i in 0..10 {
        let mut v = o;
        match i {
            0 => v.page.url = "https://example.invalid/other",
            1 => v.page.workspace = 4,
            2 => v.viewport.left += 1,
            3 => v.viewport.top += 1,
            4 => v.viewport.width += 1,
            5 => v.viewport.height += 1,
            6 => v.viewport.dpi += 1,
            7 => v.viewport.zoom_bp += 1,
            8 => v.viewport.scroll_x += 1,
            _ => v.viewport.scroll_y += 1,
        };
        assert!(Draft::open_explicit(v, &bytes, id).is_err());
    }
}
#[test]
fn private_unsupported_address_unknown_owner_and_stale_leases_refuse() {
    let o = owner();
    for u in [
        "file:///doc",
        "https://x.invalid/doc?",
        "https://x.invalid/#",
        "https://u:p@x.invalid/doc",
        "https://@x.invalid/doc",
        "https://EXAMPLE.invalid/doc",
        " https://example.invalid/doc",
        "https://x.invalid/a/../doc",
        "https://x.invalid/doc#mark",
        "https://x.invalid/doc?q=1",
    ] {
        let mut bad = o;
        bad.page.url = u;
        assert!(Draft::begin(bad, None).is_err(), "{u}");
    }
    let mut bad = o;
    bad.page.eligible = false;
    assert!(Draft::begin(bad, None).is_err());
    for i in 0..12 {
        let mut other = o;
        match i {
            0 => other.page.window += 1,
            1 => other.page.workspace += 1,
            2 => other.page.view += 1,
            3 => other.page.navigation += 1,
            4 => other.page.tab += 1,
            5 => other.epoch += 1,
            6 => other.page.request += 1,
            7 => other.loader = "doc2",
            8 => other.frame = "frame2",
            9 => other.viewport.scroll_y += 1,
            10 => other.page.eligible = false,
            _ => other.page.url = "https://example.invalid/changed",
        };
        let mut draft = Draft::begin(o, None).unwrap();
        assert!(draft
            .add(Some(other), Color::Amber, Width::Thick, &line())
            .is_err());
        assert!(
            draft
                .add(Some(o), Color::Amber, Width::Thick, &line())
                .is_err(),
            "dismissed draft must not revive"
        );
    }
    let mut d = Draft::begin(o, None).unwrap();
    assert!(d.strokes(None).is_err());
    assert!(d.strokes(Some(o)).is_err());
}
#[test]
fn transactional_stale_deleted_recreated_and_byte_changed_bindings() {
    let o = owner();
    let (a, bytes) = save(o, None);
    let (_, next) = save(o, Some(&bytes));
    let mut d = Draft::open_explicit(o, &bytes, a).unwrap();
    assert_eq!(d.prepare_save(Some(o), Some(&next)), Err(Error::Changed));
    let mut old = Draft::open_explicit(o, &bytes, a).unwrap();
    assert_eq!(old.prepare_save(Some(o), None), Err(Error::Changed));
    let mut changed_bytes = bytes.clone();
    changed_bytes.push(b' ');
    let mut old = Draft::open_explicit(o, &bytes, a).unwrap();
    assert_eq!(
        old.prepare_save(Some(o), Some(&changed_bytes)),
        Err(Error::Changed)
    );
    let mut stale = Draft::open_explicit(o, &bytes, a).unwrap();
    let deleted = Draft::open_explicit(o, &bytes, a)
        .unwrap()
        .prepare_delete(Some(o), Some(&bytes))
        .unwrap();
    let (b, recreated) = save(o, Some(&deleted));
    assert!(b > a);
    assert!(Draft::open_explicit(o, &recreated, a).is_err());
    assert_eq!(
        stale.prepare_save(Some(o), Some(&recreated)),
        Err(Error::Changed)
    );
    let mut new = Draft::begin(o, None).unwrap();
    new.add(Some(o), Color::Graphite, Width::Medium, &line())
        .unwrap();
    assert_eq!(
        new.prepare_save(Some(o), Some(&deleted)),
        Err(Error::Changed)
    );
}
#[test]
fn malformed_unknown_overlong_never_touched() {
    let o = owner();
    let (_, good) = save(o, None);
    let good: Value = serde_json::from_slice(&good).unwrap();
    let mut invalid: Vec<Vec<u8>> = vec![
        b"{".to_vec(),
        b"null".to_vec(),
        b"".to_vec(),
        vec![b' '; 256 * 1024 + 1],
    ];
    for i in 0..14 {
        let mut v = good.clone();
        match i {
            0 => v["version"] = json!(2),
            1 => v["future"] = json!(7),
            2 => v["drawings"][0]["future"] = json!("preserve"),
            3 => v["drawings"][0]["viewport"]["future"] = json!(true),
            4 => v["drawings"][0]["strokes"][0]["future"] = json!([]),
            5 => v["drawings"][0]["strokes"][0]["color"] = json!("unknown"),
            6 => v["drawings"][0]["strokes"][0]["width"] = json!("wide"),
            7 => v["drawings"][0]["strokes"][0]["points"] = json!([[0, 0], [65536, 0]]),
            8 => v["drawings"][0]["strokes"][0]["points"] = json!([[0, 0], [0, 0]]),
            9 => v["revision"] = json!(0),
            10 => v["drawings"][0]["id"] = json!(0),
            11 => v["drawings"][0]["viewport"]["dpi"] = json!(0),
            12 => v["drawings"][0]["source"] = json!("https://example.invalid/path?q=hidden"),
            _ => {
                let duplicate = v["drawings"][0].clone();
                v["drawings"].as_array_mut().unwrap().push(duplicate)
            }
        };
        invalid.push(serde_json::to_vec(&v).unwrap());
    }
    let good = good.to_string();
    invalid.push(
        good.replacen("\"version\":1", "\"version\":1,\"version\":1", 1)
            .into_bytes(),
    );
    invalid.push(
        good.replacen("\"id\":1", &format!("\"id\":{}1", " ".repeat(96 * 1024)), 1)
            .into_bytes(),
    );
    for bytes in invalid {
        let original = bytes.clone();
        assert!(Draft::begin(o, Some(&bytes)).is_err());
        assert_eq!(bytes, original);
    }
}
#[test]
fn caps_are_atomic_and_geometry_has_no_arbitrary_payload() {
    let o = owner();
    let mut d = Draft::begin(o, None).unwrap();
    for p in [&line()[..1], &[Point(2, 2), Point(2, 2)][..]] {
        assert!(d.add(Some(o), Color::Blue, Width::Thin, p).is_err());
    }
    let pts: Vec<_> = (0..257).map(|x| Point(x, 100)).collect();
    assert!(d.add(Some(o), Color::Blue, Width::Thin, &pts).is_err());
    for _ in 0..16 {
        d.add(Some(o), Color::Blue, Width::Thin, &pts[..256])
            .unwrap();
    }
    assert!(d.add(Some(o), Color::Blue, Width::Thin, &line()).is_err());
    assert_eq!(d.strokes(Some(o)).unwrap().len(), 16);
    let mut d = Draft::begin(o, None).unwrap();
    for _ in 0..128 {
        d.add(Some(o), Color::Amber, Width::Medium, &line())
            .unwrap();
    }
    assert!(d
        .add(Some(o), Color::Amber, Width::Medium, &line())
        .is_err());
    let (_, bytes) = d.prepare_save(Some(o), None).unwrap();
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["drawings"][0]["strokes"].as_array().unwrap().len(), 128);
    for transient in [
        "frame",
        "loader",
        "request",
        "epoch",
        "eligible",
        "navigation",
        "window",
        "tab",
        "view",
    ] {
        assert!(!String::from_utf8_lossy(&bytes).contains(&format!("\"{transient}\"")));
    }
}

#[test]
fn no_op_is_byte_exact_other_record_is_preserved_and_revision_never_wraps() {
    let o = owner();
    let (id, first) = save(o, None);
    let old = String::from_utf8(first)
        .unwrap()
        .replacen("\"dpi\":144", "\"dpi\" :      144", 1);
    let raw = format!("  {old}\n");
    let (_, unchanged) = Draft::open_explicit(o, raw.as_bytes(), id)
        .unwrap()
        .prepare_save(Some(o), Some(raw.as_bytes()))
        .unwrap();
    assert_eq!(unchanged, raw.as_bytes());
    let mut other = o;
    other.page.workspace = 9;
    let (b, added) = save(other, Some(raw.as_bytes()));
    let exact = String::from_utf8_lossy(&added);
    assert!(exact.contains("\"dpi\" :      144"));
    let mut d = Draft::open_explicit(other, &added, b).unwrap();
    d.add(Some(other), Color::Amber, Width::Thick, &line())
        .unwrap();
    let (id2, edited) = d.prepare_save(Some(other), Some(&added)).unwrap();
    assert_eq!(b, id2);
    assert!(String::from_utf8_lossy(&edited).contains("\"dpi\" :      144"));
    let removed = Draft::open_explicit(other, &edited, b)
        .unwrap()
        .prepare_delete(Some(other), Some(&edited))
        .unwrap();
    assert!(String::from_utf8_lossy(&removed).contains("\"dpi\" :      144"));
    let mut vmax: Value = serde_json::from_slice(&removed).unwrap();
    vmax["revision"] = json!((1u64 << 53) - 1);
    let max = serde_json::to_vec(&vmax).unwrap();
    let mut known = Draft::open_explicit(o, &max, id).unwrap();
    assert_eq!(known.prepare_delete(Some(o), Some(&max)), Err(Error::Limit));
}
#[test]
fn aggregate_wire_cap_and_record_cap_reject_without_evicting_another_workspace() {
    let o = owner();
    let pts: Vec<_> = (0..256).map(|x| Point(65000 + x, 65000 + x)).collect();
    let mut bytes = None;
    let mut reached = false;
    for n in 0..8 {
        let mut o = o;
        o.page.workspace = n;
        let mut d = Draft::begin(o, bytes.as_deref()).unwrap();
        for _ in 0..16 {
            d.add(Some(o), Color::Graphite, Width::Thin, &pts).unwrap();
        }
        match d.prepare_save(Some(o), bytes.as_deref()) {
            Ok((_, next)) => {
                assert!(next.len() <= 256 * 1024);
                bytes = Some(next);
            }
            Err(Error::Limit) => {
                reached = true;
                break;
            }
            Err(error) => panic!("unexpected {error:?}"),
        }
    }
    assert!(reached);
    Draft::open_explicit(o, bytes.as_deref().unwrap(), 1).unwrap();
    let (_, first) = save(o, None);
    let mut wire: Value = serde_json::from_slice(&first).unwrap();
    let row = wire["drawings"][0].clone();
    wire["revision"] = json!(128);
    wire["drawings"] = Value::Array(
        (1..=128)
            .map(|i| {
                let mut row = row.clone();
                row["id"] = json!(i);
                row
            })
            .collect(),
    );
    let full = serde_json::to_vec(&wire).unwrap();
    let mut d = Draft::begin(o, Some(&full)).unwrap();
    d.add(Some(o), Color::Blue, Width::Thin, &line()).unwrap();
    assert_eq!(d.prepare_save(Some(o), Some(&full)), Err(Error::Limit));
    Draft::open_explicit(o, &full, 1).unwrap();
}

#[test]
fn wire_rejects_positional_arrays_in_place_of_named_records() {
    let o = owner();
    let (_, raw) = save(o, None);
    let wire: Value = serde_json::from_slice(&raw).unwrap();
    fn positional(record: &Value, names: &[&str]) -> Value {
        Value::Array(names.iter().map(|k| record[k].clone()).collect())
    }
    for i in 0..4 {
        let mut v = wire.clone();
        match i {
            0 => v = positional(&v, &["version", "revision", "drawings"]),
            1 => {
                v["drawings"][0] = positional(
                    &v["drawings"][0],
                    &["id", "workspace", "source", "viewport", "strokes"],
                )
            }
            2 => {
                v["drawings"][0]["viewport"] = positional(
                    &v["drawings"][0]["viewport"],
                    &[
                        "left", "top", "width", "height", "dpi", "zoom_bp", "scroll_x", "scroll_y",
                    ],
                )
            }
            _ => {
                v["drawings"][0]["strokes"][0] = positional(
                    &v["drawings"][0]["strokes"][0],
                    &["color", "width", "points"],
                )
            }
        }
        let raw = serde_json::to_vec(&v).unwrap();
        assert!(
            Draft::begin(o, Some(&raw)).is_err(),
            "unnamed record type {i} accepted"
        );
    }
}

#[test]
fn draft_owns_bounded_identity_and_preparation_failure_preserves_strokes_until_owner_aba() {
    let o = owner();
    let mut d = {
        let u = o.page.url.to_owned();
        let frame = o.frame.to_owned();
        let loader = o.loader.to_owned();
        let mut borrowed = o;
        borrowed.page.url = &u;
        borrowed.frame = &frame;
        borrowed.loader = &loader;
        Draft::begin(borrowed, None).unwrap()
    }; // all owner strings already dropped
    d.add(Some(o), Color::Blue, Width::Thin, &line()).unwrap();
    assert_eq!(
        d.prepare_save(Some(o), Some(b"changed")),
        Err(Error::Changed)
    );
    assert_eq!(d.strokes(Some(o)).unwrap()[0].points(), &line());
    let first = d.prepare_save(Some(o), None).unwrap();
    assert_eq!(d.prepare_save(Some(o), None).unwrap(), first);
    let mut aba = o;
    aba.epoch += 2; // same URL, strings, viewport, after leave+return
    assert!(d.strokes(Some(aba)).is_err());
    assert!(d.strokes(Some(o)).is_err());
}
