//! #4: native explicit visible-text snapshot and comparison, not offline HTML.
//! All commands are actual controller-owned toolbar input. Only one genuine
//! Verify callback may be held/released by this disposable test to make
//! leave/reload ordering deterministic; no response or UI message fabricated.
use super::*;
use crate::page_evidence_host::{Command, Operation, Stage as CdpStage};

#[path = "snapshot_contract.rs"]
mod contract;
use contract::{record, SAVED, TITLE};
const CHANGED: &str = "Книга 41 CHF & <b> 🧾";
const AFTER_STALE: &str = "Книга 42 CHF & <b> 🧾";
const SNAPSHOT: &[&str] = &[
    "snapshot start",
    "frame",
    "isolated world",
    "read",
    "verify",
];
const COMPARE: &[&str] = &[
    "snapshot compare",
    "frame",
    "isolated world",
    "read",
    "verify",
];
const NO_OUTPUT: &str = "document.querySelector('[data-evidence=comparison]')?.hidden===true && document.querySelector('[data-evidence=comparison]')?.textContent==='' && !document.querySelector('[data-evidence=preview-text]') && document.getElementById('page-evidence').hidden && !document.getElementById('page-evidence-quick').disabled";

pub(super) fn phase(p: &str) -> bool {
    matches!(p, "snapshot" | "snapshot-reopen")
}
pub(super) fn seed(url: &str) -> BrowserData {
    contract::seed(url)
}
pub(super) fn safe_reopen(bytes: &[u8], url: &str) -> Result<()> {
    contract::validate_reopen(&open_bounded(bytes)?, url)
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    Begin,
    Preview,
    Saved,
    Compared,
    Reloaded,
    Arm,
    Held,
    Replay,
    Replayed,
}
#[derive(Default)]
pub(super) struct State {
    document: Option<Stamp>,
    saved: Option<Value>,
    nonce: Option<u64>,
    armed: bool,
    held: Option<AppEvent>,
    stale_nonce: Option<u64>,
    releasing: bool,
    delivered: bool,
}

