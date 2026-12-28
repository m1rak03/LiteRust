//! Comparison shared by the Windows layout fixture and its portable mutation tests.
use literust_browser::{
    split_view::{Axis, Pane},
    storage::{BrowserData, Tab, NEW_TAB},
    tab_groups::{Color, TabGroups},
    window_session::WindowSession,
};
use serde_json::Value;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(super) const NAME: &str = "Split references";
pub(super) const WHY: &str = "Compare the two drafts";
pub(super) const NOTES: &str = "Keep the second pane selected.";
pub(super) const ROUTES: [&str; 2] = ["left", "right"];
pub(super) const TITLES: [&str; 2] = ["Layout left", "Layout right"];
pub(super) const SAVED: [i32; 2] = [387, 659];
pub(super) fn url(base: &str, i: usize) -> String {
    format!(
        "{}/{}",
        base.strip_suffix("/left").expect("owned initial route"),
        ROUTES[i]
    )
}
pub(super) fn check_layout(
    tabs: &[Tab],
    active: usize,
    groups: &TabGroups,
    split: Option<literust_browser::split_view::SplitView>,
    base: &str,
) -> Result<[u64; 3]> {
    let [l, r, parked] = tabs else {
        return Err("Expected three ordered tabs".into());
    };
    let [g] = groups.entries() else {
        return Err("Expected exactly one tab group".into());
    };
    let s = split.ok_or("Expected native Split")?;
    let ids = [l.id, r.id, parked.id];
    if ids.contains(&0)
        || ids[0] == ids[1]
        || ids[0] == ids[2]
        || ids[1] == ids[2]
        || l.url != url(base, 0)
        || r.url != url(base, 1)
        || l.title != TITLES[0]
        || r.title != TITLES[1]
        || parked.url != NEW_TAB
        || active != 1
        || g.title != NAME
        || g.color != Color::Teal
        || g.collapsed
        || g.pinned
        || l.group != Some(g.id)
        || r.group != Some(g.id)
        || parked.group.is_some()
        || s.panes != [l.id, r.id]
        || s.focus != Pane::Second
        || s.axis != Axis::Vertical
        || s.percent != 62
    {
        return Err(
            "Wrong tab identity/order, group membership, Split geometry or selected pane".into(),
        );
    }
    Ok(ids)
}
pub(super) fn check_session(s: &WindowSession, base: &str) -> Result<[u64; 3]> {
    check_layout(&s.tabs, s.active, &s.tab_groups, s.split, base)
}
pub(super) fn check_card(d: &BrowserData, base: &str) -> Result<Value> {
    let [c] = d.task_checkpoints.entries() else {
        return Err("Expected one saved checkpoint".into());
    };
    let [l, r, parked] = c.tabs.as_slice() else {
        return Err("Expected three saved tabs".into());
    };
    let [g] = c.groups.as_slice() else {
        return Err("Expected one saved group".into());
    };
    let s = c.split.ok_or("Saved Split missing")?;
    if c.workspace != Some(0)
        || c.id != 1
        || c.active != 1
        || c.why != WHY
        || c.notes != NOTES
        || c.saved_at == 0
        || !d.notes.is_empty()
        || l.url != url(base, 0)
        || r.url != url(base, 1)
        || parked.url != NEW_TAB
        || l.title != TITLES[0]
        || r.title != TITLES[1]
        || l.scroll_position != Some([0, SAVED[0]])
        || r.scroll_position != Some([0, SAVED[1]])
        || parked.scroll_position.is_some()
        || c.tabs
            .iter()
            .any(|t| t.address_shortened || t.observed_at.is_some())
        || g.title != NAME
        || g.color != Color::Teal
        || g.collapsed
        || g.pinned
        || l.group != Some(0)
        || r.group != Some(0)
        || parked.group.is_some()
        || s.panes != [0, 1]
        || s.axis != Axis::Vertical
        || s.percent != 62
        || s.focus != Pane::Second
    {
        return Err("Stored layout, reason/notes or verified/unknown positions changed".into());
    }
    Ok(serde_json::to_value(c)?)
}
