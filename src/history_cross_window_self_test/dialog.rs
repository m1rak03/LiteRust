//! Only the opt-in two-window acceptance fixture imports this module.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Uri {
    Blank,
    Empty,
    HtmlData,
    BareHtmlType,
    NullLiteral,
    OtherAbout,
    OtherData,
    Web,
    File,
    Other,
    MissingPointer,
    GetterFailed,
}

// Compare only fixed prefixes. Neither an inline HTML body nor an external
// address is retained, copied, logged or scanned to its terminator.
pub(super) fn classify(units: impl Iterator<Item = u16> + Clone) -> Uri {
    let exact = |s: &str| units.clone().eq(s.encode_utf16());
    let prefix = |s: &str| {
        let mut it = units.clone();
        s.bytes().all(|b| {
            it.next()
                .and_then(|u| u8::try_from(u).ok())
                .is_some_and(|v| v.eq_ignore_ascii_case(&b))
        })
    };
    if exact("about:blank") {
        Uri::Blank
    } else if exact("") {
        Uri::Empty
    } else if prefix("data:text/html,") || prefix("data:text/html;") {
        Uri::HtmlData
    } else if exact("data:text/html") {
        Uri::BareHtmlType
    } else if exact("null") {
        Uri::NullLiteral
    } else if prefix("data:") {
        Uri::OtherData
    } else if prefix("about:") {
        Uri::OtherAbout
    } else if prefix("http:") || prefix("https:") {
        Uri::Web
    } else if prefix("file:") {
        Uri::File
    } else {
        Uri::Other
    }
}

#[derive(Debug, Copy, Clone)]
pub(super) struct Evidence {
    pub(super) owner: bool,
    pub(super) source: Uri,
    pub(super) event: Uri,
    pub(super) confirm: Option<bool>,
    pub(super) message: Option<bool>,
}

impl Evidence {
    pub(super) fn permits(self) -> bool {
        // Only an owned, sole top-level NavigateToString document can use the
        // inline event forms. A missing string isn't a successful empty string.
        self.owner
            && self.source == Uri::Blank
            && matches!(self.event, Uri::Blank | Uri::Empty | Uri::HtmlData)
            && self.confirm == Some(true)
            && self.message == Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn from(s: &str) -> Uri {
        classify(s.encode_utf16())
    }
    fn owned(event: Uri) -> Evidence {
        Evidence {
            owner: true,
            source: Uri::Blank,
            event,
            confirm: Some(true),
            message: Some(true),
        }
    }
    #[test]
    fn owned_blank_and_known_inline_event_markers_only() {
        for s in [
            "about:blank",
            "",
            "data:text/html,inline",
            "data:text/html;charset=utf-8,inline",
        ] {
            assert!(owned(from(s)).permits(), "expected recognized marker {s:?}");
        }
        for s in [
            "null",
            "about:blank#x",
            "about:srcdoc",
            "data:text/html",
            "data:text/htmlx,x",
            "https://example.invalid",
            "file:///x",
            "x",
            "about:blank/",
        ] {
            assert!(!owned(from(s)).permits());
        }
        for u in [Uri::MissingPointer, Uri::GetterFailed] {
            assert!(!owned(u).permits());
        }
    }
    #[test]
    fn event_marker_cannot_substitute_for_owner_source_kind_or_message() {
        let good = owned(Uri::Blank);
        for bad in [
            Evidence {
                owner: false,
                ..good
            },
            Evidence {
                source: Uri::Empty,
                ..good
            },
            Evidence {
                source: Uri::HtmlData,
                ..good
            },
            Evidence {
                source: Uri::Web,
                ..good
            },
            Evidence {
                source: Uri::GetterFailed,
                ..good
            },
            Evidence {
                confirm: None,
                ..good
            },
            Evidence {
                confirm: Some(false),
                ..good
            },
            Evidence {
                message: None,
                ..good
            },
            Evidence {
                message: Some(false),
                ..good
            },
        ] {
            assert!(!bad.permits(), "{bad:?}");
        }
    }
    #[test]
    fn categorical_diagnostics_do_not_read_inline_body() {
        for head in ["data:text/html,", "DATA:TEXT/HTML;"] {
            let it = head
                .encode_utf16()
                .chain(std::iter::from_fn(|| panic!("read inline body")));
            assert_eq!(classify(it), Uri::HtmlData);
        }
        for (s, k) in [
            ("https://redacted", Uri::Web),
            ("file:///redacted", Uri::File),
            ("data:text/htmlx,redacted", Uri::OtherData),
            ("null", Uri::NullLiteral),
            ("about:blank#redacted", Uri::OtherAbout),
        ] {
            assert_eq!(from(s), k);
        }
    }
}
