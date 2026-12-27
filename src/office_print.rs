//! Native Office preview markup from validated typed document content.
use crate::{
    office_document::{BlockKind, OfficeBlock, OfficeDocument, TextRun},
    storage::escape_html,
};
use serde::{Deserialize, Serialize};
use std::io;

/// Only supported physical paper sizes. The explicit wire spelling matches
/// the Office editor; arbitrary CSS lengths and external resource values are
/// never part of the document or the print layout.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum PrintPaper {
    A4,
    Letter,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintOrientation {
    Portrait,
    Landscape,
}

/// A uniform margin in millimetres. Both the preview and native output must
/// be bound to this same validated layout, not the current toolbar controls.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "LayoutWire")]
pub struct PrintLayout {
    pub paper: PrintPaper,
    pub orientation: PrintOrientation,
    pub margins: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutWire {
    paper: PrintPaper,
    orientation: PrintOrientation,
    margins: u8,
}

impl TryFrom<LayoutWire> for PrintLayout {
    type Error = io::Error;

    fn try_from(wire: LayoutWire) -> io::Result<Self> {
        let layout = Self {
            paper: wire.paper,
            orientation: wire.orientation,
            margins: wire.margins,
        };
        layout.validate()?;
        Ok(layout)
    }
}

impl Default for PrintLayout {
    fn default() -> Self {
        Self {
            paper: PrintPaper::A4,
            orientation: PrintOrientation::Portrait,
            margins: 15,
        }
    }
}

impl PrintLayout {
    pub fn validate(self) -> io::Result<()> {
        if self.margins > 40 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Office print margins must be between 0 and 40 mm",
            ));
        }
        Ok(())
    }

    /// Physical dimensions in the chosen orientation, for display only.
    /// Native WebView2 settings may instead accept portrait dimensions plus
    /// a separate landscape flag; do not rotate those dimensions twice.
    pub fn dimensions_mm(self) -> (f64, f64) {
        let (width, height) = match self.paper {
            PrintPaper::A4 => (210.0, 297.0),
            PrintPaper::Letter => (215.9, 279.4),
        };
        match self.orientation {
            PrintOrientation::Portrait => (width, height),
            PrintOrientation::Landscape => (height, width),
        }
    }
}

pub fn preview_a4(document: &OfficeDocument) -> io::Result<String> {
    preview(document, PrintLayout::default())
}

pub fn preview(document: &OfficeDocument, layout: PrintLayout) -> io::Result<String> {
    document.validate()?;
    layout.validate()?;
    let paper = match layout.paper {
        PrintPaper::A4 => "A4",
        PrintPaper::Letter => "Letter",
    };
    let orientation = match layout.orientation {
        PrintOrientation::Portrait => "portrait",
        PrintOrientation::Landscape => "landscape",
    };
    let margins = layout.margins;
    let (width, height) = layout.dimensions_mm();
    let screen_margin_percent = 100.0 * f64::from(margins) / width;
    // Leave room for the caption and spacing. The image itself must fit on a
    // sheet even for landscape paper and maximum margins.
    let max_image_mm = height - 2.0 * f64::from(margins) - 10.0;
    let mut body = String::new();
    if !document.title.is_empty() {
        body.push_str("<h1 class=\"title\" dir=\"auto\">");
        body.push_str(&escape_html(&document.title));
        body.push_str("</h1>");
    }
    let mut list: Option<&str> = None;
    for block in &document.blocks {
        match block {
            OfficeBlock::Text(block) => {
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
                render_runs(&mut body, &block.runs);
                body.push_str(&format!("</{tag}>"));
            }
            OfficeBlock::Table(table) => {
                if let Some(old) = list.take() {
                    body.push_str(&format!("</{old}>"));
                }
                body.push_str("<table><tbody>");
                for row in &table.rows {
                    body.push_str("<tr>");
                    for cell in row {
                        body.push_str("<td dir=\"auto\">");
                        render_runs(&mut body, &cell.runs);
                        body.push_str("</td>");
                    }
                    body.push_str("</tr>");
                }
                body.push_str("</tbody></table>");
            }
            OfficeBlock::Image(image) => {
                if let Some(old) = list.take() {
                    body.push_str(&format!("</{old}>"));
                }
                // OfficeDocument::validate has already verified a bounded,
                // canonical PNG and decoded it. Source is always a data PNG;
                // user text is never interpreted as an address or HTML.
                body.push_str("<figure><img src=\"data:image/png;base64,");
                body.push_str(&image.png);
                body.push_str("\" alt=\"");
                body.push_str(&escape_html(&image.alt));
                body.push_str("\">");
                if !image.alt.is_empty() {
                    body.push_str("<figcaption dir=\"auto\">");
                    body.push_str(&escape_html(&image.alt));
                    body.push_str("</figcaption>");
                }
                body.push_str("</figure>");
            }
        }
    }
    if let Some(old) = list {
        body.push_str(&format!("</{old}>"));
    }
    Ok(format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'"><meta name="referrer" content="no-referrer"><title>{}</title><style>
@page{{size:{paper} {orientation};margin:{margins}mm}}
*{{box-sizing:border-box}}
html{{color:#171717;background:white;color-scheme:light}}
body{{margin:0;font:11pt/1.45 system-ui,"Segoe UI",sans-serif}}
h1,h2,p,li{{white-space:pre-wrap;overflow-wrap:anywhere}}h1,h2{{line-height:1.2;break-after:avoid}}
h1{{font-size:17pt;margin:0 0 .45em}}h1.title{{font-size:22pt;margin:0 0 .6em}}
h2{{font-size:14pt;margin:0 0 .4em}}p,li{{min-height:1.45em;margin:0 0 .4em;orphans:2;widows:2}}
ol,ul{{margin:0 0 .4em;padding-inline-start:1.8em}}li{{margin-bottom:.12em}}
table{{border-collapse:collapse;table-layout:fixed;width:100%;margin:0 0 .6em}}
td{{border:1px solid #777;vertical-align:top;padding:.2em .25em;height:1.45em;white-space:pre-wrap;overflow-wrap:anywhere}}
tr{{break-inside:avoid}}
figure{{margin:0 0 .6em;max-width:100%;break-inside:avoid}}
figure img{{display:block;max-width:100%;max-height:{max_image_mm}mm;width:auto;height:auto;object-fit:contain}}
figcaption{{white-space:pre-wrap;overflow-wrap:anywhere;font-size:10pt;color:#444}}
@media screen{{html{{background:#e5e5e5}}body{{margin:16px auto;padding:min({margins}mm,{screen_margin_percent:.5}%);width:min(100%,{width}mm);min-height:{height}mm;background:#fff;box-shadow:0 2px 8px #0002}}td{{padding:min(.2em,.5vw) min(.25em,.5vw)}}}}
@media print{{html,body{{background:#fff}}body{{margin:0;padding:0}}}}
</style></head><body><main>{body}</main></body></html>"#,
        escape_html(&document.title)
    ))
}
/// Every cell and ordinary text block uses the same escaping/formatting.
fn render_runs(body: &mut String, runs: &[TextRun]) {
    for run in runs {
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