fn page_literal(text: &str) -> Op {
    let check = if text.is_empty() {
        "document.querySelector('#visible')?.hidden===true".into()
    } else {
        format!(
            "document.querySelector('#visible')?.hidden===false && document.querySelector('#visible')?.textContent==={}",
            json!(text)
        )
    };
    Op::Wait(
        Surface::Page,
        format!(
            "({check}) && document.title==={} && scrollY===0 && scrollX===0 && window.getSelection().toString()===''",
            json!(TITLE)
        ),
    )
}
fn different(text: &str) -> Op {
    Op::Wait(Surface::Toolbar,format!(
        "(()=>{{const c=document.querySelector('[data-evidence=comparison]'),p=c?.querySelectorAll('pre');return c&&!c.hidden&&p?.length===2&&p[0].textContent==={}&&p[1].textContent==={}&&c.querySelector('h3')?.textContent==='Text differs'&&c.querySelector('mark')&&c.querySelector('b')===null}})()",
        json!(SAVED),json!(text)))
}
fn open(p: &mut Vec<super::Step>) {
    p.extend([
        ("open Tools through owned dock", Op::Tools),
        (
            "open Quotes and snapshots",
            Op::Click(Surface::Toolbar, "#tool-page-evidence", 1),
        ),
    ]);
}
fn prepare(p: &mut Vec<super::Step>) {
    p.extend([
        (
            "prepare exact visible-text comparison",
            Op::Click(
                Surface::Toolbar,
                "[data-evidence-id='1'] [data-evidence=prepare-compare]",
                1,
            ),
        ),
        (
            "perform comparison through actual toolbar",
            Op::Click(
                Surface::Toolbar,
                "#page-evidence-quick[data-evidence-operation=compare_snapshot]",
                1,
            ),
        ),
    ]);
}
pub(super) fn plan(phase: &str, url: &str) -> Vec<super::Step> {
    use Surface::Toolbar as T;
    let host = |step| Op::Snapshot(step);
    let click = |sel| Op::Click(T, sel, 1);
    let wait = |code: &str| Op::Wait(T, code.into());
    let mut p = vec![
        ("verify initial exact source and owner", host(Step::Begin)),
        (
            "verify actual synthetic page without modifying it",
            page_literal(if phase == "snapshot" { SAVED } else { CHANGED }),
        ),
    ];
    open(&mut p);
    if phase == "snapshot" {
        p.extend([
            ("prepare explicit visible snapshot", click("[data-evidence=prepare-snapshot]")),
            ("request snapshot through actual toolbar", click("#page-evidence-quick[data-evidence-operation=snapshot]")),
            ("verify exact preview, not HTML, hidden or form text", Op::Wait(T,format!("document.querySelector('[data-evidence=preview-source]')?.textContent==={} && document.querySelector('[data-evidence=preview-text]')?.textContent==={} && !document.querySelector('[data-evidence=preview-text] b')",json!(url),json!(SAVED)))),
            ("require no persistence before consent", host(Step::Preview)),
            ("confirm explicit snapshot save", click("[data-evidence=save-preview]")),
            ("require saved literal and correct kind", Op::Wait(T,format!("document.querySelector('[data-evidence=notice]')?.textContent==='Saved.' && document.querySelectorAll('#page-evidence-root article').length===1 && document.querySelector('[data-evidence-id=\"1\"] h3')?.textContent==='Visible text snapshot #1' && document.querySelector('[data-evidence-id=\"1\"] pre')?.textContent==={} && document.querySelector('[data-evidence-id=\"1\"] pre+pre')?.textContent==={}",json!(url),json!(SAVED)))),
            ("verify one sealed saved snapshot", host(Step::Saved)),
        ]);
        prepare(&mut p);
        p.extend([
            ("require literal Same outcome", wait("document.querySelector('[data-evidence=comparison]')?.hidden===false && document.querySelector('[data-evidence=comparison] p')?.textContent==='The literal texts match.'")),
            ("require unchanged exact live and durable record", host(Step::Compared)),
        ]);
        return p;
    }
    // Same canonical source, new native process. Its initial document has a
    // different literal; only the real protected snapshot crosses processes.
    p.push(("require rendered original from restored sealed profile", Op::Wait(T,format!("document.querySelector('[data-evidence-id=\"1\"] pre+pre')?.textContent==={} && document.querySelector('[data-evidence=comparison]')?.hidden===true",json!(SAVED)))));
    prepare(&mut p);
    p.extend([
        (
            "require changed saved/current text and actual highlighted difference",
            different(CHANGED),
        ),
        (
            "check comparison did not mutate snapshot",
            host(Step::Compared),
        ),
        ("close result panel", click("#page-evidence .close-panel")),
        ("explicitly reload exact source", click("#reload")),
        (
            "require new native navigation on identical URL",
            host(Step::Reloaded),
        ),
        (
            "verify source with no visible eligible text",
            page_literal(""),
        ),
    ]);
    open(&mut p);
    prepare(&mut p);
    p.extend([
        (
            "empty current text is a real difference, not missing evidence",
            different(""),
        ),
        (
            "check absent-literal comparison preserved saved text",
            host(Step::Compared),
        ),
        (
            "arm one genuine native verification callback for delayed dispatch",
            host(Step::Arm),
        ),
    ]);
    prepare(&mut p);
    p.extend([
        (
            "hold genuine Verify only in this native fixture",
            host(Step::Held),
        ),
        (
            "reload source while genuine comparison callback remains pending",
            click("#reload"),
        ),
        (
            "wait for new same-address native document then release original callback",
            host(Step::Replay),
        ),
        (
            "confirm previous callback delivered and rejected by ordinary dispatch",
            host(Step::Replayed),
        ),
        (
            "check no stale comparison or preview appeared",
            wait(NO_OUTPUT),
        ),
        (
            "check new source visible and still untouched",
            page_literal(AFTER_STALE),
        ),
    ]);
    open(&mut p);
    prepare(&mut p);
    p.extend([
        (
            "fresh explicit comparison still works after stale reply",
            different(AFTER_STALE),
        ),
        (
            "confirm one unchanged original durable record",
            host(Step::Compared),
        ),
    ]);
    p
}
fn native_ready(b: &Browser, url: &str) -> bool {
    b.workspace_id() == 0
        && b.current_url() == url
        && !b.private_mode
        && b.data.split.is_none()
        && b.pages.get(&b.active_id()).is_some_and(|p| {
            p.workspace == 0
                && p.foreground
                && !p.loading
                && p._history_observer.is_some()
                && p._history_source.is_some()
                && p.view.url().is_ok_and(|u| u == url)
                && p.history
                    .try_borrow()
                    .is_ok_and(|r| r.verified_scroll_source(url))
        })
}
impl Driver {
    pub(super) fn observe_snapshot(&mut self, e: &AppEvent) {
        use AppEvent::Ui;
        let context_current = |context: &str| {
            self.snapshot
                .document
                .is_some_and(|(w, t, v, n)| context == format!("{w}:0:{t}:{v}:{n}:{}", self.url))
        };
        let name = match e {
            Ui(UiCommand::PageEvidence {
                command:
                    Command::Start {
                        operation,
                        context,
                        request,
                    },
            }) if *request > 0 && context_current(context) => match operation {
                Operation::Snapshot => "snapshot start",
                Operation::CompareSnapshot { id: 1 } => "snapshot compare",
                _ => "unexpected snapshot operation",
            },
            Ui(UiCommand::PageEvidence {
                command: Command::Confirm { token, request },
            }) if *request > 0 && self.snapshot.nonce.is_some_and(|n| *token == n.to_string()) => {
                "snapshot confirm"
            }
            Ui(UiCommand::PageEvidence { .. }) => "unexpected evidence command",
            AppEvent::PageEvidenceCdp { nonce, stage, .. } => {
                if self.snapshot.releasing
                    && self.snapshot.stale_nonce == Some(*nonce)
                    && *stage == CdpStage::Verify
                {
                    self.snapshot.releasing = false;
                    self.snapshot.delivered = true;
                    "stale verify replayed"
                } else if *stage == CdpStage::Tree
                    && *nonce > 0
                    && self.snapshot.nonce != Some(*nonce)
                {
                    self.snapshot.nonce = Some(*nonce);
                    "frame"
                } else if self.snapshot.nonce == Some(*nonce) {
                    match stage {
                        CdpStage::World => "isolated world",
                        CdpStage::Read => "read",
                        CdpStage::Verify => "verify",
                        _ => "unexpected evidence step",
                    }
                } else {
                    "unexpected evidence nonce"
                }
            }
            Ui(UiCommand::Reload) => "snapshot reload",
            Ui(
                UiCommand::Navigate { .. }
                | UiCommand::Back
                | UiCommand::Forward
                | UiCommand::NewTab
                | UiCommand::NewWindow
                | UiCommand::NewPrivateWindow,
            ) => "unexpected snapshot navigation",
            _ => return,
        };
        self.seen.push(name);
    }
    // Called ONLY in test mode, for the selected root's actual AppEvent.
    pub(super) fn snapshot_before_dispatch(&mut self, event: AppEvent) -> Result<Option<AppEvent>> {
        if phase(&self.phase) && self.snapshot.armed {
            if let AppEvent::PageEvidenceCdp {
                nonce,
                stage: CdpStage::Verify,
                ..
            } = &event
            {
                self.require(COMPARE)?;
                if self.snapshot.held.is_some() || self.snapshot.nonce != Some(*nonce) {
                    return Err("Unexpected native snapshot Verify callback".into());
                }
                self.snapshot.armed = false;
                self.snapshot.stale_nonce = Some(*nonce);
                self.snapshot.held = Some(event);
                return Ok(None);
            }
        }
        Ok(Some(event))
    }
    fn verify_snapshot_record(&mut self, b: &Browser) -> Result<()> {
        let on_disk = primary(&self.path)?;
        let loaded = BrowserData::load(&self.path)?;
        let current = record(&b.data, &self.url)?;
        if current != record(&on_disk, &self.url)?
            || current != record(&loaded, &self.url)?
            || self
                .snapshot
                .saved
                .as_ref()
                .is_some_and(|saved| *saved != current)
        {
            return Err("Snapshot changed during explicit read/comparison/reload".into());
        }
        self.snapshot.saved = Some(current);
        Ok(())
    }
    pub(super) fn snapshot_check(&mut self, windows: &[Browser], step: Step) -> Result<bool> {
        let [b] = windows else {
            return Err("Unexpected snapshot window count".into());
        };
        if b.private_mode
            || b.data.tabs.len() != 1
            || b.workspace_id() != 0
            || b.data.browser_settings.history_enabled
        {
            return Err("Unexpected snapshot session or history scope".into());
        }
        if !b.ready || b.initial_page_pending {
            return Ok(false);
        }
        if matches!(step, Step::Begin) && !self.focus_requested {
            self.focus_requested = true;
            b.window.set_focus();
        }
        if !b.smart_close_foreground() {
            if matches!(step, Step::Begin) {
                return Ok(false);
            }
            return Err("Lost snapshot foreground owner".into());
        }
        if matches!(step, Step::Begin | Step::Reloaded | Step::Replay) {
            if !native_ready(b, &self.url) || b.data.tabs[0].title != TITLE {
                return Ok(false);
            }
        } else if stamp(b) != self.snapshot.document {
            return Err("Snapshot source document changed".into());
        }
        let owner = stamp(b);
        match step {
            Step::Begin => {
                self.require(&[])?;
                self.snapshot.document = owner;
                if self.phase == "snapshot-reopen" {
                    self.verify_snapshot_record(b)?;
                } else if !b.data.page_evidence.is_pristine()
                    || !primary(&self.path)?.page_evidence.is_pristine()
                {
                    return Err("Snapshot creation did not start empty".into());
                }
            }
            Step::Preview => {
                self.require(SNAPSHOT)?;
                if !b.data.page_evidence.is_pristine()
                    || !primary(&self.path)?.page_evidence.is_pristine()
                {
                    return Err("Snapshot persisted before consent".into());
                }
            }
            Step::Saved => {
                self.require(&["snapshot confirm"])?;
                self.verify_snapshot_record(b)?;
            }
            Step::Compared => {
                self.require(COMPARE)?;
                self.verify_snapshot_record(b)?;
            }
            Step::Reloaded | Step::Replay => {
                if self.seen.is_empty() {
                    return Ok(false);
                }
                self.require(&["snapshot reload"])?;
                let (w, t, v, n) = self
                    .snapshot
                    .document
                    .ok_or("Missing previous snapshot document")?;
                let (cw, ct, cv, cn) = owner.ok_or("Missing reloaded snapshot document")?;
                if (w, t, v) != (cw, ct, cv) {
                    return Err("Reload changed snapshot window, tab or controller".into());
                }
                if n == cn || b.page_evidence_host.close_busy() {
                    return Ok(false);
                }
                self.snapshot.document = owner;
                self.verify_snapshot_record(b)?;
                if matches!(step, Step::Replay) {
                    let original = self
                        .snapshot
                        .held
                        .take()
                        .ok_or("Missing held native Verify")?;
                    self.snapshot.releasing = true;
                    if !b.proxy.send_event(original) {
                        return Err("Could not release genuine Verify to owner".into());
                    }
                }
            }
            Step::Arm => {
                self.require(&[])?;
                if b.page_evidence_host.close_busy()
                    || self.snapshot.held.is_some()
                    || self.snapshot.delivered
                {
                    return Err("Cannot arm a second stale snapshot test".into());
                }
                self.snapshot.armed = true;
            }
            Step::Held => {
                if self.snapshot.held.is_none() {
                    return Ok(false);
                }
                self.require(COMPARE)?;
                if !b.page_evidence_host.close_busy() {
                    return Err("Genuine comparison was not pending".into());
                }
            }
            Step::Replayed => {
                if !self.snapshot.delivered {
                    return Ok(false);
                }
                self.require(&["stale verify replayed"])?;
                if b.page_evidence_host.close_busy()
                    || b.panel.is_some()
                    || self.snapshot.held.is_some()
                {
                    return Err("Stale callback resurrected a pending operation or panel".into());
                }
                self.verify_snapshot_record(b)?;
            }
        }
        self.seen.clear();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use literust_browser::page_evidence::{Page, Read, VisiblePage};
    #[test]
    fn only_exact_synthetic_snapshot_can_cross_protected_restart_boundary() {
        let url = "http://127.0.0.1:17831/0123456789abcdef0123456789abcdef/snapshot";
        let mut d = super::super::seed("snapshot", url);
        d.tabs[0].id = 11;
        d.tabs[0].title = TITLE.into();
        let page = Page {
            request: 1,
            window: 2,
            workspace: 0,
            tab: 11,
            view: 3,
            navigation: 4,
            url,
            eligible: true,
        };
        d.page_evidence
            .save_snapshot(
                Read {
                    requested: page,
                    current: Some(page),
                },
                VisiblePage::Complete(SAVED),
                1,
            )
            .unwrap();
        let seal =
            |data: &BrowserData| protected_data::seal(&serde_json::to_vec(data).unwrap()).unwrap();
        assert!(safe_reopen(&seal(&d), url).is_ok());
        assert!(safe_reopen(&seal(&d), "http://127.0.0.1:17831/other").is_err());
        assert!(safe_reopen(&serde_json::to_vec(&d).unwrap(), url).is_err());
        let mut other = d.clone();
        other.tabs.push(Tab::web(url));
        assert!(safe_reopen(&seal(&other), url).is_err());
        let mut other = d.clone();
        other
            .page_evidence
            .set_annotation(0, 1, Some("unrelated"))
            .unwrap();
        assert!(safe_reopen(&seal(&other), url).is_err());
        let mut other = d;
        other.browser_settings.history_enabled = true;
        assert!(safe_reopen(&seal(&other), url).is_err());
    }
}
