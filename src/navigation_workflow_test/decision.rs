//! Decision-card acceptance only; all edits/navigation use real toolbar input.
use super::*;
use literust_browser::{work_center::WorkMutation, work_items::DecisionRow};

pub(super) fn phase(p: &str) -> bool {
    matches!(p, "decision" | "decision-reopen")
}

pub(super) const SOURCE_TWO: &str =
    ".wi-card:only-child .wi-row:nth-child(2) [data-wi-action=source-1]";
fn high_water(url: &str) -> u64 {
    2 + url.bytes().map(u64::from).sum::<u64>() % 13
}
pub(super) fn seed_allocator(d: &mut BrowserData, url: &str) {
    // Minimal empty catalog with previously retired IDs, varying for each run.
    d.work_items = serde_json::from_value(json!({"high_water":high_water(url),"entries":[]}))
        .expect("valid synthetic allocator");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    FirstSaved,
    Revised,
    Restored,
    Cancelled,
    Opened,
}

fn payload(title: &str, url: &str, revised: bool) -> WorkData {
    let row = |option: &str, value: &str, source: String| DecisionRow {
        option: option.into(),
        criterion: "Cost".into(),
        value: value.into(),
        source_url: Some(source),
    };
    let mut rows = vec![row(
        "Local A",
        "CHF 10",
        format!("{}/decision-a", url.rsplit_once('/').unwrap().0),
    )];
    if revised {
        rows.push(row("Local B", "CHF 12", url.into()));
    }
    WorkData::Decision {
        title: title.into(),
        rows,
    }
}

fn record(data: &BrowserData, title: &str, url: &str, revised: bool) -> Result<(u64, u64)> {
    let [item] = data.work_items.entries() else {
        return Err("Expected exactly one decision".into());
    };
    if item.id != high_water(url) + 1
        || item.revision != if revised { 2 } else { 1 }
        || serde_json::to_value(&data.work_items)?["high_water"] != item.id
        || item.done
        || item.data != payload(title, url, revised)
    {
        return Err(
            "Unexpected decision identity, revision, completion, row order, source or literal"
                .into(),
        );
    }
    Ok((item.id, item.revision))
}

pub(super) fn safe_reopen(bytes: &[u8], title: &str, url: &str) -> Result<()> {
    let plain = open_bounded(bytes)?;
    let data: BrowserData = serde_json::from_slice(&plain)?;
    // Do not relay unknown fields or malformed extras silently dropped by
    // tolerant loaders. Only a bounded primary from phase one is admitted.
    let raw: Value = serde_json::from_slice(&plain)?;
    if raw != serde_json::to_value(&data)? {
        return Err("Noncanonical synthetic decision profile".into());
    }
    record(&data, title, url, true)?;
    minimal_startup(data)
}

