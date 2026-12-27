use literust_browser::{
    office_document::OfficeDocument,
    office_print::{preview, preview_a4, PrintLayout, PrintOrientation, PrintPaper},
};

fn fixture() -> OfficeDocument {
    OfficeDocument::from_json(include_bytes!("../tools/office-native-layout.fixture.json")).unwrap()
}

#[test]
fn layout_wire_format_matches_editor_and_rejects_bad_values() {
    for (json, layout) in [
        (
            r#"{"paper":"A4","orientation":"portrait","margins":0}"#,
            PrintLayout {
                paper: PrintPaper::A4,
                orientation: PrintOrientation::Portrait,
                margins: 0,
            },
        ),
        (
            r#"{"paper":"Letter","orientation":"landscape","margins":40}"#,
            PrintLayout {
                paper: PrintPaper::Letter,
                orientation: PrintOrientation::Landscape,
                margins: 40,
            },
        ),
    ] {
        assert_eq!(serde_json::from_str::<PrintLayout>(json).unwrap(), layout);
        assert_eq!(
            serde_json::to_value(layout).unwrap(),
            serde_json::from_str::<serde_json::Value>(json).unwrap()
        );
    }
    for invalid in [
        r#"{"paper":"A3","orientation":"portrait","margins":15}"#,
        r#"{"paper":"a4","orientation":"portrait","margins":15}"#,
        r#"{"paper":"A4","orientation":"sideways","margins":15}"#,
        r#"{"paper":"A4","orientation":"portrait","margins":41}"#,
        r#"{"paper":"A4","orientation":"portrait","margins":-1}"#,
        r#"{"paper":"A4","orientation":"portrait","margins":2.5}"#,
        r#"{"paper":"A4","orientation":"portrait","margins":"15"}"#,
        r#"{"paper":"A4","orientation":"portrait","margins":15,"scale_percent":100}"#,
        r#"{"paper":"A4","orientation":"portrait"}"#,
        r#"{"paper":"A4","orientation":null,"margins":15}"#,
    ] {
        assert!(
            serde_json::from_str::<PrintLayout>(invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn default_a4_wrapper_is_exact_and_invalid_layout_cannot_render() {
    let doc = fixture();
    assert_eq!(
        preview_a4(&doc).unwrap(),
        preview(&doc, PrintLayout::default()).unwrap()
    );
    assert!(PrintLayout {
        margins: 41,
        ..PrintLayout::default()
    }
    .validate()
    .is_err());
    assert!(preview(
        &doc,
        PrintLayout {
            margins: 41,
            ..PrintLayout::default()
        }
    )
    .is_err());
}

#[test]
fn renderer_uses_requested_page_rule_and_preserves_text() {
    let doc = fixture();
    let layout = PrintLayout {
        paper: PrintPaper::Letter,
        orientation: PrintOrientation::Landscape,
        margins: 18,
    };
    let markup = preview(&doc, layout).unwrap();
    assert!(markup.contains("@page{size:Letter landscape;margin:18mm}"));
    assert!(markup.contains("Заявление"));
    assert!(markup.contains("Проверка печати № 71"));
    assert!(markup.contains("&lt;figure&gt;образец&lt;/figure&gt;"));
    assert!(!markup.contains("<figure>"));
    assert!(markup.contains("default-src 'none'"));
    assert!(markup.contains("<main>"));
}

#[test]
fn physical_dimensions_for_both_orientations() {
    for (paper, orientation, expected) in [
        (PrintPaper::A4, PrintOrientation::Portrait, (210.0, 297.0)),
        (PrintPaper::A4, PrintOrientation::Landscape, (297.0, 210.0)),
        (
            PrintPaper::Letter,
            PrintOrientation::Portrait,
            (215.9, 279.4),
        ),
        (
            PrintPaper::Letter,
            PrintOrientation::Landscape,
            (279.4, 215.9),
        ),
    ] {
        assert_eq!(
            PrintLayout {
                paper,
                orientation,
                margins: 15
            }
            .dimensions_mm(),
            expected
        );
    }
}
