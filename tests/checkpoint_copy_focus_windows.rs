//! Real Win32 ancestry and denial contracts, using hidden owned STATIC windows.
//! This does not claim an end-to-end positive WebView2 copy.
#![cfg(windows)]
#[path = "../src/checkpoint_copy_focus.rs"]
mod checkpoint_copy_focus;
#[path = "../src/checkpoint_copy_focus_windows.rs"]
mod native;

use native::Monitor;
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, WPARAM},
        UI::WindowsAndMessaging::*,
    },
};

struct FixtureWindow(HWND);
impl FixtureWindow {
    fn new(parent: Option<HWND>) -> Self {
        Self(unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("LiteRust owned focus test"),
                if parent.is_some() { WS_CHILD } else { WS_POPUP },
                0,
                0,
                8,
                8,
                parent,
                None,
                None,
                None,
            )
            .expect("hidden fixture window")
        })
    }
}
impl Drop for FixtureWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0).expect("owned hidden window");
        }
    }
}

#[test]
fn require_exact_direct_toolbar_not_peer_root_unknown_or_nested_container() {
    let frame = FixtureWindow::new(None);
    let peer = FixtureWindow::new(None);
    let toolbar = FixtureWindow::new(Some(frame.0));
    let nested = FixtureWindow::new(Some(toolbar.0));
    let m = Monitor::default();
    for wrong in [HWND::default(), frame.0, peer.0, nested.0] {
        assert!(!m.arm(frame.0, wrong));
    }
    assert!(!m.arm(peer.0, toolbar.0));
    assert!(m.arm(frame.0, toolbar.0));
    assert!(m.receipt_ready());
    assert!(!m.arm(frame.0, toolbar.0));
    assert!(!m.consume(frame.0, true)); // no raw attestation, hidden window
    assert!(m.revoked());
}

#[test]
fn explicit_native_deactivation_or_null_or_foreign_focus_is_final_after_regain() {
    let frame = FixtureWindow::new(None);
    let peer = FixtureWindow::new(None);
    let toolbar = FixtureWindow::new(Some(frame.0));
    for (message, data) in [
        (WM_NCACTIVATE, 0),
        (WM_ACTIVATE, WA_INACTIVE as usize),
        (WM_ACTIVATEAPP, 0),
        (WM_KILLFOCUS, 0),
        (WM_KILLFOCUS, peer.0 .0 as usize),
        (WM_NCDESTROY, 0),
    ] {
        let m = Monitor::default();
        assert!(m.arm(frame.0, toolbar.0));
        m.observe(frame.0, message, WPARAM(data));
        m.observe(frame.0, WM_NCACTIVATE, WPARAM(1));
        m.observe(frame.0, WM_SETFOCUS, WPARAM(peer.0 .0 as usize));
        assert!(m.revoked());
        assert!(!m.consume(frame.0, true));
        assert!(!m.arm(frame.0, toolbar.0));
    }
}

#[test]
fn report_separates_before_attach_blur_from_armed_blur_and_keeps_first_denial() {
    let frame = FixtureWindow::new(None);
    let toolbar = FixtureWindow::new(Some(frame.0));
    let other_child = FixtureWindow::new(Some(frame.0));
    let m = Monitor::for_owned_fixture();
    m.observe(frame.0, WM_KILLFOCUS, WPARAM(0));
    assert!(m.arm(frame.0, toolbar.0));
    m.observe(frame.0, WM_KILLFOCUS, WPARAM(other_child.0 .0 as usize));
    m.observe(frame.0, WM_KILLFOCUS, WPARAM(toolbar.0 .0 as usize));
    m.observe(frame.0, WM_ACTIVATEAPP, WPARAM(0));
    assert!(!m.consume(frame.0, true));
    assert!(!m.consume(frame.0, false));
    let r = m.report().unwrap();
    assert!(r.contains("before_arm=Some(KillFocus)"), "{r}");
    assert!(r.contains("first_blur=Some((OtherOwnedChild,"), "{r}");
    assert!(r.contains("first_deactivation=Some(AppInactive)"), "{r}");
    assert!(r.contains("consume=Some((Revoked, NotForeground))"), "{r}");
    assert!(m.revoked());
}

#[test]
fn missing_post_arm_native_transition_is_not_handoff_credit() {
    let frame = FixtureWindow::new(None);
    let toolbar = FixtureWindow::new(Some(frame.0));
    let m = Monitor::for_owned_fixture();
    assert!(m.report().is_none());
    assert!(m.arm(frame.0, toolbar.0));
    assert!(!m.consume(frame.0, true));
    // Late observations must not be mistaken for the cause of this denial.
    m.observe(frame.0, WM_KILLFOCUS, WPARAM(toolbar.0 .0 as usize));
    m.observe(frame.0, WM_ACTIVATEAPP, WPARAM(0));
    let r = m.report().unwrap();
    assert!(r.contains("first_blur=None"), "{r}");
    assert!(r.contains("first_deactivation=None"), "{r}");
    assert!(r.contains("consume=Some((Armed, NotForeground))"), "{r}");
}

#[test]
fn ordinary_owner_has_authorization_checks_but_no_diagnostic_record() {
    let frame = FixtureWindow::new(None);
    let toolbar = FixtureWindow::new(Some(frame.0));
    let m = Monitor::default();
    assert!(m.arm(frame.0, toolbar.0));
    m.observe(frame.0, WM_ACTIVATEAPP, WPARAM(0));
    assert!(!m.consume(frame.0, true));
    assert!(m.revoked());
    assert!(m.report().is_none());
}
