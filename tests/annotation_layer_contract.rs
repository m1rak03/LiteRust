//! No desktop emulation: these tests cover the pure admission/lifetime contract.
#[path = "../examples/annotation_layer/model.rs"]
mod model;
use literust_browser::page_evidence::{EvidenceStore, Page, Read, Selection, SelectionKind};
use model::{Owner, Ticket};

fn owner() -> Owner<'static> {
    Owner {
        page: Page {
            request: 9,
            window: 8,
            workspace: 7,
            tab: 6,
            view: 5,
            navigation: 4,
            url: "https://annotation.example.invalid/article",
            eligible: true,
        },
        frame: "frame1",
        loader: "loader1",
        epoch: 1,
        evidence_revision: 1,
    }
}
fn store() -> (EvidenceStore, u64) {
    let p = owner().page;
    let mut s = EvidenceStore::default();
    let id = s
        .save_selection(
            Read {
                requested: p,
                current: Some(p),
            },
            SelectionKind::Quote,
            Selection::Visible("Книга & <b>"),
            100,
        )
        .unwrap();
    s.set_annotation(p.workspace, id, Some("Отдельная & <i>заметка</i>"))
        .unwrap();
    // A revisit works with a real persisted/local evidence entry, not an in-memory note stub.
    (
        serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap(),
        id,
    )
}
#[test]
fn reading_layer_requires_persisted_note_exact_selection_exact_source_and_kind() {
    let (mut s, id) = store();
    let o = owner();
    let ticket = || Ticket::begin(&s, id, o).unwrap();
    let mut c = ticket()
        .verify(&s, Some(o), Selection::Visible("Книга & <b>"))
        .unwrap();
    assert_eq!(
        c.text(&s, Some(o)),
        Some(("Книга & <b>", "Отдельная & <i>заметка</i>"))
    );
    assert!(ticket()
        .verify(&s, Some(o), Selection::Visible("книга & <b>"))
        .is_none());
    assert!(ticket()
        .verify(&s, Some(o), Selection::Ineligible)
        .is_none());
    let mut wrong = o;
    wrong.page.url = "https://annotation.example.invalid/article#changed";
    assert!(Ticket::begin(&s, id, wrong).is_none());
    s.set_annotation(o.page.workspace, id, None).unwrap();
    assert!(Ticket::begin(&s, id, o).is_none());
    assert!(c.text(&s, Some(o)).is_none());
    let r = Read {
        requested: o.page,
        current: Some(o.page),
    };
    let other = s
        .save_selection(
            r,
            SelectionKind::LiveBookmark,
            Selection::Visible("Книга & <b>"),
            100,
        )
        .unwrap();
    s.set_annotation(o.page.workspace, other, Some("note"))
        .unwrap();
    assert!(Ticket::begin(&s, other, o).is_none());
}
#[test]
fn scope_reload_focus_revision_and_supersession_invalidate_pending_and_visible() {
    let (mut s, id) = store();
    let o = owner();
    let ticket = || Ticket::begin(&s, id, o).unwrap();
    let sel = || Selection::Visible("Книга & <b>");
    let mut c = ticket().verify(&s, Some(o), sel()).unwrap();
    let mut variants = vec![];
    for i in 0..13 {
        let mut v = o;
        match i {
            0 => v.page.window += 1,
            1 => v.page.workspace += 1,
            2 => v.page.tab += 1,
            3 => v.page.view += 1,
            4 => v.page.navigation += 1,
            5 => v.page.url = "https://other.example.invalid/",
            6 => v.frame = "other",
            7 => v.loader = "reloaded",
            8 => v.epoch += 1,
            9 => v.page.request += 1,
            10 => v.page.eligible = false,
            11 => v.evidence_revision += 1,
            _ => v.loader = "",
        };
        variants.push(Some(v));
    }
    variants.push(None);
    for now in variants {
        assert!(ticket().verify(&s, now, sel()).is_none());
        let mut lease = ticket().verify(&s, Some(o), sel()).unwrap();
        assert!(lease.text(&s, now).is_none());
        assert!(
            lease.text(&s, Some(o)).is_none(),
            "dismissed lease cannot reactivate"
        );
    }
    let pending = ticket();
    s.set_annotation(o.page.workspace, id, Some("revised elsewhere"))
        .unwrap();
    assert!(pending.verify(&s, Some(o), sel()).is_none());
    assert!(c.text(&s, Some(o)).is_none());
    let pending = Ticket::begin(&s, id, o).unwrap();
    assert!(s.remove(o.page.workspace, id));
    assert!(pending.verify(&s, Some(o), sel()).is_none());
}

#[path = "../examples/annotation_layer/startup.rs"]
mod startup;

#[test]
fn fixture_allows_one_app_owned_html_navigation_but_not_other_schemes_or_replays() {
    use startup::InitialHtml;
    for url in [
        "",
        "about:blank",
        "data:text/html",
        "data:text/html,<title>fixture</title>",
        "data:text/html;charset=utf-8;base64,AA==",
    ] {
        let first = InitialHtml::default();
        assert!(!first.admitted());
        assert!(first.allow(url), "{url}");
        assert!(first.admitted());
        assert!(!first.allow(url));
        assert!(!first.allow("about:blank"));
        assert!(!first.allow("https://example.invalid/"));
    }
    for url in [
        "https://example.invalid/",
        "file:///test.html",
        "about:blank#other",
        "data:text/htmlish,x",
        "data:image/png,x",
        "javascript:alert(1)",
    ] {
        let first = InitialHtml::default();
        assert!(!first.allow(url), "{url}");
        assert!(!first.admitted());
        assert!(!first.allow("about:blank"));
    }
}
