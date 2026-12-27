//! Native Office preview markup. Only typed document text is interpolated.
use crate::{
    office_document::{BlockKind, OfficeDocument},
    storage::escape_html,
};
use std::io;

pub fn preview_a4(document: &OfficeDocument) -> io::Result<String> {
    document.validate()?;
    let mut body = String::new();
    if !document.title.is_empty() {
        body.push_str("<h1 class=\"title\" dir=\"auto\">");
        body.push_str(&escape_html(&document.title));
        body.push_str("</h1>");
    }
    let mut list: Option<&str> = None;
    for block in &document.blocks {
        let (tag, next) = match block.kind {
            BlockKind::Paragraph => ("p", None),
            BlockKind::Heading1 => ("h1", None),
            BlockKind::Heading2 => ("h2", None),
            BlockKind::Bullet => ("li", Some("ul")),
            BlockKind::Number => ("li", Some("ol")),
        };
        if list != next {
            if let Some(old) = list {
                body.push_str(&format!("</{old}>"));
            }
            if let Some(new) = next {
                body.push_str(&format!("<{new}>"));
            }
        }
        list = next;
        body.push_str(&format!("<{tag} dir=\"auto\">"));
        for run in &block.runs {
            if run.bold == Some(true) {
                body.push_str("<strong>");
            }
            if run.italic == Some(true) {
                body.push_str("<em>");
            }
            if run.underline == Some(true) {
                body.push_str("<u>");
            }
            body.push_str(&escape_html(&run.text));
            if run.underline == Some(true) {
                body.push_str("</u>");
            }
            if run.italic == Some(true) {
                body.push_str("</em>");
            }
            if run.bold == Some(true) {
                body.push_str("</strong>");
            }
        }
        body.push_str(&format!("</{tag}>"));
    }
    if let Some(old) = list {
        body.push_str(&format!("</{old}>"));
    }
    Ok(format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><meta name="referrer" content="no-referrer"><title>{}</title><style>
@page{{size:A4 portrait;margin:15mm}}
html{{color:#171717;background:white;color-scheme:light}}
body{{margin:0;font:11pt/1.45 system-ui,"Segoe UI",sans-serif}}
h1,h2,p,li{{white-space:pre-wrap;overflow-wrap:anywhere}}h1,h2{{line-height:1.2;break-after:avoid}}
h1{{font-size:17pt;margin:0 0 .45em}}h1.title{{font-size:22pt;margin:0 0 .6em}}
h2{{font-size:14pt;margin:0 0 .4em}}p,li{{min-height:1.45em;margin:0 0 .4em;orphans:2;widows:2}}
ol,ul{{margin:0 0 .4em;padding-inline-start:1.8em}}li{{margin-bottom:.12em}}
</style></head><body><main>{body}</main></body></html>"#,
        escape_html(&document.title)
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_preview_escapes_literal_text_and_keeps_cyrillic() {
        let d=OfficeDocument::from_json(br#"{"title":"Title <tag>","blocks":[{"kind":"paragraph","runs":[{"text":"<literal> & text","bold":true}]}]}"#).unwrap();
        let html = preview_a4(&d).unwrap();
        assert!(html.contains("Title &lt;tag&gt;"));
        assert!(html.contains("<strong>&lt;literal&gt; &amp; text</strong>"));
        assert!(!html.contains("<literal>"));
        assert!(html.contains("default-src 'none'"));
        let doc =
            OfficeDocument::from_json(include_bytes!("../tools/office-acceptance.fixture.json"));
        // The acceptance fixture includes non-document metadata; use a typed separate fixture.
        assert!(doc.is_err());
        let c=OfficeDocument::from_json(r#"{"title":"Заявление","blocks":[{"kind":"paragraph","runs":[{"text":"Проверка печати № 71"}]}]}"#.as_bytes()).unwrap();
        assert!(preview_a4(&c).unwrap().contains("Проверка печати № 71"));
    }
}
