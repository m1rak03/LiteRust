//! Windows-only, opt-in spike. A passive child of the *page's* Wry container,
//! never a desktop/topmost window. Neither websites nor IPC can instantiate it.
use std::marker::PhantomData;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HANDLE, HWND, POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::*,
    },
};
use wry::{WebView, WebViewExtWindows};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Surface<'a> {
    hwnd: HWND,
    parent: HWND,
    root: HWND,
    marker: Box<u8>,
    original_focus: HWND,
    _view: PhantomData<&'a WebView>,
}
impl Drop for Surface<'_> {
    fn drop(&mut self) {
        unsafe {
            if GetPropW(self.hwnd, w!("LiteRustAnnotationFixtureOwner")).0
                == std::ptr::from_mut(&mut *self.marker).cast()
                && GetParent(self.hwnd).ok() == Some(self.parent)
            {
                let _ = RemovePropW(self.hwnd, w!("LiteRustAnnotationFixtureOwner"));
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
impl<'a> Surface<'a> {
    // Focus belongs to the existing WebView; never try to take or restore it here.
    pub fn focus(root: HWND, parent: HWND) -> Result<HWND> {
        unsafe {
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(0, &mut info)?;
            let hwnd = info.hwndFocus;
            if GetForegroundWindow() != root
                || hwnd.is_invalid()
                || (hwnd != parent && !IsChild(parent, hwnd).as_bool())
                || !IsWindowVisible(parent).as_bool()
                || IsIconic(root).as_bool()
                || GetAncestor(parent, GA_ROOT) != root
            {
                return Err("fixture is not the foreground owner with a focused page".into());
            }
            Ok(hwnd)
        }
    }
    pub fn open(view: &'a WebView, root: HWND, scale: f64, text: &str) -> Result<Self> {
        if !(0.5..=8.).contains(&scale) || text.len() > 16_384 || text.contains('\0') {
            return Err("invalid bounded card".into());
        }
        let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let mut parent = HWND::default();
            view.controller().ParentWindow(&mut parent)?;
            if GetParent(parent)? != root {
                return Err("unexpected WebView2 container".into());
            }
            let mut pid = 0;
            GetWindowThreadProcessId(parent, Some(&mut pid));
            if pid != std::process::id() {
                return Err("foreign WebView2 container".into());
            }
            let before = Self::focus(root, parent)?;
            let mut client = RECT::default();
            GetClientRect(parent, &mut client)?;
            let px = |v: f64| (v * scale).round() as i32;
            let x = px(24.);
            let y = px(80.);
            let width = px(320.);
            let height = px(92.);
            if client.right < x + width + px(8.) || client.bottom < y + height + px(8.) {
                return Err("page too small".into());
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                w!("STATIC"),
                PCWSTR(wide.as_ptr()),
                WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS | WS_BORDER | WINDOW_STYLE(0x80), // SS_NOPREFIX
                x,
                y,
                width,
                height,
                Some(parent),
                None,
                None,
                None,
            )?;
            let mut marker = Box::new(1u8);
            if let Err(e) = SetPropW(
                hwnd,
                w!("LiteRustAnnotationFixtureOwner"),
                Some(HANDLE(std::ptr::from_mut(&mut *marker).cast())),
            ) {
                let _ = DestroyWindow(hwnd);
                return Err(e.into());
            }
            let s = Self {
                hwnd,
                parent,
                root,
                original_focus: before,
                marker,
                _view: PhantomData,
            };
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
            if Self::focus(root, parent)? != before || !IsWindowVisible(hwnd).as_bool() {
                return Err("focus changed or layer hidden".into());
            }
            Ok(s)
        }
    }
    pub fn handle(&self) -> usize {
        self.hwnd.0 as usize
    }
    pub fn initial_focus(&self) -> usize {
        self.original_focus.0 as usize
    }
    pub fn dismiss(self) -> Result<()> {
        let (hwnd, parent, root, focus) = (self.hwnd, self.parent, self.root, self.original_focus);
        drop(self);
        if unsafe { IsWindow(Some(hwnd)).as_bool() } || Self::focus(root, parent)? != focus {
            return Err("card was not destroyed or original focus changed".into());
        }
        Ok(())
    }
    pub fn owns_foreground(&self) -> bool {
        Self::focus(self.root, self.parent).ok() == Some(self.original_focus)
    }
    /// Accept the fixture click only when the WebView reports its coordinates
    /// inside the real note HWND and Windows hit-tests that point to the page.
    pub fn click_crossed(&self, x: i32, y: i32) -> Result<bool> {
        unsafe {
            if !self.owns_foreground() {
                return Ok(false);
            }
            let mut p = POINT { x, y };
            ClientToScreen(self.parent, &mut p).ok()?;
            let mut r = RECT::default();
            GetWindowRect(self.hwnd, &mut r)?;
            if p.x < r.left + 2 || p.x >= r.right - 2 || p.y < r.top + 2 || p.y >= r.bottom - 2 {
                return Ok(false);
            }
            let hit = WindowFromPoint(p);
            Ok(hit != self.hwnd
                && !hit.is_invalid()
                && (hit == self.parent || IsChild(self.parent, hit).as_bool())
                && GetAncestor(hit, GA_ROOT) == self.root)
        }
    }
}
