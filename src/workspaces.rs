//! Workspace metadata and tab sessions within a single browser profile.

use std::{collections::HashSet, rc::Rc};

use serde::{Deserialize, Serialize};

use crate::{
    home::Dashboard, split_view::SplitView, storage::Tab, tab_groups::TabGroups,
    window_session::clean_tabs,
};

const MAX_WORKSPACES: usize = 12;
pub type Id = u32;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TabSession {
    pub tabs: Vec<Tab>,
    pub tab_groups: TabGroups,
    pub split: Option<SplitView>,
    pub active: usize,
}

impl TabSession {
    pub fn clean(&mut self) {
        validate_tabs(
            &mut self.tabs,
            &mut self.active,
            &mut self.tab_groups,
            &mut self.split,
        );
    }

    pub fn assign_ids(&mut self, next: &mut u64) {
        // An unattached session can contain IDs that another space in this window
        // already uses. Reassign them without breaking saved Split View references.
        let layout = self.split;
        for tab in &mut self.tabs {
            if let Some(split) = &mut self.split {
                if let Some(pane) = layout.and_then(|layout| layout.pane(tab.id)) {
                    split.panes[pane.index()] = *next;
                }
            }
            tab.id = *next;
            *next += 1;
        }
    }
}

pub(crate) fn validate_tabs(
    tabs: &mut Vec<Tab>,
    active: &mut usize,
    groups: &mut TabGroups,
    split: &mut Option<SplitView>,
) {
    let stable = clean_tabs(tabs, active);
    groups.clean(tabs, active);
    *split = split
        .filter(|value| value.panes.iter().all(|id| stable.contains(id)))
        .and_then(|value| value.validate(tabs, active));
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowWorkspaces {
    pub current: Option<Id>,
    pub ordinary: Option<TabSession>,
}

impl WindowWorkspaces {
    pub fn clean(&mut self, catalog: &Catalog, active: &mut HashSet<Id>) {
        self.current = self
            .current
            .filter(|id| catalog.get(*id).is_some() && active.insert(*id));
        if let Some(session) = &mut self.ordinary {
            session.clean();
        }
    }

    pub(crate) fn clear_navigation_history(&mut self) {
        if let Some(session) = &mut self.ordinary {
            crate::storage::clear_tab_history(&mut session.tabs);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.current.is_none() && self.ordinary.is_none()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Display {
    pub accent: Option<u32>,
    pub compact_tabs: Option<bool>,
}

impl Display {
    fn validated(mut self) -> Self {
        self.accent = self.accent.filter(|value| *value <= 0xffffff);
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub display: Display,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<Rc<Dashboard>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Rc<TabSession>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Catalog(Vec<Workspace>);

impl Catalog {
    pub fn items(&self) -> &[Workspace] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, id: Id) -> Option<&Workspace> {
        self.0.iter().find(|item| item.id == id)
    }

    pub fn get_mut(&mut self, id: Id) -> Option<&mut Workspace> {
        self.0.iter_mut().find(|item| item.id == id)
    }

    pub fn update(&mut self, id: Id, name: &str, display: Display) -> bool {
        let Some(name) = self.available_name(Some(id), name) else {
            return false;
        };
        let Some(workspace) = self.get_mut(id) else {
            return false;
        };
        workspace.name = name.into();
        workspace.display = display.validated();
        true
    }

    fn available_name<'a>(&self, excluded: Option<Id>, name: &'a str) -> Option<&'a str> {
        let name = valid_name(name)?;
        let key = name.to_lowercase();
        (!self
            .0
            .iter()
            .any(|item| Some(item.id) != excluded && item.name.to_lowercase() == key))
        .then_some(name)
    }

    pub(crate) fn clear_navigation_history(&mut self) {
        for workspace in &mut self.0 {
            if let Some(session) = &mut workspace.session {
                crate::storage::clear_tab_history(&mut Rc::make_mut(session).tabs);
            }
        }
    }

    pub fn clean(&mut self) {
        let mut ids = HashSet::new();
        self.0.retain_mut(|item| {
            let Some(name) = valid_name(&item.name) else {
                return false;
            };
            if !(1..=MAX_WORKSPACES as Id).contains(&item.id) || !ids.insert(item.id) {
                return false;
            }
            item.name = name.into();
            item.display = std::mem::take(&mut item.display).validated();
            if item.home.as_ref().is_some_and(|home| !home.valid()) {
                item.home = None;
            }
            if let Some(session) = &mut item.session {
                Rc::make_mut(session).clean();
            }
            true
        });
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum CreateError {
    InvalidName,
    NoFreeSlot,
}

impl crate::storage::ProfileData {
    pub fn create_workspace(&mut self, name: &str) -> Result<Id, CreateError> {
        let name = self
            .workspaces
            .available_name(None, name)
            .ok_or(CreateError::InvalidName)?;
        // A recovered profile can keep valid checkpoints for a missing workspace.
        // Leave those records intact; their IDs are not available for new owners.
        let id = (1..=MAX_WORKSPACES as Id)
            .find(|id| {
                self.workspaces.get(*id).is_none()
                    && !self
                        .task_checkpoints
                        .entries()
                        .iter()
                        .any(|c| c.workspace == Some(*id))
            })
            .ok_or(CreateError::NoFreeSlot)?;
        self.workspaces.0.push(Workspace {
            id,
            name: name.into(),
            display: Display::default(),
            home: None,
            session: None,
        });
        Ok(id)
    }
}

fn valid_name(name: &str) -> Option<&str> {
    let value = name.trim();
    (!value.is_empty() && value.chars().count() <= 48 && !value.chars().any(char::is_control))
        .then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{split_view::Pane, storage::BrowserData};

    fn checkpoint(data: &mut BrowserData, workspace: Option<Id>) {
        use crate::task_checkpoint::CheckpointSource;
        let session = TabSession {
            tabs: vec![Tab::new()],
            ..Default::default()
        };
        let source = CheckpointSource::from(&session);
        let source = workspace.map_or(source, |id| source.in_workspace(id));
        data.task_checkpoints
            .save(source, "fixture", "keep", 1)
            .unwrap();
    }

    #[test]
    fn recovered_checkpoint_owners_remain_reserved_across_restart_without_rewriting_data() {
        let mut data = BrowserData::default();
        let kept = data.create_workspace("Kept").unwrap();
        let missing = data.create_workspace("Invalid after recovery").unwrap();
        for owner in [None, Some(0), Some(kept), Some(missing)] {
            checkpoint(&mut data, owner);
        }
        let a = data
            .history_tree
            .record(None, "https://a.test/", "A", 1)
            .unwrap();
        data.history_tree
            .record(Some(a), "https://b.test/", "B", 2)
            .unwrap();
        let mut wire = serde_json::to_value(&data).unwrap();
        wire["workspaces"][1]["name"] = "".into();
        let dir = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("fixture.json");
        std::fs::write(&path, serde_json::to_vec(&wire).unwrap()).unwrap();
        let mut recovered = BrowserData::load(&path).unwrap();
        assert!(recovered.workspaces.get(missing).is_none());
        assert_eq!(recovered.create_workspace("New"), Ok(3));
        recovered.save(&path).unwrap();
        let mut restarted = BrowserData::load(&path).unwrap();
        assert_eq!(restarted.create_workspace("Next"), Ok(4));
        let after = serde_json::to_value(&restarted).unwrap();
        for field in ["task_checkpoints", "history_tree"] {
            assert_eq!(after[field], wire[field], "{field}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn no_workspace_is_allocated_if_all_named_slots_have_checkpoint_owners() {
        let mut data = BrowserData::default();
        for owner in 1..=MAX_WORKSPACES as Id {
            checkpoint(&mut data, Some(owner));
        }
        let before = serde_json::to_value(&data).unwrap();
        assert_eq!(data.create_workspace("New"), Err(CreateError::NoFreeSlot));
        assert_eq!(serde_json::to_value(&data).unwrap(), before);
    }

    #[test]
    fn validates_named_spaces_and_keeps_them_profile_local() {
        let mut first = BrowserData::default();
        let mut second = BrowserData::default();
        let id = first.create_workspace("  Work ").unwrap();
        assert_eq!(
            first.create_workspace("work"),
            Err(CreateError::InvalidName)
        );
        assert_eq!(
            first.create_workspace("bad\nname"),
            Err(CreateError::InvalidName)
        );
        assert!(first.workspaces.update(
            id,
            "Projects",
            Display {
                accent: Some(0xff0000),
                compact_tabs: Some(true)
            }
        ));
        assert_eq!(second.create_workspace("Work"), Ok(id));
        assert_eq!(first.workspaces.get(id).unwrap().name, "Projects");
        assert_eq!(second.workspaces.get(id).unwrap().name, "Work");
    }

    #[test]
    fn two_windows_restore_separate_workspaces_and_startup_keeps_named_sessions() {
        let mut data = BrowserData::default();
        let work = data.create_workspace("Work").unwrap();
        let study = data.create_workspace("Study").unwrap();
        data.tabs = vec![Tab::web("https://work.example/")];
        data.workspace.current = Some(work);
        data.workspace.ordinary = Some(TabSession {
            tabs: vec![Tab::web("https://ordinary.example/")],
            ..Default::default()
        });
        data.additional_windows
            .push(crate::window_session::WindowSession {
                tabs: vec![Tab::web("https://study.example/")],
                workspace: WindowWorkspaces {
                    current: Some(study),
                    ordinary: None,
                },
                ..Default::default()
            });
        let saved = serde_json::to_vec(&data).unwrap();
        let mut restored = serde_json::from_slice::<BrowserData>(&saved)
            .unwrap()
            .clean();
        assert_eq!(restored.workspace.current, Some(work));
        assert_eq!(
            restored.additional_windows[0].workspace.current,
            Some(study)
        );
        assert_eq!(
            restored.workspace.ordinary.as_ref().unwrap().tabs[0].url,
            "https://ordinary.example/"
        );
        restored.browser_settings.startup = crate::storage::Startup::NewTab;
        restored.apply_startup(false);
        assert_eq!(restored.tabs[0].url, crate::storage::NEW_TAB);
        assert_eq!(
            restored
                .workspaces
                .get(work)
                .unwrap()
                .session
                .as_ref()
                .unwrap()
                .tabs[0]
                .url,
            "https://work.example/"
        );
        assert_eq!(
            restored
                .workspaces
                .get(study)
                .unwrap()
                .session
                .as_ref()
                .unwrap()
                .tabs[0]
                .url,
            "https://study.example/"
        );
    }

    #[test]
    fn cleaning_must_not_rebind_split_to_repaired_unrelated_ids() {
        let data = serde_json::from_str::<BrowserData>(
            r#"{
                "tabs":[{"id":1,"url":"javascript:bad","title":"Removed invalid page"},
                        {"id":2,"url":"https://peer.example/","title":"Peer"},
                        {"url":"https://legacy.example/","title":"Legacy page"}],
                "active":1,
                "split":{"panes":[1,2],"percent":50,"focus":"first"}
            }"#,
        )
        .unwrap()
        .clean();
        assert_eq!(data.tabs.len(), 2);
        assert_eq!(data.tabs[0].id, 2);
        assert_eq!(data.tabs[1].id, 1);
        assert!(
            data.split.is_none(),
            "The old pane must not be assigned to the unrelated legacy page"
        );
        assert_eq!(data.tabs[data.active].url, "https://peer.example/");
    }

    #[test]
    fn discarded_duplicate_ids_invalidate_only_ambiguous_panes() {
        let data = serde_json::from_str::<BrowserData>(
            r#"{
                "tabs":[{"id":7,"url":"javascript:bad","title":"Removed"},
                        {"id":7,"url":"https://survivor.example/","title":"Survivor"},
                        {"id":8,"url":"https://peer.example/","title":"Peer"}],
                "active":2,
                "split":{"panes":[7,8],"percent":60,"focus":"first"}
            }"#,
        )
        .unwrap()
        .clean();
        assert_eq!(data.tabs.len(), 2);
        assert!(
            data.split.is_none(),
            "An ID was ambiguous before filtering invalid URLs"
        );
        assert_eq!(data.tabs[data.active].id, 8);

        let mut tabs = (1..=crate::storage::MAX_TABS as u64)
            .map(|id| {
                let mut tab = Tab::web(&format!("https://tabs.example/{id}"));
                tab.id = id;
                tab
            })
            .collect::<Vec<_>>();
        let mut duplicate = Tab::web("https://truncated.example/");
        duplicate.id = 1;
        tabs.push(duplicate);
        let data = BrowserData {
            tabs,
            active: 1,
            split: Some(SplitView::new(1, 2)),
            ..BrowserData::default()
        }
        .clean();
        assert_eq!(data.tabs.len(), crate::storage::MAX_TABS);
        assert!(
            data.split.is_none(),
            "An ID was ambiguous before truncating the session"
        );
        assert_eq!(data.tabs[data.active].id, 2);

        let mut unrelated = serde_json::from_str::<TabSession>(
            r#"{
                "tabs":[{"id":1,"url":"https://first.example/","title":"First"},
                        {"id":2,"url":"https://second.example/","title":"Second"},
                        {"id":7,"url":"https://third.example/","title":"Third"},
                        {"id":7,"url":"https://fourth.example/","title":"Fourth"}],
                "split":{"panes":[1,2],"percent":60,"focus":"second"}
            }"#,
        )
        .unwrap();
        unrelated.clean();
        assert_eq!(unrelated.tabs.len(), 4);
        assert_eq!(unrelated.split.unwrap().panes, [1, 2]);
        assert_eq!(unrelated.tabs[unrelated.active].id, 2);
    }

    #[test]
    fn detached_session_drops_ambiguous_split_but_keeps_tabs_and_selection() {
        let mut session = serde_json::from_str::<TabSession>(
            r#"{
                "tabs":[{"id":7,"url":"https://first.example/","title":"First"},
                        {"id":7,"url":"https://selected.example/","title":"Selected"},
                        {"id":8,"url":"https://peer.example/","title":"Peer"}],
                "active":1,
                "split":{"panes":[7,8],"percent":60,"focus":"first"}
            }"#,
        )
        .unwrap();
        session.clean();
        assert_eq!(session.tabs.len(), 3);
        assert_eq!(session.tabs[0].id, 7);
        assert_ne!(session.tabs[1].id, 7);
        assert_eq!(session.tabs[2].id, 8);
        assert!(session.split.is_none());
        assert_eq!(
            session.tabs[session.active].url,
            "https://selected.example/"
        );
    }

    #[test]
    fn migrates_regular_tabs_and_preserves_split_on_attachment() {
        let mut data: BrowserData = serde_json::from_str(
            r#"{"tabs":[{"id":1,"url":"https://old.example/","title":"Old site"}],"active":0}"#,
        )
        .unwrap();
        data = data.clean();
        assert!(data.workspaces.is_empty());
        assert_eq!(data.tabs[0].url, "https://old.example/");
        let mut session = TabSession {
            tabs: vec![
                Tab::web("https://one.example/"),
                Tab::web("https://two.example/"),
            ],
            ..Default::default()
        };
        session.clean();
        session.split = Some(SplitView::new(session.tabs[0].id, session.tabs[1].id));
        session.split.as_mut().unwrap().focus = Pane::Second;
        session.assign_ids(&mut 40);
        session.clean();
        assert_eq!(session.split.unwrap().panes, [40, 41]);
        assert_eq!(session.active, 1);
        assert_eq!(session.tabs[1].url, "https://two.example/");
    }
}
