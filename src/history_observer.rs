//! Passive top-level navigation observer. The owner must bind callbacks to the
//! originating controller/recording epoch and pair exact IDs. Source/title are
//! a synchronous snapshot of the sender, not proof an older navigation won.
//! A missing event means required metadata was unreadable: break lineage.
#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    NewDocument,
    BackOrForward,
    Reload,
    Unknown,
}

#[cfg(windows)]
pub(crate) struct Started {
    pub id: u64,
    pub requested: String,
    pub redirected: bool,
    pub kind: Kind,
}

pub(crate) struct Completed {
    pub id: u64,
    pub success: bool,
    pub source: String,
    pub title: String,
}

// AppEvent derives Debug. Never put URLs or document titles in diagnostic text.
#[cfg(windows)]
impl std::fmt::Debug for Started {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Started(<redacted>)")
    }
}

impl std::fmt::Debug for Completed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Completed(<redacted>)")
    }
}

fn completion(
    id: u64,
    success: bool,
    source: impl FnOnce() -> Option<String>,
    title: impl FnOnce() -> Option<String>,
) -> Option<Completed> {
    let (source, title) = if success {
        (source()?, title().unwrap_or_default())
    } else {
        (String::new(), String::new())
    };
    Some(Completed {
        id,
        success,
        source,
        title,
    })
}

// Reject, never truncate, an address. Read at most the first character beyond
// the byte budget and don't allocate an unbounded intermediate UTF-16 string.
fn bounded_utf16(units: impl IntoIterator<Item = u16>, max_bytes: usize) -> Option<String> {
    let mut s = String::new();
    for ch in char::decode_utf16(units) {
        let ch = ch.ok()?;
        if ch.len_utf8() > max_bytes - s.len() {
            return None;
        }
        s.push(ch);
    }
    Some(s)
}

/// Only recognize the data URI's HTML media type, not its opaque body.
/// Ordinary and unsupported addresses still use the exact UTF-8 byte budget.
/// An empty successful getter is an explicit unknown-address category: only
/// the owning runtime can decide whether it matches an expected HTML load.
fn bounded_address(units: impl IntoIterator<Item = u16>, max_bytes: usize) -> Option<String> {
    const HTML: &str = "data:text/html";
    let mut units = units.into_iter().fuse();
    let mut prefix = Vec::with_capacity(HTML.len() + 1);
    for expected in HTML.bytes() {
        let Some(unit) = units.next() else {
            return bounded_utf16(prefix, max_bytes);
        };
        prefix.push(unit);
        if !u8::try_from(unit).is_ok_and(|byte| byte.eq_ignore_ascii_case(&expected)) {
            return bounded_utf16(prefix.into_iter().chain(units), max_bytes);
        }
    }
    // Read one delimiter only. Neither parameters nor body need to be scanned
    // or retained; this marker never becomes a web history address.
    match units.next() {
        None | Some(0x2c | 0x3b) => (HTML.len() <= max_bytes).then(|| HTML.to_owned()),
        Some(unit) => {
            // E.g. data:text/htmlx,... is not the recognized media type.
            prefix.push(unit);
            bounded_utf16(prefix.into_iter().chain(units), max_bytes)
        }
    }
}

#[cfg(windows)]
pub(crate) use native::{install, Observer};

#[cfg(windows)]
mod native {
    use super::{bounded_address, bounded_utf16, completion, Completed, Kind, Started};
    use std::{cell::Cell, rc::Rc};
    use webview2_com::{
        CoTaskMemPWSTR, Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler,
        NavigationStartingEventHandler,
    };
    use windows::core::{Interface, Result, BOOL, PWSTR};
    use wry::{WebView, WebViewExtWindows};

    const MAX_URL_BYTES: usize = 8192;
    const MAX_TITLE_BYTES: usize = 2048;

    // SAFETY: the getter must write null or a live, task-allocated,
    // NUL-terminated string. Call only with WebView2 string properties.
    enum NativeText {
        Address,
        Title,
    }

    unsafe fn read_string(
        kind: NativeText,
        getter: impl FnOnce(*mut PWSTR) -> Result<()>,
    ) -> Option<String> {
        let mut raw = PWSTR::null();
        let ok = getter(&mut raw).is_ok();
        let owner = CoTaskMemPWSTR::from(raw);
        let ptr = owner.as_ref();
        let mut p = ptr.as_pcwstr().0;
        if !ok {
            return None;
        }
        if p.is_null() {
            // A successful URI getter can leave no string for an internal
            // NavigateToString document. Keep its ID, not a fabricated URL.
            return match kind {
                NativeText::Address => Some(String::new()),
                NativeText::Title => None,
            };
        }
        // SAFETY: 'owner' holds this WebView2 string until the iterator is
        // consumed; never advance past the terminator.
        let units = std::iter::from_fn(move || unsafe {
            let c = *p;
            if c == 0 {
                None
            } else {
                p = p.add(1);
                Some(c)
            }
        });
        match kind {
            NativeText::Address => bounded_address(units, MAX_URL_BYTES),
            NativeText::Title => bounded_utf16(units, MAX_TITLE_BYTES),
        }
    }

