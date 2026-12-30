//! #25/#29/#30 owned Windows acceptance; no synthetic app commands or external URLs.
//! Only fixture preparation and relay validation construct model data. Every edit in
//! the running process must arrive through real toolbar input and ordinary dispatch.
use super::*;
use literust_browser::work_center::WorkMutation;
#[path = "queue_contract.rs"]
mod contract;
use contract::{reading, records, reminder, route, Stage, CTX, REM, REVISED};
pub(super) fn seed(url: &str) -> BrowserData {
    contract::seed(url)
}
pub(super) fn safe_reopen(bytes: &[u8], url: &str, t: u64) -> Result<()> {
    contract::validate_reopen(&open_bounded(bytes)?, url, t)
}
pub(super) fn phase(p: &str) -> bool {
    matches!(p, "queue" | "queue-reopen")
}

const TITLE: &str = ".wi-form fieldset>.wi-field input[type=text]";
const URL_INPUT: &str = ".wi-form input[type=url]";
const CONTEXT: &str = ".wi-form input[maxlength='2048']";
const DATE: &str = ".wi-form input[type=datetime-local]";
const BUDGET: &str = ".wi-budget input";
const SEARCH: &str = ".wi-search";
const EDIT: &str = "[data-work-id='2'] [data-wi-action=edit]";
const DONE: &str = "[data-work-id='2'] [data-wi-action=done]";
pub(super) const OPEN: &str = "[data-work-id='2'] [data-wi-action=open]";
const SAVE: &str = ".wi-form button[type=submit]";
const SAVED: &str = "document.querySelector('.wi-status')?.textContent==='Saved.' && !document.querySelector('.wi-form')";
const DUE: &str = "!document.querySelector('#work-due-badge').hidden && document.querySelector('#work-due-badge').textContent==='1' && document.querySelector('#work-due-quiet').getAttribute('aria-pressed')==='false'";
pub(super) fn local_epoch() -> Result<u64> {
    // The launcher converts a FIXED literal in its Windows timezone. No wall-clock
    // override or arbitrary schedule is admitted; 1009846861 is that literal in UTC.
    let t: u64 = env::var("LITERUST_QUEUE_LOCAL_EPOCH")?.parse()?;
    if t.abs_diff(1_009_846_861) > 14 * 3600 || t % 60 != 1 {
        return Err("Invalid owned local epoch".into());
    }
    Ok(t)
}
#[derive(Clone, Copy)]
pub(super) enum Action {
    Verify(Stage),
    // Real keyboard dispatch to a bound foreground toolbar. Tab is the only
    // supported key whose accepted focus owner changes between down and up.
    Key(&'static str, &'static str, &'static str),
}
pub(super) fn plan(phase: &str, url: &str) -> Vec<Step> {
    use Stage::*;
    use Surface::Toolbar as T;
    let c = |s| Op::Click(T, s, 1);
    let w = |s: &str| Op::Wait(T, s.into());
    let v = |s| Op::Queue(Action::Verify(s));
    let typ = |sel, s: &str| Op::Type(T, sel, s.into());
    let key = |sel, after, k| Op::Queue(Action::Key(sel, after, k));
    let mut p = vec![];
    if phase == "queue" {
        p.extend([
            ("initial exact reading and annotation fixture",v(Initial)),
            ("zero due badge, quiet off",w("document.querySelector('#work-due-badge').hidden && !document.querySelector('#work-due-tools').hidden && document.querySelector('#work-due-quiet').getAttribute('aria-pressed')==='false'")),
            ("select deferred",c("[data-wi-mode=deferred]")),
            ("create reminder",c(".wi-new:not([hidden])")),
            ("focus reminder title",c(TITLE)),("enter reminder title",typ(TITLE,REM)),
            ("focus URL",c(URL_INPUT)),("enter explicit loopback reminder URL",typ(URL_INPUT,&route(url,"deferred"))),
            ("focus context",c(CONTEXT)),("enter literal context",typ(CONTEXT,CTX)),
            ("tab into first segment of actual date/time input",key(CONTEXT,DATE,"Tab")),
        ]);
        for k in serde_json::from_str::<Vec<&'static str>>(include_str!(
            "../../tools/queue-datetime-keys.json"
        ))
        .expect("fixed numeric date keys")
        {
            p.push((
                "type fixed date/time via owned segmented control",
                key(DATE, DATE, k),
            ));
        }
        p.extend([
            ("verify exact local calendar value before submission",w("document.querySelector('.wi-form input[type=datetime-local]')?.value==='2002-01-01T01:01:01'")),
            ("save reminder",c(SAVE)),("await durable acknowledgement",w(SAVED)),
            ("observe real passive badge and due card",w(&format!("({DUE}) && document.querySelector('[data-work-id=\"4\"] .wi-due')?.textContent==='Due'"))),
            ("verify due item and exact UTC in live and sealed store",v(Due)),
            ("enable quiet using actual settings control",c("#work-due-quiet")),
            ("observe badge suppressed, own session quiet",w("document.querySelector('#work-due-badge').hidden && document.querySelector('#work-due-badge').textContent==='' && document.querySelector('#work-due-quiet').getAttribute('aria-pressed')==='true'")),
            ("quiet leaves durable reminder intact",v(Quiet)),
            ("select reading queue",c("[data-wi-mode=reading]")),
            ("focus available minutes",c(BUDGET)),("select current numeric value",key(BUDGET,BUDGET,"SelectAll")),("enter exactly fifteen minutes",typ(BUDGET,"15")),
            ("verify fit IDs 1,3 and outside ID 2",w("document.querySelector('.wi-plan')?.textContent==='Planned: 14 / 15 min' && Array.from(document.querySelectorAll('[aria-label=\"Planned\"] article'),n=>n.dataset.workId).join(',')==='1,3' && Array.from(document.querySelectorAll('[aria-label=\"Outside available time\"] article'),n=>n.dataset.workId).join(',')==='2' && document.querySelector('[data-work-id=\"2\"] h3')?.textContent==='Twelve'")),
            ("edit article outside budget",c(EDIT)),("focus old title",c(TITLE)),("select title",key(TITLE,TITLE,"SelectAll")),("enter revised title",typ(TITLE,REVISED)),
            ("save revision",c(SAVE)),("await saved editor",w(SAVED)),("verify revised item is durable",v(Renamed)),
            ("select unfinished",c("[data-wi-mode=unfinished]")),("focus search",c(SEARCH)),("search for revised article",typ(SEARCH,"Twelve")),
            ("only edited unfinished ID visible",w("document.querySelectorAll('.wi-list article').length===1 && document.querySelector('[data-work-id=\"2\"] h3')?.textContent==='Twelve revised'")),
            ("focus prior query",c(SEARCH)),("select whole query",key(SEARCH,SEARCH,"SelectAll")),("clear query",key(SEARCH,SEARCH,"Backspace")),
            ("return to reading queue",c("[data-wi-mode=reading]")),("complete the revised article from outside the budget",c("[aria-label='Outside available time'] [data-work-id='2'] [data-wi-action=done]")),
            ("verify completed group",w("document.querySelector('[aria-label=\"Completed reading\"] [data-work-id=\"2\"] [data-wi-action=done]')?.textContent==='Reopen'")),
            ("return to unfinished",c("[data-wi-mode=unfinished]")),("focus unfinished search",c(SEARCH)),("search for completed article",typ(SEARCH,"Twelve")),("completed record absent from literal unfinished search",w("document.querySelector('.wi-search').value==='Twelve' && !document.querySelector('.wi-list article') && document.querySelector('.wi-empty')?.textContent==='No matching items.'")),
            ("verify all completed edits and sealed primary for distinct process",v(Done))
        ]);
    } else {
        p.extend([
            ("quiet is session only; same due item restored",w(DUE)),("verify sealed reopen before actions",v(Restored)),
            ("open reading",c("[data-wi-mode=reading]")),("focus search",c(SEARCH)),("search for completed article",typ(SEARCH,"Twelve")),
            ("completed group after restart",w("document.querySelector('[aria-label=\"Completed reading\"] [data-work-id=\"2\"] h3')?.textContent==='Twelve revised'")),
            ("reopen the completed item, not its URL",c(DONE)),("open unfinished queue",c("[data-wi-mode=unfinished]")),
            ("unfinished search finds only reopened item",w("document.querySelector('.wi-search').value==='Twelve' && document.querySelectorAll('.wi-list article').length===1 && document.querySelector('[data-work-id=\"2\"] [data-wi-action=done]')?.textContent==='Complete'")),
            ("verify reopening changed local completion only",v(Reopened)),
            ("focus search for annotation",c(SEARCH)),("select old query",key(SEARCH,SEARCH,"SelectAll")),("search local annotation references",typ(SEARCH,"Local evidence record")),
            ("open the local annotation entry",c("[data-annotated-id='1'] button")),
            ("actual local note has focus; no source document opened",w("!document.querySelector('#page-evidence').hidden && document.activeElement===document.querySelector('[data-evidence-id=\"1\"] h3') && document.querySelector('[data-evidence-id=\"1\"] textarea')?.value==='Only the local queue annotation'")),
            ("confirm unchanged tabs and sealed data",v(Reopened)),
            ("close local evidence",c("#page-evidence .close-panel")),
            ("open Tools using real dock",Op::Tools),("return to Work Center",c("#tool-work-center")),
            ("show reading",c("[data-wi-mode=reading]")),("focus search again",c(SEARCH)),("select prior query",key(SEARCH,SEARCH,"SelectAll")),("find revised article again",typ(SEARCH,"Twelve")),
            ("open the article explicitly",c(OPEN)),
            ("verify exact loaded local document",Op::Wait(Surface::Page,"document.getElementById('queue-fixture')?.textContent==='Only explicit reading open'".into())),
            ("verify original retained and one exact explicit open",v(Opened)),
        ]);
    }
    p
}
impl Driver {
    pub(super) fn queue_begin(&mut self, b: &Browser) -> Result<()> {
        let [tab] = b.data.tabs.as_slice() else {
            return Err("Unexpected queue start tabs".into());
        };
        if tab.id == 0 || tab.url != NEW_TAB || b.data.active != 0 {
            return Err("Unexpected queue owner".into());
        }
        self.sibling = Some(tab.id);
        records(
            &b.data,
            &self.url,
            local_epoch()?,
            if self.phase == "queue" {
                Stage::Initial
            } else {
                Stage::Restored
            },
        )
    }
    pub(super) fn observe_queue(&mut self, e: &AppEvent) {
        use AppEvent::Ui;
        let name = match e {
            Ui(UiCommand::WorkItemsMutate {
                mutation: WorkMutation::Create { data },
                ..
            }) if local_epoch().is_ok_and(|t| *data == reminder(&self.url, t)) => {
                "create exact deferred"
            }
            Ui(UiCommand::WorkRemindersQuiet {
                ticket,
                quiet: true,
            }) if *ticket != 0 => "quiet on",
            Ui(UiCommand::WorkItemsMutate {
                mutation:
                    WorkMutation::Replace {
                        id: 2,
                        revision: 1,
                        data,
                    },
                ..
            }) if *data == reading(&self.url, 1, true) => "revise reading two",
            Ui(UiCommand::WorkItemsMutate {
                mutation:
                    WorkMutation::SetDone {
                        id: 2,
                        revision: 2,
                        done: true,
                    },
                ..
            }) => "complete reading two",
            Ui(UiCommand::WorkItemsMutate {
                mutation:
                    WorkMutation::SetDone {
                        id: 2,
                        revision: 3,
                        done: false,
                    },
                ..
            }) => "reopen reading two",
            Ui(UiCommand::WorkItemsOpen {
                id: 2,
                revision: 4,
                source_index: None,
            }) if self.phase == "queue-reopen"
                && self.open_armed
                && self.seen == ["reopen reading two"] =>
            {
                self.open_armed = false;
                // Observed ordinary command, not a permission inside the browser. Only
                // the external one-shot fixture server uses this as an arrival-order gate.
                if self
                    .path
                    .parent()
                    .and_then(Path::parent)
                    .and_then(|r| fs::File::create_new(r.join("queue-open.receipt")).ok())
                    .is_some()
                {
                    "open reading two"
                } else {
                    "receipt failed"
                }
            }
            Ui(
                UiCommand::WorkItemsMutate { .. }
                | UiCommand::WorkItemsOpen { .. }
                | UiCommand::WorkRemindersQuiet { .. }
                | UiCommand::WorkRemindersDismiss { .. }
                | UiCommand::GoalEdit { .. }
                | UiCommand::PageEvidence { .. },
            ) => "unexpected queue command",
            _ => return,
        };
        self.seen.push(name);
    }
    pub(super) fn queue_action(&mut self, w: &[Browser], action: Action) -> Result<bool> {
        match action {
            Action::Key(before, after, k) => self.queue_key(w, before, after, k),
            Action::Verify(s) => {
                use Stage::*;
                let [b] = w else {
                    return Err("Expected exactly one queue window".into());
                };
                let create = [
                    "create exact deferred",
                    "quiet on",
                    "revise reading two",
                    "complete reading two",
                ];
                let open = ["reopen reading two", "open reading two"];
                self.require(match s {
                    Initial | Restored => &[],
                    Due => &create[..1],
                    Quiet => &create[..2],
                    Renamed => &create[..3],
                    Done => &create,
                    Reopened => &open[..1],
                    Opened => &open,
                })?;
                if b.work_reminders
                    .session
                    .borrow_mut()
                    .view(
                        &b.data.work_items,
                        super::super::unix_seconds(),
                        literust_browser::work_reminders::Gate::Active,
                    )
                    .quiet()
                    != matches!(s, Quiet | Renamed | Done)
                {
                    return Err("Wrong real reminder session quiet flag".into());
                }
                let t = local_epoch()?;
                for d in [
                    &b.data,
                    &primary(&self.path)?,
                    &BrowserData::load(&self.path)?,
                ] {
                    records(d, &self.url, t, s)?;
                    if !d.additional_windows.is_empty()
                        || d.tabs
                            .first()
                            .is_none_or(|x| x.url != NEW_TAB || Some(x.id) != self.sibling)
                    {
                        return Err("Original synthetic queue tab lost".into());
                    }
                    if s == Opened {
                        if d.tabs.len() != 2
                            || d.active != 1
                            || d.tabs[1].url != self.url
                            || Some(d.tabs[1].id) == self.sibling
                        {
                            return Err("Reading did not open to the exact new tab".into());
                        }
                    } else if d.tabs.len() != 1 || d.active != 0 {
                        return Err("Unexpected implicit queue navigation".into());
                    }
                }
                if s == Done {
                    safe_reopen(&fs::read(&self.path)?, &self.url, t)?;
                }
                writeln!(self.log,"queue {s:?}: live and sealed exact work IDs/revisions, note and owned tabs verified")?;
                Ok(true)
            }
        }
    }
    // Same owned controller and foreground checks as the pointer driver. No CDP
    // listener, global SendInput, script field assignment, IPC or app shortcuts.
    fn queue_key(&mut self, w: &[Browser], before: &str, after: &str, k: &str) -> Result<bool> {
        let Some((b, v, owner)) = surface(w, Surface::Toolbar, &self.url) else {
            return Ok(false);
        };
        self.io.bind(owner)?;
        if !b.smart_close_foreground()
            || !b.appearance_open
            || b.panel.as_deref() != Some("work-center")
            || !fixture_enabled(v)?
        {
            return Err("Lost owned queue keyboard target".into());
        }
        let mut visible = Default::default();
        unsafe {
            v.controller().IsVisible(&mut visible)?;
        }
        if !visible.as_bool() {
            return Err("Queue keyboard toolbar hidden".into());
        }
        if self.io.sent.is_some() {
            if !self.io.completed()? {
                return Ok(false);
            }
            if self.io.n == 2 {
                return Ok(true);
            }
        }
        let sel = if self.io.n == 0 { before } else { after };
        let js=format!("(()=>{{const e=document.querySelector({});return document.readyState==='complete'&&document.visibilityState==='visible'&&!!e&&e===document.activeElement&&!e.disabled&&!e.closest('[hidden],[inert]')&&e.getClientRects().length>0;}})()",json!(sel));
        let Some(focused) = self.io.evaluate(v, &js)? else {
            return Ok(false);
        };
        if focused != Value::Bool(true) {
            return Err(format!("Owned key focus mismatch for {k}").into());
        }
        let (key, code, vk, mods, text) = match k {
            "Backspace" => ("Backspace", "Backspace".into(), 8, 0, false),
            "Tab" => ("Tab", "Tab".into(), 9, 0, false),
            "SelectAll" => ("a", "KeyA".into(), 65, 2, false),
            "a" => ("a", "KeyA".into(), 65, 0, true),
            "0" | "1" | "2" => (k, format!("Digit{k}"), i32::from(k.as_bytes()[0]), 0, true),
            _ => return Err("Unexpected key in trusted queue fixture".into()),
        };
        let down = self.io.n == 0;
        let mut data = json!({"key":key,"code":code,"windowsVirtualKeyCode":vk,"modifiers":mods,
            "type":if down&&text{"keyDown"}else if down{"rawKeyDown"}else{"keyUp"}});
        if down && text {
            data["text"] = json!(key);
        }
        self.io.send(v, "Input.dispatchKeyEvent", data)?;
        Ok(false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_admits_only_expected_completed_synthetic_queue_and_local_annotation() {
        let u = "http://127.0.0.1:20123/00000000000000000000000000000000/reading-twelve";
        let t = 1_009_846_861;
        let d = contract::expected(u, t, Stage::Done);
        let seal = |v: &Value| protected_data::seal(&serde_json::to_vec(v).unwrap()).unwrap();
        let v = serde_json::to_value(&d).unwrap();
        assert!(safe_reopen(&seal(&v), u, t).is_ok());
        assert!(safe_reopen(&serde_json::to_vec(&v).unwrap(), u, t).is_err());
        assert!(safe_reopen(&seal(&v), u, t + 60).is_err());
        assert!(safe_reopen(&seal(&v), &u.replace("20123", "20124"), t).is_err());
        let mut foreign = v;
        foreign["notes"] = json!("unrelated");
        assert!(safe_reopen(&seal(&foreign), u, t).is_err());
    }
}
