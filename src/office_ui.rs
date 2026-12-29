//! Native owner-selected Office file and print bridge.
//! Only the application toolbar can issue these commands. Ordinary web pages
//! retain their existing print target and never receive Office document data.
use super::{storage, Browser};
#[cfg(windows)]
use super::{
    windows_platform, AppEvent, NewWindowResponse, PageLoadEvent, Paper, PdfLayout,
    PermissionResponse, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};
use literust_browser::office_document::{
    BlockKind, OfficeBlock, OfficeDocument, OfficeRevision, OfficeSession,
};
use serde_json::{json, Value};
#[cfg(windows)]
use std::{cell::Cell, rc::Rc};
use std::{io, path::PathBuf};

#[derive(Default)]
pub(super) struct State {
    session: Option<OfficeSession>,
    path: Option<PathBuf>,
    dirty: bool,
    sheet_dirty: bool,
    clean_preview: bool,
    pending: Option<u32>,
    dialog_open: bool,
    close_probe: Option<(Option<u64>, Option<u64>)>,
    capture_request: Option<u64>,
    close_allow: Option<Option<u64>>,
    export: Option<literust_browser::office_export::ExportTransfer>,
    #[cfg(windows)]
    reader: Option<super::office_pdf_reader::PdfReader>,
    #[cfg(windows)]
    reader_id: Option<u64>,
    #[cfg(windows)]
    preview: Option<Preview>,
}

#[cfg(windows)]
struct Preview {
    // Dedicated, inert view. Never use the ordinary page's active tab or toolbar.
    view: WebView,
    revision: OfficeRevision,
    request: u32,
    ready: bool,
    layout: literust_browser::office_print::PrintLayout,
    busy: Rc<Cell<bool>>,
}

