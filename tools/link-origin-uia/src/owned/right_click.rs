//! Optional synthetic pointer transport for the disposable hosted CI fixture.
//! No real-user desktop use, HWND-relative guesses, fallback, or retry.
use super::{api, hosted_right_click, ok, phase, ApiKind, El, Scope, R};
use std::{env, mem::size_of};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub(super) unsafe fn prepare_dpi() -> R<()> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    ok(
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
        .as_bool(),
        "physical screen coordinate DPI awareness not established",
    )
}

#[derive(PartialEq)]
struct Stamp {
    point: POINT,
    link_rect: RECT,
    root_rect: RECT,
    hit_rect: RECT,
    hit: HWND,
    focus: HWND,
}
fn inside(point: POINT, rect: RECT) -> bool {
    crate::inside(
        [point.x, point.y],
        [rect.left, rect.top, rect.right, rect.bottom],
    )
}
impl Scope {
    unsafe fn mouse_guard(&self) -> R<HWND> {
        ok(
            hosted_right_click(|key| env::var(key).ok()),
            "unverified hosted desktop",
        )?;
        self.foreground()?;
        ok(
            GetForegroundWindow() == self.root
                && !IsIconic(self.root).as_bool()
                && GetSystemMetrics(SM_SWAPBUTTON) == 0,
            "not the exact foreground root or swapped buttons",
        )?;
        let mut state = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        api(
            "GetGUIThreadInfo(pointer guard)",
            ApiKind::Strict,
            GetGUIThreadInfo(0, &mut state),
        )?;
        ok(
            state.hwndActive == self.root
                && !state.hwndFocus.is_invalid()
                && (state.hwndFocus == self.root || IsChild(self.root, state.hwndFocus).as_bool())
                && state.hwndCapture.is_invalid()
                && state.hwndMenuOwner.is_invalid()
                && state.hwndMoveSize.is_invalid()
                && state.flags.0
                    & (GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE | GUI_INMOVESIZE).0
                    == 0,
            "foreign focus, capture, menu or move mode",
        )?;
        self.window(state.hwndFocus)?;
        for key in [
            VK_LBUTTON,
            VK_RBUTTON,
            VK_MBUTTON,
            VK_XBUTTON1,
            VK_XBUTTON2,
            VK_SHIFT,
            VK_CONTROL,
            VK_MENU,
            VK_LWIN,
            VK_RWIN,
        ] {
            ok(
                GetAsyncKeyState(key.0.into()) >= 0,
                "mouse or modifier already held",
            )?;
        }
        Ok(state.hwndFocus)
    }
    unsafe fn pointer_node(&self, e: &El) -> R<()> {
        self.member(e.CurrentProcessId()?.try_into()?)?;
        let h = e.CurrentNativeWindowHandle()?;
        if !h.is_invalid() {
            self.window(h)?;
        }
        Ok(())
    }
    unsafe fn source_document(&self, e: &El) -> R<()> {
        self.guard(e, false)?;
        let walker = api(
            "RawViewWalker(source)",
            ApiKind::Strict,
            self.ui.RawViewWalker(),
        )?;
        let mut at = e.clone();
        for _ in 0..32 {
            self.pointer_node(&at)?;
            // guard verifies the complete raw ancestry, job and every native HWND.
            if at.CurrentControlType()? == UIA_DocumentControlTypeId {
                ok(
                    at.CurrentName()? == "L22 Source",
                    "not the exact fixture source document",
                )?;
                return self.guard(&at, false);
            }
            at = api(
                "RawView.GetParentElement(source)",
                ApiKind::Strict,
                walker.GetParentElement(&at),
            )?;
        }
        Err("source document not observed".into())
    }
    unsafe fn hit_link(&self, point: POINT, link: &El) -> R<()> {
        let mut at = api(
            "ElementFromPoint",
            ApiKind::Strict,
            self.ui.ElementFromPoint(point),
        )?;
        self.guard(&at, false)?;
        let walker = api(
            "RawViewWalker(hit)",
            ApiKind::Strict,
            self.ui.RawViewWalker(),
        )?;
        for _ in 0..16 {
            self.pointer_node(&at)?;
            if api(
                "CompareElements(hit, exact link)",
                ApiKind::Strict,
                self.ui.CompareElements(&at, link),
            )?
            .as_bool()
            {
                return Ok(());
            }
            // Only a real hit inside the link, never another link or the
            // document/ancestor containing the expected hyperlink.
            ok(
                at.CurrentControlType()? != UIA_HyperlinkControlTypeId
                    && at.CurrentControlType()? != UIA_DocumentControlTypeId,
                "UIA hit belongs to another link or document",
            )?;
            at = api(
                "RawView.GetParentElement(hit)",
                ApiKind::Strict,
                walker.GetParentElement(&at),
            )?;
        }
        Err("clickable point has no exact hyperlink ancestry".into())
    }
    unsafe fn pointer_stamp(&self, link: &El, name: &str) -> R<Stamp> {
        let focus = self.mouse_guard()?;
        // A second observation can only confirm the original unique element.
        // No polling/reacquisition after input has been attempted.
        let current = self
            .find(UIA_HyperlinkControlTypeId, &[name], "", false, None)?
            .ok_or("exact link disappeared before right-click")?;
        ok(
            self.ui.CompareElements(&current, link)?.as_bool(),
            "exact link changed before right-click",
        )?;
        self.source_document(&current)?;
        let link_rect = api(
            "CurrentBoundingRectangle(link)",
            ApiKind::Strict,
            current.CurrentBoundingRectangle(),
        )?;
        let mut point = POINT::default();
        ok(
            api(
                "GetClickablePoint",
                ApiKind::Strict,
                current.GetClickablePoint(&mut point),
            )?
            .as_bool()
                && inside(point, link_rect),
            "provider has no clickable point inside exact link bounds",
        )?;
        let hit = WindowFromPoint(point);
        ok(
            !hit.is_invalid()
                && hit != self.root
                && IsChild(self.root, hit).as_bool()
                && GetAncestor(hit, GA_ROOT) == self.root
                && IsWindowVisible(hit).as_bool(),
            "native hit is not a visible child of the exact candidate root",
        )?;
        self.window(hit)?;
        let (mut root_rect, mut hit_rect) = (RECT::default(), RECT::default());
        api(
            "GetWindowRect(root)",
            ApiKind::Strict,
            GetWindowRect(self.root, &mut root_rect),
        )?;
        api(
            "GetWindowRect(hit)",
            ApiKind::Strict,
            GetWindowRect(hit, &mut hit_rect),
        )?;
        ok(
            inside(point, root_rect) && inside(point, hit_rect),
            "point lies outside native geometry",
        )?;
        self.hit_link(point, &current)?;
        ok(
            self.mouse_guard()? == focus && WindowFromPoint(point) == hit,
            "native hit or foreground focus changed during proof",
        )?;
        Ok(Stamp {
            point,
            link_rect,
            root_rect,
            hit_rect,
            hit,
            focus,
        })
    }
    pub(super) unsafe fn right_click(&self, link: &El, name: &str) -> R<()> {
        ok(
            matches!(name, "Related A" | "Related B"),
            "unexpected diagnostic target",
        )?;
        crate::single_pointer_attempt(
            || phase("exact pointer proof", self.pointer_stamp(link, name)),
            |stamp| {
                ok(
                    self.mouse_guard()? == stamp.focus && WindowFromPoint(stamp.point) == stamp.hit,
                    "foreground/hit changed before pointer placement",
                )?;
                api(
                    "SetCursorPos(owned point only)",
                    ApiKind::Strict,
                    SetCursorPos(stamp.point.x, stamp.point.y),
                )
            },
            |next| self.dispatch_right_click(next),
        )
    }
    unsafe fn dispatch_right_click(&self, next: &Stamp) -> R<()> {
        let events = [MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP].map(|dw_flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: dw_flags,
                    ..Default::default()
                },
            },
        });
        ok(
            self.mouse_guard()? == next.focus,
            "final foreground focus changed",
        )?;
        // Recheck native identity and geometry once more immediately before
        // the final cursor/foreground/hit read. No input on stale ownership.
        self.window(next.hit)?;
        let (mut root_rect, mut hit_rect) = (RECT::default(), RECT::default());
        api(
            "GetWindowRect(final root)",
            ApiKind::Strict,
            GetWindowRect(self.root, &mut root_rect),
        )?;
        api(
            "GetWindowRect(final hit)",
            ApiKind::Strict,
            GetWindowRect(next.hit, &mut hit_rect),
        )?;
        ok(
            root_rect == next.root_rect
                && hit_rect == next.hit_rect
                && GetAncestor(next.hit, GA_ROOT) == self.root
                && IsChild(self.root, next.hit).as_bool()
                && IsWindowVisible(next.hit).as_bool(),
            "final native geometry or ownership changed",
        )?;
        let mut actual = POINT::default();
        api("GetCursorPos", ApiKind::Strict, GetCursorPos(&mut actual))?;
        ok(
            actual == next.point
                && GetForegroundWindow() == self.root
                && WindowFromPoint(actual) == next.hit,
            "final cursor/hit/owner changed",
        )?;
        // Exactly one normal pointer secondary-button sequence. No synthetic
        // WM_CONTEXTMENU, DOM/CDP input, guessed coordinate, or retry.
        ok(
            SendInput(&events, size_of::<INPUT>() as i32) == 2,
            "incomplete right-click delivery; abort fixture",
        )?;
        eprintln!(
            "Dispatched one owner-verified synthetic right-click; awaiting native menu evidence."
        );
        Ok(())
    }
}
