//! Explicit reviewed copy across checkpoint named-workspace -> detached ordinary window.
//! No UI, actual browser windows, or persisted metadata change.
use literust_browser::{
    checkpoint_context_transfer::{
        Consent, ContextSlot, Fields, Owner, Request, RestoreReceipt, Source, Transfer,
    },
    storage::Tab,
    task_checkpoint::{CheckpointSource, TaskCheckpoints},
    workspaces::TabSession,
};
const URL: &str = "https://paper.invalid/chapter";
const OTHER: &str = "https://paper.invalid/other";
fn source() -> Source<'static> {
    Source {
        owner: Owner {
            profile: 1,
            window: 2,
            workspace: 7,
            tab: 3,
            controller: 4,
            navigation: 5,
            epoch: 6,
            url: URL,
            private: false,
            eligible: true,
        },
        revision: 1,
        review_epoch: 9,
        foreground: true,
    }
}
fn destination() -> Owner<'static> {
    Owner {
        profile: 1,
        window: 8,
        workspace: 0,
        tab: 9,
        controller: 10,
        navigation: 11,
        epoch: 12,
        url: URL,
        private: false,
        eligible: true,
    }
}
const WHY: Fields = Fields {
    why: true,
    notes: false,
};
const BOTH: Fields = Fields {
    why: true,
    notes: true,
};
fn row(
    store: &mut TaskCheckpoints,
    workspace: Option<u32>,
    url: &str,
    why: &str,
    notes: &str,
) -> u64 {
    let session = TabSession {
        tabs: vec![Tab::web(url), Tab::web(OTHER)],
        active: 0,
        ..Default::default()
    };
    let mut page = CheckpointSource::from(&session);
    if let Some(workspace) = workspace {
        page = page.in_workspace(workspace);
    }
    store.save(page, why, notes, 10).unwrap()
}
fn request(id: u64, nonce: u64, fields: Fields) -> Request {
    Request {
        nonce,
        checkpoint: id,
        ordinal: 0,
        fields,
    }
}
fn receipt(r: Request, dest: Owner<'static>) -> RestoreReceipt<'static> {
    RestoreReceipt {
        nonce: r.nonce,
        checkpoint: r.checkpoint,
        ordinal: r.ordinal,
        source_window: 2,
        source_workspace: 7,
        destination: dest,
        newly_restored: true,
        context_empty: true,
    }
}
fn setup() -> (TaskCheckpoints, u64) {
    let mut store = TaskCheckpoints::default();
    let id = row(
        &mut store,
        Some(7),
        URL,
        "Reason <literal>",
        "Notes & private-looking text",
    );
    (store, id)
}
fn approved(store: &TaskCheckpoints, id: u64, fields: Fields) -> (Transfer, Request) {
    let mut t = Transfer::default();
    let r = request(id, 1, fields);
    t.begin(store, source(), r, 1).unwrap();
    assert!(t.preview(store, Some(source()), 1).is_some());
    t.approve(
        store,
        Some(source()),
        Consent {
            nonce: r.nonce,
            fields,
        },
        2,
    )
    .unwrap();
    (t, r)
}
#[test]
fn only_explicit_reviewed_selected_fields_arrive_in_new_matching_ordinary_document() {
    let (store, id) = setup();
    let raw = serde_json::to_vec(&store).unwrap();
    let mut slot = ContextSlot::default();
    let dest = destination();
    assert!(
        slot.view(Some(dest)).is_none(),
        "default restore must not copy"
    );
    let mut t = Transfer::default();
    let r = request(id, 1, WHY);
    t.begin(&store, source(), r, 0).unwrap();
    let p = t.preview(&store, Some(source()), 1).unwrap();
    assert_eq!(p.why, Some("Reason <literal>"));
    assert_eq!(p.notes, None);
    assert_eq!(p.url, URL);
    assert_eq!(p.source_workspace, 7);
    assert_eq!(p.nonce, 1);
    assert!(t
        .deliver(
            &store,
            Some(source()),
            receipt(r, dest),
            Some(dest),
            &mut slot,
            1
        )
        .is_err());
    t.begin(&store, source(), request(id, 2, WHY), 2).unwrap();
    assert!(t.preview(&store, Some(source()), 2).is_some());
    t.approve(
        &store,
        Some(source()),
        Consent {
            nonce: 2,
            fields: WHY,
        },
        3,
    )
    .unwrap();
    let r = request(id, 2, WHY);
    let mut after = source();
    after.foreground = false;
    after.review_epoch += 1;
    t.deliver(
        &store,
        Some(after),
        receipt(r, dest),
        Some(dest),
        &mut slot,
        4,
    )
    .unwrap();
    let card = slot.view(Some(dest)).unwrap();
    assert_eq!(card.why, Some("Reason <literal>"));
    assert!(card.notes.is_none());
    assert_eq!(serde_json::to_vec(&store).unwrap(), raw);
    assert!(t
        .deliver(
            &store,
            Some(after),
            receipt(r, dest),
            Some(dest),
            &mut slot,
            5
        )
        .is_err());
    assert!(slot.view(Some(dest)).is_some());
}
#[test]
fn rejects_noneligible_scope_address_ordinal_and_unreviewed_field_mix() {
    let (mut store, id) = setup();
    for i in 0..9 {
        let mut s = source();
        let mut r = request(id, 1, BOTH);
        match i {
            0 => s.owner.private = true,
            1 => s.owner.eligible = false,
            2 => s.owner.workspace = 0,
            3 => s.owner.workspace = 8,
            4 => s.owner.url = OTHER,
            5 => s.foreground = false,
            6 => s.revision = 0,
            7 => r.ordinal = 1,
            _ => {
                r.fields = Fields {
                    why: false,
                    notes: false,
                }
            }
        }
        assert!(Transfer::default().begin(&store, s, r, 0).is_err());
    }
    for (scope, url) in [
        (None, URL),
        (Some(7), "https://paper.invalid/chapter?token=x"),
        (Some(7), "literust://history"),
    ] {
        let other_id = row(&mut store, scope, url, "Other", "");
        assert!(Transfer::default()
            .begin(&store, source(), request(other_id, 1, WHY), 0)
            .is_err());
    }
    let mut t = Transfer::default();
    t.begin(&store, source(), request(id, 1, WHY), 0).unwrap();
    assert!(t.preview(&store, Some(source()), 0).is_some());
    assert!(t
        .approve(
            &store,
            Some(source()),
            Consent {
                nonce: 1,
                fields: BOTH
            },
            1
        )
        .is_err());
    assert!(t
        .approve(
            &store,
            Some(source()),
            Consent {
                nonce: 1,
                fields: WHY
            },
            1
        )
        .is_err());
}
#[test]
fn supersession_monotonic_nonce_review_expiry_and_owner_aba_are_fail_closed() {
    let (store, id) = setup();
    let mut t = Transfer::default();
    t.begin(&store, source(), request(id, 1, WHY), 0).unwrap();
    t.begin(&store, source(), request(id, 2, BOTH), 1).unwrap();
    assert!(t
        .approve(
            &store,
            Some(source()),
            Consent {
                nonce: 1,
                fields: WHY
            },
            2
        )
        .is_err());
    assert!(t.preview(&store, Some(source()), 2).is_some());
    let mut aba = source();
    aba.review_epoch += 2;
    assert!(t.preview(&store, Some(aba), 2).is_none());
    assert!(t.preview(&store, Some(source()), 2).is_none());
    assert!(t.begin(&store, source(), request(id, 2, BOTH), 3).is_err());
    t.begin(&store, source(), request(id, 3, BOTH), 10).unwrap();
    assert!(t
        .approve(
            &store,
            Some(source()),
            Consent {
                nonce: 3,
                fields: BOTH
            },
            9
        )
        .is_err());
    t.begin(&store, source(), request(id, 4, BOTH), 10).unwrap();
    assert!(t.preview(&store, Some(source()), 120_011).is_none());
}
#[test]
fn exact_source_and_destination_receipt_required_no_rebind_or_occupied_overwrite() {
    let (store, id) = setup();
    for i in 0..16 {
        let (mut t, r) = approved(&store, id, BOTH);
        let mut current = source();
        let mut dest = destination();
        let mut proof = receipt(r, dest);
        match i {
            0 => current.revision += 1,
            1 => current.owner.epoch += 2,
            2 => current.owner.private = true,
            3 => proof.source_workspace += 1,
            4 => proof.checkpoint += 1,
            5 => proof.ordinal += 1,
            6 => proof.newly_restored = false,
            7 => proof.context_empty = false,
            8 => dest.private = true,
            9 => dest.navigation += 1,
            10 => dest.window = 2,
            11 => dest.workspace = 7,
            12 => dest.profile += 1,
            13 => dest.url = OTHER,
            14 => dest.epoch += 2,
            _ => dest.eligible = false,
        }
        let mut slot = ContextSlot::default();
        assert!(
            t.deliver(&store, Some(current), proof, Some(dest), &mut slot, 3)
                .is_err(),
            "variant {i}"
        );
        assert!(slot.view(Some(destination())).is_none());
    }
    let (mut t, r) = approved(&store, id, BOTH);
    let dest = destination();
    let mut slot = ContextSlot::default();
    t.deliver(
        &store,
        Some(source()),
        receipt(r, dest),
        Some(dest),
        &mut slot,
        3,
    )
    .unwrap();
    let (mut t, r) = approved(&store, id, WHY);
    assert!(t
        .deliver(
            &store,
            Some(source()),
            receipt(r, dest),
            Some(dest),
            &mut slot,
            3
        )
        .is_err());
    assert_eq!(
        slot.view(Some(dest)).unwrap().notes,
        Some("Notes & private-looking text")
    );
    let mut aba = dest;
    aba.epoch += 2;
    assert!(slot.view(Some(aba)).is_none());
    assert!(slot.view(Some(dest)).is_none());
}
#[test]
fn deleted_or_replaced_source_and_expired_restore_cannot_transfer() {
    let (mut store, id) = setup();
    let (mut t, r) = approved(&store, id, BOTH);
    store.remove(id);
    let dest = destination();
    let mut slot = ContextSlot::default();
    assert!(t
        .deliver(
            &store,
            Some(source()),
            receipt(r, dest),
            Some(dest),
            &mut slot,
            3
        )
        .is_err());
    assert!(slot.view(Some(dest)).is_none());
    let id = row(
        &mut store,
        Some(7),
        URL,
        &"a".repeat(512),
        &"b".repeat(16 * 1024),
    );
    let (mut t, r) = approved(&store, id, BOTH);
    assert!(t
        .deliver(
            &store,
            Some(source()),
            receipt(r, dest),
            Some(dest),
            &mut slot,
            30_003
        )
        .is_err());
    assert!(slot.view(Some(dest)).is_none());
    let (mut t, r) = approved(&store, id, BOTH);
    t.deliver(
        &store,
        Some(source()),
        receipt(r, dest),
        Some(dest),
        &mut slot,
        3,
    )
    .unwrap();
    let p = slot.view(Some(dest)).unwrap();
    assert_eq!(p.why.unwrap().len(), 512);
    assert_eq!(p.notes.unwrap().len(), 16 * 1024);
}

#[test]
fn approval_without_a_current_preview_cannot_authorize_copy() {
    let (store, id) = setup();
    let mut t = Transfer::default();
    let r = request(id, 1, BOTH);
    t.begin(&store, source(), r, 0).unwrap();
    assert!(t
        .approve(
            &store,
            Some(source()),
            Consent {
                nonce: 1,
                fields: BOTH
            },
            1
        )
        .is_err());
    let dest = destination();
    let mut slot = ContextSlot::default();
    assert!(t
        .deliver(
            &store,
            Some(source()),
            receipt(r, dest),
            Some(dest),
            &mut slot,
            2
        )
        .is_err());
    assert!(slot.view(Some(dest)).is_none());
}

#[test]
fn changed_preview_text_even_with_same_id_and_falsely_unchanged_revision_is_denied() {
    let (store, id) = setup();
    let (mut t, r) = approved(&store, id, BOTH);
    let mut disk: serde_json::Value = serde_json::to_value(&store).unwrap();
    disk["entries"][0]["notes"] = serde_json::json!("replacement");
    let changed: TaskCheckpoints = serde_json::from_value(disk).unwrap();
    let dest = destination();
    let mut slot = ContextSlot::default();
    assert!(t
        .deliver(
            &changed,
            Some(source()),
            receipt(r, dest),
            Some(dest),
            &mut slot,
            3
        )
        .is_err());
    assert!(slot.view(Some(dest)).is_none());
}

#[test]
fn matching_receipt_for_wrong_profile_scope_internal_or_private_page_is_still_denied() {
    let (store, id) = setup();
    for i in 0..7 {
        let (mut t, r) = approved(&store, id, BOTH);
        let mut dest = destination();
        match i {
            0 => dest.private = true,
            1 => dest.workspace = 7,
            2 => dest.window = 2,
            3 => dest.profile = 9,
            4 => dest.url = "literust://history",
            5 => dest.url = "https://paper.invalid/chapter#mark",
            _ => dest.eligible = false,
        }
        let mut slot = ContextSlot::default();
        assert!(t
            .deliver(
                &store,
                Some(source()),
                receipt(r, dest),
                Some(dest),
                &mut slot,
                3
            )
            .is_err());
        assert!(slot.view(Some(destination())).is_none());
    }
}
