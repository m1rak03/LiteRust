use literust_browser::pencil_adapter_state::{self as s, Action, Completion, Mode, State};
fn request(st: &State, action: Action, n: u64) -> s::Command {
    let m = st.model().unwrap();
    s::Command {
        command: action,
        request: n,
        owner: m.owner.clone(),
        epoch: m.epoch,
        revision: m.revision,
    }
}
fn session() -> State {
    State::new("window1:9".into(), 12).unwrap()
}
#[test]
fn stale_or_replayed_wire_never_starts_an_operation() {
    let mut st = session();
    let mut cmd = request(&st, Action::Begin, 1);
    cmd.epoch -= 1;
    assert!(st.accept(cmd).is_err());
    let cmd = request(&st, Action::Begin, 2);
    st.accept(cmd.clone()).unwrap();
    assert!(st.accept(cmd.clone()).is_err());
    st.complete(Completion::Began).unwrap();
    assert!(st.accept(cmd).is_err());
}
#[test]
fn done_review_requires_native_hide_and_frozen_matching_paths() {
    let mut st = session();
    st.accept(request(&st, Action::Begin, 1)).unwrap();
    st.complete(Completion::Began).unwrap();
    st.stroke(1).unwrap();
    st.stroke(2).unwrap();
    st.accept(request(&st, Action::Undo, 2)).unwrap();
    st.complete(Completion::Undone { remaining: 1 }).unwrap();
    st.accept(request(&st, Action::Done, 3)).unwrap();
    assert!(st
        .complete(Completion::Reviewed {
            remaining: 1,
            child_destroyed: false
        })
        .is_err());
    assert_eq!(st.model().unwrap().mode, Mode::Drawing);
    let a = st
        .complete(Completion::Reviewed {
            remaining: 1,
            child_destroyed: true,
        })
        .unwrap();
    assert!(a.ok && a.model.mode == Mode::Review && a.model.can_save);
    assert!(!a.model.can_undo);
}
#[test]
fn save_requires_actual_commit_and_exact_revision_one_shot() {
    let mut st = session();
    st.accept(request(&st, Action::Begin, 1)).unwrap();
    st.complete(Completion::Began).unwrap();
    st.stroke(1).unwrap();
    assert!(st.accept(request(&st, Action::Save, 2)).is_err());
    st.accept(request(&st, Action::Done, 3)).unwrap();
    st.complete(Completion::Reviewed {
        remaining: 1,
        child_destroyed: true,
    })
    .unwrap();
    st.accept(request(&st, Action::Save, 4)).unwrap();
    let refused = st.complete(Completion::Refused).unwrap();
    assert!(!refused.ok && refused.model.dirty);
    let req = request(&st, Action::Save, 5);
    st.accept(req.clone()).unwrap();
    let ack = st.complete(Completion::Saved).unwrap();
    assert!(ack.ok && !ack.model.dirty && ack.model.mode == Mode::Idle);
    assert!(st.accept(req).is_err());
}
#[test]
fn revoked_owner_drops_pending_and_never_reopens() {
    let mut st = session();
    st.accept(request(&st, Action::Begin, 1)).unwrap();
    st.complete(Completion::Began).unwrap();
    st.stroke(1).unwrap();
    st.accept(request(&st, Action::Done, 2)).unwrap();
    st.retire();
    assert!(st.model().is_none());
    assert!(st
        .complete(Completion::Reviewed {
            remaining: 1,
            child_destroyed: true
        })
        .is_err());
    assert!(st.stroke(2).is_err());
}
#[test]
fn strict_wire_has_no_native_coordinates_or_geometry() {
    let raw = r#"{"action":"pencil_command","command":"begin","request":1,"owner":"window1:9","epoch":12,"revision":0}"#;
    assert!(s::parse_toolbar(raw).is_some());
    for v in [
        raw.replace("\"revision\":0", "\"revision\":0,\"points\":[[1,2]]"),
        raw.replace("window1:9", "https://site.com"),
        raw.replace("\"request\":1", "\"request\":0"),
        raw.replace("\"epoch\":12", "\"epoch\":9007199254740992"),
        raw.replace("pencil_command", "page_evidence"),
        raw.replace("\"owner\":", "\"owner\":\"fake\",\"owner\":"),
    ] {
        assert!(s::parse_toolbar(&v).is_none(), "{v}");
    }
}

