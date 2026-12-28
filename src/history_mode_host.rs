//! A History view choice belongs to this delivered service document, not to
//! the toolbar, an arbitrary page, or the previously active workspace.
use super::{window_snapshot, Browser};
use literust_browser::{
    storage::{HistoryViewMode, HistoryViewStore, PendingHistoryClear, HISTORY},
    window_session::WindowSession,
    workspaces,
};
use std::{collections::VecDeque, path::Path};
use tao::window::WindowId;

#[derive(Debug, Copy, Clone)]
pub(super) struct Request {
    pub tab_id: u64,
    pub generation: u64,
    pub workspace: workspaces::Id,
    pub navigation_serial: u64,
    pub token: u64,
    pub mode: HistoryViewMode,
}

impl Request {
    fn owned(self, browser: &Browser) -> bool {
        if browser.workspace_id() != self.workspace
            || browser.active_id() != self.tab_id
            || browser.current_url() != HISTORY
        {
            return false;
        }
        let Some(page) = browser.pages.get(&self.tab_id) else {
            return false;
        };
        page.generation == self.generation
            && page.workspace == self.workspace
            && page.navigation_serial.get() == self.navigation_serial
            && page.allow_internal_navigation.get()
            && page.history_shell.get() == Some(self.token)
            && page.history_shell_delivered.get() == Some(self.token)
            && {
                #[cfg(windows)]
                {
                    page.view
                        .url()
                        .is_ok_and(|url| super::history_runtime::html_url(&url))
                }
                #[cfg(not(windows))]
                {
                    true
                }
            }
    }
}

pub(super) fn process(
    windows: &mut [Browser],
    index: usize,
    focused: WindowId,
    pending: &VecDeque<WindowSession>,
    clear: &PendingHistoryClear,
    path: Option<&Path>,
) {
    let Some(request) = windows[index].history_mode_request.take() else {
        return;
    };
    if !request.owned(&windows[index]) || request.mode == windows[index].data.history_view_mode {
        return;
    }
    let private = windows[index].private_mode;
    // Processes are single-scope. Never serialize a mixed window list if that
    // architecture changes; normal and private snapshots must remain separate.
    if windows.iter().any(|w| w.private_mode != private) {
        return;
    }
    let first = windows
        .iter()
        .position(|w| w.window.id() == focused)
        .unwrap_or(index);
    let mut snapshot = window_snapshot(windows, first, pending);
    if !request.owned(&windows[index]) {
        return;
    }
    // A private process starts with a separate empty profile and has no file.
    let result = if private {
        snapshot.commit_history_view(request.mode, HistoryViewStore::PrivateSession)
    } else if let Some(path) = path {
        snapshot.commit_history_view(request.mode, HistoryViewStore::Profile { clear, path })
    } else {
        Err(std::io::Error::other("missing profile"))
    };
    if result.is_ok() {
        for peer in windows {
            peer.use_shared_profile(snapshot.profile.clone());
        }
    } else {
        windows[index].notice(windows[index].ui_language.pick(
            "Вид переключён только для этой страницы. Не удалось сохранить выбор в профиле.",
            "View changed for this page only. The preference could not be saved to the profile.",
        ));
    }
}