pub(super) fn plan(phase: &str, title: &str, url: &str) -> Vec<Step> {
    use Surface::Toolbar as T;
    let click = |s| Op::Click(T, s, 1);
    let wait = |s: &str| Op::Wait(T, s.into());
    let check = |s| Op::Host(Check::Decision(s));
    let mut p = vec![("select Decisions", click("[data-wi-mode=decision]"))];
    const TITLE: &str = ".wi-form fieldset > .wi-field input";
    const EDIT: &str = ".wi-card:only-child [data-wi-action=edit]";
    const SUBMIT: &str = ".wi-form button[type=submit]";
    const SAVED:&str="document.querySelector('.wi-status')?.textContent==='Saved.' && !document.querySelector('.wi-form')";
    fn enter(p: &mut Vec<Step>, sel: &'static str, text: &str) {
        p.push(("focus decision field", Op::Click(T, sel, 1)));
        p.push(("trusted decision text input", Op::Type(T, sel, text.into())));
    }
    if phase == "decision" {
        p.push(("start a decision", click(".wi-new:not([hidden])")));
        enter(&mut p, TITLE, title);
        enter(
            &mut p,
            ".wi-form-row:first-child label:nth-child(1) input",
            "Local A",
        );
        enter(
            &mut p,
            ".wi-form-row:first-child label:nth-child(2) input",
            "Cost",
        );
        enter(
            &mut p,
            ".wi-form-row:first-child label:nth-child(3) input",
            "CHF 10",
        );
        let a = format!("{}/decision-a", url.rsplit_once('/').unwrap().0);
        enter(
            &mut p,
            ".wi-form-row:first-child label:nth-child(4) input",
            &a,
        );
        p.extend([
            ("save first row", click(SUBMIT)),
            ("wait for real create acknowledgement", wait(SAVED)),
            ("verify first sealed revision", check(Stage::FirstSaved)),
            ("edit saved decision", click(EDIT)),
            ("add second comparison row", click(".wi-form-rows + button")),
        ]);
        enter(
            &mut p,
            ".wi-form-row:nth-child(2) label:nth-child(1) input",
            "Local B",
        );
        enter(
            &mut p,
            ".wi-form-row:nth-child(2) label:nth-child(2) input",
            "Cost",
        );
        enter(
            &mut p,
            ".wi-form-row:nth-child(2) label:nth-child(3) input",
            "CHF 12",
        );
        enter(
            &mut p,
            ".wi-form-row:nth-child(2) label:nth-child(4) input",
            url,
        );
        p.extend([
            ("save updated comparison", click(SUBMIT)),
            ("wait for real replacement acknowledgement", wait(SAVED)),
            ("verify revised live and sealed card", check(Stage::Revised)),
        ]);
    } else {
        p.push((
            "check reopened live and sealed identity",
            check(Stage::Restored),
        ));
    }
    let a = format!("{}/decision-a", url.rsplit_once('/').unwrap().0);
    let cells = json!([
        ["Local A", "Cost", "CHF 10", a],
        ["Local B", "Cost", "CHF 12", url]
    ]);
    p.push(("read both rendered decision rows and literal sources",Op::Wait(T,format!(
        "document.querySelectorAll('.wi-card').length===1 && document.querySelector('.wi-card h3')?.textContent==={} && JSON.stringify(Array.from(document.querySelectorAll('.wi-card .wi-row'),r=>Array.from(r.querySelectorAll('dd'),d=>d.textContent)))===JSON.stringify({cells})",json!(title)))));
    if phase == "decision-reopen" {
        p.push(("edit reopened decision without saving", click(EDIT)));
        enter(&mut p, TITLE, "CANCELLED");
        p.extend([("observe actual changed draft",wait("document.querySelector('.wi-form fieldset > .wi-field input')?.value.includes('CANCELLED')")),
                  ("cancel draft",click(".wi-form button[type=submit] + button")),
                  ("verify rendered draft was discarded",Op::Wait(T,format!("!document.querySelector('.wi-form') && document.querySelector('.wi-card h3')?.textContent==={}",json!(title)))),
                  ("confirm Cancel preserved sealed rows and unopened source",check(Stage::Cancelled)),
                  ("explicitly open source of row two",click(SOURCE_TWO)),
                  ("read second source from actual foreground WebView",Op::Wait(Surface::Page,"document.querySelector('#decision-document')?.textContent==='Fixture second source'".into())),
                  ("verify exactly the matching revision/index opened; original tab survived",check(Stage::Opened))]);
    }
    p
}

