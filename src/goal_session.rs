//! An explicitly selected goal per workspace. Tab links live on the actual
//! session records, not in a map keyed by mutable/tab-strip positions or URLs.
use crate::{
    storage::{BrowserData, Tab},
    work_items::{WorkData, WorkItem},
};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

const MAX: u64 = (1 << 53) - 1;
const MAX_SPACE: u32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    workspace: u32,
    goal: u64,
}
pub fn read_mark<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Mark>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<Mark>(value)
        .ok()
        .filter(|m| m.workspace <= MAX_SPACE && (1..=MAX).contains(&m.goal)))
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    revision: u64,
    goal: Option<u64>,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct Sessions(BTreeMap<u32, Slot>);
impl From<serde_json::Value> for Sessions {
    fn from(v: serde_json::Value) -> Self {
        let mut out = Self::default();
        if let Some(map) = v.as_object() {
            for space in 0..=MAX_SPACE {
                if let Some(slot) = map
                    .get(&space.to_string())
                    .and_then(|v| serde_json::from_value::<Slot>(v.clone()).ok())
                    .filter(|s| {
                        (1..=MAX).contains(&s.revision)
                            && s.goal.is_none_or(|id| (1..=MAX).contains(&id))
                    })
                {
                    out.0.insert(space, slot);
                }
            }
        }
        out
    }
}
impl Sessions {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
fn task(data: &BrowserData, id: u64) -> Option<&WorkItem> {
    data.work_items
        .get(id)
        .filter(|i| !i.done && matches!(i.data, WorkData::Task { .. }))
}
fn slot(data: &BrowserData) -> Slot {
    data.goal_sessions
        .0
        .get(&data.workspace.current.unwrap_or(0))
        .copied()
        .unwrap_or_default()
}
// Keep the last revision even when the user stops a goal, so stale clicks
// cannot replay after select/stop/select. A missing space has no live owner.
pub fn reconcile(data: &mut BrowserData) {
    let profile = std::rc::Rc::make_mut(&mut data.profile);
    profile.goal_sessions.0.retain(|space, slot| {
        if *space != 0 && profile.workspaces.get(*space).is_none() {
            return false;
        }
        if slot.goal.is_some_and(|id| {
            !profile
                .work_items
                .get(id)
                .is_some_and(|i| !i.done && matches!(i.data, WorkData::Task { .. }))
        }) {
            slot.goal = None;
            slot.revision = slot.revision.saturating_add(1).min(MAX);
        }
        true
    });
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Select {
        goal: u64,
        item_revision: u64,
        revision: u64,
    },
    Pause {
        goal: u64,
        item_revision: u64,
        revision: u64,
    },
    Link {
        goal: u64,
        item_revision: u64,
        revision: u64,
        tab: u64,
    },
    Unlink {
        goal: u64,
        item_revision: u64,
        revision: u64,
        tab: u64,
    },
}
#[derive(Debug, PartialEq, Eq)]
pub struct Refused;
#[derive(Clone, Copy, Debug)]
pub struct TabChange {
    pub id: u64,
    pub mark: Option<Mark>,
}

pub fn apply(
    data: &mut BrowserData,
    private: bool,
    edit: Edit,
) -> Result<Option<TabChange>, Refused> {
    use Edit::*;
    let (goal, item_rev, expected) = match edit {
        Select {
            goal,
            item_revision,
            revision,
        }
        | Pause {
            goal,
            item_revision,
            revision,
        }
        | Link {
            goal,
            item_revision,
            revision,
            ..
        }
        | Unlink {
            goal,
            item_revision,
            revision,
            ..
        } => (goal, item_revision, revision),
    };
    let space = data.workspace.current.unwrap_or(0);
    let prior = slot(data);
    if private
        || (space != 0 && data.workspaces.get(space).is_none())
        || prior.revision != expected
        || expected >= MAX
        || task(data, goal).is_none_or(|i| i.revision != item_rev)
    {
        return Err(Refused);
    }
    let mut change = None;
    let selected = match edit {
        Select { .. } if prior.goal != Some(goal) => Some(goal),
        Pause { .. } if prior.goal == Some(goal) => None,
        Link { tab, .. } | Unlink { tab, .. } if prior.goal == Some(goal) => {
            let t = data
                .tabs
                .get_mut(data.active)
                .filter(|t| t.id == tab && tab != 0 && tab < 1 << 52)
                .ok_or(Refused)?;
            let mark = Mark {
                workspace: space,
                goal,
            };
            match edit {
                // Replacing another task's mark is supported with an explicit UI label.
                Link { .. } if t.goal_mark != Some(mark) && eligible_tab(t) => {
                    t.goal_mark = Some(mark)
                }
                Unlink { .. } if t.goal_mark == Some(mark) => t.goal_mark = None,
                _ => return Err(Refused),
            }
            change = Some(TabChange {
                id: tab,
                mark: t.goal_mark,
            });
            Some(goal)
        }
        _ => return Err(Refused),
    };
    data.goal_sessions.0.insert(
        space,
        Slot {
            revision: expected + 1,
            goal: selected,
        },
    );
    Ok(change)
}

#[derive(Serialize)]
pub struct Summary<'a> {
    title: &'a str,
    checked: usize,
    total: usize,
    linked: usize,
    marked: bool,
}
fn eligible_tab(t: &Tab) -> bool {
    crate::storage::valid_web_url(&t.url) && crate::security::safe_top_level_navigation(&t.url)
}
pub fn active_mark(data: &BrowserData, private: bool) -> Option<Mark> {
    if private {
        None
    } else {
        selected(data)
    }
}
fn selected(data: &BrowserData) -> Option<Mark> {
    let goal = slot(data).goal?;
    task(data, goal)?;
    Some(Mark {
        workspace: data.workspace.current.unwrap_or(0),
        goal,
    })
}
fn marks<'a>(data: &'a BrowserData, mark: Mark) -> impl Iterator<Item = usize> + 'a {
    data.tabs
        .iter()
        .enumerate()
        .filter(move |(_, t)| t.goal_mark == Some(mark))
        .map(|(i, _)| i + 1)
}
pub fn summary(data: &BrowserData, private: bool) -> Option<Summary<'_>> {
    if private {
        return None;
    }
    let mark = selected(data)?;
    let WorkData::Task { title, checklist } = &task(data, mark.goal)?.data else {
        return None;
    };
    Some(Summary {
        title,
        checked: checklist.iter().filter(|s| s.checked).count(),
        total: checklist.len(),
        linked: marks(data, mark).count(),
        marked: data
            .tabs
            .get(data.active)
            .is_some_and(|t| t.goal_mark == Some(mark)),
    })
}
#[derive(Serialize)]
pub struct EditView {
    revision: u64,
    goal: Option<u64>,
    tab: Option<u64>,
    marked: bool,
    other: bool,
    linked: Vec<usize>,
}
pub fn edit_view(data: &BrowserData) -> EditView {
    let mark = selected(data);
    let t = data.tabs.get(data.active);
    let raw = t.and_then(|t| t.goal_mark);
    let marked = mark.is_some() && raw == mark;
    EditView {
        revision: slot(data).revision,
        goal: mark.map(|m| m.goal),
        tab: t.filter(|t| marked || eligible_tab(t)).map(|t: &Tab| t.id),
        marked,
        other: !marked
            && raw.is_some_and(|m| {
                m.workspace == data.workspace.current.unwrap_or(0) && task(data, m.goal).is_some()
            }),
        linked: mark.map(|m| marks(data, m).collect()).unwrap_or_default(),
    }
}
/// Existing local evidence only. Never copy its source URL, capture text, or note.
pub fn annotations(data: &BrowserData, space: u32) -> Vec<u64> {
    data.page_evidence
        .entries(space)
        .filter_map(|e| data.page_evidence.annotation(space, e.id()).map(|_| e.id()))
        .take(crate::page_evidence::MAX_ENTRIES)
        .collect()
}
