//! Real owned-toolbar acceptance for goal/checklist and duplicate-address tabs.
//! The only website is the launcher's nonce-scoped loopback document.
use super::*;
use literust_browser::{
    goal_session::{self, Edit},
    work_center::WorkMutation,
    work_items::CheckStep,
};

const ONE: u64 = 17;
const TWO: u64 = 39;
const SPACE: u32 = 1;
const SITE: &str = "Fixture goal";
const STEP: &str = "Check native goal progress";

pub(super) fn phase(s: &str) -> bool {
    matches!(s, "goal" | "goal-reopen")
}
pub(super) fn seed_goal(d: &mut BrowserData, url: &str) {
    d.browser_settings.history_enabled = false;
    d.tabs = [ONE, TWO]
        .map(|id| {
            let mut t = Tab::web(url);
            t.id = id;
            t.title = SITE.into();
            t
        })
        .to_vec();
    d.active = 0;
    assert_eq!(d.create_workspace("Unaffiliated"), Ok(SPACE));
}
fn payload(title: &str, checked: bool) -> WorkData {
    WorkData::Task {
        title: title.into(),
        checklist: vec![CheckStep {
            text: STEP.into(),
            checked,
        }],
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Stage {
    Created,
    Selected,
    First,
    Second,
    Checked,
    Other,
    Return,
    Reopened,
    Unlinked,
    Paused,
    Resumed,
    Done,
}

fn verify(data: &BrowserData, title: &str, url: &str, stage: Stage) -> Result<()> {
    use Stage::*;
    let (item_rev, slot_rev, selected, marks, active, checked, done) = match stage {
        Created => (1, 0, false, [false, false], 0, false, false),
        Selected => (1, 1, true, [false, false], 0, false, false),
        First => (1, 2, true, [true, false], 0, false, false),
        Second => (1, 3, true, [true, true], 1, false, false),
        Checked | Other | Return | Reopened => (2, 3, true, [true, true], 1, true, false),
        Unlinked => (2, 4, true, [true, false], 1, true, false),
        Paused => (2, 5, false, [true, false], 1, true, false),
        Resumed => (2, 6, true, [true, false], 1, true, false),
        Done => (3, 7, false, [true, false], 1, true, true),
    };
    let [item] = data.work_items.entries() else {
        return Err("Expected exactly one synthetic goal task".into());
    };
    if item.id != 1
        || item.revision != item_rev
        || item.done != done
        || item.data != payload(title, checked)
        || serde_json::to_value(&data.work_items)?["high_water"] != 1
        || !data.additional_windows.is_empty()
        || data.workspaces.items().len() != 1
        || data
            .workspaces
            .get(SPACE)
            .is_none_or(|w| w.name != "Unaffiliated")
        || !data.history.is_empty()
        || !data.history_tree.is_pristine()
    {
        return Err("Goal checklist, task identity or unrelated profile state changed".into());
    }
    let ordinary = if matches!(stage, Other) {
        if data.workspace.current != Some(SPACE)
            || data.tabs.len() != 1
            || data.tabs[0].url != NEW_TAB
            || data.tabs[0].goal_mark.is_some()
        {
            return Err("Goal or linked tab escaped into other workspace".into());
        }
        data.workspace
            .ordinary
            .as_ref()
            .ok_or("Ordinary session missing")?
            .tabs
            .as_slice()
    } else {
        if data.workspace.current.is_some() || data.active != active {
            return Err("Wrong ordinary workspace or selection".into());
        }
        &data.tabs
    };
    if ordinary.len() != 2 {
        return Err("Duplicate-address tabs lost".into());
    }
    for (i, t) in ordinary.iter().enumerate() {
        let mark = if marks[i] {
            json!({"workspace":0,"goal":1})
        } else {
            Value::Null
        };
        if t.id != [ONE, TWO][i] || t.url != url || serde_json::to_value(t.goal_mark)? != mark {
            return Err("Explicit goal association followed a URL instead of an exact tab".into());
        }
    }
    let slots = serde_json::to_value(&data.goal_sessions)?;
    let expected = if slot_rev == 0 {
        json!({})
    } else {
        json!({"0":{"revision":slot_rev,"goal":if selected{Some(1)}else{None}}})
    };
    if slots != expected {
        return Err("Goal slot identity/revision changed".into());
    }
    let summary = serde_json::to_value(goal_session::summary(data, false))?;
    let expected = if selected && !matches!(stage, Other) {
        json!({"title":title,"checked":usize::from(checked),"total":1,"linked":marks.iter().filter(|m|**m).count(),"marked":marks[active]})
    } else {
        Value::Null
    };
    if summary != expected || goal_session::summary(data, true).is_some() {
        return Err("Wrong visible goal summary".into());
    }
    Ok(())
}

pub(super) fn safe_reopen(bytes: &[u8], title: &str, url: &str) -> Result<()> {
    let plain = open_bounded(bytes)?;
    let d: BrowserData = serde_json::from_slice(&plain)?;
    let raw: Value = serde_json::from_slice(&plain)?;
    if raw != serde_json::to_value(&d)? {
        return Err("Noncanonical synthetic goal profile".into());
    }
    verify(&d, title, url, Stage::Reopened)?;
    // Validate the entire profile, not just Goal fields. No additional URLs,
    // nav stacks, unrelated stores, window, or unknown fields may cross phases.
    let mut expected = seed("goal", url);
    expected.placement = d.placement;
    expected.active = 1;
    expected.work_items = d.work_items.clone();
    expected.goal_sessions = d.goal_sessions.clone();
    for (out, actual) in expected.tabs.iter_mut().zip(&d.tabs) {
        out.goal_mark = actual.goal_mark
    }
    let saved_space = d
        .workspaces
        .get(SPACE)
        .and_then(|w| w.session.as_ref())
        .ok_or("Missing parked synthetic workspace")?;
    let [tab] = saved_space.tabs.as_slice() else {
        return Err("Wrong parked tabs".into());
    };
    let mut parked = Tab::new();
    parked.id = TWO + 1;
    if !matches!(tab.title.as_str(), "Новая вкладка" | "New tab") {
        return Err("Unexpected parked tab".into());
    }
    parked.title = tab.title.clone();
    expected.workspaces.get_mut(SPACE).unwrap().session =
        Some(Rc::new(literust_browser::workspaces::TabSession {
            tabs: vec![parked],
            ..Default::default()
        }));
    if raw != serde_json::to_value(&expected)? {
        return Err("Not the minimal owned goal profile".into());
    }
    Ok(())
}
pub(super) fn plan(phase: &str, title: &str) -> Vec<Step> {
    use Stage::*;
    use Surface::Toolbar as T;
    let click = |s| Op::Click(T, s, 1);
    let wait = |s: &str| Op::Wait(T, s.into());
    let check = |s| Op::Host(Check::Goal(s));
    const TITLE: &str = ".wi-form fieldset > .wi-field input";
    const ROW: &str = ".wi-form-row input[type=text]";
    const CHECK: &str = ".wi-form-row input[type=checkbox]";
    const SUBMIT: &str = ".wi-form button[type=submit]";
    const SELECT: &str = ".wi-card [data-wi-action=activate-goal]";
    const LINK: &str = ".wi-card [data-wi-action=link-goal]";
    const UNLINK: &str = ".wi-card [data-wi-action=unlink-goal]";
    const PAUSE: &str = ".wi-card [data-wi-action=pause-goal]";
    const CLOSE: &str = "#work-center .close-panel";
    const BADGE: &str = "#work-center-shortcut[data-goal]";
    const SAVED:&str="document.querySelector('.wi-status')?.textContent==='Saved.' && !document.querySelector('.wi-form')";
    let mut p = vec![];
    if phase == "goal" {
        p.extend([
            ("start real task editor",click("#work-items-root .wi-new:first-child")),
            ("focus task title",click(TITLE)),
            ("type goal title",Op::Type(T,TITLE,title.into())),
            ("add checklist step",click(".wi-form fieldset > button")),
            ("focus checklist row",click(ROW)),
            ("enter checklist row",Op::Type(T,ROW,STEP.into())),
            ("save unchecked task",click(SUBMIT)),
            ("await unchecked checklist acknowledgement",wait(SAVED)),
            ("verify unchecked task live and sealed",check(Created)),
            ("make task active goal",click(SELECT)),
            ("check visible initial badge",wait("document.querySelector('#work-center-shortcut[data-goal]')?.textContent.includes('0/1') && document.querySelector('[data-wi-action=link-goal]')")),
            ("verify selected goal live and sealed",check(Selected)),
            ("link first duplicate-address tab",click(LINK)),
            ("check mark is on first tab only",wait("document.querySelector('.tab[data-tab-id=\"17\"][data-goal-mark]') && !document.querySelector('.tab[data-tab-id=\"39\"][data-goal-mark]') && document.querySelector('[data-wi-action=unlink-goal]')")),
            ("verify first link exact ID live and sealed",check(First)),
            ("close Work Center",click(CLOSE)),
            ("select distinct second same-address tab",click(".tab[data-tab-id=\"39\"] .tab-title")),
            ("await second active tab not already marked",wait("document.querySelector('.tab[data-tab-id=\"39\"].active:not([data-goal-mark])')")),
            ("open active goal from address bar",click(BADGE)),
            ("link second exact tab",click(LINK)),
            ("check both marks and two-tab summary",wait("document.querySelectorAll('#tabs .tab[data-goal-mark]').length===2 && document.querySelector('#work-center-shortcut').title.includes('window: 2')")),
            ("verify independent links live and sealed",check(Second)),
            ("edit checklist in active goal",click(".wi-card [data-wi-action=edit]")),
            ("check real checklist checkbox",click(CHECK)),
            ("verify actual checkbox checked",wait("document.querySelector('.wi-form-row input[type=checkbox]')?.checked===true")),
            ("save checklist change",click(SUBMIT)),
            ("await updated progress and checked step",wait("document.querySelector('.wi-status')?.textContent==='Saved.' && document.querySelector('.wi-steps .wi-checked') && document.querySelector('#work-center-shortcut[data-goal]')?.textContent.includes('1/1')")),
            ("verify checklist revision and goal unchanged",check(Checked)),
            ("close Work Center before workspace switch",click(CLOSE)),
            ("open real workspace picker",click("#workspace-switcher")),
            ("select unrelated workspace",click("[data-workspace-id=\"1\"]")),
            ("await workspace and no visible goal/marks",wait("state.current_workspace===1 && !document.querySelector('#work-center-shortcut[data-goal]') && !document.querySelector('#tabs [data-goal-mark]')")),
            ("verify ordinary parked associations remain isolated",check(Other)),
            ("open workspace picker again",click("#workspace-switcher")),
            ("return to ordinary workspace",click("[data-workspace-id=\"0\"]")),
            ("verify restored goal and two distinct marked tabs",wait("!state.current_workspace && document.querySelector('#work-center-shortcut[data-goal]')?.textContent.includes('1/1') && document.querySelectorAll('#tabs .tab[data-goal-mark]').length===2")),
            ("verify restored ordinary session and sealed profile",check(Return)),
        ]);
    } else {
        p.extend([
            ("verify restarted goal badge and exact linked tabs",wait("document.querySelector('#work-center-shortcut[data-goal]')?.textContent.includes('1/1') && document.querySelectorAll('#tabs .tab[data-goal-mark]').length===2 && document.querySelector('[data-wi-action=unlink-goal]')")),
            ("verify reopened live and sealed goal",check(Reopened)),
            ("unlink only selected second tab",click(UNLINK)),
            ("check second mark removed first retained",wait("document.querySelector('.tab[data-tab-id=\"17\"][data-goal-mark]') && document.querySelector('.tab[data-tab-id=\"39\"].active:not([data-goal-mark])') && document.querySelector('[data-wi-action=link-goal]')")),
            ("verify exact unlink and retained first link",check(Unlinked)),
            ("pause active goal",click(PAUSE)),
            ("check paused badge and no displayed marks",wait("!document.querySelector('#work-center-shortcut[data-goal]') && !document.querySelector('#tabs [data-goal-mark]') && document.querySelector('[data-wi-action=activate-goal]')")),
            ("verify pause retained first mark",check(Paused)),
            ("reactivate same goal",click(SELECT)),
            ("check only original first mark returns",wait("document.querySelector('#work-center-shortcut[data-goal]') && document.querySelectorAll('#tabs .tab[data-goal-mark]').length===1 && document.querySelector('.tab[data-tab-id=\"17\"][data-goal-mark]')")),
            ("verify resumed exact goal and revision",check(Resumed)),
            ("show task cards",click("[data-wi-mode=task]")),
            ("complete task",click(".wi-card [data-wi-action=done]")),
            ("await completed card and no active goal",wait("document.querySelector('.wi-card .wi-badge')?.textContent==='Completed' && !document.querySelector('#work-center-shortcut[data-goal]')")),
            ("verify completion clears active goal durably",check(Done)),
        ]);
    }
    p
}

impl Driver {
    pub(super) fn goal_start(&self, b: &Browser) -> Result<bool> {
        if b.data.tabs.len() != 2 || b.data.tabs.iter().any(|t| t.url != self.url) {
            return Err("Unexpected duplicate-address seed".into());
        }
        let loaded = b
            .pages
            .get(&b.active_id())
            .is_some_and(|p| !p.loading && p.view.url().is_ok_and(|u| u == self.url));
        if !loaded {
            return Ok(false);
        }
        if self.phase == "goal-reopen" {
            verify(&b.data, &self.title, &self.url, Stage::Reopened)?
        } else if !b.data.work_items.is_pristine()
            || !b.data.goal_sessions.is_empty()
            || b.data.tabs.iter().any(|t| t.goal_mark.is_some())
        {
            return Err("Unexpected initial goal state".into());
        }
        Ok(true)
    }
    pub(super) fn observe_goal(&mut self, e: &AppEvent) -> bool {
        let name = match e {
            AppEvent::Ui(UiCommand::WorkItemsMutate {
                mutation: WorkMutation::Create { data },
                ..
            }) if *data == payload(&self.title, false) => "create goal task",
            AppEvent::Ui(UiCommand::WorkItemsMutate {
                mutation:
                    WorkMutation::Replace {
                        id: 1,
                        revision: 1,
                        data,
                    },
                ..
            }) if *data == payload(&self.title, true) => "check checklist row",
            AppEvent::Ui(UiCommand::WorkItemsMutate {
                mutation:
                    WorkMutation::SetDone {
                        id: 1,
                        revision: 2,
                        done: true,
                    },
                ..
            }) => "complete goal task",
            AppEvent::Ui(UiCommand::GoalEdit {
                edit:
                    Edit::Select {
                        goal: 1,
                        item_revision: 1,
                        revision: 0,
                    },
                ..
            }) => "select goal",
            AppEvent::Ui(UiCommand::GoalEdit {
                edit:
                    Edit::Link {
                        goal: 1,
                        item_revision: 1,
                        revision: 1,
                        tab: ONE,
                    },
                ..
            }) => "link first tab",
            AppEvent::Ui(UiCommand::GoalEdit {
                edit:
                    Edit::Link {
                        goal: 1,
                        item_revision: 1,
                        revision: 2,
                        tab: TWO,
                    },
                ..
            }) => "link second tab",
            AppEvent::Ui(UiCommand::GoalEdit {
                edit:
                    Edit::Unlink {
                        goal: 1,
                        item_revision: 2,
                        revision: 3,
                        tab: TWO,
                    },
                ..
            }) => "unlink second tab",
            AppEvent::Ui(UiCommand::GoalEdit {
                edit:
                    Edit::Pause {
                        goal: 1,
                        item_revision: 2,
                        revision: 4,
                    },
                ..
            }) => "pause goal",
            AppEvent::Ui(UiCommand::GoalEdit {
                edit:
                    Edit::Select {
                        goal: 1,
                        item_revision: 2,
                        revision: 5,
                    },
                ..
            }) => "resume goal",
            AppEvent::Ui(UiCommand::GoalEdit { .. } | UiCommand::WorkItemsMutate { .. }) => {
                "unexpected goal mutation"
            }
            _ => return false,
        };
        self.seen.push(name);
        true
    }
    pub(super) fn goal_check(&mut self, w: &[Browser], stage: Stage) -> Result<bool> {
        use Stage::*;
        let [b] = w else {
            return Err("Unexpected number of goal fixture windows".into());
        };
        let create = [
            "create goal task",
            "select goal",
            "link first tab",
            "link second tab",
            "check checklist row",
        ];
        let reopen = [
            "unlink second tab",
            "pause goal",
            "resume goal",
            "complete goal task",
        ];
        let expected: &[&str] = match stage {
            Created => &create[..1],
            Selected => &create[..2],
            First => &create[..3],
            Second => &create[..4],
            Checked | Other | Return => &create,
            Reopened => &[],
            Unlinked => &reopen[..1],
            Paused => &reopen[..2],
            Resumed => &reopen[..3],
            Done => &reopen,
        };
        if self.seen.len() < expected.len() {
            return Ok(false);
        }
        self.require(expected)?;
        for d in [
            &b.data,
            &primary(&self.path)?,
            &BrowserData::load(&self.path)?,
        ] {
            verify(d, &self.title, &self.url, stage)?
        }
        if matches!(stage, Return) {
            safe_reopen(&fs::read(&self.path)?, &self.title, &self.url)?
        }
        writeln!(
            self.log,
            "goal {stage:?}: live and sealed checklist, workspace and exact tab IDs verified"
        )?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relay_rejects_foreign_content_or_wrong_goal_and_exact_tab_marks() {
        let url = "http://127.0.0.1:11111/fixture/goal";
        let title = "Synthetic goal";
        let mut d = seed("goal", url);
        d.work_items.create(payload(title, false)).unwrap();
        goal_session::apply(
            &mut d,
            false,
            Edit::Select {
                goal: 1,
                item_revision: 1,
                revision: 0,
            },
        )
        .unwrap();
        goal_session::apply(
            &mut d,
            false,
            Edit::Link {
                goal: 1,
                item_revision: 1,
                revision: 1,
                tab: ONE,
            },
        )
        .unwrap();
        verify(&d, title, url, Stage::First).unwrap();
        // A stale selection of the neighbor cannot be substituted for the exact tab.
        assert!(goal_session::apply(
            &mut d,
            false,
            Edit::Link {
                goal: 1,
                item_revision: 1,
                revision: 2,
                tab: TWO
            }
        )
        .is_err());
        d.active = 1;
        goal_session::apply(
            &mut d,
            false,
            Edit::Link {
                goal: 1,
                item_revision: 1,
                revision: 2,
                tab: TWO,
            },
        )
        .unwrap();
        verify(&d, title, url, Stage::Second).unwrap();
        d.work_items.replace(1, 1, payload(title, true)).unwrap();
        let mut parked = Tab::new();
        parked.id = TWO + 1;
        d.workspaces.get_mut(SPACE).unwrap().session =
            Some(Rc::new(literust_browser::workspaces::TabSession {
                tabs: vec![parked],
                ..Default::default()
            }));
        let seal =
            |data: &BrowserData| protected_data::seal(&serde_json::to_vec(data).unwrap()).unwrap();
        let good = seal(&d);
        assert!(safe_reopen(&good, title, url).is_ok());
        assert!(safe_reopen(&serde_json::to_vec(&d).unwrap(), title, url).is_err());
        assert!(safe_reopen(&good, title, "http://127.0.0.1:11111/foreign/goal").is_err());
        let mut bad = d.clone();
        bad.tabs[1].goal_mark = None;
        assert!(safe_reopen(&seal(&bad), title, url).is_err());
        let mut bad = d.clone();
        bad.tabs[1].back.push("https://unrelated.invalid/".into());
        assert!(safe_reopen(&seal(&bad), title, url).is_err());
        let mut bad = d.clone();
        bad.notes = "unrelated".into();
        assert!(safe_reopen(&seal(&bad), title, url).is_err());
        let mut wire = serde_json::to_value(&d).unwrap();
        wire["unknown_fixture_field"] = json!("reject");
        assert!(safe_reopen(
            &protected_data::seal(&serde_json::to_vec(&wire).unwrap()).unwrap(),
            title,
            url
        )
        .is_err());
    }
}
