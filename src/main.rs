//! LiteRust desktop browser shell. Web rendering is handled by Edge WebView2.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use literust_browser::{
    diagnostics, google_passwords, import, layout,
    local_profiles::{self, Catalog, ProfileDetails},
    network_block, notes, omnibox, page_tools, security, split_view, storage, tab_groups,
    tab_resources, vpn, window_session, workspaces,
};
mod browser_diagnostics;
mod browser_resources;
mod browser_suggestions;
mod desktop_chrome;
mod desktop_commands;
mod desktop_dispatch;
mod desktop_navigation;
mod desktop_page_events;
mod desktop_print;
mod desktop_profile;
mod desktop_protocol;
mod desktop_runtime;
mod desktop_views;
mod desktop_window;
use desktop_chrome::render_library;
use desktop_dispatch::{dispatch_browser_event, dispatch_window_browser_event};
use desktop_profile::export_bookmarks;
use desktop_protocol::{AppEvent, UiCommand, WindowMessage};
#[cfg(windows)]
use desktop_runtime::run_browser;
use desktop_runtime::{apply_private_settings, run, window_snapshot};
use desktop_window::{create_browser, create_browser_with_fixture_toolbar};
#[cfg(windows)]
mod history_observer;
#[cfg(windows)]
mod history_runtime;
use literust_browser::{history_cursor::Intent as NavigationIntent, history_page};
#[cfg(windows)]
mod checkpoint_copy_focus;
#[cfg(windows)]
mod checkpoint_copy_focus_windows;
mod checkpoint_copy_host;
mod checkpoint_return_host;
mod history_mode_host;
#[cfg(windows)]
mod link_menu_probe;
#[cfg(windows)]
mod link_origin_native;
mod navigation_work_ui;
mod office_ui;
mod page_evidence_host;
#[cfg(windows)]
mod pencil_browser_host;
mod smart_close_host;
#[cfg(windows)]
mod split_heading_ui;
mod startup_trace;
#[cfg(windows)]
mod vpn_startup_dialog;
mod window_close_host;
mod work_reminder_host;
use startup_trace::Phase as StartupPhase;
#[cfg(windows)]
mod history_cross_window_self_test;
#[cfg(windows)]
mod history_tree_self_test;
#[cfg(windows)]
mod navigation_workflow_test;
#[cfg(windows)]
mod office_browser_self_test;
#[cfg(windows)]
mod office_dialog_self_test;
#[cfg(windows)]
mod office_pdf_reader;
#[cfg(windows)]
mod office_pdf_reader_self_test;
#[cfg(windows)]
mod office_self_test;
#[cfg(windows)]
mod session_self_test;
#[cfg(windows)]
mod tab_load_benchmark;
#[cfg(windows)]
mod vpn_switch_self_test;
#[cfg(windows)]
mod webview_resources;
#[cfg(windows)]
mod windows_platform;

#[cfg(test)]
use literust_browser::navigation::destination;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use storage::{
    escape_html, valid_web_url, BrowserData, Tab, BOOKMARKS, DOWNLOADS, HISTORY, MAX_TABS, NEW_TAB,
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::{Window, WindowBuilder, WindowId},
};
use wry::{
    dpi::{LogicalPosition, LogicalSize as WebLogicalSize},
    NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, Rect, WebContext,
    WebView, WebViewBuilder,
};
#[cfg(windows)]
use wry::{WebViewBuilderExtWindows, WebViewExtWindows};

