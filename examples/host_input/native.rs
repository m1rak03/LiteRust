//! Disposable, native COM fixture; no Wry product changes and no input synthesis.
use crate::dpi_gate::{
    admit_css, admit_native, event_at, CssFingerprint, CssGeometry, NativeGeometry, ScreenRect,
};
use crate::gate::{correlates, supported, Input, Motion, Origin};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::{w, Interface, BOOL, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{
            CloseHandle, FILETIME, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
        },
        Graphics::Gdi::ClientToScreen,
        System::{
            Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
            LibraryLoader::GetModuleHandleW,
            Threading::{
                GetCurrentProcess, GetCurrentThreadId, GetProcessTimes, OpenProcess,
                QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            HiDpi::{
                AreDpiAwarenessContextsEqual, GetDpiAwarenessContextForProcess, GetDpiForWindow,
                GetThreadDpiAwarenessContext, GetWindowDpiAwarenessContext,
                SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::{
                GetCurrentInputMessageSource,
                KeyboardAndMouse::{
                    GetFocus, GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
                },
                IMDT_MOUSE, IMO_HARDWARE, IMO_INJECTED, INPUT_MESSAGE_SOURCE,
            },
            Shell::SHCreateMemStream,
            WindowsAndMessaging::*,
        },
    },
};
type R<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const URLS: [&str; 2] = [
    "https://literust-fixture.invalid/left",
    "https://literust-fixture.invalid/right",
];
const HTML: &str = include_str!("../heading_wheel/fixture.html");
const OBSERVER: &str = include_str!("../heading_wheel/observer.js");
#[path = "../heading_wheel/model.rs"]
#[allow(dead_code)]
mod previous_model;

struct Observed {
    pane: Option<usize>,
    delta: i16,
    origin: Origin,
    at: Instant,
}
struct Stage {
    root: HWND,
    panes: [HWND; 2],
    foreign: HWND,
    geometry: NativeGeometry,
    phase: Option<usize>,
    claims: Vec<Observed>,
    foreign_count: u32,
    overflow: bool,
}
thread_local! {
    static STAGE: RefCell<Option<Stage>> = const{RefCell::new(None)};
    static CLOSED: Cell<bool> = const{Cell::new(false)};
    static AMBIGUOUS: Cell<bool> = const{Cell::new(false)};
    static DPI_DIRTY:Cell<bool>=const{Cell::new(false)};
}
fn own(parent: HWND, h: HWND) -> bool {
    !h.is_invalid() && (h == parent || unsafe { IsChild(parent, h) }.as_bool())
}
fn exact_owned(h: HWND) -> bool {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid)) == GetCurrentThreadId()
            && pid == std::process::id()
    }
}
// Public APIs on the dedicated fixture process, no system-wide DPI setting.
fn pmv2() -> bool {
    unsafe {
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
        .as_bool()
            && AreDpiAwarenessContextsEqual(
                GetDpiAwarenessContextForProcess(GetCurrentProcess()),
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            )
            .as_bool()
    }
}
fn establish_dpi() -> R<()> {
    // Must happen before COM or an owned HWND. An already-set context is
    // acceptable only if both the actual process AND current thread are PMv2.
    if !pmv2() {
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? }
    }
    if !pmv2() {
        return Err("fixture process/thread is not per-monitor-aware V2".into());
    }
    Ok(())
}
fn native_geometry(root: HWND, panes: [HWND; 2], foreign: HWND) -> R<NativeGeometry> {
    if !pmv2() {
        return Err("fixture DPI context unknown or changed".into());
    }
    if root == foreign || panes[0] == panes[1] || panes.iter().any(|h| *h == root || *h == foreign)
    {
        return Err("fixture DPI owner identity mismatch".into());
    }
    unsafe {
        if GetAncestor(root, GA_ROOT) != root
            || GetAncestor(foreign, GA_ROOT) != foreign
            || panes
                .iter()
                .any(|h| GetAncestor(*h, GA_PARENT) != root || GetAncestor(*h, GA_ROOT) != root)
        {
            return Err("fixture exact parent/root mismatch".into());
        }
    }
    let mut r = [ScreenRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }; 4];
    let mut dpi = [0u32; 4];
    for (i, h) in [root, panes[0], panes[1], foreign].into_iter().enumerate() {
        if !exact_owned(h)
            || !unsafe {
                AreDpiAwarenessContextsEqual(
                    GetWindowDpiAwarenessContext(h),
                    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                )
            }
            .as_bool()
        {
            return Err("fixture window DPI owner/context mismatch".into());
        }
        let mut client = RECT::default();
        unsafe { GetClientRect(h, &mut client)? }
        let mut first = POINT {
            x: client.left,
            y: client.top,
        };
        let mut last = POINT {
            x: client.right,
            y: client.bottom,
        };
        if client.left != 0
            || client.top != 0
            || !unsafe { ClientToScreen(h, &mut first) }.as_bool()
            || !unsafe { ClientToScreen(h, &mut last) }.as_bool()
        {
            return Err("fixture client/screen transform unverified".into());
        }
        if last.x.checked_sub(first.x) != Some(client.right)
            || last.y.checked_sub(first.y) != Some(client.bottom)
        {
            return Err("fixture raw physical client extent mismatch".into());
        }
        r[i] = ScreenRect {
            left: first.x,
            top: first.y,
            right: last.x,
            bottom: last.y,
        };
        dpi[i] = unsafe { GetDpiForWindow(h) };
    }
    let g = NativeGeometry { rects: r, dpi };
    if !admit_native(g) {
        return Err("unknown/mixed DPI or clipped/overlapping/unsafe fixture geometry".into());
    }
    Ok(g)
}
fn point(lp: LPARAM) -> POINT {
    POINT {
        x: (lp.0 as u16 as i16) as i32,
        y: ((lp.0 >> 16) as u16 as i16) as i32,
    }
}
fn pane_match(panes: [HWND; 2], h: HWND) -> Option<usize> {
    match (own(panes[0], h), own(panes[1], h)) {
        (true, false) => Some(0),
        (false, true) => Some(1),
        _ => None,
    }
}
unsafe fn route(
    stage: &Stage,
    hwnd: HWND,
    wp: WPARAM,
    lp: LPARAM,
    origin: Origin,
    geometry: NativeGeometry,
) -> Option<usize> {
    let pane = pane_match(stage.panes, hwnd)?;
    let p = point(lp);
    if !event_at(stage.geometry, geometry, pane + 1, p.x, p.y)
        || stage.panes[pane] != hwnd
        || !exact_owned(hwnd)
        || stage.phase.map(|v| if v == 3 { 0 } else { v }) != Some(pane)
        || GetForegroundWindow() != stage.root
        || IsIconic(stage.root).as_bool()
        || !IsWindowVisible(stage.root).as_bool()
        || !stage
            .panes
            .iter()
            .all(|p| exact_owned(*p) && own(stage.root, *p) && IsWindowVisible(*p).as_bool())
        || origin == Origin::Unknown
        || wp.0 & 0xffff != 0
        || [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            .any(|k| GetKeyState(k.0 as i32) < 0)
        || pane_match(stage.panes, GetFocus()) != Some(pane)
        || pane_match(
            stage.panes,
            WindowFromPoint(POINT {
                x: (lp.0 as u16 as i16) as i32,
                y: ((lp.0 >> 16) as u16 as i16) as i32,
            }),
        ) != Some(pane)
    {
        return None;
    }
    Some(pane)
}
unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        CLOSED.with(|c| c.set(true));
    }
    if msg == WM_CLOSE {
        CLOSED.with(|c| c.set(true));
        return LRESULT(0);
    }
    // Once the baseline exists, own DPI-change messages revoke the entire
    // diagnostic run; never clear this latch between phases. Geometry moves
    // are checked, not consumed. No hooks are installed.
    if matches!(
        msg,
        WM_DPICHANGED
            | WM_DPICHANGED_BEFOREPARENT
            | WM_DPICHANGED_AFTERPARENT
            | WM_MOVE
            | WM_SIZE
            | WM_WINDOWPOSCHANGED
    ) {
        STAGE.with(|s| match s.try_borrow() {
            Ok(b) => {
                if let Some(a) = b.as_ref() {
                    if matches!(
                        msg,
                        WM_DPICHANGED | WM_DPICHANGED_BEFOREPARENT | WM_DPICHANGED_AFTERPARENT
                    ) || native_geometry(a.root, a.panes, a.foreign).ok() != Some(a.geometry)
                    {
                        DPI_DIRTY.with(|c| c.set(true));
                    }
                }
            }
            Err(_) => DPI_DIRTY.with(|c| c.set(true)),
        });
    }
    if (msg == WM_ACTIVATE && wp.0 & 0xffff == WA_INACTIVE as usize) || msg == WM_KILLFOCUS {
        STAGE.with(|s| match s.try_borrow_mut() {
            Ok(mut b) => {
                if let Some(a) = b.as_mut() {
                    if a.phase.is_some() && !a.claims.is_empty() {
                        a.overflow = true
                    }
                }
            }
            Err(_) => AMBIGUOUS.with(|c| c.set(true)),
        });
    }
    if msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL {
        // Read metadata synchronously inside our own WndProc before anything COM-related.
        let mut source = INPUT_MESSAGE_SOURCE::default();
        let origin = if GetCurrentInputMessageSource(&mut source).is_ok()
            && source.deviceType == IMDT_MOUSE
        {
            match source.originId {
                IMO_HARDWARE => Origin::HardwareLabel,
                IMO_INJECTED => Origin::Injected,
                _ => Origin::Unknown,
            }
        } else {
            Origin::Unknown
        };
        STAGE.with(|s| {
            if let Ok(mut b) = s.try_borrow_mut() {
                if let Some(stage) = b.as_mut() {
                    if stage.phase.is_some() {
                        let geometry = native_geometry(stage.root, stage.panes, stage.foreign);
                        if DPI_DIRTY.with(Cell::get)
                            || geometry.as_ref().ok() != Some(&stage.geometry)
                        {
                            DPI_DIRTY.with(|c| c.set(true));
                            stage.overflow = true;
                            return;
                        }
                        let geometry = geometry.expect("verified exact own geometry");
                        if stage.claims.len() >= 8 {
                            stage.overflow = true
                        } else {
                            let valid_foreign = stage.phase == Some(2)
                                && h == stage.foreign
                                && event_at(stage.geometry, geometry, 3, point(lp).x, point(lp).y)
                                && exact_owned(h)
                                && GetForegroundWindow() == h
                                && IsWindowVisible(h).as_bool()
                                && !IsIconic(h).as_bool()
                                && msg == WM_MOUSEWHEEL
                                && (wp.0 >> 16) as i16 == -120
                                && origin != Origin::Unknown
                                && wp.0 & 0xffff == 0
                                && own(h, GetFocus())
                                && own(
                                    h,
                                    WindowFromPoint(POINT {
                                        x: (lp.0 as u16 as i16) as i32,
                                        y: ((lp.0 >> 16) as u16 as i16) as i32,
                                    }),
                                );
                            if valid_foreign {
                                stage.foreign_count += 1
                            }
                            let pane = if msg == WM_MOUSEWHEEL {
                                route(stage, h, wp, lp, origin, geometry)
                            } else {
                                None
                            };
                            stage.claims.push(Observed {
                                pane,
                                delta: (wp.0 >> 16) as i16,
                                origin,
                                at: Instant::now(),
                            });
                        }
                    }
                }
            } else {
                AMBIGUOUS.with(|c| c.set(true));
            }
        });
    }
    // No custom forwarding, consumption or manipulation of wheel messages.
    DefWindowProcW(h, msg, wp, lp)
}
fn pump() -> R<()> {
    unsafe {
        let mut m = MSG::default();
        // Finite batch avoids an unbounded flooding loop.
        for _ in 0..256 {
            if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                break;
            }
            if m.message == WM_QUIT {
                return Err("quit".into());
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    if CLOSED.with(Cell::get) {
        return Err("fixture closed or interrupted".into());
    }
    if DPI_DIRTY.with(Cell::get) {
        return Err("fixture DPI/physical geometry drift".into());
    }
    Ok(())
}
fn until<T>(seconds: u64, mut get: impl FnMut() -> Option<T>) -> R<T> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        pump()?;
        if let Some(v) = get() {
            return Ok(v);
        }
        if Instant::now() >= deadline {
            return Err("bounded callback deadline".into());
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}
fn pause(seconds: u64) -> R<()> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    until(seconds + 1, || (Instant::now() >= deadline).then_some(()))
}
fn emit(v: Value) {
    println!("{v}");
    let _ = std::io::stdout().flush();
}
fn take_pw(s: PWSTR) -> String {
    CoTaskMemPWSTR::from(s).to_string()
}
fn runtime_folder(folder: Option<&HSTRING>) -> PCWSTR {
    folder.map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr()))
}
fn version_available(folder: Option<&HSTRING>) -> R<String> {
    let mut s = PWSTR::null();
    unsafe { GetAvailableCoreWebView2BrowserVersionString(runtime_folder(folder), &mut s)? }
    Ok(take_pw(s))
}
fn live_process(pid: u32, expected: &Path, after_start: u64) -> R<(u32, u64)> {
    if pid == 0 {
        return Err("browser PID absent".into());
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)? };
    let result = (|| -> R<(u32, u64)> {
        let mut path = vec![0u16; 32768];
        let mut n = path.len() as u32;
        let (mut born, mut exit, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut n,
            )?;
            GetProcessTimes(handle, &mut born, &mut exit, &mut kernel, &mut user)?;
        }
        let time = (u64::from(born.dwHighDateTime) << 32) | u64::from(born.dwLowDateTime);
        if time < after_start {
            return Err("browser process predates isolated launch".into());
        }
        use std::os::windows::ffi::OsStringExt;
        let actual =
            PathBuf::from(std::ffi::OsString::from_wide(&path[..n as usize])).canonicalize()?;
        if actual != expected {
            return Err("browser process image differs from expected verified runtime path".into());
        }
        Ok((pid, time))
    })();
    let _ = unsafe { CloseHandle(handle) };
    result
}
fn check_controllers(
    c: &[Controller; 2],
    parents: [HWND; 2],
    expected: &Path,
    started: u64,
) -> R<(u32, u64)> {
    let mut pid = [0u32; 2];
    for i in 0..2 {
        let mut h = HWND::default();
        let mut private = BOOL::default();
        unsafe {
            c[i].0.ParentWindow(&mut h)?;
            let core = c[i].0.CoreWebView2()?;
            core.BrowserProcessId(&mut pid[i])?;
            core.cast::<ICoreWebView2_13>()?
                .Profile()?
                .IsInPrivateModeEnabled(&mut private)?;
        }
        if h != parents[i] || !exact_owned(h) || !private.as_bool() {
            return Err("controller identity or private profile mismatch".into());
        }
    }
    if pid[0] != pid[1] {
        return Err("fixture controllers did not share isolated browser process".into());
    }
    live_process(pid[0], expected, started)
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
struct Windows(Vec<HWND>);
impl Drop for Windows {
    fn drop(&mut self) {
        for h in self.0.iter().rev() {
            unsafe {
                let _ = DestroyWindow(*h);
            }
        }
    }
}
impl Windows {
    fn make(
        &mut self,
        title: PCWSTR,
        parent: Option<HWND>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> R<HWND> {
        let module = unsafe { GetModuleHandleW(None)? };
        let style = if parent.is_some() {
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS
        } else {
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN
        };
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("LiteRustHostInputFixture"),
                title,
                style,
                x,
                y,
                w,
                h,
                parent,
                None,
                Some(HINSTANCE(module.0)),
                None,
            )?
        };
        self.0.push(hwnd);
        if !exact_owned(hwnd) {
            return Err("window owner mismatch".into());
        }
        Ok(hwnd)
    }
}
struct Controller(ICoreWebView2Controller);
impl Drop for Controller {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Close();
        }
    }
}
fn environment(profile: &Path, folder: Option<&HSTRING>) -> R<ICoreWebView2Environment> {
    let value = Rc::new(RefCell::new(None));
    let cb = value.clone();
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |r, v| {
        *cb.borrow_mut() = Some((r, v));
        Ok(())
    }));
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            runtime_folder(folder),
            &HSTRING::from(profile.as_os_str()),
            None::<&ICoreWebView2EnvironmentOptions>,
            &handler,
        )?
    }
    let (r, env) = until(25, || value.borrow_mut().take())?;
    r?;
    env.ok_or("environment absent".into())
}
fn controller(env: &ICoreWebView2Environment, parent: HWND, enabled: bool) -> R<Controller> {
    let env10 = env.cast::<ICoreWebView2Environment10>()?;
    let opts = unsafe { env10.CreateCoreWebView2ControllerOptions()? };
    let opts4 = opts.cast::<ICoreWebView2ControllerOptions4>()?;
    let mut b = BOOL::default();
    unsafe { opts4.AllowHostInputProcessing(&mut b)? }
    if b.as_bool() {
        return Err("unexpected default AllowHostInputProcessing".into());
    }
    unsafe {
        opts.SetIsInPrivateModeEnabled(true)?;
        if enabled {
            opts4.SetAllowHostInputProcessing(true)?
        }
        opts4.AllowHostInputProcessing(&mut b)?;
    }
    if b.as_bool() != enabled {
        return Err("Options4 readback mismatch".into());
    }
    let value = Rc::new(RefCell::new(None));
    let cb = value.clone();
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |r, v| {
        *cb.borrow_mut() = Some((r, v));
        Ok(())
    }));
    unsafe { env10.CreateCoreWebView2ControllerWithOptions(parent, &opts, &handler)? }
    let (r, v) = until(25, || value.borrow_mut().take())?;
    r?;
    let c = Controller(v.ok_or("controller absent")?);
    let mut actual = HWND::default();
    unsafe {
        c.0.ParentWindow(&mut actual)?;
        c.0.SetBounds(RECT {
            left: 0,
            top: 0,
            right: 330,
            bottom: 330,
        })?;
        c.0.SetIsVisible(true)?
    }
    if actual != parent || !exact_owned(parent) {
        return Err("controller parent mismatch".into());
    }
    Ok(c)
}
fn configure(
    env: &ICoreWebView2Environment,
    core: &ICoreWebView2,
    index: usize,
) -> R<Rc<Cell<u32>>> {
    let url = URLS[index];
    let loaded = Rc::new(Cell::new(0u32));
    let c = loaded.clone();
    let once = Rc::new(Cell::new(false));
    let mut t = 0;
    unsafe {
        let settings = core.Settings()?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    let mut raw = PWSTR::null();
                    a.Uri(&mut raw)?;
                    let valid = take_pw(raw) == url && !once.replace(true);
                    a.SetCancel(!valid)?;
                    if !valid {
                        CLOSED.with(|c| c.set(true));
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, a| {
                if let Some(a) = a {
                    a.SetCancel(true)?
                }
                Ok(())
            })),
            &mut t,
        )?;
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, a| {
                if let Some(a) = a {
                    a.SetHandled(true)?
                }
                Ok(())
            })),
            &mut t,
        )?;
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, a| {
                if let Some(a) = a {
                    a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?
                }
                Ok(())
            })),
            &mut t,
        )?;
        core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, a| {
                if let Some(a) = a {
                    a.SetCancel(true)?;
                    a.SetHandled(true)?
                }
                Ok(())
            })),
            &mut t,
        )?;
        core.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        let env = env.clone();
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, a| {
                let Some(a) = a else { return Ok(()) };
                let mut raw = PWSTR::null();
                a.Request()?.Uri(&mut raw)?;
                let accepted = take_pw(raw) == url;
                let stream = SHCreateMemStream(Some(if accepted { HTML.as_bytes() } else { b"" }));
                if accepted && stream.is_none() {
                    return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                        0x80004005u32 as i32,
                    )));
                }
                let response = env.CreateWebResourceResponse(
                    stream.as_ref(),
                    if accepted { 200 } else { 403 },
                    if accepted { w!("OK") } else { w!("Forbidden") },
                    w!("Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\n"),
                )?;
                a.SetResponse(&response)?;
                Ok(())
            })),
            &mut t,
        )?;
        core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(|_, _| {
                CLOSED.with(|c| c.set(true));
                Ok(())
            })),
            &mut t,
        )?;
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, a| {
                let mut ok = BOOL::default();
                if let Some(a) = a {
                    a.IsSuccess(&mut ok)?
                }
                c.set(if ok.as_bool() {
                    c.get().saturating_add(1)
                } else {
                    u32::MAX
                });
                Ok(())
            })),
            &mut t,
        )?;
        core.Navigate(&HSTRING::from(url))?;
    }
    Ok(loaded)
}
fn cdp(core: &ICoreWebView2, method: &str, params: Value) -> R<Value> {
    Ok(cdp_timed(core, method, params)?.0)
}
fn cdp_timed(core: &ICoreWebView2, method: &str, params: Value) -> R<(Value, Instant)> {
    let val = Rc::new(RefCell::new(None));
    let c = val.clone();
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |e, s| {
        *c.borrow_mut() = Some((e, s, Instant::now()));
        Ok(())
    }));
    unsafe {
        core.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(params.to_string()),
            &handler,
        )?
    }
    let (e, s, at) = until(8, || val.borrow_mut().take())?;
    e?;
    if s.len() > 8192 {
        return Err("CDP reply too large".into());
    }
    let v: Value = serde_json::from_str(&s)?;
    if !v.is_object() || v.get("error").is_some() || v.get("exceptionDetails").is_some() {
        return Err("CDP reply invalid".into());
    }
    Ok((v, at))
}
struct Probe {
    core: ICoreWebView2,
    stamp: (String, String),
    object: String,
    index: usize,
    loaded: Rc<Cell<u32>>,
}
impl Probe {
    fn start(core: ICoreWebView2, index: usize, loaded: Rc<Cell<u32>>) -> R<Self> {
        until(12, || (loaded.get() != 0).then_some(()))?;
        if loaded.get() != 1 {
            return Err("fixture navigation failed".into());
        }
        let stamp =
            previous_model::stamp(&cdp(&core, "Page.getFrameTree", json!({}))?, URLS[index])?;
        let world = cdp(
            &core,
            "Page.createIsolatedWorld",
            json!({"frameId":stamp.0,"worldName":"LiteRustHostFixture","grantUniveralAccess":false}),
        )?;
        let context = world
            .get("executionContextId")
            .and_then(Value::as_u64)
            .filter(|&c| c > 0 && c <= i32::MAX as u64)
            .ok_or("no isolated context")?;
        let expr = format!(
            "(()=>{{if(location.href!=={})return null;return({OBSERVER})}})()",
            json!(URLS[index])
        );
        let res = cdp(
            &core,
            "Runtime.evaluate",
            json!({"expression":expr,"contextId":context,"objectGroup":"LiteRustHostFixture","returnByValue":false,"silent":true,"userGesture":false}),
        )?;
        let object = res
            .pointer("/result/objectId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() < 256 && !s.chars().any(char::is_control))
            .ok_or("observer identity absent")?
            .to_owned();
        Ok(Self {
            core,
            stamp,
            object,
            index,
            loaded,
        })
    }
    fn verify(&self) -> R<()> {
        let current = previous_model::stamp(
            &cdp(&self.core, "Page.getFrameTree", json!({}))?,
            URLS[self.index],
        )?;
        if current != self.stamp || self.loaded.get() != 1 {
            return Err("fixture document changed".into());
        }
        Ok(())
    }
    fn call(&self, body: &str) -> R<Value> {
        Ok(self.call_timed(body)?.0)
    }
    fn call_timed(&self, body: &str) -> R<(Value, Instant)> {
        self.verify()?;
        let (r, at) = cdp_timed(
            &self.core,
            "Runtime.callFunctionOn",
            json!({"objectId":self.object,"functionDeclaration":body,"returnByValue":true,"silent":true,"userGesture":false}),
        )?;
        self.verify()?;
        Ok((
            r.pointer("/result/value")
                .cloned()
                .ok_or("no fixture value")?,
            at,
        ))
    }
    fn sample(&self) -> R<(Motion, Instant)> {
        let (r, at) = self.call_timed("function(){return this.sample()}")?;
        let read = |k: &str| {
            r.get(k)
                .and_then(Value::as_u64)
                .filter(|&v| v <= 65535)
                .map(|v| v as u32)
                .ok_or("invalid fixture count")
        };
        let y = r
            .get("y")
            .and_then(Value::as_i64)
            .filter(|v| (0..=10000).contains(v))
            .ok_or("invalid fixture offset")?;
        let direction = r
            .get("direction")
            .and_then(Value::as_i64)
            .filter(|v| (-1..=1).contains(v))
            .ok_or("invalid fixture direction")?;
        let age_ms = match r.get("age_ms") {
            Some(Value::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .filter(|&a| a <= 300000)
                    .ok_or("invalid fixture age")?,
            ),
            _ => return Err("missing age".into()),
        };
        Ok((
            Motion {
                trusted: read("trusted")?,
                rejected: read("rejected")?,
                y: y as i32,
                direction: direction as i32,
                age_ms,
            },
            at,
        ))
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        let _ = cdp(
            &self.core,
            "Runtime.releaseObjectGroup",
            json!({"objectGroup":"LiteRustHostFixture"}),
        );
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DpiAdmission {
    native: NativeGeometry,
    css: [CssFingerprint; 2],
}
impl DpiAdmission {
    fn receipt(self) -> Value {
        json!({"context":"per-monitor-v2","dpi":self.native.dpi,"rects":self.native.rects.map(ScreenRect::coords),
            "css":self.css.map(|c|[c.width,c.height,c.dpr_ppm,c.raster_ppm]),"zoom_ppm":1_000_000,"visual_scale_ppm":1_000_000,"bounds_mode":"raw_pixels"})
    }
}
fn dpi_admission(
    root: HWND,
    parents: [HWND; 2],
    foreign: HWND,
    controllers: &[Controller; 2],
    probes: &[Probe; 2],
) -> R<DpiAdmission> {
    let native = native_geometry(root, parents, foreign)?;
    let mut css = Vec::new();
    for i in 0..2 {
        let c = &controllers[i].0;
        let c3 = c.cast::<ICoreWebView2Controller3>()?;
        let mut bounds = RECT::default();
        let mut zoom = 0.;
        let mut raster = 0.;
        let mut mode = COREWEBVIEW2_BOUNDS_MODE::default();
        let mut h = HWND::default();
        unsafe {
            c.ParentWindow(&mut h)?;
            c.Bounds(&mut bounds)?;
            c.ZoomFactor(&mut zoom)?;
            c3.RasterizationScale(&mut raster)?;
            c3.BoundsMode(&mut mode)?
        }
        if h != parents[i] {
            return Err("DPI sample controller owner mismatch".into());
        }
        let v=probes[i].call("function(){if(!window.visualViewport)return null;return {width:window.innerWidth,height:window.innerHeight,dpr:window.devicePixelRatio,visual:window.visualViewport.scale}}")?;
        let dim = |k: &str| {
            v.get(k)
                .and_then(Value::as_u64)
                .filter(|&n| n > 0 && n <= 65535)
                .map(|n| n as u32)
                .ok_or("CSS viewport extent missing")
        };
        let scale = |k: &str| {
            v.get(k)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
                .ok_or("CSS scale missing or invalid")
        };
        let sample = CssGeometry {
            width: dim("width")?,
            height: dim("height")?,
            dpr: scale("dpr")?,
            visual_scale: scale("visual")?,
            zoom,
            raster_scale: raster,
            bounds: ScreenRect {
                left: bounds.left,
                top: bounds.top,
                right: bounds.right,
                bottom: bounds.bottom,
            },
            raw_pixels: mode == COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS,
        };
        css.push(
            admit_css(native.dpi[i + 1], native.rects[i + 1], sample)
                .ok_or("controller/raw pixel/CSS viewport or scale mismatch")?,
        );
    }
    if DPI_DIRTY.with(Cell::get) || native_geometry(root, parents, foreign)? != native {
        return Err("DPI/geometry changed during CSS observation".into());
    }
    Ok(DpiAdmission {
        native,
        css: css.try_into().map_err(|_| "expected two DPI witnesses")?,
    })
}
fn sample(probes: &[Probe; 2]) -> R<([Motion; 2], [Instant; 2])> {
    let (a, at) = probes[0].sample()?;
    let (b, bt) = probes[1].sample()?;
    Ok(([a, b], [at, bt]))
}
struct PhaseResult {
    records: Vec<Input>,
    foreign: u32,
    after: [Motion; 2],
}
fn phase(i: usize, seconds: u64, probes: &[Probe; 2]) -> R<PhaseResult> {
    let reset = || {
        STAGE.with(|s| {
            let mut b = s.borrow_mut();
            let stage = b.as_mut().unwrap();
            stage.claims.clear();
            stage.foreign_count = 0;
            stage.overflow = false;
            stage.phase = Some(i);
        })
    };
    reset();
    AMBIGUOUS.with(|c| c.set(false));
    emit(
        json!({"stage":(["left","right","foreign","cancelled-left"][i]),"wait_seconds":seconds,"instruction":"focus the named fixture window; move wheel down exactly one notch"}),
    );
    pause(seconds)?;
    // Sample while still recording any extra native message. A race is rejected.
    let (m, t) = sample(probes)?;
    STAGE.with(|s| s.borrow_mut().as_mut().unwrap().phase = None);
    let (records, foreign) = STAGE.with(|s| {
        let b = s.borrow();
        let stage = b.as_ref().unwrap();
        if stage.overflow || AMBIGUOUS.with(Cell::get) {
            return Err("ambiguous, overflow or interrupted wheel stage");
        }
        let now = t[if i == 1 { 1 } else { 0 }];
        if stage.claims.iter().any(|r| r.at > now) {
            return Err("wheel arrived after sample");
        }
        Ok((
            stage
                .claims
                .iter()
                .map(|r| Input {
                    pane: r.pane,
                    delta: r.delta,
                    origin: r.origin,
                    age_ms: now.saturating_duration_since(r.at).as_millis() as u64,
                })
                .collect::<Vec<_>>(),
            stage.foreign_count,
        ))
    })?;
    let owner_after = STAGE.with(|s| {
        let b = s.borrow();
        let stage = b.as_ref().unwrap();
        unsafe {
            if i == 2 {
                GetForegroundWindow() == stage.foreign && own(stage.foreign, GetFocus())
            } else {
                GetForegroundWindow() == stage.root
                    && pane_match(stage.panes, GetFocus()) == Some(if i == 1 { 1 } else { 0 })
            }
        }
    });
    if !owner_after {
        return Err("fixture owner/focus changed before sample".into());
    }
    emit(
        json!({"sample":(["left","right","foreign","cancelled-left"][i]),"host_count":records.len(),"trusted":m.map(|v|v.trusted),"rejected":m.map(|v|v.rejected),"root_y":m.map(|v|v.y)}),
    );
    Ok(PhaseResult {
        records,
        foreign,
        after: m,
    })
}
pub(crate) fn run() -> R<()> {
    establish_dpi()?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (enabled,expected,image,fixed)=match args.as_slice(){
        [a,b,c,d] if a=="--synthetic-own-windows"&&matches!(b.as_str(),"A"|"B")&&supported(c)=>{
            let path=Path::new(d);
            if !path.is_absolute()||!path.file_name().is_some_and(|n|n.to_string_lossy().eq_ignore_ascii_case("msedgewebview2.exe")){
                return Err("expected verified absolute runtime executable".into())
            }
            (b=="B",c,path.canonicalize()?,None)
        }
        [a,b,c,root,cab,manifest,exe] if a=="--synthetic-own-windows-fixed"&&matches!(b.as_str(),"A"|"B")=>{
            let p=crate::fixed::Prepared::admit(root,c,cab,manifest,exe)?;
            (b=="B",c,p.image().canonicalize()?,Some(p))
        }
        _=>return Err("usage: --synthetic-own-windows A|B <exact installed version> <preverified absolute msedgewebview2.exe> OR --synthetic-own-windows-fixed A|B <exact version> <preprepared dedicated fixture root> <CAB SHA256> <manifest SHA256> <image SHA256>".into())
    };
    // One immutable selection used in both public APIs. The Fixed branch always
    // passes a non-null path and never retries with installed Runtime.
    let selected_folder = fixed
        .as_ref()
        .map(|p| HSTRING::from(p.runtime().as_os_str()));
    let launched_after = 116444736000000000u64
        + u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
                / 100,
        )?;
    if std::env::vars_os().any(|(k, _)| {
        k.to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("WEBVIEW2_")
    }) {
        return Err("runtime environment override present".into());
    }
    let preflight = version_available(selected_folder.as_ref())?;
    if !supported(&preflight) || &preflight != expected {
        return Err("unsupported or unexpected selected runtime; no fallback".into());
    }
    emit(
        json!({"preflight_version":preflight,"runtime_selection":if fixed.is_some(){"fixed-preprepared"}else{"installed"},"enable_host_processing":enabled,"physical_hid_claim":false}),
    );
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _sta = Apartment;
    let profile_parent = fixed
        .as_ref()
        .map_or_else(std::env::temp_dir, |p| p.root().to_path_buf());
    let profile = profile_parent.join(format!(
        "literust-host-input-fixture-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&profile)?;
    let env = environment(&profile, selected_folder.as_ref())?;
    let mut folder = PWSTR::null();
    unsafe {
        env.cast::<ICoreWebView2Environment7>()?
            .UserDataFolder(&mut folder)?
    }
    if PathBuf::from(take_pw(folder)).canonicalize()? != profile.canonicalize()? {
        return Err("environment UDF override".into());
    }
    let mut ver = PWSTR::null();
    unsafe { env.BrowserVersionString(&mut ver)? }
    if take_pw(ver) != *expected {
        return Err("live environment version differs; no fallback".into());
    }
    let module: HMODULE = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: HINSTANCE(module.0),
        hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(
            (windows::Win32::Graphics::Gdi::COLOR_WINDOW.0 + 1) as _,
        ),
        lpszClassName: w!("LiteRustHostInputFixture"),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err("fixture class unavailable".into());
    }
    let mut windows = Windows(Vec::new());
    let root = windows.make(
        w!("LiteRust diagnostic LEFT and RIGHT"),
        None,
        30,
        30,
        700,
        390,
    )?;
    let parents = [
        windows.make(w!("Left own pane"), Some(root), 5, 5, 330, 330)?,
        windows.make(w!("Right own pane"), Some(root), 340, 5, 330, 330)?,
    ];
    let foreign = windows.make(
        w!("LiteRust diagnostic FOREIGN own window"),
        None,
        760,
        30,
        320,
        240,
    )?;
    if parents[0] == parents[1] || parents.iter().any(|p| *p == root || !own(root, *p)) {
        return Err("distinct owner check".into());
    }
    let c = [
        controller(&env, parents[0], enabled)?,
        controller(&env, parents[1], enabled)?,
    ];
    let instance = check_controllers(&c, parents, &image, launched_after)?;
    emit(
        json!({"own_fixture_pid":std::process::id(),"own_runtime_pid":instance.0,"profile_leaf":profile.file_name().and_then(|x|x.to_str()),"live_runtime_version":expected,"options4_verified":true,"exact_runtime_image_verified":true}),
    );
    let core = [unsafe { c[0].0.CoreWebView2()? }, unsafe {
        c[1].0.CoreWebView2()?
    }];
    let loaded = [configure(&env, &core[0], 0)?, configure(&env, &core[1], 1)?];
    unsafe {
        let _ = ShowWindow(root, SW_SHOW);
    }
    let probes = [
        Probe::start(core[0].clone(), 0, loaded[0].clone())?,
        Probe::start(core[1].clone(), 1, loaded[1].clone())?,
    ];
    // Baseline is measured on both panes after visible documents exist.
    let admitted = dpi_admission(root, parents, foreign, &c, &probes)?;
    emit(json!({"dpi_admission":admitted.receipt()}));
    let checked = || -> R<()> {
        if check_controllers(&c, parents, &image, launched_after)? != instance {
            return Err("browser process instance changed".into());
        }
        if dpi_admission(root, parents, foreign, &c, &probes)? != admitted {
            return Err("DPI/geometry/CSS witness changed".into());
        }
        Ok(())
    };
    STAGE.with(|s| {
        *s.borrow_mut() = Some(Stage {
            root,
            panes: parents,
            foreign,
            geometry: admitted.native,
            phase: None,
            claims: Vec::new(),
            foreign_count: 0,
            overflow: false,
        })
    });
    checked()?;
    let (mut before, _) = sample(&probes)?;
    if before
        .iter()
        .any(|m| m.y != 0 || m.trusted != 0 || m.rejected != 0)
    {
        return Err("not a clean baseline".into());
    }
    let mut delivered = [false; 2];
    let mut page_motion = [false; 2];
    for i in 0..2 {
        checked()?;
        let observed = phase(i, 12, &probes)?;
        let after = observed.after;
        checked()?;
        let result = correlates(i, &before, &after, &observed.records);
        delivered[i] = result.is_some();
        let peer = 1 - i;
        page_motion[i] = after[i].trusted == before[i].trusted + 1
            && after[i].rejected == before[i].rejected
            && after[i].direction == 1
            && after[i].y > before[i].y
            && after[peer].y == before[peer].y
            && after[peer].trusted == before[peer].trusted
            && after[peer].rejected == before[peer].rejected
            && after[peer].direction == before[peer].direction;
        emit(
            json!({"pane":i,"host_correlation":delivered[i],"page_motion":page_motion[i],"origin":result.map(|o|format!("{o:?}")),"hardware_proof":false,"causal_attribution":false}),
        );
        before = after;
    }
    unsafe {
        let _ = ShowWindow(foreign, SW_SHOW);
    }
    checked()?;
    let observed = phase(2, 12, &probes)?;
    checked()?;
    let after = observed.after;
    let stable = before.iter().zip(after).all(|(a, b)| {
        a.y == b.y
            && a.trusted == b.trusted
            && a.rejected == b.rejected
            && a.direction == b.direction
    });
    let foreign_ok = observed.foreign == 1
        && observed.records.len() == 1
        && observed.records[0].pane.is_none()
        && stable;
    // A fixture-only cancel listener participates before the existing observer on the bubble path.
    let installed=probes[0].call("function(){document.addEventListener('wheel',e=>e.preventDefault(),{capture:true,passive:false,once:true});return true}")?;
    checked()?;
    let cancelled = phase(3, 12, &probes)?;
    checked()?;
    let same = |a: Motion, b: Motion| {
        a.y == b.y
            && a.trusted == b.trusted
            && a.rejected == b.rejected
            && a.direction == b.direction
    };
    let cancelled_ok = installed == Value::Bool(true)
        && cancelled.after[0].y == after[0].y
        && cancelled.after[0].trusted == after[0].trusted
        && cancelled.after[0].rejected == after[0].rejected + 1
        && same(cancelled.after[1], after[1])
        && (!enabled
            || matches!(cancelled.records.as_slice(),[i] if i.pane==Some(0)&&i.delta==-120&&i.origin!=Origin::Unknown));
    let after = cancelled.after;
    checked()?;
    AMBIGUOUS.with(|c| c.set(false));
    // Local script motion never carries a native source token. Reject concurrent host wheel.
    STAGE.with(|s| {
        let mut state = s.borrow_mut();
        let a = state.as_mut().unwrap();
        a.phase = Some(4);
        a.claims.clear();
        a.overflow = false;
    });
    let script =
        probes[0].call("function(){document.scrollingElement.scrollTop+=120;return true}")?;
    let (script_after, _) = sample(&probes)?;
    let script_ok = script == Value::Bool(true)
        && script_after[0].y > after[0].y
        && script_after[0].trusted == after[0].trusted
        && script_after[0].rejected == after[0].rejected
        && same(script_after[1], after[1]);
    let triggered=probes[0].call("function(){window.dispatchEvent(new WheelEvent('wheel',{deltaY:120,cancelable:true}));return true}")?;
    let (untrusted_after, _) = sample(&probes)?;
    let untrusted_ok = triggered == Value::Bool(true)
        && untrusted_after[0].y == script_after[0].y
        && untrusted_after[0].trusted == script_after[0].trusted
        && untrusted_after[0].rejected == script_after[0].rejected + 1
        && same(untrusted_after[1], script_after[1]);
    let no_control_wheel = STAGE.with(|s| {
        let mut state = s.borrow_mut();
        let a = state.as_mut().unwrap();
        a.phase = None;
        a.claims.is_empty() && !a.overflow && !AMBIGUOUS.with(Cell::get)
    });
    checked()?;
    // Evidence collection is already stopped; recheck the same signed payload
    // before publishing the result (the check does not pump input).
    if let Some(p) = &fixed {
        p.verify()?;
    }
    checked()?;
    emit(
        json!({"mode":if enabled{"B"}else{"A"},"host_correlations":delivered,"normal_page_motion":page_motion,"foreign_control":foreign_ok,"cancelled_control":cancelled_ok,"script_only_control":script_ok,"untrusted_control":untrusted_ok,"no_competing_host_input":no_control_wheel,"native_default_causality_proven":false,"physical_hid_proven":false,"dpi_witness_revalidated":true,"fixture_only":true}),
    );
    // Leave the unique disposable profile if runtime shutdown lingers.
    for p in &probes {
        let _ = p.call("function(){return this.dispose()}");
    }
    STAGE.with(|s| *s.borrow_mut() = None);
    if !no_control_wheel
        || !foreign_ok
        || !cancelled_ok
        || !script_ok
        || !untrusted_ok
        || !page_motion.iter().all(|x| *x)
        || (enabled && !delivered.iter().all(|x| *x))
    {
        return Err("inconclusive or failed fixture gates".into());
    }
    Ok(())
}
