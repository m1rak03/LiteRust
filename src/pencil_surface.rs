//! Windows child-only pencil surface, shared with the standalone native gate.
//! No page IPC, site script, global input hook/capture, persistence or focus theft.
//! Owner holds the Guard before dropping its WebView; callbacks may immediately
//! revoke through a weak handle. A dead instance can never reopen.
use crate::{
    pencil_drawing::{Color, Viewport},
    pencil_surface_ink::{CapturedStroke, Ink, Phase, Style},
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{EnableWindow, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            WindowsAndMessaging::*,
        },
    },
};
use wry::{WebView, WebViewExtWindows};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const KEY: COLORREF = COLORREF(0xff00ff);
const ACTIVE: COLORREF = COLORREF(0x504030);
// Keep a well-known class+marker for the native test to verify. No class-wide ink state.
const CLASS: PCWSTR = w!("LiteRustPencilSurface");
const MARKER: PCWSTR = w!("LiteRustPencilSurfaceOwner");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
#[derive(Clone, Copy)]
pub enum Notice {
    Stroke { count: usize, points: usize },
    Cancelled { count: usize },
    Revoked,
}

fn owned_pid(hwnd: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        !hwnd.is_invalid()
            && GetWindowThreadProcessId(hwnd, Some(&mut pid)) != 0
            && pid == std::process::id()
    }
}
fn rect(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        Some(r)
    }
}
fn client(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r).ok()?;
        Some(r)
    }
}
fn same_rect(a: RECT, b: RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}
fn parent(ctrl: &ICoreWebView2Controller, root: HWND) -> Option<HWND> {
    unsafe {
        let mut p = HWND::default();
        ctrl.ParentWindow(&mut p).ok()?;
        (owned_pid(root)
            && owned_pid(p)
            && GetParent(p).ok() == Some(root)
            && GetAncestor(p, GA_ROOT) == root
            && IsWindowVisible(p).as_bool())
        .then_some(p)
    }
}
fn origin(hwnd: HWND, x: i32, y: i32) -> Option<POINT> {
    unsafe {
        let mut p = POINT { x, y };
        ClientToScreen(hwnd, &mut p).as_bool().then_some(p)
    }
}
fn focus(root: HWND, p: HWND, toolbar: Option<HWND>) -> Option<HWND> {
    unsafe {
        if GetForegroundWindow() != root {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(0, &mut info).ok()?;
        let hwnd = info.hwndFocus;
        let under = |parent: HWND| hwnd == parent || IsChild(parent, hwnd).as_bool();
        // Normal WebView pointer interaction may capture during a trusted
        // control/page click. Never accept capture owned by another view.
        let capture_under =
            |p: HWND| info.hwndCapture == p || IsChild(p, info.hwndCapture).as_bool();
        (GetForegroundWindow() == root
            && info.hwndActive == root
            && IsWindowVisible(root).as_bool()
            && !IsIconic(root).as_bool()
            && !hwnd.is_invalid()
            && GetAncestor(hwnd, GA_ROOT) == root
            && (under(p) || toolbar.is_some_and(under))
            && (info.hwndCapture.is_invalid()
                || capture_under(p)
                || toolbar.is_some_and(capture_under))
            && info.hwndMenuOwner.is_invalid()
            && info.hwndMoveSize.is_invalid()
            && info.flags.0 & 0x1e == 0)
            .then_some(hwnd)
    }
}
fn sample(
    ctrl: &ICoreWebView2Controller,
    root: HWND,
    place: Placement,
    scroll_x: i32,
    scroll_y: i32,
) -> Option<(HWND, RECT, Viewport)> {
    unsafe {
        let p = parent(ctrl, root)?;
        let c = client(p)?;
        if place.x < 0
            || place.y < 0
            || place.width < 2
            || place.height < 2
            || place.x.checked_add(place.width)? > c.right
            || place.y.checked_add(place.height)? > c.bottom
        {
            return None;
        }
        let pos = origin(p, place.x, place.y)?;
        let dpi = u16::try_from(GetDpiForWindow(p)).ok()?;
        let mut zoom = 0.;
        ctrl.ZoomFactor(&mut zoom).ok()?;
        let bp = zoom * 10000.;
        if !bp.is_finite() || (bp - bp.round()).abs() > 1e-6 || !(2500.0..=50000.0).contains(&bp) {
            return None;
        }
        let v = Viewport {
            left: pos.x,
            top: pos.y,
            width: place.width as u32,
            height: place.height as u32,
            dpi,
            zoom_bp: bp.round() as u32,
            scroll_x,
            scroll_y,
        };
        v.normalize(0, 0)?;
        Some((p, c, v))
    }
}

/// Capture only native coordinates, DPI and WebView2 zoom. Caller supplies
/// independently verified CSS scroll and must revoke on any scroll / layout change.
pub fn observe_viewport(
    view: &WebView,
    root: HWND,
    place: Placement,
    scroll_x: i32,
    scroll_y: i32,
) -> Result<Viewport> {
    sample(&view.controller(), root, place, scroll_x, scroll_y)
        .map(|(_, _, v)| v)
        .ok_or_else(|| "unverified pencil viewport".into())
}

struct Instance {
    hwnd: HWND,
    root: HWND,
    parent: HWND,
    parent_client: RECT,
    controller: ICoreWebView2Controller,
    toolbar: Option<(HWND, ICoreWebView2Controller)>,
    place: Placement,
    viewport: Viewport,
    alive: Cell<bool>,
    checking: Cell<bool>,
    ink: RefCell<Ink>,
    // Both callbacks are UI-thread-only, non-panicking, non-blocking. admitted
    // must consult only host-owned lease state; notice must enqueue, not reenter.
    admitted: Rc<dyn Fn() -> bool>,
    notice: Rc<dyn Fn(Notice)>,
}
impl Instance {
    fn token(&self) -> usize {
        self as *const Self as usize
    }
    // The raw Rc slot uniquely identifies our still-live native instance,
    // even if its marker or parent was changed. This permits hiding/destroying
    // only OUR old child on invalidation, never a reused HWND.
    fn native_instance(&self) -> bool {
        unsafe {
            let mut name = [0u16; 64];
            let n = GetClassNameW(self.hwnd, &mut name);
            let expected = CLASS.as_wide();
            owned_pid(self.hwnd)
                && n > 0
                && name.get(..n as usize) == Some(expected)
                && GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as usize == self.token()
        }
    }
    fn attached(&self) -> bool {
        self.native_instance() && unsafe { GetPropW(self.hwnd, MARKER).0 as usize == self.token() }
    }
    fn current(&self) -> bool {
        if !self.alive.get() {
            return false;
        }
        // A native/COM call might pump messages. Never run nested admission
        // or give a late outer check the power to resurrect a revoked lease.
        if self.checking.replace(true) {
            self.revoke();
            return false;
        }
        let good = (|| unsafe {
            if !self.attached()
                || !(self.admitted)()
                || !self.alive.get()
                || !IsWindowVisible(self.hwnd).as_bool()
                || GetParent(self.hwnd).ok() != Some(self.parent)
                || GetAncestor(self.hwnd, GA_ROOT) != self.root
                || GetWindowLongPtrW(self.hwnd, GWL_STYLE) & WS_CHILD.0 as isize == 0
            {
                return Some(false);
            }
            let (p, r, v) = sample(
                &self.controller,
                self.root,
                self.place,
                self.viewport.scroll_x,
                self.viewport.scroll_y,
            )?;
            if p != self.parent || !same_rect(r, self.parent_client) || v != self.viewport {
                return Some(false);
            }
            let screen = RECT {
                left: v.left,
                top: v.top,
                right: v.left.checked_add(self.place.width)?,
                bottom: v.top.checked_add(self.place.height)?,
            };
            if !same_rect(rect(self.hwnd)?, screen) {
                return Some(false);
            }
            let t = match &self.toolbar {
                Some((expected, controller))
                    if parent(controller, self.root) == Some(*expected) =>
                {
                    Some(*expected)
                }
                Some(_) => return Some(false),
                None => None,
            };
            Some(focus(self.root, self.parent, t).is_some())
        })() == Some(true)
            && self.alive.get();
        self.checking.set(false);
        if !good {
            self.revoke();
        }
        good
    }
    fn revoke(&self) {
        if !self.alive.replace(false) {
            return;
        }
        self.ink.borrow_mut().revoke();
        if self.native_instance() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        (self.notice)(Notice::Revoked);
    }
    fn redraw(&self) -> bool {
        if !self.alive.get() || !self.attached() {
            return false;
        }
        if unsafe { InvalidateRect(Some(self.hwnd), None, false).as_bool() } {
            true
        } else {
            self.revoke();
            false
        }
    }
    fn path_point(&self, x: i32, y: i32) -> Option<crate::pencil_drawing::Point> {
        let q = self.viewport.normalize(x, y)?;
        let p = origin(self.hwnd, x, y)?;
        (unsafe { WindowFromPoint(p) } == self.hwnd).then_some(q)
    }
}
#[derive(Clone)]
pub struct Revoker(Weak<Instance>);
impl Revoker {
    /// Invalidate synchronously, erase pending and committed transient ink, hide
    /// the verified child; owning Surface will destroy it. No re-admission.
    pub fn revoke(&self) {
        if let Some(i) = self.0.upgrade() {
            i.revoke()
        }
    }
}
fn color(s: Style) -> COLORREF {
    match s.color {
        Color::Amber => COLORREF(0x44ddfc),
        Color::Blue => COLORREF(0xff9848),
        Color::Graphite => COLORREF(0x302823),
    }
}
unsafe fn stroke(dc: HDC, v: Viewport, path: &CapturedStroke) -> bool {
    let s = path.style();
    let pen = CreatePen(
        PS_SOLID,
        (i32::from(s.width.dip()) * i32::from(v.dpi) + 48) / 96,
        color(s),
    );
    if pen.is_invalid() {
        return false;
    }
    let old = SelectObject(dc, pen.into());
    if old.is_invalid() {
        let _ = DeleteObject(pen.into());
        return false;
    }
    let ok = path.points().iter().enumerate().all(|(j, p)| {
        let Some((x, y)) = v.pixel(*p) else {
            return false;
        };
        if j == 0 {
            MoveToEx(dc, x, y, None).as_bool()
        } else {
            LineTo(dc, x, y).as_bool()
        }
    });
    SelectObject(dc, old);
    let _ = DeleteObject(pen.into());
    ok
}
unsafe fn paint(i: &Instance) {
    if !i.current() {
        return;
    }
    let (phase, paths, pending) = {
        let ink = i.ink.borrow();
        (ink.phase(), ink.paths().to_vec(), ink.pending().cloned())
    };
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(i.hwnd, &mut ps);
    let ok = if dc.is_invalid() || !i.alive.get() {
        false
    } else {
        let brush = CreateSolidBrush(if phase == Phase::Passive { KEY } else { ACTIVE });
        if brush.is_invalid() {
            false
        } else {
            let fill = FillRect(
                dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: i.place.width,
                    bottom: i.place.height,
                },
                brush,
            ) != 0;
            let _ = DeleteObject(brush.into());
            fill && paths
                .iter()
                .chain(pending.iter())
                .all(|p| stroke(dc, i.viewport, p))
        }
    };
    let ended = EndPaint(i.hwnd, &ps).as_bool();
    if !ok || !ended {
        i.revoke();
    }
}
// GWLP_USERDATA is installed once on a newly-created hidden instance and holds
// one Rc reference until WM_NCDESTROY. The Guard holds a separate reference.
// Every dispatch clones that reference before calling potentially reentrant APIs.
unsafe fn from_hwnd(hwnd: HWND) -> Option<Rc<Instance>> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Instance;
    if ptr.is_null() {
        return None;
    }
    Rc::increment_strong_count(ptr);
    Some(Rc::from_raw(ptr))
}
unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCDESTROY {
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Instance;
        if !raw.is_null() {
            // This slot owns precisely one raw Rc (the class never accepts a
            // pointer via a window message); detach before releasing it.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = RemovePropW(hwnd, MARKER);
            let i = Rc::from_raw(raw);
            let alive = i.alive.replace(false);
            i.ink.borrow_mut().revoke();
            if alive {
                (i.notice)(Notice::Revoked);
            }
        }
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let Some(i) = from_hwnd(hwnd) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_PAINT => {
            if i.alive.get() {
                paint(&i);
            } else {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            i.revoke();
            LRESULT(0)
        }
        WM_CANCELMODE | WM_CAPTURECHANGED | 0x02a3 => {
            if i.ink.borrow_mut().cancel() {
                i.redraw();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP => {
            if !i.current() || i.ink.borrow().phase() != Phase::Draw {
                return LRESULT(0);
            }
            let x = (lp.0 as u16 as i16) as i32;
            let y = ((lp.0 >> 16) as u16 as i16) as i32;
            let Some(p) = i.path_point(x, y) else {
                if i.ink.borrow_mut().cancel() {
                    i.redraw();
                }
                return LRESULT(0);
            };
            let event = match msg {
                WM_LBUTTONDOWN => {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        ..Default::default()
                    };
                    if TrackMouseEvent(&mut track).is_ok() {
                        i.ink.borrow_mut().begin(p);
                    } else {
                        i.revoke();
                    }
                    None
                }
                WM_MOUSEMOVE if wp.0 & 1 != 0 => {
                    i.ink.borrow_mut().extend(p);
                    None
                }
                WM_LBUTTONUP => {
                    let mut ink = i.ink.borrow_mut();
                    ink.finish(p).map(|points| Notice::Stroke {
                        count: ink.paths().len(),
                        points,
                    })
                }
                WM_RBUTTONDOWN => {
                    let mut ink = i.ink.borrow_mut();
                    ink.cancel().then(|| Notice::Cancelled {
                        count: ink.paths().len(),
                    })
                }
                _ => {
                    i.ink.borrow_mut().cancel();
                    None
                }
            };
            if i.redraw() {
                if let Some(event) = event {
                    (i.notice)(event);
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Closed construction-failure vocabulary for the hosted browser fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenError {
    Geometry,
    ViewportChanged,
    Lease,
    ToolbarOwner,
    Focus,
    WindowClass,
    ExistingChild,
    Create,
    Marker,
    NativeAssociation,
    LayeredAttributes,
    Show,
    OwnerRecheck,
}
impl OpenError {
    pub(crate) fn fixture_category(self) -> &'static str {
        match self {
            Self::Geometry => "draw-surface-geometry",
            Self::ViewportChanged => "draw-surface-viewport-changed",
            Self::Lease => "draw-surface-lease",
            Self::ToolbarOwner => "draw-surface-toolbar-owner",
            Self::Focus => "draw-surface-focus",
            Self::WindowClass => "draw-surface-window-class",
            Self::ExistingChild => "draw-surface-existing-child",
            Self::Create => "draw-surface-create",
            Self::Marker => "draw-surface-marker",
            Self::NativeAssociation => "draw-surface-native-association",
            Self::LayeredAttributes => "draw-surface-layered-attributes",
            Self::Show => "draw-surface-show",
            Self::OwnerRecheck => "draw-surface-owner-recheck",
        }
    }
}
impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.fixture_category())
    }
}
impl std::error::Error for OpenError {}

/// Guard owns this exact HWND; keep it before the owning LivePage WebView.
pub struct Surface(Rc<Instance>);
impl Surface {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        view: &WebView,
        toolbar: Option<&WebView>,
        root: HWND,
        place: Placement,
        viewport: Viewport,
        style: Style,
        admitted: Rc<dyn Fn() -> bool>,
        notice: Rc<dyn Fn(Notice)>,
    ) -> std::result::Result<Self, OpenError> {
        unsafe {
            let controller = view.controller();
            let (parent_hwnd, parent_client, observed) = sample(
                &controller,
                root,
                place,
                viewport.scroll_x,
                viewport.scroll_y,
            )
            .ok_or(OpenError::Geometry)?;
            if observed != viewport {
                return Err(OpenError::ViewportChanged);
            }
            if !admitted() {
                return Err(OpenError::Lease);
            }
            let toolbar = match toolbar {
                Some(t) => {
                    let c = t.controller();
                    let h = parent(&c, root).ok_or(OpenError::ToolbarOwner)?;
                    Some((h, c))
                }
                None => None,
            };
            focus(root, parent_hwnd, toolbar.as_ref().map(|t| t.0)).ok_or(OpenError::Focus)?;
            let inst = HINSTANCE(GetWindowLongPtrW(root, GWLP_HINSTANCE) as _);
            let class = WNDCLASSW {
                hInstance: inst,
                lpszClassName: CLASS,
                lpfnWndProc: Some(wnd_proc),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                let mut existing = WNDCLASSW::default();
                if GetClassInfoW(Some(inst), CLASS, &mut existing).is_err()
                    || existing.lpfnWndProc.map(|p| p as *const ()) != Some(wnd_proc as *const ())
                {
                    return Err(OpenError::WindowClass);
                }
            }
            if FindWindowExW(Some(parent_hwnd), None, CLASS, PCWSTR::null()).is_ok() {
                return Err(OpenError::ExistingChild);
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                CLASS,
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS,
                place.x,
                place.y,
                place.width,
                place.height,
                Some(parent_hwnd),
                None,
                Some(inst),
                None,
            )
            .map_err(|_| OpenError::Create)?;
            let i = Rc::new(Instance {
                hwnd,
                root,
                parent: parent_hwnd,
                parent_client,
                controller,
                toolbar,
                place,
                viewport,
                alive: Cell::new(true),
                checking: Cell::new(false),
                ink: RefCell::new(Ink::new(style)),
                admitted,
                notice,
            });
            if SetPropW(hwnd, MARKER, Some(HANDLE(Rc::as_ptr(&i).cast_mut().cast()))).is_err() {
                let _ = DestroyWindow(hwnd);
                return Err(OpenError::Marker);
            }
            let ptr = Rc::into_raw(i.clone());
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                // Ownership was not transferred. Child is still hidden.
                drop(Rc::from_raw(ptr));
                let _ = RemovePropW(hwnd, MARKER);
                let _ = DestroyWindow(hwnd);
                return Err(OpenError::NativeAssociation);
            }
            let surface = Self(i);
            SetLayeredWindowAttributes(hwnd, KEY, 170, LWA_ALPHA)
                .map_err(|_| OpenError::LayeredAttributes)?;
            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .map_err(|_| OpenError::Show)?;
            if !surface.current() {
                return Err(OpenError::OwnerRecheck);
            }
            Ok(surface)
        }
    }
    pub fn handle(&self) -> HWND {
        self.0.hwnd
    }
    pub fn revoker(&self) -> Revoker {
        Revoker(Rc::downgrade(&self.0))
    }
    pub fn current(&self) -> bool {
        self.0.current()
    }
    pub fn current_focus(&self) -> Option<HWND> {
        if !self.current() {
            return None;
        }
        let f = focus(
            self.0.root,
            self.0.parent,
            self.0.toolbar.as_ref().map(|t| t.0),
        );
        if f.is_none() {
            self.0.revoke();
        }
        f
    }
    pub fn set_style(&self, style: Style) -> bool {
        self.current() && self.0.ink.borrow_mut().set_style(style)
    }
    pub fn stroke_count(&self) -> Option<usize> {
        self.current().then(|| self.0.ink.borrow().paths().len())
    }
    pub fn cancel_pending(&self) -> Result<bool> {
        if !self.current() {
            return Err("pencil unavailable".into());
        }
        let changed = self.0.ink.borrow_mut().cancel();
        if changed && !self.0.redraw() {
            return Err("pencil paint request failed".into());
        }
        Ok(changed)
    }
    pub fn undo(&self) -> Result<bool> {
        if !self.current() {
            return Err("pencil unavailable".into());
        }
        let changed = self.0.ink.borrow_mut().undo();
        if changed && !self.0.redraw() {
            return Err("pencil paint request failed".into());
        }
        Ok(changed)
    }
    /// Same child remains visible but disabled and click-through. No focus
    /// change or input generation: toolbar host owns any explicit focus handoff.
    pub fn done(&self) -> Result<()> {
        unsafe {
            if !self.current() || !self.0.ink.borrow_mut().done() {
                return Err("pencil cannot finish".into());
            }
            let h = self.0.hwnd;
            let old = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, old | WS_EX_TRANSPARENT.0 as isize);
            let _ = EnableWindow(h, false);
            let ok = SetLayeredWindowAttributes(h, KEY, 255, LWA_COLORKEY).is_ok()
                && SetWindowPos(
                    h,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
                )
                .is_ok()
                && GetWindowLongPtrW(h, GWL_STYLE) & WS_DISABLED.0 as isize != 0
                && GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 as isize != 0;
            if !ok || !self.0.redraw() || !self.current() {
                self.0.revoke();
                return Err("pencil passive transition failed".into());
            }
            Ok(())
        }
    }
    /// Host may transfer only completed, passive ink into the independently
    /// validated Draft. Never return any points after owner loss.
    pub fn completed(&self) -> Result<Vec<CapturedStroke>> {
        if !self.current() || self.0.ink.borrow().phase() != Phase::Passive {
            return Err("pencil is not passive".into());
        }
        Ok(self.0.ink.borrow().paths().to_vec())
    }
    /// Used by a local owner to check that a passive click hit its page beneath
    /// this exact child; no synthetic input or DOM writes.
    pub fn crossed(&self, x: i32, y: i32) -> bool {
        unsafe {
            if !self.current() || self.0.ink.borrow().phase() != Phase::Passive {
                return false;
            }
            let Some(p) = origin(self.0.parent, x, y) else {
                return false;
            };
            let Some(r) = rect(self.0.hwnd) else {
                return false;
            };
            if p.x <= r.left || p.x >= r.right - 1 || p.y <= r.top || p.y >= r.bottom - 1 {
                return false;
            }
            let hit = WindowFromPoint(p);
            hit != self.0.hwnd
                && !hit.is_invalid()
                && (hit == self.0.parent || IsChild(self.0.parent, hit).as_bool())
                && GetAncestor(hit, GA_ROOT) == self.0.root
        }
    }
    pub fn dismiss(self) -> Result<()> {
        let hwnd = self.0.hwnd;
        drop(self);
        if unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return Err("pencil child still exists".into());
        }
        Ok(())
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        self.0.revoke();
        if self.0.native_instance() {
            unsafe {
                let _ = DestroyWindow(self.0.hwnd);
            }
        }
        // If destruction unexpectedly fails, the hidden HWND retains its raw
        // reference until WM_NCDESTROY. Never free callback state prematurely.
    }
}
