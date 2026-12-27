//! Cancel only a freshly observed, uniquely owned native dialog in a
//! disposable Windows fixture. Never send input to an unrelated window,
//! select a printer, submit a job, or accept a file.
use super::{
    office_self_test, windows_platform, AppEvent, BrowserProxy, Paper, PdfLayout, WindowMessage,
};
use std::{
    cell::Cell,
    collections::HashSet,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicI8, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::WindowBuilder,
};
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::{
            Input::KeyboardAndMouse::IsWindowEnabled,
            WindowsAndMessaging::{
                EnumWindows, GetAncestor, GetClassNameW, GetDlgCtrlID, GetDlgItem, GetWindow,
                GetWindowThreadProcessId, IsChild, IsWindow, IsWindowVisible, PostMessageW,
                GA_ROOT, GW_OWNER, IDCANCEL, WM_COMMAND,
            },
        },
    },
};
use wry::{
    PageLoadEvent, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

type Error = Box<dyn std::error::Error>;
const OBSERVE_LIMIT: Duration = Duration::from_secs(15);
const CLOSE_LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    hwnd: usize,
    owner: usize,
    pid: u32,
    tid: u32,
}

fn handle(value: usize) -> HWND {
    HWND(value as *mut std::ffi::c_void)
}

fn windows() -> Result<Vec<usize>, windows::core::Error> {
    unsafe extern "system" fn collect(hwnd: HWND, param: LPARAM) -> BOOL {
        // EnumWindows is synchronous, and the Vec lives for this call only.
        unsafe {
            (&mut *(param.0 as *mut Vec<usize>)).push(hwnd.0 as usize);
        }
        true.into()
    }
    let mut out = Vec::new();
    unsafe {
        EnumWindows(
            Some(collect),
            LPARAM((&mut out as *mut Vec<usize>) as isize),
        )?;
    }
    Ok(out)
}

fn identity(value: usize) -> Option<Identity> {
    let hwnd = handle(value);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class);
        if len != 6 || &class[..6] != [35, 51, 50, 55, 55, 48] {
            return None;
        } // "#32770"
        let owner = GetWindow(hwnd, GW_OWNER).ok()?.0 as usize;
        let mut pid = 0;
        let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if tid == 0 || pid == 0 || owner == 0 {
            return None;
        }
        Some(Identity {
            hwnd: value,
            owner,
            pid,
            tid,
        })
    }
}

fn exact_cancel(dialog: Identity) -> Option<usize> {
    unsafe {
        let hwnd = handle(dialog.hwnd);
        let id = IDCANCEL.0;
        let child = GetDlgItem(Some(hwnd), id).ok()?;
        if !IsChild(hwnd, child).as_bool()
            || !IsWindowVisible(child).as_bool()
            || !IsWindowEnabled(child).as_bool()
            || GetDlgCtrlID(child) != id
        {
            return None;
        }
        let mut class = [0u16; 32];
        let len = GetClassNameW(child, &mut class);
        let child_class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        let mut pid = 0;
        let tid = GetWindowThreadProcessId(child, Some(&mut pid));
        if !child_class.eq_ignore_ascii_case("Button") || pid != dialog.pid || tid != dialog.tid {
            return None;
        }
        Some(child.0 as usize)
    }
}

#[derive(Clone)]
struct Scope {
    owners: Vec<usize>,
    fixture_pid: u32,
    fixture_tid: u32,
    browser_pid: Option<u32>,
    baseline: HashSet<usize>,
}
impl Scope {
    fn new(view: &WebView, system_print: bool) -> Result<Self, Error> {
        unsafe {
            let mut parent = HWND::default();
            view.controller().ParentWindow(&mut parent)?;
            let root = GetAncestor(parent, GA_ROOT);
            if root.is_invalid() || parent.is_invalid() {
                return Err("Fixture owner missing".into());
            }
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(root, Some(&mut pid));
            if pid != std::process::id() || tid == 0 {
                return Err("WebView root is not the fixture window".into());
            }
            let owners = if system_print && parent != root {
                vec![root.0 as usize, parent.0 as usize]
            } else {
                vec![root.0 as usize]
            };
            let browser_pid = if system_print {
                let mut child = 0;
                view.webview().BrowserProcessId(&mut child)?;
                if child == 0 {
                    return Err("WebView2 browser process missing".into());
                }
                Some(child)
            } else {
                None
            };
            Ok(Self {
                owners,
                fixture_pid: pid,
                fixture_tid: tid,
                browser_pid,
                baseline: windows()?.into_iter().collect(),
            })
        }
    }
    fn matches(&self, dialog: Identity) -> bool {
        if !self.owners.contains(&dialog.owner) || self.baseline.contains(&dialog.hwnd) {
            return false;
        }
        let mut owner_pid = 0;
        let owner_tid =
            unsafe { GetWindowThreadProcessId(handle(dialog.owner), Some(&mut owner_pid)) };
        if owner_pid != self.fixture_pid || owner_tid != self.fixture_tid {
            return false;
        }
        if let Some(browser_pid) = self.browser_pid {
            dialog.pid == self.fixture_pid || dialog.pid == browser_pid
        } else {
            dialog.pid == self.fixture_pid && dialog.tid == self.fixture_tid
        }
    }
    fn candidates(&self) -> Result<Vec<Identity>, windows::core::Error> {
        Ok(windows()?
            .into_iter()
            .filter_map(identity)
            .filter(|d| self.matches(*d))
            .collect())
    }
}

