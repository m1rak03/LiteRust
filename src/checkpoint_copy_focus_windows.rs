//! Runs entirely on the existing UI thread in the owned frame's subclass.
//! Never change keyboard focus here; record only synchronous Win32 evidence.
use super::checkpoint_copy_focus::{Handoff, Phase};
use std::cell::Cell;
use windows::Win32::{
    Foundation::{HWND, WPARAM},
    UI::WindowsAndMessaging::*,
};

// Bounded, categorical observations only. No HWND, process/window title, timing,
// URL, page text or input may be retained in the evidence. The frozen fields
// never participate in any focus decision.
#[derive(Clone, Copy, Debug)]
enum Signal {
    KillFocus,
    NonClientInactive,
    WindowInactive,
    AppInactive,
    Destroyed,
}
#[derive(Clone, Copy, Debug)]
enum Relation {
    Null,
    ToolbarUnbound,
    Toolbar,
    ToolbarDescendant,
    Frame,
    OtherOwnedChild,
    OtherRootOrGone,
}
#[derive(Clone, Copy, Debug)]
enum Readback {
    PastFirstRestore,
    ThreadUnavailable,
    NotForeground,
    GuiUnavailable,
    NotActive,
    HiddenOrMinimized,
    InputCapture,
    MenuOrMove,
    ExactToolbar,
    OtherTarget(Relation),
    NotExactToolbar,
}
impl Readback {
    fn description(self) -> String {
        match self {
            Self::OtherTarget(relation) => format!("OtherTarget({relation:?})"),
            other => format!("{other:?}"),
        }
    }
}
#[derive(Default)]
pub(crate) struct Monitor {
    handoff: Handoff,
    collect_fixture_trace: bool,
    toolbar: Cell<HWND>,
    before_arm: Cell<Option<Signal>>,
    first_blur: Cell<Option<(Relation, bool)>>,
    repeat_blur: Cell<bool>,
    first_deactivation: Cell<Option<Signal>>,
    regained_after_credit: Cell<bool>,
    consume_at: Cell<Option<(Phase, Readback)>>,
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
fn relation(frame: HWND, toolbar: HWND, target: HWND) -> Relation {
    if target.is_invalid() {
        Relation::Null
    } else if !owned(frame, toolbar) {
        Relation::ToolbarUnbound
    } else if target == toolbar {
        Relation::Toolbar
    } else if target == frame {
        Relation::Frame
    } else if unsafe { GetAncestor(target, GA_ROOT) != frame } {
        Relation::OtherRootOrGone
    } else if unsafe { IsChild(toolbar, target).as_bool() } {
        Relation::ToolbarDescendant
    } else {
        Relation::OtherOwnedChild
    }
}
impl Monitor {
    pub(crate) fn for_owned_fixture() -> Self {
        Self {
            collect_fixture_trace: true,
            ..Self::default()
        }
    }
    // Available only on the staged destination and only queried by the disposable
    // fixture on timeout. Every category is frozen at its first observation.
    pub(crate) fn report(&self) -> Option<String> {
        if !self.collect_fixture_trace || self.toolbar.get().is_invalid() {
            return None;
        }
        let consume = self.consume_at.get().map_or_else(
            || "None".to_owned(),
            |(phase, reason)| format!("Some(({phase:?}, {}))", reason.description()),
        );
        Some(format!("before_arm={:?}; first_blur={:?}; repeat_blur={}; first_deactivation={:?}; regained_after_credit={}; consume={consume}", self.before_arm.get(), self.first_blur.get(), self.repeat_blur.get(), self.first_deactivation.get(), self.regained_after_credit.get()))
    }
    pub(crate) fn arm(&self, frame: HWND, toolbar: HWND) -> bool {
        if !owned(frame, toolbar) || !self.handoff.arm() {
            return false;
        }
        self.toolbar.set(toolbar);
        true
    }
    pub(crate) fn observe(&self, frame: HWND, msg: u32, w: WPARAM) {
        if self.collect_fixture_trace && self.consume_at.get().is_none() {
            // Freeze raw observations at the first Tao boundary; later events
            // still revoke real authority, but cannot rewrite why it was lost.
            let signal = match msg {
                WM_KILLFOCUS => Some(Signal::KillFocus),
                WM_NCACTIVATE if w.0 == 0 => Some(Signal::NonClientInactive),
                WM_ACTIVATE if w.0 & 0xffff == WA_INACTIVE as usize => Some(Signal::WindowInactive),
                WM_ACTIVATEAPP if w.0 == 0 => Some(Signal::AppInactive),
                WM_NCDESTROY => Some(Signal::Destroyed),
                _ => None,
            };
            if let Some(signal) = signal {
                if self.toolbar.get().is_invalid() {
                    if self.before_arm.get().is_none() {
                        self.before_arm.set(Some(signal));
                    }
                } else if matches!(signal, Signal::KillFocus) {
                    if self.first_blur.get().is_none() {
                        self.first_blur.set(Some((
                            relation(frame, self.toolbar.get(), HWND(w.0 as _)),
                            unsafe { GetForegroundWindow() == frame },
                        )));
                    } else {
                        self.repeat_blur.set(true);
                    }
                } else if self.first_deactivation.get().is_none() {
                    self.first_deactivation.set(Some(signal));
                }
            }
            if msg == WM_SETFOCUS && matches!(self.handoff.phase(), Phase::Credit | Phase::Spent) {
                self.regained_after_credit.set(true);
            }
        }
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
        let readback = if !before_first {
            Readback::PastFirstRestore
        } else if thread == 0 {
            Readback::ThreadUnavailable
        } else if unsafe { GetForegroundWindow() != frame } {
            Readback::NotForeground
        } else if unsafe { GetGUIThreadInfo(thread, &mut info).is_err() } {
            Readback::GuiUnavailable
        } else if info.hwndActive != frame {
            Readback::NotActive
        } else if unsafe { !IsWindowVisible(frame).as_bool() || IsIconic(frame).as_bool() } {
            Readback::HiddenOrMinimized
        } else if !info.hwndCapture.is_invalid() {
            Readback::InputCapture
        } else if !info.hwndMenuOwner.is_invalid()
            || !info.hwndMoveSize.is_invalid()
            || info.flags.0 & 0x1e != 0
        {
            Readback::MenuOrMove
        } else if exact(frame, self.toolbar.get(), info.hwndFocus) {
            Readback::ExactToolbar
        } else if self.collect_fixture_trace {
            Readback::OtherTarget(relation(frame, self.toolbar.get(), info.hwndFocus))
        } else {
            Readback::NotExactToolbar
        };
        if self.collect_fixture_trace && self.consume_at.get().is_none() {
            self.consume_at.set(Some((self.handoff.phase(), readback)));
        }
        self.handoff
            .consume(matches!(readback, Readback::ExactToolbar), before_first)
    }
    pub(crate) fn receipt_ready(&self) -> bool {
        self.handoff.receipt_ready()
    }
    pub(crate) fn revoked(&self) -> bool {
        self.handoff.revoked()
    }
}
