//! Runs entirely on the existing UI thread in the owned frame's subclass.
//! Never change keyboard focus here; record only synchronous Win32 evidence.
use super::checkpoint_copy_focus::Handoff;
use std::cell::Cell;
use windows::Win32::{
    Foundation::{HWND, WPARAM},
    UI::WindowsAndMessaging::*,
};

#[derive(Default)]
pub(crate) struct Monitor {
    handoff: Handoff,
    toolbar: Cell<HWND>,
}
fn owned(frame: HWND, toolbar: HWND) -> bool {
    !frame.is_invalid()
        && !toolbar.is_invalid()
        && unsafe {
            GetAncestor(toolbar, GA_PARENT) == frame && GetAncestor(toolbar, GA_ROOT) == frame
        }
}
fn exact(frame: HWND, toolbar: HWND, target: HWND) -> bool {
    !target.is_invalid()
        && owned(frame, toolbar)
        && unsafe {
            GetForegroundWindow() == frame
                && (target == toolbar || IsChild(toolbar, target).as_bool())
                && GetAncestor(target, GA_ROOT) == frame
        }
}
impl Monitor {
    pub(crate) fn arm(&self, frame: HWND, toolbar: HWND) -> bool {
        if !owned(frame, toolbar) || !self.handoff.arm() {
            return false;
        }
        self.toolbar.set(toolbar);
        true
    }
    pub(crate) fn observe(&self, frame: HWND, msg: u32, w: WPARAM) {
        match msg {
            WM_NCACTIVATE | WM_ACTIVATEAPP if w.0 == 0 => self.handoff.deactivate(),
            WM_ACTIVATE if w.0 & 0xffff == WA_INACTIVE as usize => self.handoff.deactivate(),
            WM_SETFOCUS => self.handoff.frame_regained(),
            WM_NCDESTROY => self.handoff.deactivate(),
            WM_KILLFOCUS if self.handoff.watching() => {
                self.handoff
                    .native_blur(exact(frame, self.toolbar.get(), HWND(w.0 as _)))
            }
            _ => {}
        }
    }
    pub(crate) fn consume(&self, frame: HWND, before_first: bool) -> bool {
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as _,
            ..Default::default()
        };
        // Ask only the participating frame's thread, not an unrelated foreground queue.
        let thread = unsafe { GetWindowThreadProcessId(frame, None) };
        let current = before_first
            && thread != 0
            && unsafe {
                GetForegroundWindow() == frame && GetGUIThreadInfo(thread, &mut info).is_ok()
            }
            && info.hwndActive == frame
            && unsafe { IsWindowVisible(frame).as_bool() && !IsIconic(frame).as_bool() }
            && info.hwndCapture.is_invalid()
            && info.hwndMenuOwner.is_invalid()
            && info.hwndMoveSize.is_invalid()
            && info.flags.0 & 0x1e == 0
            && exact(frame, self.toolbar.get(), info.hwndFocus);
        self.handoff.consume(current, before_first)
    }
    pub(crate) fn receipt_ready(&self) -> bool {
        self.handoff.receipt_ready()
    }
    pub(crate) fn revoked(&self) -> bool {
        self.handoff.revoked()
    }
}
