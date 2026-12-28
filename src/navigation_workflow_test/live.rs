//! Isolated native acceptance; no test bypass of public-source eligibility.
//! A fresh profile maps a single synthetic origin to its owned loopback listener.
use super::*;
use crate::page_evidence_host::{Command, Operation, Stage};
use std::sync::OnceLock;

static ROUTE_ARGS: OnceLock<String> = OnceLock::new();
pub(super) fn phase(p: &str) -> bool {
    matches!(p, "live-present" | "live-missing" | "live-unknown")
}
pub(super) fn configure(nonce: &str, port: u16) -> Result<String> {
    if nonce.len() != 32
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || port == 0
    {
        return Err("Invalid fixture route".into());
    }
    let host = format!("revisit-{nonce}.fixture.invalid");
    ROUTE_ARGS.set(format!("--no-proxy-server --disable-background-networking --host-resolver-rules=\"MAP {host} 127.0.0.1:{port}, MAP * ~NOTFOUND\""))
        .map_err(|_| "Already configured live fixture")?;
    Ok(format!("http://{host}/live-story"))
}
pub(super) fn browser_args() -> Option<&'static str> {
    ROUTE_ARGS.get().map(String::as_str)
}

#[derive(Clone, Copy)]
pub(super) enum Step {
    Start,
    Preview,
    Saved,
    Enabled,
    BeforeReload,
    Reloaded,
    Departed,
    Submit,
    Result,
    Cleared,
}
#[derive(Default)]
pub(super) struct State {
    reload_armed: bool,
    navigate_armed: bool,
    after_reload: Option<Stamp>,
    departure: Option<Stamp>,
    checked: Option<Stamp>,
    saved: Option<Value>,
}

fn outcome(phase: &str) -> (&'static str, &'static str, &'static str) {
    match phase {
        "live-present" => ("☆✓", "Saved text found on this page.", "revisit present"),
        "live-missing" => (
            "☆!",
            "Saved text not found in the checked page text.",
            "revisit missing",
        ),
        "live-unknown" => ("☆?", "Match not verified.", "revisit unknown"),
        _ => unreachable!(),
    }
}

