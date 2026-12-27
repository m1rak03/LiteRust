use literust_browser::{
    office_document::{BlockKind, OfficeBlock, OfficeDocument},
    office_print::preview_a4,
};

#[test]
fn native_image_is_literal_self_contained_and_terminates_lists() {
    let png = include_str!("../tools/office-image-canvas.fixture.b64").trim();
    let alt = "Фото <b>пример</b> & \"да\"";
    let doc = OfficeDocument {
        title: "Документ".into(),
        blocks: vec![
            OfficeBlock::text(BlockKind::Bullet, vec![]),
            OfficeBlock::image(png.into(), alt.into()),
            OfficeBlock::text(BlockKind::Number, vec![]),
        ],
    };
    let html = preview_a4(&doc).unwrap();
    assert!(html.contains(&format!("</ul><figure><img src=\"data:image/png;base64,{png}\" alt=\"Фото &lt;b&gt;пример&lt;/b&gt; &amp; &quot;да&quot;\">")));
    assert!(html.contains("<figcaption dir=\"auto\">Фото &lt;b&gt;пример&lt;/b&gt; &amp; &quot;да&quot;</figcaption></figure><ol>"));
    assert!(html.contains("img-src data:"));
    assert!(!html.contains("<b>"));
    assert!(html.contains("default-src 'none'"));
}

#[test]
fn native_renderer_refuses_invalid_publicly_constructed_images() {
    let valid = include_str!("../tools/office-image-canvas.fixture.b64").trim();
    for block in [
        OfficeBlock::image("https://example.invalid/a.png".into(), String::new()),
        OfficeBlock::image(format!("{valid} "), String::new()),
        OfficeBlock::image(valid.into(), "я".repeat(257)),
    ] {
        let doc = OfficeDocument {
            title: String::new(),
            blocks: vec![block],
        };
        assert!(preview_a4(&doc).is_err());
    }
    let doc = OfficeDocument {
        title: String::new(),
        blocks: vec![OfficeBlock::image(valid.into(), String::new()); 5],
    };
    assert!(preview_a4(&doc).is_err());
}
