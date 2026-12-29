//! Exact title of each existing owned native fixture. Pencil derives its
//! title from the very same static HTML bytes that its local launcher serves.
const PENCIL_HTML: &str = include_str!("../../tools/pencil-browser-fixture.html");

pub(super) fn title_from_fixture(html: &str) -> Option<&str> {
    let (before, tail) = html.split_once("<title>")?;
    let (title, after) = tail.split_once("</title>")?;
    if title.is_empty()
        || title.len() > 128
        || title.chars().any(char::is_control)
        || title.contains(['<', '>'])
        || before.contains("</title>")
        || after.contains("<title>")
        || after.contains("</title>")
    {
        return None;
    }
    Some(title)
}

pub(super) fn expected_title(phase: &str) -> Option<&'static str> {
    match phase {
        "smart" => Some("Fixture form"),
        "evidence" => Some("Fixture evidence"),
        "pencil" => title_from_fixture(PENCIL_HTML),
        _ => Some("Fixture scroll"),
    }
}