#[test]
fn empty_done_is_refusable_and_stale_toolbar_ack_never_applies() {
    let mut st = session();
    st.accept(request(&st, Action::Begin, 1)).unwrap();
    st.complete(Completion::Began).unwrap();
    st.accept(request(&st, Action::Done, 2)).unwrap();
    let a = st.complete(Completion::Refused).unwrap();
    assert!(!a.ok && a.model.mode == Mode::Drawing);
    let old = request(&st, Action::Undo, 3);
    st.stroke(1).unwrap();
    assert!(st.accept(old.clone()).is_err());
    let a = st.refuse(&old).unwrap();
    assert!(!a.ok && a.model.dirty && a.revision < a.model.revision);
    let mut foreign = old;
    foreign.epoch += 1;
    assert!(st.refuse(&foreign).is_none());
}

#[test]
fn unproved_cleanup_quarantines_entire_window_across_ui_epochs() {
    let gate = s::WindowGate::default();
    gate.claim(12).unwrap();
    assert!(gate.current(12));
    assert!(gate.claim(13).is_err());
    gate.retire(12, false);
    assert!(!gate.current(12));
    assert!(gate.claim(12).is_err());
    gate.claim(13).unwrap();
    gate.retire(12, true);
    assert!(gate.current(13));
    gate.retire(13, true);
    assert!(gate.claim(14).is_err());
    assert!(gate.claim(100).is_err());
}

#[test]
fn product_activation_is_still_blocked() {
    assert!(!std::hint::black_box(
        literust_browser::pencil_host::PRODUCT_ADMISSION_READY
    ));
    #[cfg(all(windows, feature = "desktop"))]
    {
        // Independent blockers: proving just one cannot accidentally publish
        // drawing on arbitrary pages; this test also compiles in release mode.
        assert!(!std::hint::black_box(
            literust_browser::pencil_adapter::ADAPTER_CONFORMANCE_READY
        ));
        assert!(!literust_browser::pencil_adapter::product_ready());
    }
}

#[cfg(all(windows, feature = "desktop"))]
#[test]
fn normal_test_process_has_no_hosted_fixture_authority_even_with_owned_lock() {
    use literust_browser::{pencil_adapter::FixturePermit, profile::ProfileLock};
    use std::{fs, path::PathBuf};
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).unwrap();
    let nonce: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
    let root = Temp(std::env::temp_dir().join(format!("literust-no-pencil-authority-{nonce}")));
    fs::create_dir(&root.0).unwrap();
    let lock = ProfileLock::acquire(&root.0).unwrap();
    let source = format!("http://127.0.0.1:34567/{nonce}/pencil");
    // Valid-looking loopback source and a real local lock are not authority
    // in a normal executable or test process. Do not spoof hosted variables.
    assert!(FixturePermit::admit(&lock, &source).is_none());
    assert!(FixturePermit::admit(&lock, "https://fixture.invalid/pencil").is_none());
    assert!(!root.0.join("pencil-drawings.json").exists());
    drop(lock);
}

#[test]
fn pending_save_identity_cannot_be_replaced_while_waiting_or_survive_retirement() {
    let mut st = session();
    st.accept(request(&st, Action::Begin, 1)).unwrap();
    assert_eq!(st.pending_save_request(), None);
    st.complete(Completion::Began).unwrap();
    st.stroke(1).unwrap();
    st.accept(request(&st, Action::Done, 2)).unwrap();
    st.complete(Completion::Reviewed {
        remaining: 1,
        child_destroyed: true,
    })
    .unwrap();
    let req = request(&st, Action::Save, 3);
    st.accept(req.clone()).unwrap();
    assert_eq!(st.pending_save_request(), Some(3));
    assert!(st.accept(req).is_err());
    let replacement = request(&st, Action::Save, 4);
    assert!(st.accept(replacement.clone()).is_err());
    assert!(st.refuse(&replacement).is_none());
    assert_eq!(st.pending_save_request(), Some(3));
    st.retire();
    assert_eq!(st.pending_save_request(), None);
    assert!(st.complete(Completion::Saved).is_err());
}