const CAPTURE: &[&str] = &[
    "live capture",
    "frame",
    "isolated world",
    "read evidence",
    "verify frame",
];
const CONFIRM: &str = "confirm live bookmark";
const ENABLE: &str = "enable live bookmark";
const RELOAD: &str = "explicit ordinary reload";
const NAVIGATE: &str = "explicit address visit";
const HOME: &str = "explicit local Home";
pub(super) fn plan(phase: &str, url: &str) -> Vec<super::Step> {
    use Surface::{Page as P, Toolbar as T};
    let wait = |v, s: &str| Op::Wait(v, s.into());
    let click = |v, s| Op::Click(v, s, 1);
    let badge = "document.querySelector('#page-evidence-revisit')";
    let (glyph, status, _) = outcome(phase);
    let word = if phase == "live-missing" {
        "Amberquartz"
    } else {
        WORD
    };
    let row=format!("document.querySelectorAll('#page-evidence-root article').length===1 && document.querySelector('[data-evidence-id=\"1\"] pre')?.textContent==={} && document.querySelector('[data-evidence-id=\"1\"] pre+pre')?.textContent==={}",json!(url),json!(WORD));
    vec![
        ("owned foreground, committed initial fixture source",Op::Live(Step::Start)),
        ("open Tools with trusted dock input",Op::Tools),
        ("open Quotes and snapshots",click(T,"#tool-page-evidence")),
        ("prepare live bookmark",click(T,"[data-evidence=prepare-live_bookmark]")),
        ("return to ordinary visible source",wait(T,"document.querySelector('#page-evidence').hidden && document.querySelector('#page-evidence-quick[data-evidence-operation=live_bookmark]')?.disabled===false")),
        ("native double click exact selected text",Op::Click(P,"#quotation",2)),
        ("verify real selection",wait(P,"getSelection()?.toString()==='Bluejayquartz'")),
        ("request live bookmark via real toolbar",click(T,"#page-evidence-quick[data-evidence-operation=live_bookmark]")),
        ("read exact preview before persistence",Op::Wait(T,format!("document.querySelector('[data-evidence=preview-source]')?.textContent==={} && document.querySelector('[data-evidence=preview-text]')?.textContent==={}",json!(url),json!(WORD)))),
        ("nothing saved before consent",Op::Live(Step::Preview)),
        ("save bookmark through confirmation",click(T,"[data-evidence=save-preview]")),
        ("saved live bookmark must default off",Op::Wait(T,format!("{row} && document.querySelector('[data-evidence=notice]')?.textContent==='Saved.' && document.querySelector('[data-evidence=revisit-toggle]')?.getAttribute('aria-pressed')==='false' && {badge}.hidden"))),
        ("verify exact protected save, no opt-in",Op::Live(Step::Saved)),
        ("explicit per-record opt-in",click(T,"[data-evidence=revisit-toggle]")),
        ("durable opt-in acknowledgement without checking now",Op::Wait(T,format!("{row} && document.querySelector('[data-evidence=notice]')?.textContent==='Saved.' && document.querySelector('[data-evidence=revisit-toggle]')?.getAttribute('aria-pressed')==='true' && document.querySelector('[data-evidence=revisit-status]')?.textContent==='Match not verified.' && {badge}.hidden"))),
        ("verify persisted opt-in and zero revisit callbacks",Op::Live(Step::Enabled)),
        ("close evidence panel",click(T,"#page-evidence .close-panel")),
        ("authorize ordinary reload only when source visible",Op::Live(Step::BeforeReload)),
        ("ordinary reload does not authorize a revisit check",click(T,"#reload")),
        ("verify second actual document, no extra HTTP",wait(P,"document.querySelector('main p:first-child')?.textContent==='Fixture reload' && performance.getEntriesByType('navigation')[0]?.type==='reload'")),
        ("assert reload changed document but no revisit callback",Op::Live(Step::Reloaded)),
        ("leave the source for ordinary local Home before revisiting",click(T,"#home")),
        ("confirm departed native source",Op::Live(Step::Departed)),
        ("focus blank address input",click(T,"#address")),
        ("verify the address is blank and focused",wait(T,"document.activeElement?.id==='address' && document.activeElement.value===''")),
        ("type exact source through trusted browser input",Op::Type(T,"#address",url.into())),
        ("press Enter on the exact reviewed source",Op::Live(Step::Submit)),
        ("read actual independently committed third document",Op::Wait(P,format!("document.querySelector('main p:first-child')?.textContent==='Fixture navigate' && document.querySelector('#quotation')?.textContent==={} && scrollY===0",json!(word)))),
        ("wait for exact six-stage revisit outcome",Op::Live(Step::Result)),
        ("show current-document badge, not a price or replacement text",Op::Wait(T,format!("!{badge}.hidden && {badge}.textContent==={} && {badge}.title==={}",json!(glyph),json!(format!("Live bookmarks: {status}"))))),
        ("click current badge",click(T,"#page-evidence-revisit")),
        ("show exact unchanged saved row and scoped result",Op::Wait(T,format!("{row} && document.querySelector('[data-evidence=revisit-status]')?.textContent==={}",json!(status)))),
        ("close panel",click(T,"#page-evidence .close-panel")),
        ("leave source for local Home",click(T,"#home")),
        ("require badge disappear on source change",Op::Wait(T,format!("{badge}.hidden"))),
        ("no new save, no new read, no stale badge on another source",Op::Live(Step::Cleared)),
    ]
}

fn record(d: &BrowserData, url: &str, enabled: bool) -> Result<Value> {
    let rows: Vec<_> = d.page_evidence.entries(0).collect();
    let [e] = rows.as_slice() else {
        return Err("Expected exactly one live bookmark".into());
    };
    if e.id() != 1
        || e.kind() != Kind::LiveBookmark
        || e.source() != url
        || e.literal() != WORD
        || e.saved_at() == 0
        || !e.revisit_allowed()
        || e.revisit_enabled() != enabled
        || d.page_evidence.annotation(0, 1).is_some()
        || d.page_evidence.revisit_targets(0, url).count() != usize::from(enabled)
    {
        return Err("Live bookmark identity, text, permission or time changed".into());
    }
    let raw = serde_json::to_value(&d.page_evidence)?;
    if raw["high_water"] != 1 {
        return Err("Unexpected evidence allocator".into());
    }
    Ok(raw)
}
impl Driver {
    fn receipt(&self, name: &str) -> bool {
        self.path
            .parent()
            .and_then(Path::parent)
            .and_then(|root| fs::File::create_new(root.join(name)).ok())
            .is_some()
    }
    pub(super) fn observe_live(&mut self, e: &AppEvent) {
        use AppEvent::Ui;
        let tag = match e {
            Ui(UiCommand::PageEvidence {
                command:
                    Command::Start {
                        operation: Operation::LiveBookmark,
                        ..
                    },
            }) => "live capture",
            AppEvent::PageEvidenceCdp {
                stage: Stage::Tree, ..
            } => "frame",
            AppEvent::PageEvidenceCdp {
                stage: Stage::World,
                ..
            } => "isolated world",
            AppEvent::PageEvidenceCdp {
                stage: Stage::Read, ..
            } => "read evidence",
            AppEvent::PageEvidenceCdp {
                stage: Stage::Verify,
                ..
            } => "verify frame",
            Ui(UiCommand::PageEvidence {
                command: Command::Confirm { .. },
            }) => CONFIRM,
            Ui(UiCommand::PageEvidence {
                command:
                    Command::SetRevisit {
                        previous: false,
                        enabled: true,
                        id: 1,
                        ..
                    },
            }) => ENABLE,
            Ui(UiCommand::PageEvidence { .. }) | AppEvent::PageEvidenceCdp { .. } => {
                "unexpected page-evidence event"
            }
            Ui(UiCommand::Reload)
                if self.live.reload_armed && self.receipt("live-reload.receipt") =>
            {
                self.live.reload_armed = false;
                RELOAD
            }
            Ui(UiCommand::Navigate { value })
                if self.live.navigate_armed
                    && value == &self.url
                    && self.receipt("live-navigate.receipt") =>
            {
                self.live.navigate_armed = false;
                NAVIGATE
            }
            Ui(UiCommand::Home) => HOME,
            Ui(UiCommand::Reload | UiCommand::Navigate { .. } | UiCommand::OmniboxPick { .. }) => {
                "unexpected navigation"
            }
            AppEvent::LiveRevisitCdp(reply) => reply.fixture_category(),
            _ => return,
        };
        self.seen.push(tag);
    }

