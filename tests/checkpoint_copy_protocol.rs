//! The host bridge owns the exact native facts; here they are bounded synthetic
//! inputs. Real Windows controller/focus/restore verification is separate.
use literust_browser::{
    checkpoint_context_transfer::{ContextSlot, Owner, RestoreReceipt, Source},
    checkpoint_copy_protocol::{Command, Context, Host, Outcome, Plan},
    storage::Tab,
    task_checkpoint::{CheckpointSource, TaskCheckpoints},
    workspaces::TabSession,
};
use serde_json::{json, Value};
const URL: &str = "https://paper.invalid/read";
fn fixture() -> TaskCheckpoints {
    let session = TabSession {
        tabs: vec![Tab::web(URL)],
        ..Default::default()
    };
    let mut s = TaskCheckpoints::default();
    s.save(
        CheckpointSource::from(&session).in_workspace(4),
        "Why <literal>",
        "Notes private",
        10,
    )
    .unwrap();
    s
}
fn context(s: &TaskCheckpoints) -> Context<'static> {
    Context {
        profile_id: "p1",
        source: Source {
            owner: Owner {
                profile: 1,
                window: 2,
                workspace: 4,
                tab: 3,
                controller: 4,
                navigation: 5,
                epoch: 6,
                url: URL,
                private: false,
                eligible: true,
            },
            revision: s.copy_revision().unwrap(),
            review_epoch: 7,
            foreground: true,
        },
    }
}
fn offer(h: &mut Host, s: &TaskCheckpoints, ctx: Context<'_>) -> Value {
    let mut out = json!({});
    assert_eq!(h.enrich(&mut out, s, Some(ctx), 0), None);
    out["checkpoint_copy_offers"][0].clone()
}
fn command(o: &Value, action: &str, request: u64, nonce: Option<u64>) -> Value {
    let mut v = json!({"action":action,"context_key":o["context_key"],"profile_key":o["profile_key"],
        "scope_key":o["scope_key"],"offer_key":o["key"],"id":o["id"],"tab_index":o["tab_index"],"request":request,"fields":{"why":true,"notes":false}});
    if let Some(n) = nonce {
        v["review_nonce"] = json!(n);
    }
    v
}
fn call(h: &mut Host, s: &TaskCheckpoints, c: Context<'_>, v: &Value, now: u64) -> Outcome {
    h.handle(s, Some(c), Command::parse(&v.to_string()).unwrap(), now)
}
fn review(h: &mut Host, s: &TaskCheckpoints, c: Context<'_>) -> (Value, u64) {
    let o = offer(h, s, c);
    let r = command(&o, "checkpoint_copy_preview", 1, None);
    assert!(matches!(call(h, s, c, &r, 1), Outcome::None));
    let mut out = json!({});
    let nonce = h.enrich(&mut out, s, Some(c), 2).unwrap();
    let p = &out["checkpoint_copy_preview"];
    assert_eq!(p["why"], "Why <literal>");
    assert_eq!(p["notes"], Value::Null);
    (o, nonce)
}
fn ready(h: &mut Host, s: &TaskCheckpoints, c: Context<'_>) -> Plan {
    let (o, n) = review(h, s, c);
    h.published(n);
    assert!(matches!(
        call(
            h,
            s,
            c,
            &command(&o, "checkpoint_copy_confirm", 1, Some(n)),
            3
        ),
        Outcome::Queue { checkpoint: 1, .. }
    ));
    h.take_plan(s, Some(c), 1, 4).unwrap()
}
fn dest() -> Owner<'static> {
    Owner {
        profile: 1,
        window: 8,
        workspace: 0,
        tab: 9,
        controller: 10,
        navigation: 1,
        epoch: 1,
        url: URL,
        private: false,
        eligible: true,
    }
}
fn receipt(p: &Plan, d: Owner<'static>) -> RestoreReceipt<'static> {
    RestoreReceipt {
        nonce: p.nonce,
        checkpoint: p.checkpoint,
        ordinal: p.ordinal,
        source_window: p.source_window,
        source_workspace: p.source_workspace,
        destination: d,
        newly_restored: true,
        context_empty: true,
    }
}
#[test]
fn protocol_requires_exact_published_preview_and_one_actual_receipt() {
    let s = fixture();
    let c = context(&s);
    let mut h = Host::default();
    let (o, n) = review(&mut h, &s, c);
    let confirm = command(&o, "checkpoint_copy_confirm", 1, Some(n));
    assert!(matches!(call(&mut h, &s, c, &confirm, 3), Outcome::None));
    h.published(n);
    assert!(matches!(
        call(&mut h, &s, c, &confirm, 4),
        Outcome::Queue { checkpoint: 1, .. }
    ));
    let p = h.take_plan(&s, Some(c), 1, 5).unwrap();
    let mut slot = ContextSlot::default();
    let d = dest();
    let mut after = c.source;
    after.foreground = false;
    after.review_epoch += 1;
    assert!(p.matches_source(after));
    assert!(h
        .deliver(&s, Some(after), receipt(&p, d), Some(d), &mut slot, 6)
        .is_ok());
    assert_eq!(slot.view(Some(d)).unwrap().why, Some("Why <literal>"));
    assert!(slot.view(Some(d)).unwrap().notes.is_none());
    assert!(h
        .deliver(&s, Some(after), receipt(&p, d), Some(d), &mut slot, 6)
        .is_err());
}
#[test]
fn protocol_never_accepts_renderer_text_identity_or_unreviewed_fields() {
    let s = fixture();
    let c = context(&s);
    let mut h = Host::default();
    let (o, n) = review(&mut h, &s, c);
    h.published(n);
    let good = command(&o, "checkpoint_copy_confirm", 1, Some(n));
    for field in ["why", "notes", "url", "workspace", "owner", "destination"] {
        let mut v = good.clone();
        v[field] = json!("forged");
        assert!(Command::parse(&v.to_string()).is_none());
    }
    let mut bad = good.clone();
    bad["fields"]["notes"] = json!(true);
    assert!(matches!(call(&mut h, &s, c, &bad, 3), Outcome::None));
    assert!(h.take_plan(&s, Some(c), 1, 3).is_err());
}
#[test]
fn cancel_boundary_revision_and_wrong_restore_window_fail_closed() {
    let mut s = fixture();
    let c = context(&s);
    let mut h = Host::default();
    let (o, n) = review(&mut h, &s, c);
    assert!(matches!(
        call(
            &mut h,
            &s,
            c,
            &command(&o, "checkpoint_copy_cancel", 1, None),
            3
        ),
        Outcome::None
    ));
    h.published(n);
    assert!(matches!(
        call(
            &mut h,
            &s,
            c,
            &command(&o, "checkpoint_copy_confirm", 1, Some(n)),
            4
        ),
        Outcome::None
    ));
    let mut h = Host::default();
    let p = ready(&mut h, &s, c);
    s.observe(1, 0, URL, 11).unwrap();
    let after = context(&s);
    assert!(!p.matches_source(after.source));
    let mut slot = ContextSlot::default();
    assert!(h
        .deliver(
            &s,
            Some(after.source),
            receipt(&p, dest()),
            Some(dest()),
            &mut slot,
            5
        )
        .is_err());
    let mut h = Host::default();
    let p = ready(&mut h, &s, after);
    let mut wrong = dest();
    wrong.workspace = 4;
    assert!(h
        .deliver(
            &s,
            Some(after.source),
            receipt(&p, wrong),
            Some(wrong),
            &mut slot,
            5
        )
        .is_err());
    let mut h = Host::default();
    let (o, n) = review(&mut h, &s, after);
    h.published(n);
    h.review_boundary();
    assert!(matches!(
        call(
            &mut h,
            &s,
            after,
            &command(&o, "checkpoint_copy_confirm", 1, Some(n)),
            3
        ),
        Outcome::None
    ));
}

#[test]
fn ordinary_eligible_named_owner_gets_only_opt_in_offer_without_fixture_permit() {
    let s = fixture();
    let c = context(&s);
    let mut h = Host::default();
    let mut out = json!({});
    // No probe or fixture permit is an input to the production protocol.
    // An eligible owner gets only availability, never data or a queued copy.
    assert_eq!(h.enrich(&mut out, &s, Some(c), 0), None);
    assert_eq!(out["checkpoint_copy_scope"]["workspace"], 4);
    assert_eq!(out["checkpoint_copy_offers"].as_array().unwrap().len(), 1);
    assert!(out.get("checkpoint_copy_preview").is_none());
    let rendered = out.to_string();
    assert!(!rendered.contains("Why <literal>"));
    assert!(!rendered.contains("Notes private"));
    let o = &out["checkpoint_copy_offers"][0];
    let confirm_without_review = command(o, "checkpoint_copy_confirm", 1, Some(1));
    assert!(matches!(
        call(&mut h, &s, c, &confirm_without_review, 1),
        Outcome::None
    ));
    assert!(h.take_plan(&s, Some(c), 1, 2).is_err());
}

#[test]
fn ordinary_activated_gate_still_refuses_ineligible_sources_and_foreign_consent() {
    let s = fixture();
    let good = context(&s);
    let mut invalid = Vec::new();
    for i in 0..9 {
        let mut c = good;
        match i {
            0 => c.source.owner.private = true,
            1 => c.source.owner.workspace = 0,
            2 => c.source.owner.workspace = 8,
            3 => c.source.foreground = false,
            4 => c.source.owner.eligible = false,
            5 => c.source.owner.profile = 0,
            6 => c.source.owner.url = "https://paper.invalid/read?secret=private",
            7 => c.source.owner.navigation = 0,
            _ => c.profile_id = "",
        }
        invalid.push(c);
    }
    for c in invalid {
        let mut h = Host::default();
        let mut out = json!({});
        assert_eq!(h.enrich(&mut out, &s, Some(c), 0), None);
        assert_eq!(out, json!({}));
        assert!(h.take_plan(&s, Some(c), 1, 1).is_err());
    }
    let mut h = Host::default();
    let (o, nonce) = review(&mut h, &s, good);
    h.published(nonce);
    let mut foreign = good;
    foreign.source.owner.profile = 9;
    foreign.profile_id = "other-profile";
    assert!(matches!(
        call(
            &mut h,
            &s,
            foreign,
            &command(&o, "checkpoint_copy_confirm", 1, Some(nonce)),
            3
        ),
        Outcome::None
    ));
    assert!(h.take_plan(&s, Some(foreign), 1, 4).is_err());
}
