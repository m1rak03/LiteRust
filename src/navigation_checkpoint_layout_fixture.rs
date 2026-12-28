//! Isolated self-test only. Seed ordinary tab metadata, never checkpoint data,
//! saved scroll, group or Split. The application receives normal owner events.
use super::{
    primary, AppEvent, Browser, BrowserData, Io, Op, Result, Stamp, Surface, Tab, UiCommand,
};
use literust_browser::{
    checkpoint_scroll::Ticket,
    split_view::{Operation as Split, Pane},
    tab_groups::{Color, Operation as GroupOp},
    work_center::CheckpointMutation,
};
use serde_json::{json, Value};
use std::path::Path;
use wry::WebView;

const IDS: [u64; 3] = [301, 302, 303];
#[path = "navigation_layout_oracle.rs"]
mod oracle;
use oracle::*;
const CHANGED: [i32; 2] = [113, 239];
pub(super) fn seed(d: &mut BrowserData, base: &str) {
    d.tabs = vec![Tab::web(&url(base, 0)), Tab::web(&url(base, 1)), Tab::new()];
    for (tab, id) in d.tabs.iter_mut().zip(IDS) {
        tab.id = id
    }
    d.active = 0;
}

#[derive(Clone, Copy)]
pub(super) enum Step {
    Start,
    Group,
    Open,
    Axis,
    Size,
    Focus,
    Record,
    NoneSaved,
    Saved,
    Cancelled,
    Restored,
    // (owner index, page ordinal, write instead of read, expected y)
    Position(usize, usize, bool, i32),
}
pub(super) fn plan() -> Vec<super::Step> {
    use Step::*;
    let t = Surface::Toolbar;
    let click = |sel| Op::Click(t, sel, 1);
    let wait = |s: &str| Op::Wait(t, s.into());
    let tag = Op::Layout;
    vec![
        ("initial session without a group, Split or checkpoint",tag(Start)),
        ("request group for the two actual tabs",tag(Group)),
        ("open second page in Split",tag(Open)),
        ("set vertical Split",tag(Axis)),
        ("resize Split to 62 percent",tag(Size)),
        ("select second pane",tag(Focus)),
        ("record both exact original owners and live document sources",tag(Record)),
        ("scroll source left",tag(Position(0,0,true,SAVED[0]))),
        ("scroll source right",tag(Position(0,1,true,SAVED[1]))),
        ("open Tools",Op::Tools),
        ("open Work Center",click("#tool-work-center")),
        ("select checkpoints",click("#checkpoint-view")),
        ("focus reason",click(".ck-form input")),
        ("enter reason",Op::Type(t,".ck-form input",WHY.into())),
        ("focus notes",click(".ck-form textarea")),
        ("enter notes",Op::Type(t,".ck-form textarea",NOTES.into())),
        ("draft did not create a checkpoint",tag(NoneSaved)),
        ("explicitly save current window",click("[data-ck-focus=save]")),
        ("read save acknowledgement",wait("document.querySelector('.ck-status')?.textContent==='Checkpoint saved.'")),
        ("verify sealed snapshot, both callbacks and unknown unvisited position",tag(Saved)),
        ("close Work Center",click("#work-center .close-panel")),
        ("change original left position",tag(Position(0,0,true,CHANGED[0]))),
        ("change original right position",tag(Position(0,1,true,CHANGED[1]))),
        ("reopen Tools",Op::Tools),
        ("reopen Work Center",click("#tool-work-center")),
        ("open checkpoint list",click("#checkpoint-view")),
        ("open saved details",click("[data-ck-focus=detail-1]")),
        ("read saved reason, notes, layout, both positions and explicit unknown",wait("(()=>{const c=document.querySelector('.ck-card');const rows=c?.querySelectorAll('.ck-tab');return rows?.length===3 && c.querySelector('h4')?.textContent==='Compare the two drafts' && c.querySelector('.ck-note p')?.textContent==='Keep the second pane selected.' && c.textContent.includes('Split view · vertical · 62%') && rows[0].textContent.includes('Group: Split references') && rows[0].textContent.includes('Position: 0, 387') && rows[1].textContent.includes('Selected') && rows[1].textContent.includes('Position: 0, 659') && rows[2].textContent.includes('Position unknown')})()")),
        ("open separate restore confirmation",click("[data-ck-focus=restore-1]")),
        ("confirmation defaults to cancel",wait("document.activeElement?.dataset.ckFocus==='cancel-1' && !!document.querySelector('.ck-confirm')")),
        ("cancel without requesting navigation",click("[data-ck-focus=cancel-1]")),
        ("cancel returned to the same card",wait("!document.querySelector('.ck-confirm') && document.activeElement?.dataset.ckFocus==='restore-1'")),
        ("cancel preserved original session, owners and sealed snapshot",tag(Cancelled)),
        ("cancel did not reset left scroll",tag(Position(0,0,false,CHANGED[0]))),
        ("cancel did not reset right scroll",tag(Position(0,1,false,CHANGED[1]))),
        ("again request separate restore",click("[data-ck-focus=restore-1]")),
        ("explicitly confirm a separate window",click("[data-ck-focus=confirm-1]")),
        ("verify two actual windows and both durable sessions",tag(Restored)),
        ("restored left scroll is independently observed",tag(Position(1,0,false,SAVED[0]))),
        ("restored right scroll is independently observed",tag(Position(1,1,false,SAVED[1]))),
        ("original left controller kept independent scroll",tag(Position(0,0,false,CHANGED[0]))),
        ("original right controller kept independent scroll",tag(Position(0,1,false,CHANGED[1]))),
        ("recheck identities and persistence after DOM checks",tag(Restored)),
    ]
}
#[derive(Default)]
pub(super) struct State {
    focus_requested: bool,
    original: Option<[Stamp; 2]>,
    destination: Option<[Stamp; 2]>,
    // Only owner-directed events are forwarded by the ordinary main event loop.
    events: Vec<Event>,
    checkpoint: Option<Value>,
}
enum Event {
    Save(String),
    Position(Ticket, Option<[i32; 2]>),
    Restore(u64, String),
    Other,
}
fn page<'a>(b: &'a Browser, base: &str, i: usize) -> Option<(&'a WebView, Stamp)> {
    let t = b.data.tabs.get(i)?;
    let p = b.pages.get(&t.id)?;
    let wanted = url(base, i);
    if !b.ready
        || b.initial_page_pending
        || b.private_mode
        || b.workspace_id() != 0
        || t.url != wanted
        || t.title != TITLES[i]
        || p.loading
        || p.workspace != 0
        || p.view.url().ok()? != wanted
        || !p.history.try_borrow().ok()?.verified_scroll_source(&wanted)
    {
        return None;
    }
    Some((
        &p.view,
        (
            b.print_window_instance,
            t.id,
            p.generation,
            p.navigation_serial.get(),
        ),
    ))
}
fn owners(b: &Browser, base: &str) -> Option<[Stamp; 2]> {
    Some([page(b, base, 0)?.1, page(b, base, 1)?.1])
}
impl State {
    pub(super) fn observe(&mut self, e: &AppEvent) {
        let ev = match e {
            AppEvent::Ui(UiCommand::CheckpointMutate {
                context_key,
                mutation: CheckpointMutation::Save { why, notes },
                ..
            }) if why == WHY && notes == NOTES => Event::Save(context_key.clone()),
            AppEvent::Ui(UiCommand::CheckpointMutate { .. }) => Event::Other,
            AppEvent::CheckpointScroll { ticket, position } => Event::Position(*ticket, *position),
            AppEvent::Ui(UiCommand::CheckpointRestore { id, context_key }) => {
                Event::Restore(*id, context_key.clone())
            }
            _ => return,
        };
        self.events.push(ev);
    }
    fn verify_events(&self, restored: bool) -> Result<()> {
        let original = self.original.ok_or("Missing original controllers")?;
        let context = format!("{}:0", original[0].0);
        let ev = self.events.as_slice();
        if ev.len() != 3 + usize::from(restored)
            || !matches!(&ev[0],Event::Save(key) if key==&context)
            || restored && !matches!(&ev[3],Event::Restore(1,key) if key==&context)
        {
            return Err("Expected one explicit save and only the confirmed restore".into());
        }
        let mut seen = [false; 2];
        let mut batch = None;
        for e in &ev[1..3] {
            let Event::Position(t, pos) = e else {
                return Err("Expected actual page callback".into());
            };
            let id = (t.window, t.tab, t.generation, t.navigation);
            let i = original
                .iter()
                .position(|s| *s == id)
                .ok_or("Callback not from saved original")?;
            if t.workspace != 0
                || t.capture == 0
                || *pos != Some([0, SAVED[i]])
                || seen[i]
                || batch.replace(t.capture).is_some_and(|x| x != t.capture)
            {
                return Err("Invalid or duplicated captured position".into());
            }
            seen[i] = true;
        }
        Ok(())
    }
    pub(super) fn advance(
        &mut self,
        step: Step,
        windows: &[Browser],
        base: &str,
        path: &Path,
        io: &mut Io,
    ) -> Result<bool> {
        use Step::*;
        let b = windows.first().ok_or("Original window missing")?;
        let send = |op| -> Result<bool> {
            if b.smart_close_foreground() && b.proxy.send_event(AppEvent::Ui(op)) {
                Ok(true)
            } else {
                Err("Lost original owner before fixture command".into())
            }
        };
        match step {
            Start => {
                if !b.ready || b.initial_page_pending {
                    return Ok(false);
                }
                if !self.focus_requested {
                    self.focus_requested = true;
                    b.window.set_focus()
                }
                if !b.smart_close_foreground() || page(b, base, 0).is_none() {
                    return Ok(false);
                }
                if windows.len() != 1
                    || b.data.active != 0
                    || b.data.tabs.iter().map(|t| t.id).ne(IDS)
                    || b.data.split.is_some()
                    || !b.data.tab_groups.entries().is_empty()
                    || !b.data.task_checkpoints.is_pristine()
                {
                    return Err("Unexpected initial layout".into());
                }
            }
            Group => {
                return send(UiCommand::TabGroup {
                    operation: GroupOp::Create {
                        ids: IDS[..2].to_vec(),
                        title: NAME.into(),
                        color: Color::Teal,
                    },
                })
            }
            Open => {
                return send(UiCommand::Split {
                    operation: Split::Open { tab: IDS[1] },
                })
            }
            Axis => {
                return send(UiCommand::Split {
                    operation: Split::Axis {
                        axis: literust_browser::split_view::Axis::Vertical,
                    },
                })
            }
            Size => {
                return send(UiCommand::Split {
                    operation: Split::Resize { percent: 62 },
                })
            }
            Focus => {
                return send(UiCommand::Split {
                    operation: Split::Focus { pane: Pane::Second },
                })
            }
            Record => {
                let Some(ids) = owners(b, base) else {
                    return Ok(false);
                };
                if check_session(&b.session(), base)? != IDS || b.pages.contains_key(&IDS[2]) {
                    return Err("Wrong initial owners/parked tab".into());
                }
                self.original = Some(ids);
            }
            Position(w, i, write, y) => {
                let owner = windows.get(w).ok_or("Missing expected window")?;
                let Some((view, stamp)) = page(owner, base, i) else {
                    return Ok(false);
                };
                let expected = if w == 0 {
                    self.original
                } else {
                    self.destination
                }
                .ok_or("No bound controller")?;
                if stamp != expected[i] {
                    return Err("Document identity changed before scroll observation".into());
                }
                io.bind(stamp)?;
                let act = if write {
                    format!("(scrollTo(0,{y}),true)")
                } else {
                    "true".into()
                };
                let script=format!("document.readyState==='complete' && location.href==={} && !!document.querySelector('#layout-{}') && {} && scrollX===0 && scrollY==={}",json!(url(base,i)),ROUTES[i],act,y);
                return Ok(io.evaluate(view, &script)? == Some(Value::Bool(true)));
            }
            NoneSaved | Saved | Cancelled | Restored => {
                let restoring = matches!(step, Restored);
                if restoring && windows.len() == 1 {
                    return Ok(false);
                }
                if windows.len() != 1 + usize::from(restoring)
                    || owners(b, base) != self.original
                    || check_session(&b.session(), base)? != IDS
                    || b.pages.contains_key(&IDS[2])
                {
                    return Err("Original window, controllers or layout changed".into());
                }
                let disk = primary(path)?;
                if matches!(step, NoneSaved) {
                    if !self.events.is_empty()
                        || !disk.task_checkpoints.is_pristine()
                        || !b.data.task_checkpoints.is_pristine()
                        || !disk.additional_windows.is_empty()
                    {
                        return Err("Draft wrote checkpoint or created window".into());
                    }
                    return Ok(true);
                }
                self.verify_events(restoring)?;
                let row = check_card(&disk, base)?;
                if row != check_card(&b.data, base)?
                    || self.checkpoint.as_ref().is_some_and(|old| old != &row)
                {
                    return Err(
                        "Sealed and live checkpoint differ or original snapshot changed".into(),
                    );
                }
                self.checkpoint = Some(row);
                if restoring {
                    let c = &windows[1];
                    let Some(dest) = owners(c, base) else {
                        return Ok(false);
                    };
                    let fresh = check_session(&c.session(), base)?;
                    if b.window.id() == c.window.id()
                        || b.print_window_instance == c.print_window_instance
                        || fresh.iter().any(|id| IDS.contains(id))
                        || c.pages.contains_key(&fresh[2])
                        || self.destination.is_some_and(|old| old != dest)
                        || Some(check_card(&c.data, base)?) != self.checkpoint
                    {
                        return Err(
                            "Restored owner, tab identity or shared checkpoint is wrong".into()
                        );
                    }
                    self.destination = Some(dest);
                    let [extra] = disk.additional_windows.as_slice() else {
                        return Err("Missing separate window in sealed primary".into());
                    };
                    let top =
                        check_layout(&disk.tabs, disk.active, &disk.tab_groups, disk.split, base)?;
                    let other = check_session(extra, base)?;
                    if !((top == IDS && other == fresh) || (top == fresh && other == IDS)) {
                        return Err("Sealed window ownership/layout mismatch".into());
                    }
                } else if !disk.additional_windows.is_empty()
                    || check_layout(&disk.tabs, disk.active, &disk.tab_groups, disk.split, base)?
                        != IDS
                {
                    return Err(
                        "Unexpected separate window or mutated original before confirmation".into(),
                    );
                }
            }
        }
        Ok(true)
    }
}
