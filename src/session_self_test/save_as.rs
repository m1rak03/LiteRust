//! Readiness probe for the Windows native Save As fixture. No browser writes or retries.
use std::io;

const BODY_END: &str = "LiteRust-split-body-end-01";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Probe {
    Ready,
    Waiting(&'static str),
    Failed(&'static str),
}

pub(super) fn probe(
    callback: Option<(bool, bool)>,
    busy: bool,
    read: impl FnOnce() -> io::Result<String>,
) -> Probe {
    match callback {
        None => return Probe::Waiting("Save As callback not received"),
        Some((_, true)) => return Probe::Failed("Save As callback reported cancellation"),
        Some((false, false)) => return Probe::Failed("Save As callback reported failure"),
        Some((true, false)) if busy => return Probe::Failed("Save As callback left the page busy"),
        Some((true, false)) => {}
    }
    // A successful ShowSaveAsUI with the dialog suppressed starts the download.
    // It does not promise a readable, complete file when the callback runs.
    // "First" occurs in the title before any body bytes. Require the last
    // synthetic body marker too, independent of WebView2's HTML serialization.
    match read() {
        Ok(html) if html.contains("First") && html.contains(BODY_END) => Probe::Ready,
        Ok(html) if html.contains("First") => {
            Probe::Waiting("Save As HTML body marker not received")
        }
        Ok(html) if html.is_empty() => Probe::Waiting("Save As HTML file is empty"),
        Ok(_) => Probe::Waiting("Save As HTML does not contain the expected fixture text"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Probe::Waiting("Save As HTML file not found")
        }
        // Win32 ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION from a writer.
        Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) => {
            Probe::Waiting("Save As HTML file is locked")
        }
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            Probe::Failed("Save As HTML is not valid UTF-8")
        }
        Err(_) => Probe::Failed("Save As HTML could not be read"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST_PAGE: &str = include_str!("../../tools/split-first.fixture.html");

    #[test]
    fn save_as_does_not_advance_on_title_or_partial_body() {
        let check = |html: &str| probe(Some((true, false)), false, || Ok(html.into()));
        let marker_end = FIRST_PAGE.find(BODY_END).unwrap() + BODY_END.len();
        for prefix in 0..marker_end {
            assert!(
                matches!(check(&FIRST_PAGE[..prefix]), Probe::Waiting(_)),
                "read {prefix} bytes"
            );
        }
        assert_eq!(
            check("<title>First</title>"),
            Probe::Waiting("Save As HTML body marker not received")
        );
        assert_eq!(check(FIRST_PAGE), Probe::Ready);
        assert!(matches!(check(BODY_END), Probe::Waiting(_)));
    }

    #[test]
    fn save_as_waits_for_actual_fixture_html_after_ui_success() {
        let check = |read| probe(Some((true, false)), false, || read);
        assert_eq!(
            check(Err(io::ErrorKind::NotFound.into())),
            Probe::Waiting("Save As HTML file not found")
        );
        assert_eq!(
            check(Ok(String::new())),
            Probe::Waiting("Save As HTML file is empty")
        );
        assert_eq!(
            check(Ok("<title>Second</title>".into())),
            Probe::Waiting("Save As HTML does not contain the expected fixture text")
        );
        assert_eq!(check(Ok(FIRST_PAGE.into())), Probe::Ready);
    }

    #[test]
    fn save_as_callback_and_busy_guard_cannot_be_masked_by_existing_output() {
        let no_read = || -> io::Result<String> { panic!("output must not override a native gate") };
        assert_eq!(
            probe(None, false, no_read),
            Probe::Waiting("Save As callback not received")
        );
        assert_eq!(
            probe(Some((false, true)), false, no_read),
            Probe::Failed("Save As callback reported cancellation")
        );
        assert_eq!(
            probe(Some((false, false)), false, no_read),
            Probe::Failed("Save As callback reported failure")
        );
        assert_eq!(
            probe(Some((true, false)), true, no_read),
            Probe::Failed("Save As callback left the page busy")
        );
    }

    #[test]
    fn save_as_distinguishes_a_temporary_file_lock_from_invalid_output() {
        let error = |e| probe(Some((true, false)), false, || Err(e));
        assert_eq!(
            error(io::Error::from_raw_os_error(32)),
            Probe::Waiting("Save As HTML file is locked")
        );
        assert_eq!(
            error(io::ErrorKind::InvalidData.into()),
            Probe::Failed("Save As HTML is not valid UTF-8")
        );
        assert_eq!(
            error(io::ErrorKind::PermissionDenied.into()),
            Probe::Failed("Save As HTML could not be read")
        );
    }
}