struct Watch {
    stop: Arc<AtomicBool>,
    result: JoinHandle<Result<(), String>>,
}

impl Watch {
    fn begin(view: &WebView, system_print: bool, report: &Path) -> Result<Self, Error> {
        let scope = Scope::new(view, system_print)?;
        let mut log = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(report)?;
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let result = thread::spawn(move || {
            let work = (|| -> Result<(), String> {
                let start = Instant::now();
                // Do not guess based on a title, foreground window, or
                // global input. Only a new owned dialog with its own exact
                // enabled IDCANCEL Button is actionable.
                let mut seen = false;
                while start.elapsed() < OBSERVE_LIMIT {
                    if signal.load(Ordering::Acquire) {
                        return Err(
                            "Native operation returned without an observed cancellation".into()
                        );
                    }
                    let found = scope
                        .candidates()
                        .map_err(|e| format!("Enumerate fixture windows: {e}"))?;
                    if found.len() > 1 {
                        return Err("Multiple new owned dialogs; no cancellation sent".into());
                    }
                    if let Some(dialog) = found.first().copied() {
                        if !seen {
                            let _=writeln!(log,"OBSERVED: one new #32770 dialog, exact fixture owner and process/thread scope");
                            let _ = log.flush();
                            seen = true;
                        }
                        if let Some(button) = exact_cancel(dialog) {
                            // Repeat all ownership and control checks just
                            // before posting. Never send a click to a stale,
                            // changed, or ambiguous HWND.
                            let current = scope.candidates().map_err(|e| e.to_string())?;
                            if current != [dialog] || exact_cancel(dialog) != Some(button) {
                                return Err("Dialog identity changed; no command sent".into());
                            }
                            unsafe {
                                PostMessageW(
                                    Some(handle(dialog.hwnd)),
                                    WM_COMMAND,
                                    WPARAM(IDCANCEL.0 as usize),
                                    LPARAM(button as isize),
                                )
                                .map_err(|e| format!("Post exact IDCANCEL: {e}"))?;
                            }
                            let _ = writeln!(
                                log,
                                "CANCEL SENT: WM_COMMAND IDCANCEL to exact owned dialog only"
                            );
                            let _ = log.flush();
                            let sent = Instant::now();
                            while sent.elapsed() < CLOSE_LIMIT {
                                // Exact observed native window must actually
                                // disappear; an accepted PostMessage alone
                                // is not a successful cancellation.
                                if !unsafe { IsWindow(Some(handle(dialog.hwnd))).as_bool() } {
                                    let _ = writeln!(log, "CANCELLED: observed dialog destroyed");
                                    return Ok(());
                                }
                                if let Some(current) = identity(dialog.hwnd) {
                                    if current != dialog {
                                        return Err("Dialog handle identity changed before close was verified".into());
                                    }
                                }
                                thread::sleep(Duration::from_millis(50));
                            }
                            return Err(
                                "Owned dialog did not disappear after its one cancel command"
                                    .into(),
                            );
                        }
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                Err(if seen {
                    "No exact visible enabled IDCANCEL button; no command sent"
                } else {
                    "No uniquely owned #32770 dialog observed; no command sent"
                }
                .into())
            })();
            if let Err(error) = &work {
                let _ = writeln!(log, "UNVERIFIED: {error}");
            }
            work
        });
        Ok(Self { stop, result })
    }
    fn finished(&self) -> bool {
        self.result.is_finished()
    }
    fn abort(&self) {
        self.stop.store(true, Ordering::Release);
    }
    fn join(self) -> Result<(), Error> {
        self.result
            .join()
            .map_err(|_| "Dialog observer panicked")?
            .map_err(Into::into)
    }
}

fn environment() -> Result<PathBuf, Error> {
    let root = office_self_test::root()?;
    // A fresh fixture uses its own default directory and WebView profiles.
    // Do not navigate the picker or open any default-listed file.
    std::env::set_current_dir(&root)?;
    for key in [
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        "WEBVIEW2_USER_DATA_FOLDER",
        "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
    ] {
        std::env::remove_var(key);
    }
    Ok(root)
}

fn file_case(
    view: &WebView,
    name: &str,
    root: &Path,
    picker: impl FnOnce(&WebView) -> windows::core::Result<Option<PathBuf>>,
) -> Result<(), Error> {
    let watch = Watch::begin(view, false, &root.join(format!("{name}.observer.log")))?;
    let returned = picker(view);
    // If the picker returned unexpectedly, the observer may already be
    // verifying a real cancellation. Do not stop it merely because the
    // modal call returned before its last poll.
    watch.join()?;
    if returned?.is_some() {
        return Err("Cancelled picker returned a file selection".into());
    }
    Ok(())
}

pub(super) fn files() -> Result<(), Error> {
    let root = environment()?;
    let mut log = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join("results.log"))?;
    let events = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("LiteRust dialog fixture")
        .with_inner_size(LogicalSize::new(800., 600.))
        .with_visible(true)
        .build(&events)?;
    let mut context = WebContext::new(Some(root.join("file-picker-context")));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_html("<!doctype html><title>Fixture</title>")
        .build_as_child(&window)?;
    for (name, save) in [("document-open", false), ("document-save", true)] {
        file_case(&view, name, &root, |view| {
            windows_platform::choose_office_document(view, save)
        })?;
        writeln!(
            log,
            "PASS: {name}, exact owned picker observed/cancelled and returned no file"
        )?;
    }
    file_case(
        &view,
        "pdf-open",
        &root,
        windows_platform::choose_office_pdf,
    )?;
    writeln!(
        log,
        "PASS: pdf-open, exact owned picker observed/cancelled and returned no file"
    )?;
    file_case(
        &view,
        "sheet-save",
        &root,
        windows_platform::choose_office_sheet,
    )?;
    writeln!(
        log,
        "PASS: sheet-save, exact owned picker observed/cancelled and returned no file"
    )?;
    file_case(
        &view,
        "clean-save",
        &root,
        windows_platform::choose_office_clean_text,
    )?;
    writeln!(
        log,
        "PASS: clean-save, exact owned picker observed/cancelled and returned no file"
    )?;
    file_case(&view, "docx-save", &root, |v| {
        windows_platform::choose_office_export(v, literust_browser::office_export::ExportKind::Docx)
    })?;
    writeln!(
        log,
        "PASS: docx-save, exact owned picker observed/cancelled and returned no file"
    )?;
    file_case(&view, "xlsx-save", &root, |v| {
        windows_platform::choose_office_export(v, literust_browser::office_export::ExportKind::Xlsx)
    })?;
    writeln!(
        log,
        "PASS: xlsx-save, exact owned picker observed/cancelled and returned no file"
    )?;
    file_case(&view, "pdf-save", &root, windows_platform::choose_pdf)?;
    writeln!(
        log,
        "PASS: pdf-save, exact owned picker observed/cancelled and returned no file"
    )?;
    // The picker only returns a selection and must not create output files.
    if ["LiteRust.lrdoc", "LiteRust.pdf", "document.pdf"]
        .iter()
        .any(|name| root.join(name).exists())
    {
        return Err("Cancelled picker unexpectedly left an output file".into());
    }
    Ok(())
}

#[derive(Debug)]
enum PrintStage {
    Load,
    Verify,
    Dialog,
    Retry,
    Complete,
}

pub(super) fn print() -> Result<(), Error> {
    let root = environment()?;
    let mut log = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join("results.log"))?;
    let mut events = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("LiteRust system print cancellation fixture")
        .with_inner_size(LogicalSize::new(800., 600.))
        .with_visible(true)
        .build(&events)?;
    let mut context = WebContext::new(Some(root.join("print-picker-context")));
    let ordinary = WebViewBuilder::new_with_web_context(&mut context)
        .with_html("<!doctype html><title>Fixture owner</title>")
        .build_as_child(&window)?;
    let loaded = Rc::new(Cell::new(false));
    let ready = loaded.clone();
    // Mirror the production Office preview being hidden. The visible root
    // is disposable; we do not switch to a visible preview simply to
    // manufacture a passing result.
    let preview=WebViewBuilder::new().with_environment(ordinary.environment())
        .with_visible(false).with_incognito(true).with_focused(false)
        .with_bounds(super::rect(0.,0.,800.,1100.))
        .with_html("<!doctype html><meta charset=utf-8><main>LiteRust native dialog cancellation fixture</main>")
        .with_on_page_load_handler(move |event,_|{if matches!(event,PageLoadEvent::Finished){ready.set(true);}})
        .build_as_child(&window)?;
    let proxy = BrowserProxy {
        window: window.id(),
        event_loop: events.create_proxy(),
    };
    let pdf = root.join("after-cancel.pdf");
    let busy = Rc::new(Cell::new(false));
    let mut watch: Option<Watch> = None;
    let mut stage = PrintStage::Load;
    let probe = Arc::new(AtomicI8::new(0));
    let mut result: Result<(), Error> = Err("System print cancellation fixture timed out".into());
    let mut completed = None;
    let started = Instant::now();
    events.run_return(|event,_,flow|{
        *flow=ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(50));
        if started.elapsed()>Duration::from_secs(50){
            if let Some(watch)=&watch{watch.abort();}
            let _=writeln!(log,"UNVERIFIED {stage:?}: timeout without confirmed cancellation");
            *flow=ControlFlow::Exit;return;
        }
        if let Event::UserEvent(WindowMessage::Browser{window:source,event:AppEvent::OfficePdfFinished{request:73,success}})=event{
            if source==window.id(){completed=Some(success);}
        }
        let work=(||->Result<(),Error>{
            match stage{
                PrintStage::Load if loaded.get()=>{
                    let answer=probe.clone();
                    preview.evaluate_script_with_callback("document.querySelector('main')?.textContent === 'LiteRust native dialog cancellation fixture'",move |json|{
                        answer.store(if json=="true"{1}else{-1},Ordering::Release);
                    })?;
                    stage=PrintStage::Verify;
                }
                PrintStage::Verify if probe.load(Ordering::Acquire)!=0=>{
                    if probe.load(Ordering::Acquire)!=1{return Err("Hidden preview has unexpected document".into());}
                    watch=Some(Watch::begin(&preview,true,&root.join("system-print.observer.log"))?);
                    // This invokes only ShowPrintUI(SYSTEM), NOT Print or a
                    // printer job. HRESULT success is not proof a dialog exists.
                    if let Err(error)=windows_platform::office_print_dialog(&preview){
                        if let Some(watch)=&watch{watch.abort();}
                        return Err(format!("ShowPrintUI failed: {error}").into());
                    }
                    writeln!(log,"INFO: ShowPrintUI returned; awaiting proof of actual owned dialog")?;
                    stage=PrintStage::Dialog;
                }
                PrintStage::Dialog if watch.as_ref().is_some_and(Watch::finished)=>{
                    watch.take().ok_or("No system dialog observer")?.join()?;
                    writeln!(log,"PASS: actual owned system print dialog observed and cancelled; no print command sent")?;
                    // Independent PDF API must no longer be blocked by a
                    // pending print-dialog operation. This creates a file,
                    // not a physical job.
                    windows_platform::office_print_pdf(&preview,pdf.clone(),
                        windows_platform::PdfOptions{header:"",footer:"",captions:false,backgrounds:false,
                            layout:PdfLayout{paper:Paper::A4,landscape:false,scale_percent:100,margin_mm:15}},
                        busy.clone(),proxy.clone(),73)?;
                    stage=PrintStage::Retry;
                }
                PrintStage::Retry if completed.is_some()=>{
                    if completed!=Some(true)||busy.get()||!pdf.is_file(){return Err("PDF retry after cancelled system dialog failed".into());}
                    writeln!(log,"PASS: shared native PrintToPdf succeeded after dialog cancellation and released busy flag")?;
                    stage=PrintStage::Complete;result=Ok(());*flow=ControlFlow::Exit;
                }
                _=>{}
            }
            Ok(())
        })();
        if let Err(error)=work{
            let _=writeln!(log,"UNVERIFIED {stage:?}: {error}");
            result=Err(error);*flow=ControlFlow::Exit;
        }
    });
    if let Some(watch) = watch {
        watch.abort();
        let _ = watch.join();
    }
    result
}
