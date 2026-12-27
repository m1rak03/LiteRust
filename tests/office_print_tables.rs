use literust_browser::{office_document::OfficeDocument, office_print::preview_a4};

#[test]
fn table_cells_render_typed_runs_and_lists_close_at_table() {
    let document = OfficeDocument::from_json(r#"{"title":"Таблица","blocks":[
        {"kind":"bullet","runs":[{"text":"До"}]},
        {"kind":"table","rows":[
            [{"runs":[{"text":"<figure>ячейка & текст</figure>","bold":true,"italic":true,"underline":true}]},{"runs":[]}],
            [{"runs":[{"text":"Один"}]},{"runs":[{"text":"Два"}]}]]},
        {"kind":"number","runs":[{"text":"После"}]}]}"#.as_bytes()).unwrap();
    let html = preview_a4(&document).unwrap();
    assert!(html.contains("</li></ul><table><tbody><tr><td dir=\"auto\"><strong><em><u>&lt;figure&gt;ячейка &amp; текст&lt;/figure&gt;</u></em></strong></td><td dir=\"auto\"></td></tr>"));
    assert!(html.contains(
        "<tr><td dir=\"auto\">Один</td><td dir=\"auto\">Два</td></tr></tbody></table><ol>"
    ));
    assert_eq!(html.matches("<td dir=\"auto\">").count(), 4);
    assert!(!html.contains("<figure>"));
    assert!(html.contains("default-src 'none'"));
}

#[test]
fn invalid_table_schema_never_reaches_the_renderer() {
    for encoded in [
        r#"{"title":"x","blocks":[{"kind":"table","rows":[]}]}"#,
        r#"{"title":"x","blocks":[{"kind":"table","rows":[[]]}]}"#,
        r#"{"title":"x","blocks":[{"kind":"table","rows":[[{"runs":[]}],[{"runs":[]},{"runs":[]}]]}]}"#,
        r#"{"title":"x","blocks":[{"kind":"table","rows":[[{"runs":[],"html":"<x>"}]]}]}"#,
        r#"{"title":"x","blocks":[{"kind":"table","rows":[[{"runs":[{"text":"a","href":"https://invalid.example"}]}]]}]}"#,
        r#"{"title":"x","blocks":[{"kind":"table","rows":[[{"runs":[]}]],"runs":[]}]}"#,
    ] {
        assert!(
            OfficeDocument::from_json(encoded.as_bytes()).is_err(),
            "{encoded}"
        );
    }
}

#[test]
fn renderer_rechecks_publicly_constructed_table_bounds() {
    use literust_browser::office_document::{OfficeBlock, TableCell};
    let cell = TableCell { runs: vec![] };
    let invalid = OfficeDocument {
        title: "Invalid".into(),
        blocks: vec![OfficeBlock::table(vec![vec![cell; 9]])],
    };
    assert!(preview_a4(&invalid).is_err());
}
