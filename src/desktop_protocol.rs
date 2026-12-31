//! Typed commands and events exchanged by the desktop UI and its native host.

use super::{history_mode_host, page_evidence_host, PdfLayout, TranslationDocument};
#[cfg(windows)]
use super::{
    history_runtime, link_origin_native, office_pdf_reader, split_heading_ui, webview_resources,
};
use literust_browser::{
    layout,
    local_profiles::{Catalog, ProfileDetails},
    notes, omnibox, split_view, storage, tab_groups, tab_resources, vpn, workspaces,
};
use serde::Deserialize;
use std::path::PathBuf;
use tao::window::WindowId;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(super) enum UiCommand {
    SaveHome {
        value: literust_browser::home::Dashboard,
    },
    SetSidebar {
        value: layout::Sidebar,
    },
    DockExpanded {
        open: bool,
        #[serde(default)]
        animate: bool,
        #[serde(default)]
        peek: bool,
    },
    ProfileCreate {
        name: String,
    },
    ProfileSwitch {
        id: String,
    },
    ProfileUpdate {
        id: String,
        name: String,
        avatar: String,
    },
    ProfileDelete {
        id: String,
    },
    ProfileRestore {
        id: String,
    },
    ProfilePurge {
        id: String,
    },
    ProfileDetails,
    ProfileBackup,
    WorkspaceCreate {
        name: String,
    },
    WorkspaceSwitch {
        id: workspaces::Id,
    },
    WorkspaceUpdate {
        id: workspaces::Id,
        name: String,
        display: workspaces::Display,
    },
    Shortcut {
        name: String,
    },
    SetShortcuts {
        value: literust_browser::shortcuts::Shortcuts,
    },
    ShortcutRecording {
        active: bool,
    },
    VpnScope {
        system: bool,
    },
    SetCustomIcon {
        target: String,
        value: String,
        #[serde(default)]
        rgba: String,
    },
    SetCustomization {
        value: storage::Customization,
    },
    SetBrowserSettings(storage::BrowserSettingsEdit),
    SetBackground {
        value: String,
    },
    SetSearchEngine {
        engine: literust_browser::navigation::SearchEngine,
    },
    Ready,
    WindowMinimize,
    WindowMaximize,
    WindowClose,
    WindowDrag,
    DockReady,
    ShowTools,
    PageEvidence {
        command: page_evidence_host::Command,
    },
    WorkItemsMutate {
        request: u64,
        mutation: literust_browser::work_center::WorkMutation,
    },
    WorkRemindersDismiss {
        ticket: u64,
    },
    WorkRemindersQuiet {
        ticket: u64,
        quiet: bool,
    },
    GoalEdit {
        request: u64,
        context_key: String,
        edit: literust_browser::goal_session::Edit,
    },
    WorkItemsOpen {
        id: u64,
        revision: u64,
        source_index: Option<usize>,
    },
    CheckpointMutate {
        request: u64,
        mutation: literust_browser::work_center::CheckpointMutation,
        context_key: String,
        preview_key: Option<String>,
    },
    CheckpointReturnTab {
        id: u64,
        tab_index: usize,
        context_key: String,
    },
    TabObservationRefresh {
        key: String,
    },
    CheckpointRefresh {
        key: String,
    },
    CheckpointObserve {
        id: u64,
        tab_index: usize,
        context_key: String,
    },
    CheckpointRestore {
        id: u64,
        context_key: String,
    },
    ShowOffice,
    OfficeCaptureSelection,
    OfficeLoad {
        request: u32,
    },
    OfficeDirty {
        session: String,
        dirty: bool,
    },
    OfficeSheetDirty {
        session: String,
        dirty: bool,
    },
    OfficeAck {
        request: u32,
        session: Option<String>,
        dirty: bool,
        sheet_dirty: bool,
    },
    OfficeDialogClosed {
        expected: literust_browser::office_document::OfficeRevision,
    },
    OfficeNew {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        discard: bool,
    },
    OfficeOpen {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        discard: bool,
    },
    OfficeSave {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        document: literust_browser::office_document::OfficeDocument,
        #[serde(default)]
        save_as: bool,
    },
    OfficePdfOpen {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
    },
    OfficePdfClose,
    OfficeImportDocument {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        document: literust_browser::office_document::OfficeDocument,
        discard: bool,
    },
    OfficeCleanPreview {
        session: String,
        open: bool,
    },
    OfficeCleanExport {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        text: String,
    },
    OfficeExportBegin {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        kind: literust_browser::office_export::ExportKind,
        total_bytes: usize,
    },
    OfficeExportChunk {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        id: String,
        index: u32,
        encoded: String,
    },
    OfficeExportFinish {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        id: String,
    },
    OfficeExportCancel {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
    },
    OfficeSheetSave {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        sheet: literust_browser::office_sheet::Sheet,
    },
    OfficePrepare {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        document: literust_browser::office_document::OfficeDocument,
        layout: literust_browser::office_print::PrintLayout,
    },
    OfficeOutput {
        request: u32,
        expected: literust_browser::office_document::OfficeRevision,
        preview_request: u32,
        pdf: bool,
    },
    DuplicateTab,
    ShowAccounts,
    SetAccountPrompt {
        always: bool,
    },
    OpenAccount {
        provider: String,
    },
    SetBackgroundStyle {
        value: storage::BackgroundStyle,
    },
    NoteCreate,
    NoteEdit {
        id: u64,
        edit: notes::Edit,
    },
    NoteLink {
        id: u64,
        attach: bool,
    },
    NoteRemove {
        id: u64,
    },
    SetHiddenTools {
        tools: Vec<String>,
    },
    TranslateSelection,
    TranslateOpen {
        language: storage::Language,
    },
    SavePage,
    PrintPage,
    PrintNative {
        source: String,
    },
    OpenCertificates,
    PrintPdf {
        source: String,
        header: String,
        footer: String,
        captions: bool,
        backgrounds: bool,
        #[serde(default)]
        layout: PdfLayout,
    },
    HomeSuggest {
        query: String,
        request: u32,
    },
    HomeSearch {
        query: String,
    },
    CancelHomeSuggest {
        request: u32,
    },
    SetOnlineSuggestions {
        enabled: bool,
    },
    Suggest {
        query: String,
        request: u32,
        workspace: workspaces::Id,
    },
    CancelSuggest {
        request: u32,
        workspace: workspaces::Id,
    },
    OmniboxPick {
        target: omnibox::Action,
        workspace: workspaces::Id,
        pane: Option<split_view::Pane>,
    },
    SuggestionPanel {
        rows: u8,
    },
    ShowSettings,
    DefaultBrowserSettings,
    ShowPasswords,
    ShowAbout,
    SavePalette {
        name: String,
        value: Option<storage::Palette>,
    },
    PasswordAutosave {
        enabled: bool,
    },
    ShowSecurity,
    ShowAppearance,
    ShowVpn,
    VpnProbe {
        active_server: usize,
    },
    SetDock {
        position: layout::DockPosition,
    },
    VpnImport {
        value: String,
        #[serde(default)]
        kind: vpn::ImportKind,
        #[serde(default)]
        active_server: Option<usize>,
    },
    VpnApply {
        #[serde(default)]
        system: bool,
        enabled: bool,
        selected: usize,
    },
    GoogleAccountExternal,
    Navigate {
        value: String,
    },
    Back,
    Forward,
    Reload,
    Home,
    NewTab,
    NewWindow,
    NextWindow,
    Split {
        operation: split_view::Operation,
    },
    TabGroup {
        operation: tab_groups::Operation,
    },
    MoveTab {
        source: u64,
        target: u64,
        after: bool,
    },
    SelectTab {
        index: usize,
        tab_id: Option<u64>,
    },
    CloseTab {
        index: usize,
        tab_id: Option<u64>,
    },
    WindowCloseDecision {
        window: String,
        serial: String,
        close: bool,
    },
    SmartCloseDecision {
        window: String,
        serial: String,
        close: bool,
    },
    ToggleBookmark,
    ShowBookmarks,
    ShowHistory,
    ShowDownloads,
    DownloadControl {
        id: u64,
        operation: storage::DownloadAction,
    },
    DownloadFolder {
        id: u64,
    },
    BookmarkUpdate(storage::BookmarkEdit),
    BookmarkRemove {
        url: String,
    },
    BookmarkFolder {
        previous: Option<String>,
        name: Option<String>,
    },
    ClearHistory,
    ExportBookmarks,
    ClearDownloadHistory,
    ImportBookmarks {
        html_base64: String,
    },
    ClearSiteData,
    OpenGooglePasswords,
    OpenYandexSecurity,
    OpenGoogleAccount,
    SetAppearance {
        design: u8,
        theme: u16,
        base_palette: Option<Box<storage::Palette>>,
        #[serde(default)]
        clear_base: bool,
        #[serde(default)]
        reset_colors: bool,
    },
    AppearancePanel {
        open: bool,
        #[serde(default)]
        name: Option<String>,
    },
    DiscardBackground,
    NewPrivateWindow,
    ToggleCosmeticFilter,
    ToggleNetworkBlocking,
    ToggleSiteAdblock,
    CycleMemoryMode,
    ToggleAutoDiscard,
    SetResourceMode {
        mode: tab_resources::Mode,
    },
    SampleResources,
    ReadDiagnostics {
        preview: bool,
    },
    ExportDiagnostics,
    SetBackgroundPolicy {
        policy: tab_resources::BackgroundPolicy,
    },
}

