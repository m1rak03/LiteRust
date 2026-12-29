//! Standalone fixture startup only. No renderer may grant a navigation.
use std::cell::Cell;

pub fn source_kind(url: &str) -> &'static str {
    if url.is_empty() {
        "empty"
    } else if url == "about:blank" {
        "blank"
    } else if url == "data:text/html"
        || url.starts_with("data:text/html,")
        || url.starts_with("data:text/html;")
    {
        "html"
    } else {
        "other"
    }
}

#[derive(Default)]
pub struct InitialHtml(Cell<Option<bool>>);
impl InitialHtml {
    pub fn allow(&self, url: &str) -> bool {
        if self.0.get().is_some() {
            return false;
        }
        let allowed = source_kind(url) != "other";
        self.0.set(Some(allowed));
        allowed
    }
    pub fn admitted(&self) -> bool {
        self.0.get() == Some(true)
    }
}