const TOOLBAR: &str = include_str!("../ui/toolbar.html");
const LIBRARY: &str = include_str!("../ui/library.html");
const PAGE_ACTIVITY: &str = include_str!("../ui/page-activity.js");
const COSMETIC_FILTER: &str = include_str!("../ui/cosmetic-filter.js");
const APPEARANCE_SCRIPT: &str = include_str!("../ui/appearance.js");
const DOCK: &str = include_str!("../ui/dock.html");
const TOOLBAR_HEIGHT: f64 = 108.0;
const SPLIT_TOOLBAR_HEIGHT: f64 = 64.0;
// All views sharing a WebView2 environment must use identical proxy options,
// including private toolbar/dock views (whose default context is shared).
fn routed_builder(builder: WebViewBuilder<'_>, port: Option<u16>) -> WebViewBuilder<'_> {
    #[cfg(windows)]
    {
        let mut args = String::from("--disable-gpu --site-per-process");
        if let Some(port) = port {
            args.push(' ');
            args.push_str(&vpn::browser_args(port));
        }
        if let Some(fixture) = navigation_workflow_test::live_fixture_browser_args() {
            // Only the validated, empty-profile native acceptance process sets this.
            // Its exact synthetic hostname maps to its owned ephemeral listener.
            assert!(port.is_none(), "Fixture must not use an external proxy");
            args.push(' ');
            args.push_str(fixture);
        }
        builder
            .with_devtools(false)
            .with_additional_browser_args(args)
    }
    #[cfg(not(windows))]
    {
        let _ = port;
        builder
    }
}
#[derive(Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
enum Paper {
    #[default]
    Letter,
    A4,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(default)]
struct PdfLayout {
    paper: Paper,
    landscape: bool,
    scale_percent: u16,
    margin_mm: u8,
}

impl Default for PdfLayout {
    fn default() -> Self {
        Self {
            paper: Paper::Letter,
            landscape: false,
            scale_percent: 100,
            margin_mm: 10,
        }
    }
}

#[derive(Clone)]
struct BrowserProxy {
    window: WindowId,
    event_loop: EventLoopProxy<WindowMessage>,
}

impl BrowserProxy {
    fn send_event(&self, event: AppEvent) -> bool {
        self.event_loop
            .send_event(WindowMessage::Browser {
                window: self.window,
                event,
            })
            .is_ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
struct TranslationDocument {
    tab: u64,
    view: u64,
    navigation: u64,
}

struct LivePage {
    #[cfg(windows)]
    pencil_owner: literust_browser::pencil_adapter::PageRevocation,
    workspace: workspaces::Id,
    allow_internal_navigation: std::rc::Rc<std::cell::Cell<bool>>,
    pending_html_navigation: std::rc::Rc<std::cell::Cell<bool>>,
    downloads: std::rc::Rc<std::cell::Cell<usize>>,
    #[cfg(windows)]
    printing: std::rc::Rc<std::cell::Cell<bool>>,
    #[cfg(windows)]
    _link_menu: Option<link_origin_native::Guard>,
    // Both observers detach before the owning WebView is closed.
    #[cfg(windows)]
    _history_source: Option<history_runtime::SourceGuard>,
    #[cfg(windows)]
    _history_observer: Option<history_observer::Observer>,
    #[cfg(windows)]
    history: std::rc::Rc<std::cell::RefCell<history_runtime::Runtime>>,
    history_shell: std::rc::Rc<std::cell::Cell<Option<u64>>>,
    history_shell_delivered: std::rc::Rc<std::cell::Cell<Option<u64>>>,
    view: WebView,
    last_used: u64,
    last_visible: std::time::Instant,
    generation: u64,
    navigation_serial: std::rc::Rc<std::cell::Cell<u64>>,
    #[cfg(windows)]
    idle_hint_approved: Option<bool>,
    #[cfg(windows)]
    memory_hint_low: bool,
    loading: bool,
    foreground: bool,
}

impl LivePage {
    fn busy(&self) -> bool {
        self.downloads.get() > 0 || self.printing()
    }

    fn printing(&self) -> bool {
        #[cfg(windows)]
        {
            self.printing.get()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

struct DrawerAnimation {
    from: f64,
    started: std::time::Instant,
}

// Native window handles can be reused after closure. A process-local instance
// prevents a delayed print IPC from matching another window with the same tabs.
fn next_print_window_instance() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

struct Browser {
    #[cfg(windows)]
    pencil_window: std::cell::RefCell<pencil_browser_host::State>,
    #[cfg(windows)]
    link_origin: link_origin_native::State,
    print_window_instance: u64,
    #[cfg(windows)]
    heading_sync: split_heading_ui::State,
    smart_close: smart_close_host::State,
    window_close: window_close_host::State,
    dock_animation: Option<DrawerAnimation>,
    dock_width: std::cell::Cell<f64>,
    dock_expanded: bool,
    dock_peek: bool,
    suggestion_rows: u8,
    suggestions: browser_suggestions::Requests,
    panel: Option<String>,
    history_mode_request: Option<history_mode_host::Request>,
    navigation_work: navigation_work_ui::State,
    checkpoint_return: checkpoint_return_host::State,
    work_reminders: work_reminder_host::State,
    page_evidence_host: page_evidence_host::State,
    dock_state_cache: std::cell::RefCell<String>,
    toolbar_state_cache: std::cell::RefCell<String>,
    local_profiles: Catalog,
    profile_details: Option<ProfileDetails>,
    profile_revision: u64,
    profile_scan_pending: bool,
    shortcuts: std::rc::Rc<std::cell::RefCell<literust_browser::shortcuts::Runtime>>,
    closed_tabs: HashMap<workspaces::Id, Vec<String>>,
    attached_workspaces: HashSet<workspaces::Id>,
    workspace_request: Option<workspaces::Id>,
    system_vpn_active: bool,
    app_icon_applied: bool,
    // Drop child controllers before the context and native parent window.
    office: office_ui::State,
    pages: HashMap<u64, LivePage>,
    toolbar: WebView,
    dock: WebView,
    #[cfg(windows)]
    page_environment:
        Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment>,
    context: Option<WebContext>,
    window: Window,
    vpn_vault: std::rc::Rc<vpn::Vault>,
    vpn_port: Option<u16>,
    vpn_running: bool,
    vpn_importing: bool,
    vpn_import_error: &'static str,
    vpn_apply_error: &'static str,
    vpn_probe: String,
    vpn_probing: bool,
    // Only the window that launched a worker may accept its completion.
    vpn_worker_id: Option<u64>,
    restart_requested: bool,
    #[cfg(windows)]
    vpn_hot_request: Option<vpn::Vault>,
    data: BrowserData,
    ui_language: storage::Language,
    shortcut_catalog: Vec<(&'static str, String, &'static str)>,
    dirty: std::cell::Cell<bool>,
    resources: browser_resources::Controller,
    note_cache: std::cell::RefCell<Option<notes::Notebook>>,
    note_save_at: Option<std::time::Instant>,
    translation_request: u64,
    translation_selection: Option<(TranslationDocument, String)>,
    backup_requested: bool,
    shared_home_changed: bool,
    new_window_requested: bool,
    next_window_requested: bool,
    proxy: BrowserProxy,
    private_mode: bool,
    #[cfg(windows)]
    downloads: windows_platform::Downloads,
    next_tab_id: u64,
    next_generation: u64,
    fresh_history_tabs: HashSet<u64>,
    usage_clock: u64,
    close_requested: bool,
    #[cfg(windows)]
    vpn_clipped: std::cell::Cell<bool>,
    appearance_open: bool,
    account_prompt_checked: bool,
    initial_page_pending: bool,
    first_document: Option<(u64, u64)>,
    diagnostic_preview: Option<String>,
    ready: bool,
}

impl Browser {
    #[allow(clippy::too_many_arguments)]
    fn new(
        window: Window,
        toolbar: WebView,
        dock: WebView,
        context: Option<WebContext>,
        data: BrowserData,
        proxy: BrowserProxy,
        private_mode: bool,
        local_profiles: Catalog,
        #[cfg(windows)] downloads: windows_platform::Downloads,
    ) -> Self {
        let next_tab_id = data
            .tabs
            .iter()
            .map(|tab| tab.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .max(1);
        Self {
            #[cfg(windows)]
            link_origin: Default::default(),
            office: Default::default(),
            print_window_instance: next_print_window_instance(),
            #[cfg(windows)]
            heading_sync: Default::default(),
            smart_close: Default::default(),
            window_close: Default::default(),
            dock_animation: None,
            dock_width: std::cell::Cell::new(54.0),
            dock_expanded: false,
            dock_peek: false,
            suggestion_rows: 0,
            suggestions: Default::default(),
            panel: None,
            history_mode_request: None,
            navigation_work: Default::default(),
            checkpoint_return: Default::default(),
            work_reminders: Default::default(),
            page_evidence_host: Default::default(),
            #[cfg(windows)]
            pencil_window: Default::default(),
            dock_state_cache: std::cell::RefCell::new(String::new()),
            toolbar_state_cache: Default::default(),
            local_profiles,
            profile_details: None,
            profile_revision: 0,
            profile_scan_pending: false,
            shortcuts: std::rc::Rc::new(std::cell::RefCell::new(
                literust_browser::shortcuts::Runtime {
                    bindings: data.shortcuts.clone(),
                    recording: false,
                },
            )),
            closed_tabs: HashMap::new(),
            attached_workspaces: HashSet::from([data.workspace.current.unwrap_or(0)]),
            workspace_request: None,
            app_icon_applied: false,
            system_vpn_active: false,
            window,
            toolbar,
            dock,
            vpn_vault: Default::default(),
            vpn_port: None,
            vpn_running: false,
            vpn_importing: false,
            vpn_import_error: "",
            vpn_apply_error: "",
            vpn_probe: String::new(),
            vpn_probing: false,
            vpn_worker_id: None,
            restart_requested: false,
            #[cfg(windows)]
            vpn_hot_request: None,
            context,
            #[cfg(windows)]
            page_environment: None,
            pages: HashMap::new(),
            ui_language: data.browser_settings.language,
            shortcut_catalog: literust_browser::shortcuts::ACTIONS
                .iter()
                .map(|&(id, label, keys)| {
                    (
                        id,
                        literust_browser::i18n::template(label, data.browser_settings.language),
                        keys,
                    )
                })
                .collect(),
            data,
            dirty: std::cell::Cell::new(false),
            resources: Default::default(),
            note_cache: Default::default(),
            note_save_at: None,
            translation_request: 0,
            translation_selection: None,
            backup_requested: false,
            shared_home_changed: false,
            new_window_requested: false,
            next_window_requested: false,
            proxy,
            private_mode,
            #[cfg(windows)]
            downloads,
            next_tab_id,
            next_generation: 1,
            fresh_history_tabs: HashSet::new(),
            usage_clock: 0,
            close_requested: false,
            #[cfg(windows)]
            vpn_clipped: Default::default(),
            appearance_open: false,
            account_prompt_checked: false,
            initial_page_pending: true,
            first_document: None,
            diagnostic_preview: None,
            ready: false,
        }
    }

    fn system_vpn_running(&self) -> bool {
        self.system_vpn_active
    }

    fn active_id(&self) -> u64 {
        self.data.tabs[self.data.active].id
    }
    fn current_url(&self) -> &str {
        &self.data.tabs[self.data.active].url
    }
}

#[derive(Clone)]
struct WindowOptions {
    private_mode: bool,
    #[cfg(windows)]
    downloads: windows_platform::Downloads,
    local_profiles: Catalog,
    vpn_vault: std::rc::Rc<vpn::Vault>,
    vpn_port: Option<u16>,
    vpn_running: bool,
    system_vpn_active: bool,
}

// A stale completion cannot be accepted by a later worker, even if the OS
// reuses a closed window's native ID.
fn next_vpn_worker_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn permitted_page_navigation(url: &str) -> bool {
    security::safe_top_level_navigation(url) && (valid_web_url(url) || url == "about:blank")
}

/// Explicitly ask on sensitive permissions, deny silent high-risk API access.
/// The native WebView2 permission prompt is used; no fake permission UI.
fn site_permission_policy(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Camera
        | PermissionKind::Microphone
        | PermissionKind::Geolocation
        | PermissionKind::DisplayCapture => PermissionResponse::Default,
        PermissionKind::Notifications
        | PermissionKind::ClipboardRead
        | PermissionKind::Midi
        | PermissionKind::Sensors
        | PermissionKind::AutomaticDownloads
        | PermissionKind::FileSystemAccess => PermissionResponse::Deny,
        PermissionKind::Autoplay => PermissionResponse::Default,
        _ => PermissionResponse::Deny,
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: WebLogicalSize::new(width.max(1.0), height.max(1.0)).into(),
    }
}

fn physical_rect(x: f64, y: f64, width: f64, height: f64, scale: f64) -> Rect {
    let (x, width) = layout::physical_axis(x, width, scale);
    let (y, height) = layout::physical_axis(y, height, scale);
    Rect {
        position: wry::dpi::PhysicalPosition::new(x, y).into(),
        size: wry::dpi::PhysicalSize::new(width, height).into(),
    }
}

fn app_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|home| PathBuf::from(home).join("AppData").join("Local"))
        })
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .join("LiteRustBrowser")
}

static CURRENT_PROFILE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
fn current_profile_id() -> &'static str {
    CURRENT_PROFILE.get().map(String::as_str).unwrap_or("main")
}
fn profile_root() -> PathBuf {
    literust_browser::local_profiles::root(&app_root(), current_profile_id())
        .expect("validated local profile id")
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

static DIAGNOSTICS: std::sync::OnceLock<diagnostics::Journal> = std::sync::OnceLock::new();

fn note_diagnostic(event: diagnostics::Event) {
    if let Some(journal) = DIAGNOSTICS.get() {
        journal.record(event);
    }
}

fn startup_log(message: &str) {
    startup_trace::note(message);
}

fn main() {
    startup_trace::enter();
    #[cfg(windows)]
    {
        let args: Vec<String> = std::env::args().collect();
        link_menu_probe::arm(&args[1..]);
        if let Some(pair) = args.windows(2).find(|a| a[0] == "--session-self-test") {
            let result = match pair[1].as_str() {
                "extensions" => session_self_test::extensions(),
                "downloads" => session_self_test::downloads(),
                "vpn-switch" => vpn_switch_self_test::run(),
                "split" => session_self_test::split(false),
                "split-private" => session_self_test::split(true),
                "office" => office_self_test::run(),
                "history-tree" => history_tree_self_test::run(),
                "history-cross-window" => run(),
                "navigation-workflows" => navigation_workflow_test::run(),
                "office-browser" => office_browser_self_test::run(),
                "office-pdf-reader" => office_pdf_reader_self_test::run(),
                "office-dialog-files" => office_dialog_self_test::files(),
                "office-dialog-print" => office_dialog_self_test::print(),
                "tab-load" => tab_load_benchmark::run(),
                phase => session_self_test::run(phase),
            };
            if let Err(error) = result {
                eprintln!("Native self-test failed: {error}");
                std::process::exit(1);
            }
            return;
        }
    }

    // Do this before spawning threads or creating WebView2 environments.
    for key in [
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        "WEBVIEW2_USER_DATA_FOLDER",
        "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
    ] {
        std::env::remove_var(key);
    }
    #[cfg(windows)]
    if std::env::args().any(|arg| arg == "--tun-self-test") {
        let result = literust_browser::system_vpn::self_test();
        let log = std::env::current_exe()
            .unwrap()
            .with_file_name("tun-self-test.log");
        let _ = fs::write(
            log,
            match &result {
                Ok(_) => "PASS: Windows TUN to SOCKS fixture and owned cleanup".to_string(),
                Err(e) => format!("FAIL: {e}"),
            },
        );
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }

    #[cfg(windows)]
    if std::env::args().any(|arg| arg == "--check-runtime") {
        std::process::exit(
            if wry::webview_version().is_ok_and(|version| !version.trim().is_empty()) {
                0
            } else {
                1
            },
        );
    }

    if let Err(error) = run() {
        startup_log("Startup failed");
        note_diagnostic(diagnostics::Event::StartupFailed);
        #[cfg(windows)]
        unsafe {
            use windows::{
                core::HSTRING,
                Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK},
            };
            let message = HSTRING::from(format!("LiteRust не удалось запустить: {error}"));
            MessageBoxW(
                None,
                &message,
                &HSTRING::from("LiteRust — ошибка запуска"),
                MB_OK | MB_ICONERROR,
            );
        }
        #[cfg(not(windows))]
        eprintln!("LiteRust startup failed: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_settings_keep_effective_mode_after_normal_profile_defaults_are_requested() {
        let mut value = storage::BrowserSettings {
            startup: storage::Startup::Home,
            language: storage::Language::Ru,
            history_enabled: true,
            zoom_percent: 125,
            ..Default::default()
        };
        apply_private_settings(&mut value, storage::Language::En);
        assert!(!value.history_enabled);
        assert_eq!(value.startup, storage::Startup::NewTab);
        assert_eq!(value.language, storage::Language::En);
        assert_eq!(value.zoom_percent, 125);
    }

    #[test]
    fn settings_commands_accept_both_legacy_and_field_scoped_saves() {
        let current = storage::BrowserSettings {
            history_enabled: false,
            ..Default::default()
        };
        for (command, history) in [
            (
                r#"{"action":"set_browser_settings","value":{"zoom_percent":133}}"#,
                true,
            ),
            (
                r#"{"action":"set_browser_settings","value":{"zoom_percent":133},"fields":["zoom_percent"]}"#,
                false,
            ),
        ] {
            let UiCommand::SetBrowserSettings(edit) = serde_json::from_str(command).unwrap() else {
                panic!("expected browser preferences");
            };
            let settings = edit.resolve(&current).unwrap();
            assert_eq!(settings.zoom_percent, 133);
            assert_eq!(settings.history_enabled, history);
        }
    }
    #[test]
    fn google_manager_command_is_explicitly_opt_in() {
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"open_google_passwords"}"#),
            Ok(UiCommand::OpenGooglePasswords)
        ));
    }
    #[test]
    fn memory_mode_command_is_supported() {
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"cycle_memory_mode"}"#),
            Ok(UiCommand::CycleMemoryMode)
        ));
    }
    #[test]
    fn bookmark_export_and_download_cleanup_commands_are_supported() {
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"export_bookmarks"}"#),
            Ok(UiCommand::ExportBookmarks)
        ));
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"clear_download_history"}"#),
            Ok(UiCommand::ClearDownloadHistory)
        ));
    }
    #[test]
    fn site_adblock_toggle_command_is_supported() {
        assert!(matches!(
            serde_json::from_str::<UiCommand>(r#"{"action":"toggle_site_adblock"}"#),
            Ok(UiCommand::ToggleSiteAdblock)
        ));
    }
    #[test]
    fn input_search_or_url() {
        assert_eq!(destination("   "), NEW_TAB);
        assert_eq!(
            destination("https://example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(destination("example.org"), "https://example.org/");
        assert_eq!(destination("localhost:8080"), "http://localhost:8080/");
        assert!(
            destination("mailto:test@example.com").starts_with("https://www.google.com/search?")
        );
        assert!(destination("javascript:alert(1)").starts_with("https://www.google.com/search?"));
        assert_eq!(destination("как работает Rust"), "https://www.google.com/search?q=%D0%BA%D0%B0%D0%BA+%D1%80%D0%B0%D0%B1%D0%BE%D1%82%D0%B0%D0%B5%D1%82+Rust");
    }
    #[test]
    fn block_untrusted_top_level_schemes() {
        assert!(!permitted_page_navigation("javascript:alert(1)"));
        assert!(!permitted_page_navigation("file:///C:/secret.txt"));
        assert!(!permitted_page_navigation("data:text/html,hi"));
        assert!(permitted_page_navigation("https://example.com/login"));
    }
    #[test]
    fn sensitive_permissions_are_not_silently_granted() {
        assert!(matches!(
            site_permission_policy(PermissionKind::Geolocation),
            PermissionResponse::Default
        ));
        assert!(matches!(
            site_permission_policy(PermissionKind::Microphone),
            PermissionResponse::Default
        ));
        assert!(matches!(
            site_permission_policy(PermissionKind::ClipboardRead),
            PermissionResponse::Deny
        ));
    }
    #[test]
    fn download_library_labels_preserve_suffix_without_exposing_path() {
        let mut data = BrowserData::default();
        let file = format!("C:\\private\\{}<name>.txt", "x".repeat(248));
        data.record_download_start(1, "https://fixture.example/file".into(), file.clone());
        let doc = render_library(DOWNLOADS, &data, storage::Language::Ru, 0);
        let label = escape_html(&page_tools::download_label(&file));
        assert!(doc.contains(&format!("<strong class=\"download-name\">{label}</strong>")));
        assert!(label.ends_with("&lt;name&gt;.txt"));
        assert!(!doc.contains("C:\\private"));
        assert_eq!(data.downloads[0].file, file);
    }
    #[test]
    fn bookmark_import_wire_fits_the_toolbar_ipc_limit() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let source = "<a href='https://fixture.example/'>Закладка</a>";
        let html = format!("{source}{}", "\n".repeat(1_500_000 - source.len()));
        let payload = serde_json::json!({
            "action": "import_bookmarks",
            "html_base64": STANDARD.encode(html.as_bytes())
        })
        .to_string();
        assert!(payload.len() <= 2_100_000);
        let UiCommand::ImportBookmarks { html_base64 } =
            serde_json::from_str::<UiCommand>(&payload).unwrap()
        else {
            panic!("wrong command");
        };
        let mut data = BrowserData::default();
        assert_eq!(
            import::import_wire_bookmarks(&mut data, &html_base64)
                .unwrap()
                .added,
            1
        );
        assert_eq!(data.bookmarks[0].title, "Закладка");
        assert!(
            serde_json::from_str::<UiCommand>(r#"{"action":"import_bookmarks","html":"old"}"#)
                .is_err()
        );
    }

    #[test]
    fn escaped_library_data() {
        let mut data = BrowserData::default();
        data.toggle_bookmark(
            "https://example.com/?q=<script>",
            "<script>alert('x')</script>",
        );
        let doc = render_library(BOOKMARKS, &data, storage::Language::Ru, 0);
        assert!(doc.contains("&lt;script&gt;"));
        assert!(!doc.contains("<script>alert('x')</script>"));
    }
}