impl std::fmt::Debug for UiCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UiCommand(<redacted>)")
    }
}
#[derive(Debug)]
pub(super) enum AppEvent {
    CheckpointCopy(literust_browser::checkpoint_copy_protocol::Command),
    #[cfg(windows)]
    ExternalUrl(String),
    InitializePages,
    SuggestionsReady(Vec<String>),
    InternalCommand {
        tab_id: u64,
        generation: u64,
        navigation_serial: u64,
        command: UiCommand,
    },
    HistoryMode(history_mode_host::Request),
    HistoryVisit {
        tab_id: u64,
        generation: u64,
        workspace: workspaces::Id,
        navigation_serial: u64,
        token: u64,
        id: u64,
    },
    #[cfg(windows)]
    NativeHistoryStarted {
        tab_id: u64,
        generation: u64,
        serial: u64,
    },
    #[cfg(windows)]
    NativeHistoryGap {
        tab_id: u64,
        generation: u64,
        serial: u64,
    },
    #[cfg(windows)]
    ObservationInvalidated {
        tab_id: u64,
        generation: u64,
    },
    #[cfg(windows)]
    NativeHistoryTitle {
        tab_id: u64,
        generation: u64,
        update: history_runtime::TitleUpdate,
    },
    #[cfg(windows)]
    NativeHistoryFinished {
        tab_id: u64,
        generation: u64,
        event: history_runtime::Finished,
    },
    Ui(UiCommand),
    #[cfg(windows)]
    PencilCommand(literust_browser::pencil_adapter_state::Command),
    #[cfg(windows)]
    PencilEvent(literust_browser::pencil_adapter::Event),
    #[cfg(windows)]
    NativeLinkSelected(link_origin_native::Selected),
    #[cfg(windows)]
    ConfirmLinkGroup {
        preview: link_origin_native::Preview,
        title: String,
        color: tab_groups::Color,
    },
    #[cfg(windows)]
    HeadingCommand(literust_browser::split_heading_host::Command),
    #[cfg(windows)]
    HeadingReply(split_heading_ui::Reply),
    #[cfg(windows)]
    OfficePdfReaderStatus {
        id: u64,
        status: office_pdf_reader::ReaderStatus,
    },
    #[cfg(windows)]
    OfficePdfReaderTimeout {
        id: u64,
    },
    OfficeCloseChecked {
        window_review: Option<u64>,
        session: String,
        tab: Option<u64>,
        allowed: bool,
    },
    VpnImported {
        worker_id: u64,
        result: Result<Vec<vpn::Node>, &'static str>,
    },
    VpnProbed {
        worker_id: u64,
        result: Result<u128, &'static str>,
    },
    ProfilesScanned {
        revision: u64,
        result: std::io::Result<(Catalog, ProfileDetails)>,
    },
    #[cfg(windows)]
    LiveRevisitCdp(page_evidence_host::live_revisit::Reply),
    PageEvidenceCdp {
        nonce: u64,
        stage: page_evidence_host::Stage,
        response: page_evidence_host::Response,
    },
    OfficeSelectionCaptured {
        request: u64,
        document: TranslationDocument,
        evidence: Option<literust_browser::office_capture::Evidence>,
    },
    TranslationSelected {
        document: TranslationDocument,
        request: u64,
        text: Option<String>,
    },
    WindowCloseReading {
        serial: u64,
        site: literust_browser::window_close::Site,
        reading: literust_browser::window_close::Reading,
    },
    SmartCloseAssessed {
        ticket: literust_browser::smart_close::Ticket,
        form: literust_browser::smart_close::Form,
    },
    CheckpointRefreshAssessed {
        request: u64,
        clean: bool,
    },
    CheckpointScroll {
        ticket: literust_browser::checkpoint_scroll::Ticket,
        position: Option<[i32; 2]>,
    },
    ReleaseAssessed {
        request: u64,
        position: Option<[i32; 2]>,
    },
    #[cfg(windows)]
    PageAudioChanged {
        tab_id: u64,
        generation: u64,
    },
    #[cfg(windows)]
    ResourcesMeasured(webview_resources::Sample),
    #[cfg(windows)]
    SavePageFinished {
        saved: bool,
        cancelled: bool,
    },
    #[cfg(windows)]
    OfficePreviewReady {
        request: u32,
        revision: literust_browser::office_document::OfficeRevision,
    },
    #[cfg(windows)]
    OfficePreviewVerified {
        request: u32,
        revision: literust_browser::office_document::OfficeRevision,
    },
    #[cfg(windows)]
    OfficePreviewTimeout {
        request: u32,
        revision: literust_browser::office_document::OfficeRevision,
    },
    #[cfg(windows)]
    OfficePdfFinished {
        request: u32,
        success: bool,
    },
    #[cfg(windows)]
    PdfFinished {
        path: PathBuf,
        success: bool,
    },
    #[cfg(windows)]
    PageFocused {
        tab_id: u64,
        generation: u64,
    },
    Page {
        tab_id: u64,
        generation: u64,
        url: String,
        loading: bool,
    },
    Title {
        tab_id: u64,
        generation: u64,
        title: String,
    },
    Popup {
        tab_id: u64,
        generation: u64,
        url: String,
    },
    DownloadStarted {
        id: u64,
        url: String,
        file: String,
    },
    DownloadState {
        id: u64,
        file: PathBuf,
        status: storage::DownloadStatus,
        progress: storage::DownloadProgress,
    },
    #[cfg(windows)]
    DownloadBytesChanged,
    #[cfg(windows)]
    DownloadLimit,
}

#[derive(Debug)]
pub(super) enum WindowMessage {
    Browser { window: WindowId, event: AppEvent },
}