    struct Callbacks {
        active: Cell<bool>,
        start: Box<dyn Fn(Option<Started>)>,
        complete: Box<dyn Fn(Option<Completed>)>,
    }

    // Keep this guard ahead of its WebView field so drop detaches it first.
    // Closures registered on COM hold only Weak pointers, even if removal
    // fails on a controller which has already closed.
    #[must_use = "retain the observer for the lifetime of this page controller"]
    pub(crate) struct Observer {
        core: ICoreWebView2,
        callbacks: Rc<Callbacks>,
        start: Option<i64>,
        complete: Option<i64>,
    }

    impl Drop for Observer {
        fn drop(&mut self) {
            self.callbacks.active.set(false);
            // SAFETY: the same UI-apartment core that issued each token.
            unsafe {
                if let Some(t) = self.complete.take() {
                    let _ = self.core.remove_NavigationCompleted(t);
                }
                if let Some(t) = self.start.take() {
                    let _ = self.core.remove_NavigationStarting(t);
                }
            }
        }
    }

    pub(crate) fn install(
        view: &WebView,
        on_start: impl Fn(Option<Started>) + 'static,
        on_complete: impl Fn(Option<Completed>) + 'static,
    ) -> Result<Observer> {
        let callbacks = Rc::new(Callbacks {
            active: Cell::new(false),
            start: Box::new(on_start),
            complete: Box::new(on_complete),
        });
        let mut guard = Observer {
            core: view.webview(),
            callbacks,
            start: None,
            complete: None,
        };
        // SAFETY: these WebView2 interfaces and subscriptions are UI-thread
        // bound. No callback changes args, returns a navigation decision, or
        // captures an owning reference to the WebView.
        unsafe {
            let weak = Rc::downgrade(&guard.callbacks);
            let mut token = 0;
            guard.core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                    if let Some(cb) = weak.upgrade().filter(|c| c.active.get()) {
                        let event = (|| {
                            let _sender = sender?;
                            let args = args?;
                            let mut id = 0;
                            let mut redirected = BOOL::default();
                            args.NavigationId(&mut id).ok()?;
                            args.IsRedirected(&mut redirected).ok()?;
                            let requested = read_string(NativeText::Address, |p| args.Uri(p))?;
                            let kind = args
                                .cast::<ICoreWebView2NavigationStartingEventArgs3>()
                                .ok()
                                .and_then(|args| {
                                    let mut kind = COREWEBVIEW2_NAVIGATION_KIND::default();
                                    args.NavigationKind(&mut kind).ok().map(|()| kind)
                                });
                            Some(Started {
                                id,
                                requested,
                                redirected: redirected.as_bool(),
                                kind: match kind {
                                    Some(COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT) => {
                                        Kind::NewDocument
                                    }
                                    Some(COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD) => {
                                        Kind::BackOrForward
                                    }
                                    Some(COREWEBVIEW2_NAVIGATION_KIND_RELOAD) => Kind::Reload,
                                    _ => Kind::Unknown,
                                },
                            })
                        })();
                        (cb.start)(event);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            guard.start = Some(token);
            let weak = Rc::downgrade(&guard.callbacks);
            let mut token = 0;
            guard.core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                    if let Some(cb) = weak.upgrade().filter(|c| c.active.get()) {
                        let event = (|| {
                            let sender = sender?;
                            let args = args?;
                            let mut id = 0;
                            let mut success = BOOL::default();
                            args.NavigationId(&mut id).ok()?;
                            args.IsSuccess(&mut success).ok()?;
                            completion(
                                id,
                                success.as_bool(),
                                || read_string(NativeText::Address, |p| sender.Source(p)),
                                || read_string(NativeText::Title, |p| sender.DocumentTitle(p)),
                            )
                        })();
                        (cb.complete)(event);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            guard.complete = Some(token);
        }
        guard.callbacks.active.set(true);
        Ok(guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_a_completion_never_exposes_page_data() {
        let e = completion(
            9,
            true,
            || Some("private-address".into()),
            || Some("private-title".into()),
        )
        .unwrap();
        assert_eq!(format!("{e:?}"), "Completed(<redacted>)");
    }

    #[cfg(windows)]
    #[test]
    fn formatting_a_start_never_exposes_page_data() {
        let e = Started {
            id: 9,
            kind: Kind::NewDocument,
            redirected: false,
            requested: "private-address".into(),
        };
        assert_eq!(format!("{e:?}"), "Started(<redacted>)");
    }

    #[test]
    fn failed_completion_never_samples_the_previous_document() {
        let e = completion(
            42,
            false,
            || panic!("read stale source"),
            || panic!("read stale title"),
        )
        .unwrap();
        assert_eq!(
            (e.id, e.success, e.source.as_str(), e.title.as_str()),
            (42, false, "", "")
        );
    }

    #[test]
    fn success_uses_only_available_source_and_never_guesses() {
        assert!(completion(42, true, || None, || panic!("unowned title")).is_none());
        let e = completion(
            17,
            true,
            || Some("https://fixture.invalid/".into()),
            || Some("Тест".into()),
        )
        .unwrap();
        assert_eq!(
            (e.id, e.success, e.source.as_str(), e.title.as_str()),
            (17, true, "https://fixture.invalid/", "Тест")
        );
    }

    // The C2 Windows observation was a missing Start for initial Home. The URI
    // reader must preserve exact HTTP addresses while recognizing opaque HTML
    // without reading or copying even its first payload unit.
    #[test]
    fn inline_html_prefix_does_not_read_payload() {
        for prefix in [
            "data:text/html,",
            "data:text/html;charset=UTF-8,",
            "DATA:TEXT/HTML;",
        ] {
            // Stop immediately at the media type boundary, not after scanning
            // the entire data URI, parameters, or body.
            let boundary = prefix.find([',', ';']).unwrap();
            let units = prefix[..=boundary]
                .encode_utf16()
                .chain(std::iter::from_fn(|| {
                    panic!("must never read HTML payload")
                }));
            assert_eq!(
                bounded_address(units, 8192).as_deref(),
                Some("data:text/html")
            );
        }
        let input = "data:text/html;base64,".to_owned() + &"A".repeat(100_000);
        assert_eq!(
            bounded_address(input.encode_utf16(), 8192).as_deref(),
            Some("data:text/html")
        );
    }

    #[test]
    fn exact_web_address_keeps_original_byte_limit() {
        let base = "https://fixture.invalid/";
        let max = format!("{base}{}", "x".repeat(8192 - base.len()));
        assert_eq!(
            bounded_address(max.encode_utf16(), 8192).as_deref(),
            Some(max.as_str())
        );
        let long = max.clone() + "x";
        assert_eq!(bounded_address(long.encode_utf16(), 8192), None);
        assert_eq!(bounded_address([0xd800], 8192), None);
        let unicode = "https://fixture.invalid/я🌙";
        assert_eq!(
            bounded_address(unicode.encode_utf16(), unicode.len()).as_deref(),
            Some(unicode)
        );
        assert_eq!(
            bounded_address(unicode.encode_utf16(), unicode.len() - 1),
            None
        );
    }

    #[test]
    fn unknown_and_other_sources_are_not_invented_as_html_or_web() {
        for source in [
            "",
            "about:blank",
            "data:text/htm",
            "data:text/htmlx",
            "literust://history?x=1",
            "data:image/png,123",
            "https://fixture.invalid/",
            "d",
        ] {
            assert_eq!(
                bounded_address(source.encode_utf16(), 8192).as_deref(),
                Some(source)
            );
        }
        let overlong = "data:text/htmlx,".to_owned() + &"a".repeat(8192);
        assert_eq!(bounded_address(overlong.encode_utf16(), 8192), None);
    }

    #[test]
    fn empty_successful_source_retains_native_identity_but_is_not_a_web_url() {
        let e = completion(19, true, || Some(String::new()), || None)
            .expect("available ID and empty native source must reach owning runtime");
        assert_eq!(
            (e.id, e.success, e.source.as_str(), e.title.as_str()),
            (19, true, "", "")
        );
        assert!(completion(19, true, || None, || panic!("failed getter")).is_none());
    }

    #[test]
    fn missing_optional_title_does_not_invent_one() {
        let e = completion(
            17,
            true,
            || Some("https://fixture.invalid/".into()),
            || None,
        )
        .unwrap();
        assert_eq!(e.title, "");
    }

    #[test]
    fn native_strings_require_exact_bounded_unicode() {
        assert_eq!(
            bounded_utf16("я🌙".encode_utf16(), 6).as_deref(),
            Some("я🌙")
        );
        assert!(bounded_utf16("я🌙".encode_utf16(), 5).is_none());
        assert!(bounded_utf16([0xd800], 8).is_none());
        let input = (0..=3)
            .map(|_| u16::from(b'A'))
            .chain(std::iter::from_fn(|| panic!("unbounded read")));
        assert!(bounded_utf16(input, 3).is_none());
    }
}