impl Driver {
    pub(super) fn decision_start(&mut self, b: &Browser) -> Result<()> {
        let [tab] = b.data.tabs.as_slice() else {
            return Err("Unexpected decision startup tab count".into());
        };
        if tab.url != NEW_TAB || b.current_url() != NEW_TAB || !b.data.additional_windows.is_empty()
        {
            return Err("Unexpected decision startup session".into());
        }
        self.sibling = Some(tab.id);
        if self.phase == "decision-reopen" {
            self.decision_key = Some(record(&b.data, &self.title, &self.url, true)?);
        } else if !b.data.work_items.entries().is_empty()
            || serde_json::to_value(&b.data.work_items)?["high_water"] != high_water(&self.url)
        {
            return Err("Decision creation did not start empty".into());
        }
        Ok(())
    }
    pub(super) fn observe_decision(&mut self, e: &AppEvent) -> bool {
        use AppEvent::Ui;
        let name = match e {
            Ui(UiCommand::WorkItemsMutate {
                mutation: WorkMutation::Create { data },
                ..
            }) if *data == payload(&self.title, &self.url, false) => "create decision",
            Ui(UiCommand::WorkItemsMutate {
                mutation: WorkMutation::Replace { id, revision, data },
                ..
            }) if self.decision_key == Some((*id, *revision))
                && *data == payload(&self.title, &self.url, true) =>
            {
                "revise decision"
            }
            Ui(UiCommand::WorkItemsOpen {
                id,
                revision,
                source_index: Some(1),
            }) if self.open_armed && self.decision_key == Some((*id, *revision)) => {
                self.open_armed = false;
                // Observer runs before ordinary dispatch; only the matching owner
                // command after Cancel lets the server serve one exact document.
                if self
                    .path
                    .parent()
                    .and_then(Path::parent)
                    .and_then(|root| fs::File::create_new(root.join("decision-open.receipt")).ok())
                    .is_some()
                {
                    "open decision source two"
                } else {
                    "could not record explicit open"
                }
            }
            Ui(UiCommand::WorkItemsMutate { .. } | UiCommand::WorkItemsOpen { .. }) => {
                "unexpected decision command"
            }
            _ => return false,
        };
        self.seen.push(name);
        true
    }
    pub(super) fn decision_check(&mut self, windows: &[Browser], stage: Stage) -> Result<bool> {
        let [b] = windows else {
            return Err("Decision test changed window count".into());
        };
        self.require(match stage {
            Stage::FirstSaved => &["create decision"],
            Stage::Revised => &["create decision", "revise decision"],
            Stage::Restored | Stage::Cancelled => &[],
            Stage::Opened => &["open decision source two"],
        })?;
        let mut key = None;
        for data in [
            &b.data,
            &primary(&self.path)?,
            &BrowserData::load(&self.path)?,
        ] {
            let k = record(data, &self.title, &self.url, stage != Stage::FirstSaved)?;
            if key.replace(k).is_some_and(|prev| prev != k) {
                return Err("Live and durable decision keys disagree".into());
            }
            if !data.additional_windows.is_empty()
                || data
                    .tabs
                    .first()
                    .is_none_or(|t| t.url != NEW_TAB || Some(t.id) != self.sibling)
            {
                return Err("Original decision tab lost".into());
            }
            if stage == Stage::Opened {
                if data.tabs.len() != 2
                    || data.active != 1
                    || data.tabs[1].id == data.tabs[0].id
                    || data.tabs[1].url != self.url
                {
                    return Err("Unexpected decision source tab".into());
                }
            } else if data.tabs.len() != 1 || data.active != 0 {
                return Err("Source opened before explicit choice".into());
            }
        }
        match stage {
            Stage::FirstSaved => self.decision_key = key,
            Stage::Revised if self.decision_key.map(|k| k.0) == key.map(|k| k.0) => {
                self.decision_key = key
            }
            _ if self.decision_key != key => {
                return Err("Replaced current decision with different identity".into())
            }
            _ => (),
        }
        if let Some((id, rev)) = key {
            writeln!(
                self.log,
                "decision {stage:?}: live and sealed id={id}, revision={rev}"
            )?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relay_only_accepts_the_exact_revised_minimal_sealed_card() {
        let url = "http://127.0.0.1:11111/fixture/decision-b";
        let mut d = seed("decision", url);
        let id = d.work_items.create(payload("test", url, false)).unwrap();
        let seal = |d: &BrowserData| protected_data::seal(&serde_json::to_vec(d).unwrap()).unwrap();
        assert!(safe_reopen(&seal(&d), "test", url).is_err());
        d.work_items
            .replace(id, 1, payload("test", url, true))
            .unwrap();
        assert!(safe_reopen(&seal(&d), "test", url).is_ok());
        assert!(safe_reopen(&seal(&d), "test", "http://127.0.0.1:11112/other/decision-b").is_err());
        assert!(safe_reopen(&serde_json::to_vec(&d).unwrap(), "test", url).is_err());
        let mut unknown = serde_json::to_value(&d).unwrap();
        unknown["unknown"] = json!("unrelated");
        assert!(safe_reopen(
            &protected_data::seal(&serde_json::to_vec(&unknown).unwrap()).unwrap(),
            "test",
            url
        )
        .is_err());
        d.tabs[0] = Tab::web(url);
        assert!(safe_reopen(&seal(&d), "test", url).is_err());
    }
}
