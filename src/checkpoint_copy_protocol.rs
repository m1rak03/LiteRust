//! Trusted toolbar protocol adapter for the dormant checkpoint-copy bridge.
//! Native owner and restore evidence are independent inputs from the app's
//! owning event loop, never fields supplied by renderer IPC.
use crate::{checkpoint_context_transfer as copy, task_checkpoint::TaskCheckpoints};
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_JS_ID: u64 = (1 << 53) - 1;
fn js_id(n: u64) -> bool {
    (1..=MAX_JS_ID).contains(&n)
}
#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Fields {
    why: bool,
    notes: bool,
}
impl From<Fields> for copy::Fields {
    fn from(f: Fields) -> Self {
        Self {
            why: f.why,
            notes: f.notes,
        }
    }
}
#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Action {
    #[serde(rename = "checkpoint_copy_preview")]
    Preview,
    #[serde(rename = "checkpoint_copy_confirm")]
    Confirm,
    #[serde(rename = "checkpoint_copy_cancel")]
    Cancel,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    action: Action,
    context_key: String,
    profile_key: String,
    scope_key: String,
    offer_key: String,
    id: u64,
    tab_index: usize,
    request: u64,
    fields: Fields,
    review_nonce: Option<u64>,
}
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CheckpointCopyCommand(<scoped>)")
    }
}
fn bounded(s: &str) -> bool {
    !s.is_empty() && s.len() <= 512
}
impl Command {
    /// Redacted categorical label for the owned acceptance driver.
    pub fn kind(&self) -> &'static str {
        match self.action {
            Action::Preview => "copy preview",
            Action::Confirm => "copy confirm",
            Action::Cancel => "copy cancel",
        }
    }
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 4096 {
            return None;
        }
        let c: Self = serde_json::from_str(raw).ok()?;
        (js_id(c.request)
            && js_id(c.id)
            && c.tab_index < crate::storage::MAX_TABS
            && [
                c.context_key.as_str(),
                &c.profile_key,
                &c.scope_key,
                &c.offer_key,
            ]
            .into_iter()
            .all(bounded)
            && (c.fields.why || c.fields.notes)
            && match c.action {
                Action::Confirm => c.review_nonce.is_some_and(js_id),
                _ => c.review_nonce.is_none(),
            })
        .then_some(c)
    }
}
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub source: copy::Source<'a>,
    pub profile_id: &'a str,
}
impl Context<'_> {
    fn scope(&self) -> String {
        let o = self.source.owner;
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}",
            o.profile,
            o.window,
            o.workspace,
            o.tab,
            o.controller,
            o.navigation,
            o.epoch,
            self.source.revision,
            self.source.review_epoch
        )
    }
    fn context(&self) -> String {
        format!(
            "{}:{}",
            self.source.owner.window, self.source.owner.workspace
        )
    }
    fn profile(&self) -> String {
        format!("copy-{}", self.source.owner.profile)
    }
    fn eligible(&self) -> bool {
        let o = self.source.owner;
        self.source.foreground
            && self.source.revision != 0
            && self.source.review_epoch != 0
            && o.workspace != 0
            && o.valid()
            && bounded(self.profile_id)
            && js_id(o.tab)
    }
}
#[derive(Clone, PartialEq, Eq)]
struct Binding {
    context: String,
    profile: String,
    scope: String,
    offer: String,
    id: u64,
    ordinal: usize,
    workspace: u32,
    url: String,
    allow_why: bool,
    allow_notes: bool,
}
impl Binding {
    fn new(ctx: Context<'_>, store: &TaskCheckpoints, id: u64) -> Option<Self> {
        if !ctx.eligible() || store.copy_revision() != Some(ctx.source.revision) || !js_id(id) {
            return None;
        }
        let row = store.get(id)?;
        let ordinal = row.active;
        let o = ctx.source.owner;
        if row.return_page(o.workspace, ordinal) != Some(o.url) || row.restored_session().is_err() {
            return None;
        }
        let scope = ctx.scope();
        Some(Self {
            context: ctx.context(),
            profile: ctx.profile(),
            offer: format!("{scope}:{id}:{ordinal}"),
            scope,
            id,
            ordinal,
            workspace: o.workspace,
            url: o.url.into(),
            allow_why: !row.why.is_empty(),
            allow_notes: !row.notes.is_empty(),
        })
    }
    fn matches(&self, c: &Command) -> bool {
        c.context_key == self.context
            && c.profile_key == self.profile
            && c.scope_key == self.scope
            && c.offer_key == self.offer
            && c.id == self.id
            && c.tab_index == self.ordinal
            && (!c.fields.why || self.allow_why)
            && (!c.fields.notes || self.allow_notes)
    }
    fn offer_value(&self) -> Value {
        json!({"context_key":self.context,"profile_key":self.profile,"scope_key":self.scope,"workspace":self.workspace,
            "key":self.offer,"id":self.id,"tab_index":self.ordinal,"url":self.url,"allow_why":self.allow_why,"allow_notes":self.allow_notes})
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Plan {
    pub nonce: u64,
    pub checkpoint: u64,
    pub ordinal: usize,
    pub source_window: u64,
    pub source_workspace: u32,
    pub url: String,
    pub profile: u64,
    source_tab: u64,
    source_controller: u64,
    source_navigation: u64,
    source_epoch: u64,
    source_revision: u64,
}
impl Plan {
    pub fn matches_source(&self, s: copy::Source<'_>) -> bool {
        let o = s.owner;
        o.valid()
            && o.profile == self.profile
            && o.window == self.source_window
            && o.workspace == self.source_workspace
            && o.tab == self.source_tab
            && o.controller == self.source_controller
            && o.navigation == self.source_navigation
            && o.epoch == self.source_epoch
            && s.revision == self.source_revision
            && o.url == self.url
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Review,
    Queued,
    InFlight,
}
struct Pending {
    binding: Binding,
    fields: Fields,
    request: u64,
    plan: Plan,
    phase: Phase,
    published: bool,
    deadline_ms: u64,
}
impl Pending {
    fn exact(&self, c: &Command) -> bool {
        self.binding.matches(c) && self.fields == c.fields && self.request == c.request
    }
}
#[derive(Default)]
pub struct Host {
    transfer: copy::Transfer,
    pending: Option<Pending>,
    next_nonce: u64,
    last_request: u64,
}
pub enum Outcome {
    None,
    Queue { checkpoint: u64, context: String },
}
impl Host {
    pub fn cancel(&mut self) {
        self.transfer.cancel();
        self.pending = None;
    }
    pub fn review_boundary(&mut self) {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.phase != Phase::InFlight)
        {
            self.cancel();
        }
    }
    pub fn deadline_ms(&self) -> Option<u64> {
        self.pending.as_ref().map(|p| p.deadline_ms)
    }
    pub fn expire(&mut self, now: u64) -> bool {
        if self.deadline_ms().is_some_and(|deadline| now >= deadline) {
            self.cancel();
            true
        } else {
            false
        }
    }
    pub fn is_queued(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.phase == Phase::Queued)
    }
    pub fn in_flight(&self, plan: &Plan) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.phase == Phase::InFlight && p.plan == *plan)
    }
    pub fn handle(
        &mut self,
        store: &TaskCheckpoints,
        ctx: Option<Context<'_>>,
        cmd: Command,
        now: u64,
    ) -> Outcome {
        self.expire(now);
        let Some(ctx) = ctx else {
            self.review_boundary();
            return Outcome::None;
        };
        let Some(binding) = Binding::new(ctx, store, cmd.id).filter(|b| b.matches(&cmd)) else {
            return Outcome::None;
        };
        match cmd.action {
            Action::Preview => {
                if cmd.request <= self.last_request
                    || self
                        .pending
                        .as_ref()
                        .is_some_and(|p| p.phase != Phase::Review)
                {
                    return Outcome::None;
                }
                self.last_request = cmd.request;
                self.cancel();
                let Some(nonce) = self.next_nonce.checked_add(1).filter(|n| js_id(*n)) else {
                    return Outcome::None;
                };
                self.next_nonce = nonce;
                let req = copy::Request {
                    nonce,
                    checkpoint: binding.id,
                    ordinal: binding.ordinal,
                    fields: cmd.fields.into(),
                };
                if self.transfer.begin(store, ctx.source, req, now).is_err() {
                    return Outcome::None;
                }
                let o = ctx.source.owner;
                let plan = Plan {
                    nonce,
                    checkpoint: binding.id,
                    ordinal: binding.ordinal,
                    source_window: o.window,
                    source_workspace: binding.workspace,
                    url: binding.url.clone(),
                    profile: o.profile,
                    source_tab: o.tab,
                    source_controller: o.controller,
                    source_navigation: o.navigation,
                    source_epoch: o.epoch,
                    source_revision: ctx.source.revision,
                };
                self.pending = Some(Pending {
                    binding,
                    fields: cmd.fields,
                    request: cmd.request,
                    plan,
                    phase: Phase::Review,
                    published: false,
                    deadline_ms: now.saturating_add(120_000),
                });
                Outcome::None
            }
            Action::Confirm => {
                let Some(p) = &mut self.pending else {
                    return Outcome::None;
                };
                if p.phase != Phase::Review
                    || !p.exact(&cmd)
                    || p.binding != binding
                    || !p.published
                    || cmd.review_nonce != Some(p.plan.nonce)
                {
                    return Outcome::None;
                }
                if self
                    .transfer
                    .approve(
                        store,
                        Some(ctx.source),
                        copy::Consent {
                            nonce: p.plan.nonce,
                            fields: p.fields.into(),
                        },
                        now,
                    )
                    .is_err()
                {
                    self.cancel();
                    return Outcome::None;
                }
                p.phase = Phase::Queued;
                p.deadline_ms = now.saturating_add(30_000);
                Outcome::Queue {
                    checkpoint: p.binding.id,
                    context: p.binding.context.clone(),
                }
            }
            Action::Cancel => {
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.phase == Phase::Review && p.exact(&cmd))
                {
                    self.cancel();
                }
                Outcome::None
            }
        }
    }
    /// Host state snapshot. Caller must call published only after handing this
    /// exact preview to the trusted toolbar successfully.
    pub fn enrich(
        &mut self,
        out: &mut Value,
        store: &TaskCheckpoints,
        ctx: Option<Context<'_>>,
        now: u64,
    ) -> Option<u64> {
        self.expire(now);
        let Some(ctx) = ctx.filter(Context::eligible) else {
            self.review_boundary();
            return None;
        };
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.phase != Phase::Review)
        {
            return None;
        }
        let bindings: Vec<_> = store
            .entries()
            .iter()
            .filter_map(|r| Binding::new(ctx, store, r.id))
            .collect();
        if bindings.is_empty() {
            self.review_boundary();
            return None;
        }
        out["checkpoint_copy_scope"] = json!({"context_key":ctx.context(),"profile_key":ctx.profile(),"scope_key":ctx.scope(),
            "profile_id":ctx.profile_id,"source_tab":ctx.source.owner.tab,"workspace":ctx.source.owner.workspace});
        out["checkpoint_copy_offers"] =
            Value::Array(bindings.iter().map(Binding::offer_value).collect());
        let p = self.pending.as_ref()?;
        if !bindings.contains(&p.binding) {
            self.cancel();
            return None;
        }
        let Some(preview) = self.transfer.preview(store, Some(ctx.source), now) else {
            self.cancel();
            return None;
        };
        if preview.nonce != p.plan.nonce {
            self.cancel();
            return None;
        }
        out["checkpoint_copy_preview"] = json!({"context_key":p.binding.context,"profile_key":p.binding.profile,"scope_key":p.binding.scope,
            "workspace":p.binding.workspace,"offer_key":p.binding.offer,"id":p.binding.id,"tab_index":p.binding.ordinal,"url":p.binding.url,
            "request":p.request,"review_nonce":p.plan.nonce,"destination":"new_ordinary_window","fields":{"why":p.fields.why,"notes":p.fields.notes},
            "why":preview.why,"notes":preview.notes});
        Some(p.plan.nonce)
    }
    pub fn published(&mut self, nonce: u64) {
        if let Some(p) = &mut self.pending {
            if p.phase == Phase::Review && p.plan.nonce == nonce {
                p.published = true;
            }
        }
    }
    pub fn take_plan(
        &mut self,
        store: &TaskCheckpoints,
        ctx: Option<Context<'_>>,
        id: u64,
        now: u64,
    ) -> Result<Plan, copy::Error> {
        self.expire(now);
        let Some(p) = &mut self.pending else {
            return Err(copy::Error::Stale);
        };
        let binding = ctx.and_then(|v| Binding::new(v, store, id));
        if p.phase != Phase::Queued || binding.as_ref() != Some(&p.binding) {
            self.cancel();
            return Err(copy::Error::Stale);
        }
        p.phase = Phase::InFlight;
        Ok(p.plan.clone())
    }
    /// Current source/destination are native inputs obtained immediately
    /// before this pure install. No external operation is implicit.
    pub fn deliver(
        &mut self,
        store: &TaskCheckpoints,
        source: Option<copy::Source<'_>>,
        receipt: copy::RestoreReceipt<'_>,
        destination: Option<copy::Owner<'_>>,
        slot: &mut copy::ContextSlot,
        now: u64,
    ) -> Result<(), copy::Error> {
        self.expire(now);
        if !self
            .pending
            .as_ref()
            .is_some_and(|p| p.phase == Phase::InFlight && p.plan.nonce == receipt.nonce)
        {
            return Err(copy::Error::Stale);
        }
        let result = self
            .transfer
            .deliver(store, source, receipt, destination, slot, now);
        self.cancel();
        result
    }
}