    pub(super) fn live_check(&mut self, windows: &[Browser], check: Step) -> Result<bool> {
        let [b] = windows else {
            return Err("Live fixture changed window count".into());
        };
        let mut expected = CAPTURE.to_vec();
        if matches!(
            check,
            Step::Saved
                | Step::Enabled
                | Step::BeforeReload
                | Step::Reloaded
                | Step::Departed
                | Step::Submit
                | Step::Result
                | Step::Cleared
        ) {
            expected.push(CONFIRM);
        }
        if matches!(
            check,
            Step::Enabled
                | Step::BeforeReload
                | Step::Reloaded
                | Step::Departed
                | Step::Submit
                | Step::Result
                | Step::Cleared
        ) {
            expected.push(ENABLE);
        }
        if matches!(
            check,
            Step::Reloaded | Step::Departed | Step::Submit | Step::Result | Step::Cleared
        ) {
            expected.push(RELOAD);
        }
        if matches!(
            check,
            Step::Departed | Step::Submit | Step::Result | Step::Cleared
        ) {
            expected.push(HOME);
        }
        if matches!(check, Step::Result | Step::Cleared) {
            expected.extend([
                NAVIGATE,
                "revisit tree",
                "revisit isolated world",
                "revisit retained document",
                "revisit bound frame",
                outcome(&self.phase).2,
                "revisit verified frame",
            ]);
        }
        if matches!(check, Step::Cleared) {
            expected.push(HOME);
        }
        match check {
            Step::Start => {
                if b.private_mode || b.data.tabs.len() != 1 || !b.data.page_evidence.is_pristine() {
                    return Err("Unexpected initial live fixture state".into());
                }
                if !b.ready || b.initial_page_pending {
                    return Ok(false);
                }
                if !self.focus_requested {
                    self.focus_requested = true;
                    b.window.set_focus();
                }
                if !b.smart_close_foreground()
                    || surface(windows, Surface::Page, &self.url).is_none()
                    || !b.pages.get(&b.active_id()).is_some_and(|p| {
                        p.history
                            .try_borrow()
                            .is_ok_and(|r| r.verified_scroll_source(&self.url))
                    })
                {
                    return Ok(false);
                }
                self.require(&[])?;
                self.original = stamp(b);
                return Ok(true);
            }
            Step::Submit => {
                // KeyDown alone submits the address. KeyUp returns only to the
                // same trusted toolbar, never to the reloaded page document.
                if self.io.sent.is_some() {
                    if !self.io.completed()? {
                        return Ok(false);
                    }
                    if self.io.n == 2 {
                        return Ok(true);
                    }
                }
                self.io.bind((b.print_window_instance, 0, 0, 0))?;
                if !b.smart_close_foreground() || !fixture_enabled(&b.toolbar)? || b.panel.is_some()
                {
                    return Err("Lost owned address control".into());
                }
                if self.io.n == 0 {
                    self.require(&expected)?;
                    if stamp(b) != self.live.departure {
                        return Err("Unexpected source before address visit".into());
                    }
                    let Some(ok)=self.io.evaluate(&b.toolbar,&format!("document.visibilityState==='visible' && document.activeElement?.id==='address' && document.activeElement.value==={}",json!(self.url)))? else{return Ok(false)};
                    if ok != Value::Bool(true) {
                        return Err("Address lacks exact source and native focus".into());
                    }
                    self.live.navigate_armed = true;
                }
                let down = self.io.n == 0;
                self.io.send(&b.toolbar,"Input.dispatchKeyEvent",json!({"type":if down{"rawKeyDown"}else{"keyUp"},"key":"Enter","code":"Enter","windowsVirtualKeyCode":13,"nativeVirtualKeyCode":13}))?;
                return Ok(false);
            }
            Step::Departed | Step::Result | Step::Cleared
                if self.seen.len() < expected.len() && expected.starts_with(&self.seen) =>
            {
                return Ok(false)
            }
            _ => (),
        }
        if !b.smart_close_foreground() {
            return Err("Lost foreground owner during live fixture".into());
        }
        self.require(&expected)?;
        if matches!(check, Step::Preview) {
            if stamp(b) != self.original
                || !b.data.page_evidence.is_pristine()
                || !primary(&self.path)?.page_evidence.is_pristine()
            {
                return Err("Unexpected persistence before explicit consent".into());
            }
            return Ok(true);
        }
        let enabled = !matches!(check, Step::Saved);
        let live = record(&b.data, &self.url, enabled)?;
        if live != record(&primary(&self.path)?, &self.url, enabled)? {
            return Err("Live and protected profile disagree".into());
        }
        if matches!(check, Step::Saved | Step::Enabled) {
            let mut previous = self.live.saved.replace(live.clone());
            if enabled {
                if let Some(v) = previous.as_mut() {
                    v["entries"][0]["revisit"] = Value::Bool(true);
                }
                if previous.as_ref() != Some(&live) {
                    return Err("Opt-in changed the saved text, time or identity".into());
                }
            }
        } else if self.live.saved.as_ref() != Some(&live) {
            return Err("Revisit changed persisted evidence".into());
        }
        match check {
            Step::Saved | Step::Enabled => {
                if stamp(b) != self.original {
                    return Err("Save changed source".into());
                }
            }
            Step::BeforeReload => {
                if b.panel.is_some() || b.appearance_open {
                    return Ok(false);
                }
                if stamp(b) != self.original {
                    return Err("Changed source before reload".into());
                }
                self.live.reload_armed = true;
            }
            Step::Reloaded => {
                let now = stamp(b);
                if now == self.original
                    || now
                        .zip(self.original)
                        .is_none_or(|(a, o)| (a.0, a.1, a.2) != (o.0, o.1, o.2))
                {
                    return Err("Reload changed tab/controller or kept old document".into());
                }
                self.live.after_reload = now;
            }
            Step::Departed => {
                let now = stamp(b);
                if b.current_url() != NEW_TAB
                    || !b.pages.get(&b.active_id()).is_some_and(|p| {
                        p.allow_internal_navigation.get()
                            && !p.loading
                            && p.history
                                .try_borrow()
                                .is_ok_and(|r| r.can_end_loading_hint())
                    })
                {
                    return Ok(false);
                }
                if now == self.live.after_reload
                    || now
                        .zip(self.live.after_reload)
                        .is_none_or(|(a, o)| (a.0, a.1, a.2) != (o.0, o.1, o.2))
                {
                    return Err("Departure did not preserve owner and replace source".into());
                }
                self.live.departure = now;
            }
            Step::Result => {
                let now = stamp(b);
                if now == self.live.departure
                    || now
                        .zip(self.live.departure)
                        .is_none_or(|(a, o)| (a.0, a.1, a.2) != (o.0, o.1, o.2))
                {
                    return Err(
                        "Revisit did not create a committed document in the same controller".into(),
                    );
                }
                self.live.checked = now;
            }
            Step::Cleared => {
                if b.current_url() != NEW_TAB
                    || !b.pages.get(&b.active_id()).is_some_and(|p| {
                        p.allow_internal_navigation.get()
                            && !p.loading
                            && p.history
                                .try_borrow()
                                .is_ok_and(|r| r.can_end_loading_hint())
                    })
                {
                    return Ok(false);
                }
                let now = stamp(b);
                if now == self.live.checked
                    || now
                        .zip(self.live.checked)
                        .is_none_or(|(a, o)| (a.0, a.1, a.2) != (o.0, o.1, o.2))
                {
                    return Err("Final source change did not preserve exact owner".into());
                }
            }
            _ => (),
        }
        Ok(true)
    }
}
