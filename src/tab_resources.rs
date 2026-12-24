use serde::{Deserialize, Serialize};

/// Manual is also the fallback for profiles that have never opted into auto release.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Automatic,
    Saver,
    Performance,
    #[default]
    #[serde(other)]
    Manual,
}

impl Mode {
    pub fn for_profile(mode: Option<Self>, auto_discard: bool) -> Self {
        mode.unwrap_or(if auto_discard {
            Self::Automatic
        } else {
            Self::Manual
        })
    }

    /// These are targets. Active and protected tabs may keep more views alive.
    pub fn target(self, legacy_budget: u8, visible: usize) -> Option<usize> {
        match self {
            Self::Automatic => Some(usize::from(legacy_budget).max(visible)),
            Self::Saver => Some(visible.max(2)),
            Self::Manual | Self::Performance => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundPolicy {
    Off,
    IdleSites,
    #[default]
    #[serde(other)]
    BrowserPages,
}

impl BackgroundPolicy {
    pub fn for_mode(self, mode: Mode) -> Self {
        if mode == Mode::Performance {
            Self::Off
        } else {
            self
        }
    }
}

/// Only redundant, history-free start pages are eligible for the default cache.
/// A renderer must still confirm it has no local state before it is dropped.
pub fn cacheable_home(tab: &crate::storage::Tab) -> bool {
    tab.url == crate::storage::NEW_TAB
        && tab.back.is_empty()
        && tab.forward.is_empty()
        && tab.scroll_position.is_none()
}

/// Keep the most recently used hidden home ready for an immediate switch.
/// Candidates are (last use, tab id). Never evict the spare after a failed probe.
pub fn redundant_home(
    homes: impl Iterator<Item = (u64, u64)>,
    checked: &std::collections::HashSet<u64>,
) -> Option<u64> {
    let mut newest = None;
    let mut oldest = None;
    for item in homes {
        newest = newest.max(Some(item));
        if !checked.contains(&item.1) && oldest.is_none_or(|other| item < other) {
            oldest = Some(item);
        }
    }
    oldest
        .filter(|&item| Some(item) != newest)
        .map(|(_, id)| id)
}

/// Script results contain only coordinates. Unknown, incomplete and modified
/// documents do not return a coordinate pair.
pub fn release_position(json: &str) -> Option<[i32; 2]> {
    if json.len() > 48 {
        return None;
    }
    serde_json::from_str(json).ok()
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct TabCounts {
    pub total: usize,
    pub visible: usize,
    pub background: usize,
    pub live: usize,
    pub pinned: usize,
    pub idle: usize,
    pub playing_audio: usize,
    pub downloading: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_the_newest_hidden_home_even_when_older_ones_have_drafts() {
        let mut checked = std::collections::HashSet::new();
        let homes = [(5, 17), (2, 7), (3, 8)];
        assert_eq!(redundant_home(homes.into_iter(), &checked), Some(7));
        checked.insert(7);
        assert_eq!(redundant_home(homes.into_iter(), &checked), Some(8));
        checked.insert(8);
        assert_eq!(redundant_home(homes.into_iter(), &checked), None);
        assert_eq!(redundant_home([(1, 1)].into_iter(), &checked), None);
    }

    #[test]
    fn cache_only_start_pages_without_navigation_history() {
        use crate::storage::{Tab, NEW_TAB};
        let mut tab = Tab::new();
        assert!(cacheable_home(&tab));
        tab.navigate("https://example.org/");
        assert!(!cacheable_home(&tab));
        assert!(tab.go_back());
        assert_eq!(tab.url, NEW_TAB);
        assert!(!cacheable_home(&tab));
        assert!(tab.go_forward());
        tab.navigate(NEW_TAB);
        assert!(!cacheable_home(&tab));
    }

    #[test]
    fn legacy_budget_and_explicit_modes_coexist() {
        assert_eq!(Mode::for_profile(None, false), Mode::Manual);
        assert_eq!(Mode::for_profile(None, true).target(5, 1), Some(5));
        assert_eq!(Mode::for_profile(None, true).target(1, 2), Some(2));
        assert_eq!(
            Mode::for_profile(Some(Mode::Performance), true).target(1, 1),
            None
        );
        assert_eq!(Mode::Saver.target(5, 1), Some(2));
        assert_eq!(Mode::Manual.target(1, 1), None);
    }

    #[test]
    fn only_bounded_numeric_positions_can_authorize_release() {
        assert_eq!(release_position("[0,240]"), Some([0, 240]));
        assert_eq!(release_position("null"), None);
        assert_eq!(release_position("[0,2147483648]"), None);
        assert_eq!(release_position(r#"{"x":0,"y":240}"#), None);
        assert_eq!(release_position(&" ".repeat(50)), None);
    }
}
