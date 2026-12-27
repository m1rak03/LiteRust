//! Native read-only PDF view. A user-selected, bounded local file is copied
//! into memory once; WebView2 receives it only from an exact synthetic HTTPS
//! resource. No file URLs, folder mapping, host objects, or privileged IPC.
use std::{
    cell::Cell,
    fs::{self, OpenOptions},
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    rc::Rc,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, DownloadStartingEventHandler,
    LaunchingExternalUriSchemeEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler, ProcessFailedEventHandler,
    WebResourceRequestedEventHandler,
};
use windows::{
    core::{w, Error, Interface, BOOL, HRESULT, HSTRING, PWSTR},
    Win32::{
        System::Com::IStream,
        UI::{Input::KeyboardAndMouse::GetKeyState, Shell::SHCreateMemStream},
    },
};
use wry::{
    NewWindowResponse, PermissionResponse, Rect, WebContext, WebView, WebViewBuilder,
    WebViewExtWindows,
};

pub(super) const MAX_PDF_BYTES: usize = 16 * 1024 * 1024;
// Bound repeated requests for the same bytes, including a hostile document
// trying to reload itself. No partial stream is ever served as a full PDF.
const MAX_RESPONSES: u32 = 8;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x00200000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReaderStatus {
    Loading,
    // Navigation succeeded for the expected response, not a guarantee that
    // the viewer rendered every page. Actual rendering needs native QA.
    Navigated,
    Failed,
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct ReaderStats {
    pub(super) served: u32,
    pub(super) blocked_resources: u32,
    pub(super) blocked_navigation: u32,
}

struct State {
    status: Cell<ReaderStatus>,
    navigation: Cell<Option<u64>>,
    stats: Cell<ReaderStats>,
    notify: Box<dyn Fn(ReaderStatus)>,
}

impl State {
    fn new(notify: impl Fn(ReaderStatus) + 'static) -> Self {
        Self {
            status: Cell::new(ReaderStatus::Loading),
            navigation: Cell::new(None),
            stats: Cell::new(ReaderStats::default()),
            notify: Box::new(notify),
        }
    }
    fn set_status(&self, value: ReaderStatus) {
        if self.status.replace(value) != value {
            (self.notify)(value);
        }
    }
    fn record(&self, f: impl FnOnce(&mut ReaderStats)) {
        let mut stats = self.stats.get();
        f(&mut stats);
        self.stats.set(stats);
    }
    fn blocked_navigation(&self) {
        self.record(|s| s.blocked_navigation = s.blocked_navigation.saturating_add(1));
    }
}

struct ProfileDir(PathBuf);

impl ProfileDir {
    fn create() -> io::Result<Self> {
        let parent = fs::canonicalize(std::env::temp_dir())?;
        local_drive(&parent)?;
        let path = parent.join(format!("LiteRust-Pdf-{}", nonce()?));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for ProfileDir {
    fn drop(&mut self) {
        // Drop the view first (field declaration order). The directory is
        // owned by this viewer only. Windows may still hold handles; do not
        // try to terminate any process or delete anything outside it.
        if fs::symlink_metadata(&self.0)
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
            && self.0.canonicalize().is_ok_and(|p| p == self.0)
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

pub(super) struct PdfReader {
    view: WebView,
    state: Rc<State>,
    // Fresh environment per viewer; normal browser/Office preview settings
    // stay untouched, including PDF toolbar and profile-level preferences.
    _profile: ProfileDir,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn native_error(message: &str) -> Error {
    Error::new(HRESULT(0x80004005u32 as i32), message)
}

fn nonce() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|_| io::Error::other("PDF nonce unavailable"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn local_drive(path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        || path.components().any(|c| {
            matches!(c, Component::ParentDir)
                || matches!(c, Component::Normal(s) if s.to_string_lossy().contains(':'))
        })
    {
        return Err(invalid("Select one ordinary local-drive PDF file"));
    }
    Ok(())
}

fn read_pdf(path: &Path) -> io::Result<Vec<u8>> {
    local_drive(path)?;
    if !path
        .extension()
        .and_then(|v| v.to_str())
        .is_some_and(|v| v.eq_ignore_ascii_case("pdf"))
    {
        return Err(invalid("Only PDF files can open in the local reader"));
    }
    let parent = fs::canonicalize(path.parent().ok_or_else(|| invalid("PDF parent missing"))?)?;
    local_drive(&parent)?;
    let path = parent.join(
        path.file_name()
            .ok_or_else(|| invalid("PDF filename missing"))?,
    );
    // Use a single opened handle and reject final-component reparse points
    // from that handle, not from a separate metadata/path lookup.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || metadata.len() > MAX_PDF_BYTES as u64
    {
        return Err(invalid("Expected a regular PDF up to 16 MiB"));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_PDF_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PDF_BYTES || !bytes.starts_with(b"%PDF-") {
        return Err(invalid("Not a bounded PDF file"));
    }
    Ok(bytes)
}

fn allowed_navigation(uri: &str, exact: &str) -> bool {
    // Same-document page/zoom anchors are permitted on the exact synthetic
    // document. Resource requests never receive authorization from a fragment.
    uri.split('#').next() == Some(exact)
}

fn full_response_headers(length: usize) -> HSTRING {
    HSTRING::from(format!(
        "Content-Type: application/pdf\r\nContent-Disposition: inline\r\nContent-Length: {length}\r\nAccept-Ranges: none\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n"
    ))
}

impl PdfReader {
    pub(super) fn open(
        window: &tao::window::Window,
        selected: &Path,
        bounds: Rect,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::open_with_callback(window, selected, bounds, |_| {})
    }

    pub(super) fn open_with_callback(
        window: &tao::window::Window,
        selected: &Path,
        bounds: Rect,
        on_status: impl Fn(ReaderStatus) + 'static,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let bytes = Rc::new(read_pdf(selected)?);
        let exact = format!("https://literust-pdf.invalid/{}/document.pdf", nonce()?);
        let directory = ProfileDir::create()?;
        let mut context = WebContext::new(Some(directory.0.clone()));
        // Deliberately create a blank view first. Mandatory native guards
        // and response handlers must be installed before document navigation.
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_visible(false)
            .with_focused(false)
            .with_incognito(true)
            .with_bounds(bounds)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .build_as_child(window)?;

        let state = Rc::new(State::new(on_status));
        unsafe {
            let core = view.webview();
            // These interface casts are mandatory. Older runtimes that
            // cannot enforce all-source-kind interception fail closed.
            let all_sources: ICoreWebView2_22 = core.cast()?;
            let external: ICoreWebView2_18 = core.cast()?;
            let downloads: ICoreWebView2_4 = core.cast()?;
            let profile: ICoreWebView2_13 = core.cast()?;
            let mut private = BOOL::default();
            profile.Profile()?.IsInPrivateModeEnabled(&mut private)?;
            if !private.as_bool() {
                return Err(native_error("Local PDF viewer is not private").into());
            }
            let base = core.Settings()?;
            base.SetAreHostObjectsAllowed(false)?;
            base.SetIsWebMessageEnabled(false)?;
            base.SetAreDevToolsEnabled(false)?;
            base.SetAreDefaultContextMenusEnabled(false)?;
            base.SetAreDefaultScriptDialogsEnabled(false)?;
            // Normal page scripts must not run. Native PDF reader support
            // under this setting is subject to actual runtime verification.
            base.SetIsScriptEnabled(false)?;
            let keys: ICoreWebView2Settings3 = base.cast()?;
            keys.SetAreBrowserAcceleratorKeysEnabled(false)?;
            let autofill: ICoreWebView2Settings4 = base.cast()?;
            autofill.SetIsPasswordAutosaveEnabled(false)?;
            autofill.SetIsGeneralAutofillEnabled(false)?;
            let pdf: ICoreWebView2Settings7 = base.cast()?;
            pdf.SetHiddenPdfToolbarItems(
                COREWEBVIEW2_PDF_TOOLBAR_ITEMS_PRINT
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE_AS
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_FULL_SCREEN
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_MORE_SETTINGS,
            )?;

            // Browser accelerators and hidden buttons are not host commands.
            // Also suppress Ctrl+P/S/O and F12 on this dedicated reader.
            view.controller().add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut key = 0u32;
                        args.VirtualKey(&mut key)?;
                        let ctrl = GetKeyState(0x11) < 0;
                        if key == 0x7b || (ctrl && matches!(key, 0x50 | 0x53 | 0x4f)) {
                            args.SetHandled(true)?;
                        }
                    }
                    Ok(())
                })),
                &mut 0,
            )?;
            downloads.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                        args.SetHandled(true)?;
                    }
                    Ok(())
                })),
                &mut 0,
            )?;
            external.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut 0,
            )?;

            let target = exact.clone();
            let navigation_state = state.clone();
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        if allowed_navigation(&take_pwstr(uri), &target) {
                            let mut id = 0;
                            args.NavigationId(&mut id)?;
                            navigation_state.navigation.set(Some(id));
                            args.SetCancel(false)?;
                        } else {
                            navigation_state.blocked_navigation();
                        }
                    }
                    Ok(())
                })),
                &mut 0,
            )?;
            let target = exact.clone();
            let frame_state = state.clone();
            core.add_FrameNavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        let uri = take_pwstr(uri);
                        // Do not open arbitrary extensions or remote frames.
                        // The native viewer may create its own empty frame.
                        if uri == "about:blank" || allowed_navigation(&uri, &target) {
                            args.SetCancel(false)?;
                        } else {
                            frame_state.blocked_navigation();
                        }
                    }
                    Ok(())
                })),
                &mut 0,
            )?;

            let environment = view.environment();
            let blocked = environment.CreateWebResourceResponse(
                None::<&IStream>,
                403,
                w!("Blocked"),
                w!("Content-Length: 0\r\nCache-Control: no-store\r\n"),
            )?;
            let target = exact.clone();
            let response_state = state.clone();
            let response_headers = full_response_headers(bytes.len());
            core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
                    let Some(args) = args else {
                        return Ok(());
                    };
                    // First establish a denial. If later parsing or stream
                    // creation fails, the request keeps this blocked response.
                    if let Err(error) = args.SetResponse(&blocked) {
                        response_state.set_status(ReaderStatus::Failed);
                        if let Some(sender) = sender {
                            let _ = sender.Stop();
                        }
                        return Err(error);
                    }
                    let request = args.Request()?;
                    let mut uri = PWSTR::null();
                    request.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    let mut method = PWSTR::null();
                    request.Method(&mut method)?;
                    let method = take_pwstr(method);
                    if uri != target
                        || method != "GET"
                        || response_state.stats.get().served >= MAX_RESPONSES
                    {
                        response_state.record(|s| {
                            s.blocked_resources = s.blocked_resources.saturating_add(1)
                        });
                        return Ok(());
                    }
                    // A server may ignore ranges and return the entire file.
                    // Explicitly advertise that choice. No disk path is ever
                    // computed from a request. SHCreateMemStream copies the
                    // bounded immutable snapshot into the response stream.
                    let stream = SHCreateMemStream(Some(bytes.as_slice()))
                        .ok_or_else(|| native_error("PDF response stream unavailable"))?;
                    let response = environment.CreateWebResourceResponse(
                        &stream,
                        200,
                        w!("OK"),
                        &response_headers,
                    )?;
                    args.SetResponse(&response)?;
                    response_state.record(|s| s.served = s.served.saturating_add(1));
                    Ok(())
                })),
                &mut 0,
            )?;
            all_sources.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;

            let target = exact.clone();
            let completion = state.clone();
            core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                    let (Some(sender), Some(args)) = (sender, args) else {
                        return Ok(());
                    };
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    if completion.navigation.get() != Some(id) {
                        return Ok(());
                    }
                    let mut success = BOOL::default();
                    let mut source = PWSTR::null();
                    args.IsSuccess(&mut success)?;
                    sender.Source(&mut source)?;
                    let source = take_pwstr(source);
                    if success.as_bool()
                        && completion.status.get() != ReaderStatus::Failed
                        && allowed_navigation(&source, &target)
                        && completion.stats.get().served > 0
                    {
                        completion.set_status(ReaderStatus::Navigated);
                    } else {
                        completion.set_status(ReaderStatus::Failed);
                    }
                    Ok(())
                })),
                &mut 0,
            )?;
            let crash = state.clone();
            core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                    crash.set_status(ReaderStatus::Failed);
                    Ok(())
                })),
                &mut 0,
            )?;
            core.Navigate(&HSTRING::from(exact))?;
        }
        Ok(Self {
            view,
            state,
            _profile: directory,
        })
    }

    pub(super) fn view(&self) -> &WebView {
        &self.view
    }
    pub(super) fn status(&self) -> ReaderStatus {
        self.state.status.get()
    }
    pub(super) fn stats(&self) -> ReaderStats {
        self.state.stats.get()
    }
    pub(super) fn set_visible(&self, visible: bool) -> wry::Result<()> {
        self.view.set_visible(visible)
    }
    pub(super) fn set_bounds(&self, bounds: Rect) -> wry::Result<()> {
        self.view.set_bounds(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_pdf_document_navigation_is_allowed() {
        let target = "https://literust-pdf.invalid/example/document.pdf";
        assert!(allowed_navigation(target, target));
        assert!(allowed_navigation(&format!("{target}#page=2"), target));
        assert!(!allowed_navigation(
            "https://literust-pdf.invalid/other.pdf",
            target
        ));
        assert!(!allowed_navigation("file:///C:/fixture.pdf", target));
        assert!(!allowed_navigation("https://example.invalid/", target));
        assert!(!allowed_navigation(&format!("{target}?other=1"), target));
    }
}