impl State {
    pub(super) fn pdf_reader_open(&self) -> bool {
        #[cfg(windows)]
        {
            self.reader.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    pub(super) fn blocked(&self) -> bool {
        self.dirty
            || self.sheet_dirty
            || self.clean_preview
            || self.pending.is_some()
            || self.dialog_open
            || self.print_busy()
    }
    pub(super) fn print_busy(&self) -> bool {
        #[cfg(windows)]
        {
            self.preview.as_ref().is_some_and(|p| p.busy.get())
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    pub(super) fn has_session(&self) -> bool {
        self.session.is_some()
    }
    pub(super) fn take_close_allow(&mut self, tab: Option<u64>) -> bool {
        if self.close_allow == Some(tab) {
            self.close_allow = None;
            true
        } else {
            false
        }
    }
    pub(super) fn cancel_window_close_probe(&mut self) -> bool {
        if self.close_probe.is_some_and(|(tab, _)| tab.is_none()) {
            self.close_probe = None;
            true
        } else {
            false
        }
    }
    pub(super) fn draft_count(&self) -> u8 {
        u8::from(self.dirty) + u8::from(self.sheet_dirty)
    }
    pub(super) fn revision(&self) -> Option<OfficeRevision> {
        self.session.as_ref().map(OfficeSession::revision)
    }
    fn current(&self, expected: &OfficeRevision) -> bool {
        self.revision().as_ref() == Some(expected)
    }
    fn make_blank() -> io::Result<OfficeSession> {
        OfficeSession::new(OfficeDocument {
            title: String::new(),
            blocks: vec![OfficeBlock::text(BlockKind::Paragraph, Vec::new())],
        })
    }
}

impl Browser {
    fn office_reply(&self, request: u32, ok: bool, document: bool, status: Option<&str>) {
        let value: Value = json!({"request":request,"ok":ok,"revision":self.office.revision(),
            "document":if document { self.office.session.as_ref().map(OfficeSession::document) } else {None},
            "status":status});
        // Serialize bare data into a JS expression, never a document template or an HTML string.
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.officeReply?.({value});"));
    }
    fn office_begin(&mut self, request: u32) -> bool {
        if self.office.pending.is_some() {
            return false;
        }
        self.office.pending = Some(request);
        true
    }
    pub(super) fn office_ack(
        &mut self,
        request: u32,
        session: Option<String>,
        dirty: bool,
        sheet_dirty: bool,
    ) {
        if self.office.pending == Some(request)
            && self.office.revision().map(|r| r.session) == session
        {
            self.office.pending = None;
            self.office.export = None;
            self.office.dirty = dirty;
            self.office.sheet_dirty = sheet_dirty;
        }
    }
    pub(super) fn office_dialog_closed(&mut self, expected: OfficeRevision) {
        if self.office.current(&expected) {
            self.office.dialog_open = false;
        }
    }
    pub(super) fn office_probe_close(&mut self, tab: Option<u64>) {
        let Some(revision) = self.office.revision() else {
            return;
        };
        if self.office.close_probe.is_some() {
            return;
        }
        let window_review = tab
            .is_none()
            .then(|| self.window_close_admitted())
            .flatten();
        self.office.close_probe = Some((tab, window_review));
        let proxy = self.proxy.clone();
        let session = revision.session;
        if self
            .toolbar
            .evaluate_script_with_callback("window.officePrepareClose?.() === true", move |value| {
                proxy.send_event(super::AppEvent::OfficeCloseChecked {
                    session: session.clone(),
                    tab,
                    window_review,
                    allowed: serde_json::from_str::<bool>(&value).unwrap_or(false),
                });
            })
            .is_err()
        {
            self.office.close_probe = None;
        }
    }
    pub(super) fn office_close_checked(
        &mut self,
        session: String,
        tab: Option<u64>,
        window_review: Option<u64>,
        allowed: bool,
    ) {
        if self.office.close_probe != Some((tab, window_review))
            || !self.office.revision().is_some_and(|r| r.session == session)
        {
            return;
        }
        self.office.close_probe = None;
        if tab.is_none()
            && (window_review.is_none() || window_review != self.window_close_admitted())
        {
            let _ = self.toolbar.evaluate_script("window.officeUnfreeze?.();");
            return;
        }
        if !allowed || self.office.blocked() {
            if tab.is_none() {
                self.window_close_dismiss();
            }
            let _ = self.toolbar.evaluate_script("window.officeUnfreeze?.();");
            self.notice(self.ui_language.pick(
                "Сохраните или отмените правки в офисном центре перед закрытием.",
                "Save or discard Office edits before closing.",
            ));
            return;
        }
        self.office.close_allow = Some(tab);
        if let Some(id) = tab {
            if let Some(index) = self.data.tabs.iter().position(|t| t.id == id) {
                self.handle(super::UiCommand::CloseTab {
                    index,
                    tab_id: Some(id),
                });
            } else {
                self.office.close_allow = None;
                let _ = self.toolbar.evaluate_script("window.officeUnfreeze?.();");
            }
        } else {
            self.close_requested = true;
        }
    }
    pub(super) fn office_reset(&mut self) {
        self.office = State::default();
        let _ = self.toolbar.evaluate_script("window.officeReset?.();");
    }
    fn office_access(&self) -> bool {
        !self.private_mode && self.current_url() == storage::OFFICE
    }
    pub(super) fn office_load(&mut self, request: u32) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access() {
            self.office_reply(request, false, false, None);
            return;
        }
        if self.office.session.is_none() {
            self.office.session = State::make_blank().ok();
        }
        self.office_reply(request, self.office.session.is_some(), true, None);
    }
    pub(super) fn office_dirty(&mut self, session: String, dirty: bool) {
        if self.office.revision().is_some_and(|r| r.session == session)
            && (dirty || self.office.pending.is_none())
        {
            self.office.dirty = dirty;
        }
    }
    pub(super) fn office_sheet_dirty(&mut self, session: String, dirty: bool) {
        if self.office.revision().is_some_and(|r| r.session == session)
            && (dirty || self.office.pending.is_none())
        {
            self.office.sheet_dirty = dirty;
        }
    }
    pub(super) fn office_change(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        discard: bool,
        open: bool,
    ) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access()
            || !self.office.current(&expected)
            || self.office.clean_preview
            || self.office.dialog_open
            || self.office.print_busy()
            || (self.office.dirty && !discard)
        {
            self.office_reply(request, false, false, None);
            return;
        }
        let result: io::Result<Option<(OfficeSession, Option<PathBuf>)>> = if open {
            #[cfg(windows)]
            {
                windows_platform::choose_office_document(&self.toolbar, false)
                    .map_err(io::Error::other)
                    .and_then(|chosen| {
                        chosen
                            .map(|path| {
                                OfficeSession::open(&path).map(|session| (session, Some(path)))
                            })
                            .transpose()
                    })
            }
            #[cfg(not(windows))]
            {
                Ok(None)
            }
        } else {
            State::make_blank().map(|session| Some((session, None)))
        };
        if let Ok(Some((session, path))) = result {
            self.office.session = Some(session);
            self.office.path = path;
            self.office.dirty = false;
            #[cfg(windows)]
            {
                self.office.preview = None;
            }
            self.office_reply(request, true, true, None);
        } else {
            self.office_reply(request, false, false, None);
        }
    }
    pub(super) fn office_save(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        document: OfficeDocument,
        save_as: bool,
    ) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access()
            || !self.office.current(&expected)
            || self.office.clean_preview
            || self.office.dialog_open
            || self.office.print_busy()
        {
            self.office_reply(request, false, false, None);
            return;
        }
        // Select the destination first. Cancelling changes neither path nor stored document.
        #[cfg(windows)]
        let selected = if save_as {
            None
        } else {
            self.office.path.clone()
        }
        .or_else(|| {
            windows_platform::choose_office_document(&self.toolbar, true)
                .ok()
                .flatten()
        });
        #[cfg(not(windows))]
        let selected: Option<PathBuf> = {
            let _ = save_as;
            None
        };
        let Some(path) = selected else {
            self.office_reply(request, false, false, None);
            return;
        };
        let result = self
            .office
            .session
            .as_mut()
            .ok_or_else(|| io::Error::other("No Office session"))
            .and_then(|session| {
                let revision = session.replace(&expected, document)?;
                session.save_as(&path, &revision)
            });
        if result.is_ok() {
            self.office.path = Some(path);
            // UI must acknowledge the exact saved snapshot; a later edit can still be dirty.
        }
        // A failed write may still have advanced the in-memory revision. Always
        // return it; the editor keeps its unsaved draft until an exact successful acknowledgement.
        let conflict = result.as_ref().err().is_some_and(|err| {
            err.kind() == io::ErrorKind::AlreadyExists || err.kind() == io::ErrorKind::InvalidData
        });
        self.office_reply(
            request,
            result.is_ok(),
            false,
            if conflict {
                Some("choose_new_name")
            } else {
                None
            },
        );
    }
    pub(super) fn office_capture_selection(&mut self) {
        if self.private_mode
            || self.panel.as_deref() != Some("tools")
            || self.office.pending.is_some()
            || self.office.dialog_open
            || self.office.print_busy()
            || self.office.pdf_reader_open()
        {
            self.notice(self.ui_language.pick(
                "Откройте обычную страницу и завершите операции в офисном центре.",
                "Open an ordinary page and finish pending Office operations.",
            ));
            return;
        }
        let Some(document) = self.translation_document() else {
            self.notice(self.ui_language.pick(
                "Выделите фрагмент на открытой странице.",
                "Select text on an open page.",
            ));
            return;
        };
        let url = self.current_url().to_owned();
        let request = super::next_print_window_instance();
        self.office.capture_request = Some(request);
        let proxy = self.proxy.clone();
        let now = super::unix_seconds();
        let script = r"(()=>{const s=window.getSelection()?.toString()||'';return s.length<=2048 ? s : null;})()";
        if self.pages[&document.tab]
            .view
            .evaluate_script_with_callback(script, move |json| {
                let evidence = literust_browser::office_capture::Evidence::from_selection_json(
                    &json, &url, now,
                );
                proxy.send_event(super::AppEvent::OfficeSelectionCaptured {
                    request,
                    document,
                    evidence,
                });
            })
            .is_err()
        {
            self.office.capture_request = None;
        }
    }
    pub(super) fn office_selection_captured(
        &mut self,
        request: u64,
        document: super::TranslationDocument,
        evidence: Option<literust_browser::office_capture::Evidence>,
    ) {
        if self.office.capture_request != Some(request) {
            return;
        }
        self.office.capture_request = None;
        if self.private_mode
            || self.panel.as_deref() != Some("tools")
            || self.translation_document() != Some(document)
            || self.office.pending.is_some()
            || self.office.pdf_reader_open()
        {
            return;
        }
        let Some(evidence) = evidence.filter(|e| e.url == self.current_url()) else {
            self.notice(self.ui_language.pick(
                "Фрагмент или адрес пустой либо слишком большой. Ничего не добавлено.",
                "The selection or source is empty or too large. Nothing was added.",
            ));
            return;
        };
        self.open_service(storage::OFFICE);
        if self.office_access() {
            let payload = literust_browser::home::script_json(&evidence);
            let _ = self
                .toolbar
                .evaluate_script(&format!("window.officeEvidenceQueue?.({payload});"));
        }
    }

    pub(super) fn office_pdf_open(&mut self, request: u32, expected: OfficeRevision) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access()
            || !self.office.current(&expected)
            || self.office.pdf_reader_open()
            || self.office.dialog_open
            || self.office.print_busy()
        {
            self.office_reply(request, false, false, None);
            return;
        }
        #[cfg(windows)]
        {
            let Ok(Some(path)) = windows_platform::choose_office_pdf(&self.toolbar) else {
                self.office_reply(request, false, false, None);
                return;
            };
            let id = super::next_print_window_instance();
            let proxy = self.proxy.clone();
            let result = super::office_pdf_reader::PdfReader::open_with_callback(
                &self.window,
                &path,
                self.office_reader_bounds(),
                move |status| {
                    proxy.send_event(AppEvent::OfficePdfReaderStatus { id, status });
                },
            );
            match result {
                Ok(reader) => {
                    self.office.reader = Some(reader);
                    self.office.reader_id = Some(id);
                    self.office_reply(request, true, false, Some("reader_loading"));
                    self.sync_office_reader();
                    self.resize();
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(20));
                        proxy.send_event(AppEvent::OfficePdfReaderTimeout { id });
                    });
                }
                Err(_) => self.office_reply(request, false, false, None),
            }
        }
        #[cfg(not(windows))]
        self.office_reply(request, false, false, None);
    }
    pub(super) fn office_pdf_close(&mut self) {
        if !self.office_access() {
            return;
        }
        #[cfg(windows)]
        {
            self.office.reader = None;
            self.office.reader_id = None;
            self.sync_office_reader();
            self.resize();
        }
    }
    #[cfg(windows)]
    fn office_reader_bounds(&self) -> wry::Rect {
        let scale = self.window.scale_factor();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        let inset = self.frame_inset();
        let top = self.content_top() + if size.width < 460. { 155. } else { 112. };
        super::physical_rect(
            inset,
            top,
            (size.width - 2. * inset).max(1.),
            (size.height - top - inset).max(1.),
            scale,
        )
    }
    #[cfg(windows)]
    fn sync_office_reader(&self) {
        use super::office_pdf_reader::ReaderStatus;
        let (open, status) = match self.office.reader.as_ref() {
            Some(reader) => (
                true,
                match reader.status() {
                    ReaderStatus::Loading => "loading",
                    ReaderStatus::Navigated => "navigated",
                    ReaderStatus::Failed => "failed",
                },
            ),
            None => (false, "loading"),
        };
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.officeReaderUpdate?.({open},'{status}');"));
    }
    #[cfg(windows)]
    pub(super) fn office_reader_resize(&self) {
        if let Some(reader) = self.office.reader.as_ref() {
            let visible = self.current_url() == storage::OFFICE
                && self.appearance_open
                && reader.status() == super::office_pdf_reader::ReaderStatus::Navigated;
            let _ = reader.set_visible(visible);
            if visible {
                let _ = reader.set_bounds(self.office_reader_bounds());
                let _ = windows_platform::raise(reader.view());
            }
        }
    }
    #[cfg(windows)]
    pub(super) fn office_reader_status(
        &mut self,
        id: u64,
        status: super::office_pdf_reader::ReaderStatus,
    ) {
        if self.office.reader_id != Some(id) {
            return;
        }
        if self
            .office
            .reader
            .as_ref()
            .is_some_and(|reader| reader.status() == status)
        {
            self.sync_office_reader();
            self.resize();
        }
    }
    #[cfg(windows)]
    pub(super) fn office_reader_timeout(&mut self, id: u64) {
        if self.office.reader_id == Some(id)
            && self.office.reader.as_ref().is_some_and(|reader| {
                reader.status() == super::office_pdf_reader::ReaderStatus::Loading
            })
        {
            self.office.reader = None;
            self.office.reader_id = None;
            self.sync_office_reader();
            self.resize();
            self.notice(self.ui_language.pick(
                "Не удалось загрузить локальный PDF.",
                "Unable to load the local PDF.",
            ));
        }
    }

    pub(super) fn office_import_document(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        document: OfficeDocument,
        discard: bool,
    ) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access()
            || !self.office.current(&expected)
            || self.office.clean_preview
            || self.office.dialog_open
            || self.office.print_busy()
            || (self.office.dirty && !discard)
        {
            self.office_reply(request, false, false, None);
            return;
        }
        let Ok(session) = OfficeSession::new(document) else {
            self.office_reply(request, false, false, None);
            return;
        };
        self.office.session = Some(session);
        self.office.path = None;
        self.office.dirty = true;
        #[cfg(windows)]
        {
            self.office.preview = None;
        }
        self.office_reply(request, true, true, None);
    }

    pub(super) fn office_clean_preview(&mut self, session: String, open: bool) {
        if self.office.revision().is_some_and(|r| r.session == session) {
            self.office.clean_preview = open;
        }
    }
    pub(super) fn office_clean_export(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        text: String,
    ) {
        self.office_clean_export_impl(request, expected, text, None);
    }

    /// The disposable Browser self-test substitutes only the picker destination.
    /// No public UI command accepts a path.
    #[cfg(windows)]
    pub(super) fn office_clean_fixture_export(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        text: String,
        path: PathBuf,
    ) {
        self.office_clean_export_impl(request, expected, text, Some(path));
    }

    fn office_clean_export_impl(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        text: String,
        fixture_path: Option<PathBuf>,
    ) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access()
            || !self.office.current(&expected)
            || !self.office.clean_preview
            || self.office.pdf_reader_open()
            || self.office.dialog_open
            || self.office.print_busy()
            || text.len() > literust_browser::office_clean_export::MAX_CLEAN_TEXT_BYTES
            || text.contains('\0')
        {
            self.office_reply(request, false, false, None);
            return;
        }
        #[cfg(windows)]
        let result = fixture_path
            .or_else(|| {
                windows_platform::choose_office_clean_text(&self.toolbar)
                    .ok()
                    .flatten()
            })
            .map(|path| literust_browser::office_clean_export::save_text_copy(&text, &path));
        #[cfg(not(windows))]
        let result: Option<io::Result<()>> = {
            let _ = fixture_path;
            None
        };
        let ok = result.as_ref().is_some_and(Result::is_ok);
        self.office_reply(
            request,
            ok,
            false,
            if ok {
                Some("clean_saved")
            } else if result.is_some_and(|r| r.is_err()) {
                Some("choose_new_name")
            } else {
                None
            },
        );
    }
    pub(super) fn office_export_begin(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        kind: literust_browser::office_export::ExportKind,
        total_bytes: usize,
    ) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access()
            || !self.office.current(&expected)
            || self.office.dialog_open
            || self.office.print_busy()
        {
            self.office_reply(request, false, false, None);
            return;
        }
        let Ok(transfer) = literust_browser::office_export::ExportTransfer::start(
            kind,
            expected.clone(),
            total_bytes,
        ) else {
            self.office_reply(request, false, false, None);
            return;
        };
        let ticket = transfer.ticket();
        self.office.export = Some(transfer);
        let value = json!({"request":request,"ok":true,"revision":expected,"ticket":ticket});
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.officeReply?.({value});"));
    }
    pub(super) fn office_export_chunk(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        id: String,
        index: u32,
        encoded: String,
    ) {
        if self.office.pending != Some(request) {
            return;
        }
        if !self.office_access() || !self.office.current(&expected) {
            self.office.export = None;
            self.office_reply(request, false, false, None);
            return;
        }
        let Some(transfer) = self.office.export.as_mut() else {
            self.office_reply(request, false, false, None);
            return;
        };
        match transfer.append(&id, &expected, index, &encoded) {
            Ok(complete) => {
                let value =
                    json!({"request":request,"id":id,"index":index,"ok":true,"complete":complete});
                let _ = self
                    .toolbar
                    .evaluate_script(&format!("window.officeExportChunkReply?.({value});"));
            }
            Err(_) => {
                self.office.export = None;
                self.office_reply(request, false, false, None);
            }
        }
    }
    pub(super) fn office_export_cancel(&mut self, request: u32, expected: OfficeRevision) {
        if self.office.pending == Some(request) && self.office.current(&expected) {
            self.office.export = None;
            self.office_reply(request, false, false, None);
        }
    }
    pub(super) fn office_export_finish(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        id: String,
    ) {
        if self.office.pending != Some(request) {
            return;
        }
        let Some(transfer) = self.office.export.take() else {
            self.office_reply(request, false, false, None);
            return;
        };
        if !self.office_access() || !self.office.current(&expected) {
            self.office_reply(request, false, false, None);
            return;
        }
        let Ok(kind) = transfer.ready(&id, &expected) else {
            self.office_reply(request, false, false, None);
            return;
        };
        #[cfg(windows)]
        let result = windows_platform::choose_office_export(&self.toolbar, kind)
            .ok()
            .flatten()
            .map(|path| transfer.save(&id, &expected, &path));
        #[cfg(not(windows))]
        let result: Option<io::Result<()>> = {
            let _ = kind;
            None
        };
        let ok = result.as_ref().is_some_and(Result::is_ok);
        self.office_reply(
            request,
            ok,
            false,
            if ok {
                Some("export_saved")
            } else if result.is_some_and(|r| r.is_err()) {
                Some("choose_new_name")
            } else {
                None
            },
        );
    }
    pub(super) fn office_sheet_save(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        sheet: literust_browser::office_sheet::Sheet,
    ) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access()
            || !self.office.current(&expected)
            || self.office.dialog_open
            || self.office.print_busy()
            || sheet.validate().is_err()
        {
            self.office_reply(request, false, false, None);
            return;
        }
        #[cfg(windows)]
        let result = windows_platform::choose_office_sheet(&self.toolbar)
            .ok()
            .flatten()
            .map(|path| sheet.save_copy(&path));
        #[cfg(not(windows))]
        let result: Option<io::Result<()>> = None;
        self.office_reply(
            request,
            result.as_ref().is_some_and(Result::is_ok),
            false,
            if result.is_some_and(|r| r.is_err()) {
                Some("choose_new_name")
            } else {
                None
            },
        );
    }
    pub(super) fn office_prepare(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        document: OfficeDocument,
        layout: literust_browser::office_print::PrintLayout,
    ) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access()
            || !self.office.current(&expected)
            || self.office.clean_preview
            || self.office.dialog_open
            || self.office.print_busy()
            || layout.validate().is_err()
        {
            self.office_reply(request, false, false, None);
            return;
        }
        let Some(session) = self.office.session.as_mut() else {
            self.office_reply(request, false, false, None);
            return;
        };
        let Ok(revision) = session.replace(&expected, document) else {
            self.office_reply(request, false, false, None);
            return;
        };
        #[cfg(windows)]
        {
            let Ok(mut html) = literust_browser::office_print::preview(session.document(), layout)
            else {
                self.office_reply(request, false, false, None);
                return;
            };
            // This literal marker is generated from the native session ID, never
            // from document text. Verify the loaded view before permitting output.
            let marker = format!("{}:{}:{}", revision.session, revision.sequence, request);
            html = html.replacen(
                "<main>",
                &format!(
                    "<main data-office-preview=\"{}\">",
                    storage::escape_html(&marker)
                ),
                1,
            );
            // NavigateToString has a finite native size limit; never truncate.
            if html.len() > 1_800_000 {
                self.office_reply(request, false, false, None);
                return;
            }
            let proxy = self.proxy.clone();
            let event_revision = revision.clone();
            let allowed = Cell::new(true);
            let builder = WebViewBuilder::new().with_environment(self.toolbar.environment());
            let result = super::routed_builder(builder, self.vpn_port)
                .with_visible(false)
                .with_focused(false)
                .with_incognito(true)
                .with_bounds(super::rect(0.0, 0.0, 800.0, 1100.0))
                .with_permission_handler(|_| PermissionResponse::Deny)
                .with_navigation_handler(move |url| {
                    allowed.replace(false)
                        && (url == "about:blank"
                            || url.is_empty()
                            || url.starts_with("data:text/html"))
                })
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_on_page_load_handler(move |event, _| {
                    if matches!(event, PageLoadEvent::Finished) {
                        proxy.send_event(AppEvent::OfficePreviewReady {
                            request,
                            revision: event_revision.clone(),
                        });
                    }
                })
                .with_html(html)
                .build_as_child(&self.window);
            match result {
                Ok(view) => {
                    let timeout_proxy = self.proxy.clone();
                    let timeout_revision = revision.clone();
                    self.office.preview = Some(Preview {
                        view,
                        revision,
                        request,
                        ready: false,
                        layout,
                        busy: Rc::new(Cell::new(false)),
                    });
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(15));
                        timeout_proxy.send_event(AppEvent::OfficePreviewTimeout {
                            request,
                            revision: timeout_revision,
                        });
                    });
                }
                Err(_) => self.office_reply(request, false, false, None),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = revision;
            self.office_reply(request, false, false, None);
        }
    }
    #[cfg(windows)]
    pub(super) fn office_preview_ready(&mut self, request: u32, revision: OfficeRevision) {
        if !self.office.current(&revision) {
            return;
        }
        if let Some(preview) = self
            .office
            .preview
            .as_ref()
            .filter(|p| p.request == request && p.revision == revision && !p.ready)
        {
            let marker = format!("{}:{}:{}", revision.session, revision.sequence, request);
            let proxy = self.proxy.clone();
            // The preview is a dedicated view with no page IPC/navigation. Its
            // DOM marker must be from this specific native snapshot, not an
            // initial blank document or previous preview.
            let _=preview.view.evaluate_script_with_callback(
                "Array.from(document.images).every(img=>img.complete && img.naturalWidth>0 && img.naturalHeight>0) ? (document.querySelector('main[data-office-preview]')?.getAttribute('data-office-preview') || null) : null",
                move |json| {
                    let matched=serde_json::from_str::<String>(&json).is_ok_and(|value|value==marker);
                    if matched {proxy.send_event(AppEvent::OfficePreviewVerified{request,revision:revision.clone()});}
                });
        }
    }
    #[cfg(windows)]
    pub(super) fn office_preview_verified(&mut self, request: u32, revision: OfficeRevision) {
        if !self.office.current(&revision) {
            return;
        }
        if let Some(preview) = self
            .office
            .preview
            .as_mut()
            .filter(|p| p.request == request && p.revision == revision && !p.ready)
        {
            preview.ready = true;
            self.office_reply(request, true, false, None);
        }
    }
    #[cfg(windows)]
    pub(super) fn office_preview_timeout(&mut self, request: u32, revision: OfficeRevision) {
        if self
            .office
            .preview
            .as_ref()
            .is_some_and(|p| p.request == request && p.revision == revision && !p.ready)
        {
            self.office.preview = None;
            self.office_reply(request, false, false, None);
        }
    }
    pub(super) fn office_output(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        preview_request: u32,
        pdf: bool,
    ) {
        self.office_output_impl(request, expected, preview_request, pdf, None);
    }

    /// Called only from the explicit disposable Windows self-test entry point.
    /// No UiCommand accepts a path or can invoke these hooks.
    #[cfg(windows)]
    pub(super) fn office_fixture_set_path(&mut self, path: PathBuf) {
        assert!(self.office_access() && self.office.session.is_some() && !path.exists());
        self.office.path = Some(path);
    }

    #[cfg(windows)]
    pub(super) fn office_fixture_output(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        preview_request: u32,
        path: PathBuf,
    ) {
        self.office_output_impl(request, expected, preview_request, true, Some(path));
    }

    fn office_output_impl(
        &mut self,
        request: u32,
        expected: OfficeRevision,
        preview_request: u32,
        pdf: bool,
        fixture_path: Option<PathBuf>,
    ) {
        if !self.office_begin(request) {
            return;
        }
        if !self.office_access() || !self.office.current(&expected) {
            self.office_reply(request, false, false, None);
            return;
        }
        #[cfg(windows)]
        {
            let Some(preview) = self.office.preview.as_ref().filter(|p| {
                p.ready && p.revision == expected && p.request == preview_request && !p.busy.get()
            }) else {
                self.office_reply(request, false, false, None);
                return;
            };
            if pdf {
                let picked = match fixture_path {
                    Some(path) => Ok(Some(path)),
                    None => windows_platform::choose_pdf(&preview.view),
                };
                let Ok(Some(path)) = picked else {
                    self.office_reply(request, false, false, None);
                    return;
                };
                let options = windows_platform::PdfOptions {
                    header: "",
                    footer: "",
                    captions: false,
                    backgrounds: false,
                    layout: PdfLayout {
                        paper: match preview.layout.paper {
                            literust_browser::office_print::PrintPaper::A4 => Paper::A4,
                            literust_browser::office_print::PrintPaper::Letter => Paper::Letter,
                        },
                        landscape: preview.layout.orientation
                            == literust_browser::office_print::PrintOrientation::Landscape,
                        scale_percent: 100,
                        margin_mm: preview.layout.margins,
                    },
                };
                if windows_platform::office_print_pdf(
                    &preview.view,
                    path,
                    options,
                    preview.busy.clone(),
                    self.proxy.clone(),
                    request,
                )
                .is_err()
                {
                    self.office_reply(request, false, false, None);
                }
            } else {
                let ok = windows_platform::office_print_dialog(&preview.view).is_ok();
                if ok {
                    self.office.dialog_open = true;
                }
                self.office_reply(request, ok, false, if ok { Some("dialog") } else { None });
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (pdf, preview_request, fixture_path);
            self.office_reply(request, false, false, None);
        }
    }
    #[cfg(windows)]
    pub(super) fn office_pdf_finished(&self, request: u32, success: bool) {
        self.office_reply(
            request,
            success,
            false,
            if success { Some("pdf") } else { None },
        );
    }
}
