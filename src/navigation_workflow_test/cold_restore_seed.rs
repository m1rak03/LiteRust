//! Fixture-only, valid saved metadata. Never uses a real profile or a web URL.
use super::cold_restore_contract::{ACTIVE_ID, PARKED_ID, PARKED_WORKSPACE, PEER_ID, PIN_IDS};
use literust_browser::{
    home::Dashboard,
    split_view::{Pane, SplitView},
    storage::{BrowserData, Language, Startup, Tab, MAX_TABS, NEW_TAB},
    tab_groups::Color,
    tab_resources::{BackgroundPolicy, Mode},
    workspaces::TabSession,
};
use std::rc::Rc;

fn local_tab(id: u64) -> Tab {
    Tab { id, ..Tab::new() }
}

pub(super) fn seed(data: &mut BrowserData) {
    data.account_prompt_seen = true;
    data.account_prompt_always = false;
    data.browser_settings.language = Language::En;
    data.browser_settings.startup = Startup::Restore;
    data.browser_settings.background_links = false;
    data.online_suggestions = false;
    // Explicit empty Dashboard prevents fallback to Google/YouTube and their
    // lazy favicons. This is not a change to the normal Home defaults.
    data.home = Some(Dashboard::default());
    data.resource_mode = Some(Mode::Manual);
    data.auto_discard = false;
    data.background_policy = BackgroundPolicy::Off;
    data.tabs = (1..=24).map(local_tab).collect();
    data.active = 23;
    assert!(data.tab_groups.create(
        &mut data.tabs,
        &mut data.active,
        &PIN_IDS,
        "Fixture pinned",
        Color::Blue,
    ));
    let id = data.tab_groups.entries()[0].id;
    data.tab_groups
        .toggle_pin(&mut data.tabs, &mut data.active, id);
    let mut split = SplitView::new(PEER_ID, ACTIVE_ID);
    split.focus = Pane::Second;
    data.split = Some(split);
    let parked = data
        .create_workspace("Fixture parked")
        .expect("fixture workspace");
    assert_eq!(parked, PARKED_WORKSPACE);
    data.workspaces
        .get_mut(parked)
        .expect("fixture workspace")
        .session = Some(Rc::new(TabSession {
        tabs: vec![local_tab(PARKED_ID)],
        ..Default::default()
    }));
}

pub(super) fn metadata_matches(data: &BrowserData) -> bool {
    let [group] = data.tab_groups.entries() else {
        return false;
    };
    let Some(parked) = data.workspaces.get(PARKED_WORKSPACE) else {
        return false;
    };
    let Some(session) = parked.session.as_deref() else {
        return false;
    };
    MAX_TABS == 24
        && data.tabs.len() == 24
        && (1..=24).all(|id| data.tabs.iter().filter(|tab| tab.id == id).count() == 1)
        && data.tabs.iter().all(|tab| {
            tab.url == NEW_TAB
                && tab.group == PIN_IDS.contains(&tab.id).then_some(group.id)
                && tab.back.is_empty()
                && tab.forward.is_empty()
        })
        && group.pinned
        && !group.collapsed
        && data
            .tabs
            .get(data.active)
            .is_some_and(|t| t.id == ACTIVE_ID)
        && data
            .split
            .is_some_and(|split| split.panes == [PEER_ID, ACTIVE_ID] && split.focus == Pane::Second)
        && data.workspace.current.is_none()
        && data.workspace.ordinary.is_none()
        && data.workspaces.items().len() == 1
        && parked.home.is_none()
        && session.tabs.len() == 1
        && session.tabs[0].id == PARKED_ID
        && session.tabs[0].url == NEW_TAB
        && session.active == 0
        && session.split.is_none()
        && data.additional_windows.is_empty()
        && data.browser_settings.startup == Startup::Restore
        && data.browser_settings.home_url.is_empty()
        && !data.online_suggestions
        && data
            .active_home()
            .is_some_and(|home| home.valid() && home.tiles.is_empty())
        && data.background.is_empty()
        && data.custom_icons.is_empty()
        && data.bookmarks.is_empty()
        && data.resource_mode == Some(Mode::Manual)
        && !data.auto_discard
        && data.background_policy == BackgroundPolicy::Off
}
