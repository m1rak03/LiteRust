//! Disposable child window only. Its opaque native identity and geometry are checked
//! before each pointer operation. There is no pointer capture, hook or page injection.
use super::{
    model::{Ink, QPoint},
    passive_owner,
};
use std::{cell::RefCell, marker::PhantomData};
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        UI::{
            Input::KeyboardAndMouse::{EnableWindow, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            WindowsAndMessaging::*,
        },
    },
};
use wry::{WebView, WebViewExtWindows};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const KEY: COLORREF = COLORREF(0xff00ff);
const ACTIVE: COLORREF = COLORREF(0x504030);
const STROKE: COLORREF = COLORREF(0x44ddfc);
#[derive(Clone, Copy)]
struct Identity {
    hwnd: HWND,
    parent: HWND,
    root: HWND,
    focus: HWND,
    marker: usize,
    w: i32,
    h: i32,
    pen: i32,
}
impl Identity {
    fn owned(self) -> bool {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(self.hwnd, Some(&mut pid));
            pid == std::process::id()
                && GetPropW(self.hwnd, w!("LiteRustPencilFixtureOwner")).0 as usize == self.marker
                && GetParent(self.hwnd).ok() == Some(self.parent)
                && GetParent(self.parent).ok() == Some(self.root)
        }
    }
    fn current(self) -> bool {
        self.owned()
            && passive_owner::Surface::focus(self.root, self.parent).ok() == Some(self.focus)
    }
}
// The native callback never dereferences application pointers. The marker is only
// compared for identity. No callback holds a RefCell borrow across a Win32 call.
thread_local! {static STATE: RefCell<Option<(Identity,Ink)>>=const{RefCell::new(None)};}
fn identity(hwnd: HWND) -> Option<Identity> {
    STATE.with(|s| {
        s.borrow()
            .as_ref()
            .and_then(|(id, _)| (id.hwnd == hwnd).then_some(*id))
    })
}
fn edit<R>(hwnd: HWND, f: impl FnOnce(&mut Ink) -> R) -> Option<R> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let (id, ink) = s.as_mut()?;
        (id.hwnd == hwnd).then(|| f(ink))
    })
}
unsafe fn redraw(hwnd: HWND) {
    let _ = InvalidateRect(Some(hwnd), None, false);
}
unsafe fn paint(id: Identity) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(id.hwnd, &mut ps);
    if !dc.is_invalid() {
        if let Some((passive, paths)) = edit(id.hwnd, |ink| {
            let mut paths = ink.paths.clone();
            if let Some(line) = &ink.pending {
                paths.push(line.clone());
            }
            (ink.passive, paths)
        }) {
            let brush = CreateSolidBrush(if passive { KEY } else { ACTIVE });
            if !brush.is_invalid() {
                FillRect(
                    dc,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: id.w,
                        bottom: id.h,
                    },
                    brush,
                );
                let _ = DeleteObject(brush.into());
            }
            let pen = CreatePen(PS_SOLID, id.pen, STROKE);
            if !pen.is_invalid() {
                let old = SelectObject(dc, pen.into());
                for line in paths {
                    for (j, p) in line.into_iter().enumerate() {
                        let (x, y) = p.pixel(id.w, id.h);
                        if j == 0 {
                            let _ = MoveToEx(dc, x, y, None);
                        } else {
                            let _ = LineTo(dc, x, y);
                        }
                    }
                }
                SelectObject(dc, old);
                let _ = DeleteObject(pen.into());
            }
        }
    }
    let _ = EndPaint(id.hwnd, &ps);
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(id) = identity(hwnd) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg{
        WM_PAINT=>{paint(id);LRESULT(0)}
        WM_ERASEBKGND=>LRESULT(1),
        WM_MOUSEACTIVATE=>LRESULT(MA_NOACTIVATE as isize),
        WM_CANCELMODE | WM_CAPTURECHANGED | 0x02a3 /* WM_MOUSELEAVE */=>{
            if edit(hwnd,Ink::cancel)==Some(true){redraw(hwnd);}
            LRESULT(0)
        }
        WM_LBUTTONDOWN|WM_MOUSEMOVE|WM_LBUTTONUP|WM_RBUTTONDOWN|WM_RBUTTONUP=>{
            let x=(lp.0 as u16 as i16) as i32;
            let y=((lp.0>>16) as u16 as i16) as i32;
            let pt=QPoint::from_px(x,y,id.w,id.h);
            if !id.current() || pt.is_none() {
                if edit(hwnd,Ink::cancel)==Some(true){redraw(hwnd);}
                return LRESULT(0)
            }
            let p=pt.unwrap();
            match msg{
                WM_LBUTTONDOWN=>{
                    let mut tracking=TRACKMOUSEEVENT{cbSize:std::mem::size_of::<TRACKMOUSEEVENT>() as u32,dwFlags:TME_LEAVE,hwndTrack:hwnd,..Default::default()};
                    if TrackMouseEvent(&mut tracking).is_ok(){edit(hwnd,|ink|ink.begin(p));}
                }
                WM_MOUSEMOVE if wp.0 & 1!=0=>{edit(hwnd,|ink|ink.extend(p));}
                WM_LBUTTONUP=>{
                    if let Some(Some((count,points)))=edit(hwnd,|ink|{let n=ink.finish(p)?;Some((ink.paths.len(),n))}){
                        println!("STROKE {count} {points}");
                    }
                }
                WM_RBUTTONDOWN=>{
                    if let Some(Some(count))=edit(hwnd,|ink|ink.cancel().then_some(ink.paths.len())){println!("CANCEL {count}");}
                }
                _=>{edit(hwnd,Ink::cancel);}
            }
            redraw(hwnd);LRESULT(0)
        }
        _=>DefWindowProcW(hwnd,msg,wp,lp)
    }
}
pub struct Surface<'a> {
    id: Identity,
    _marker: Box<u8>,
    inst: HINSTANCE,
    _view: PhantomData<&'a WebView>,
}
impl Drop for Surface<'_> {
    fn drop(&mut self) {
        unsafe {
            if self.id.owned() {
                edit(self.id.hwnd, Ink::cancel);
                let _ = RemovePropW(self.id.hwnd, w!("LiteRustPencilFixtureOwner"));
                let _ = DestroyWindow(self.id.hwnd);
            }
            STATE.with(|s| {
                s.borrow_mut().take();
            });
            let _ = UnregisterClassW(w!("LiteRustPencilFixture"), Some(self.inst));
        }
    }
}
impl<'a> Surface<'a> {
    pub fn open(view: &'a WebView, root: HWND, scale: f64) -> Result<Self> {
        unsafe {
            if !(0.5..=8.).contains(&scale) || STATE.with(|s| s.borrow().is_some()) {
                return Err("invalid pencil canvas".into());
            }
            let mut parent = HWND::default();
            view.controller().ParentWindow(&mut parent)?;
            let mut pid = 0;
            GetWindowThreadProcessId(parent, Some(&mut pid));
            if GetParent(parent)? != root || pid != std::process::id() {
                return Err("foreign pencil parent".into());
            }
            let focus = passive_owner::Surface::focus(root, parent)?;
            let mut r = RECT::default();
            GetClientRect(parent, &mut r)?;
            let px = |n: f64| (n * scale).round() as i32;
            let (x, y, w, h) = (px(24.), px(64.), px(320.), px(144.));
            if r.right < x + w + px(8.) || r.bottom < y + h + px(8.) {
                return Err("pencil canvas clipped".into());
            }
            let inst = HINSTANCE(GetWindowLongPtrW(root, GWLP_HINSTANCE) as _);
            let class = WNDCLASSW {
                hInstance: inst,
                lpszClassName: w!("LiteRustPencilFixture"),
                lpfnWndProc: Some(proc),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err("cannot register isolated pencil class".into());
            }
            let hwnd = match CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                w!("LiteRustPencilFixture"),
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS,
                x,
                y,
                w,
                h,
                Some(parent),
                None,
                Some(inst),
                None,
            ) {
                Ok(hwnd) => hwnd,
                Err(e) => {
                    let _ = UnregisterClassW(class.lpszClassName, Some(inst));
                    return Err(e.into());
                }
            };
            let marker = Box::new(1_u8);
            let token = &*marker as *const u8 as usize;
            if let Err(e) = SetPropW(
                hwnd,
                w!("LiteRustPencilFixtureOwner"),
                Some(HANDLE(token as _)),
            ) {
                let _ = DestroyWindow(hwnd);
                let _ = UnregisterClassW(class.lpszClassName, Some(inst));
                return Err(e.into());
            }
            let id = Identity {
                hwnd,
                parent,
                root,
                focus,
                marker: token,
                w,
                h,
                pen: px(6.).max(2),
            };
            STATE.with(|s| *s.borrow_mut() = Some((id, Ink::default())));
            let s = Self {
                id,
                inst,
                _marker: marker,
                _view: PhantomData,
            };
            // Partially transparent while drawing, to see the underlying page. Non-zero
            // alpha everywhere makes the entire owned canvas hit-testable in this mode.
            SetLayeredWindowAttributes(hwnd, KEY, 170, LWA_ALPHA)?;
            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
            if !s.current() {
                return Err("pencil changed native focus".into());
            }
            Ok(s)
        }
    }
    pub fn handle(&self) -> usize {
        self.id.hwnd.0 as _
    }
    pub fn focus(&self) -> usize {
        self.id.focus.0 as _
    }
    pub fn current(&self) -> bool {
        self.id.current()
    }
    pub fn undo(&self) -> Result<()> {
        if !self.current() || edit(self.id.hwnd, |i| i.paths.len() == 2 && i.undo()) != Some(true) {
            return Err("expected two separate strokes before Undo".into());
        }
        unsafe {
            redraw(self.id.hwnd);
        }
        Ok(())
    }
    pub fn finish(&self) -> Result<()> {
        unsafe {
            if !self.current()
                || edit(self.id.hwnd, |i| i.paths.len() == 1 && i.done()) != Some(true)
            {
                return Err("expected one completed stroke before Done".into());
            }
            let h = self.id.hwnd;
            let old = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, old | WS_EX_TRANSPARENT.0 as isize);
            let _ = EnableWindow(h, false);
            SetLayeredWindowAttributes(h, KEY, 255, LWA_COLORKEY)?;
            SetWindowPos(
                h,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
            )?;
            redraw(h);
            if !self.current()
                || GetWindowLongPtrW(h, GWL_STYLE) & WS_DISABLED.0 as isize == 0
                || GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 as isize == 0
            {
                return Err("pencil did not enter passive mode".into());
            }
            Ok(())
        }
    }
    pub fn crossed(&self, x: i32, y: i32) -> bool {
        unsafe {
            if !self.current() || edit(self.id.hwnd, |i| i.passive) != Some(true) {
                return false;
            }
            let mut p = POINT { x, y };
            let mut r = RECT::default();
            if !ClientToScreen(self.id.parent, &mut p).as_bool()
                || GetWindowRect(self.id.hwnd, &mut r).is_err()
                || p.x <= r.left
                || p.x >= r.right - 1
                || p.y <= r.top
                || p.y >= r.bottom - 1
            {
                return false;
            }
            let hit = WindowFromPoint(p);
            hit != self.id.hwnd
                && !hit.is_invalid()
                && (hit == self.id.parent || IsChild(self.id.parent, hit).as_bool())
                && GetAncestor(hit, GA_ROOT) == self.id.root
        }
    }
    pub fn dismiss(self) -> Result<()> {
        let id = self.id;
        drop(self);
        if unsafe { IsWindow(Some(id.hwnd)).as_bool() }
            || passive_owner::Surface::focus(id.root, id.parent)? != id.focus
        {
            return Err("pencil not destroyed or focus changed".into());
        }
        Ok(())
    }
}
