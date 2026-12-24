//! Window-local selection and geometry for two existing tab WebViews.
use crate::{
    layout::Bounds,
    storage::{self, Tab},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pane {
    #[default]
    First,
    Second,
}

impl Pane {
    pub const BOTH: [Self; 2] = [Self::First, Self::Second];

    pub fn index(self) -> usize {
        usize::from(self == Self::Second)
    }

    pub fn other(self) -> Self {
        match self {
            Self::First => Self::Second,
            Self::Second => Self::First,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitView {
    pub panes: [u64; 2],
    #[serde(default)]
    pub axis: Axis,
    pub percent: u8,
    #[serde(default)]
    pub focus: Pane,
}

impl SplitView {
    pub fn new(first: u64, second: u64) -> Self {
        Self {
            panes: [first, second],
            axis: Axis::Horizontal,
            percent: 50,
            focus: Pane::First,
        }
    }

    /// Service panels use the toolbar controller, not an independent page WebView.
    pub fn supports_tab(tab: &Tab) -> bool {
        storage::service_panel(&tab.url).is_none()
    }

    fn valid_panes(self, tabs: &[Tab]) -> bool {
        self.panes[0] != self.panes[1]
            && self.panes.iter().all(|id| {
                tabs.iter()
                    .any(|tab| tab.id == *id && Self::supports_tab(tab))
            })
    }

    pub fn validate(mut self, tabs: &[Tab], active: &mut usize) -> Option<Self> {
        if !self.valid_panes(tabs) {
            return None;
        }
        self.resize(self.percent);
        *active = tabs.iter().position(|tab| tab.id == self.tab(self.focus))?;
        Some(self)
    }

    /// Selecting a standalone service tab exits Split View instead of assigning
    /// it a blank pane. Normal tab selection still replaces the focused pane.
    pub fn with_selection(mut self, tabs: &[Tab], tab: u64) -> Option<Self> {
        self.select(tab);
        self.valid_panes(tabs).then_some(self)
    }

    /// An incompatible or duplicate pane choice must not mutate the layout.
    pub fn choose(&mut self, tabs: &[Tab], pane: Pane, tab: u64) -> Option<usize> {
        if self.tab(pane.other()) == tab {
            return None;
        }
        let index = tabs
            .iter()
            .position(|item| item.id == tab && Self::supports_tab(item))?;
        let mut next = *self;
        next.focus = pane;
        *self = next.with_selection(tabs, tab)?;
        Some(index)
    }

    pub fn tab(self, pane: Pane) -> u64 {
        self.panes[pane.index()]
    }

    pub fn pane(self, tab: u64) -> Option<Pane> {
        Pane::BOTH.into_iter().find(|pane| self.tab(*pane) == tab)
    }

    pub fn select(&mut self, tab: u64) {
        if let Some(pane) = self.pane(tab) {
            self.focus = pane;
        } else {
            self.panes[self.focus.index()] = tab;
        }
    }

    pub fn swap(&mut self) {
        self.panes.swap(0, 1);
        self.focus = self.focus.other();
    }

    pub fn resize(&mut self, percent: u8) {
        self.percent = percent.clamp(25, 75);
    }

    pub fn bounds(self, bounds: Bounds, pane: Pane) -> Bounds {
        let length = match self.axis {
            Axis::Horizontal => bounds.width,
            Axis::Vertical => bounds.height,
        };
        let gap = (length / 12.0).min(5.0);
        let available = (length - gap).max(1.0);
        let first = available * f64::from(self.percent) / 100.0;
        let (start, size) = match pane {
            Pane::First => (0.0, first),
            Pane::Second => (first + gap, available - first),
        };
        match self.axis {
            Axis::Horizontal => Bounds {
                x: bounds.x + start,
                width: size,
                ..bounds
            },
            Axis::Vertical => Bounds {
                y: bounds.y + start,
                height: size,
                ..bounds
            },
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    Open { tab: u64 },
    Focus { pane: Pane },
    Choose { pane: Pane, tab: u64 },
    Navigate { pane: Pane, value: String },
    Axis { axis: Axis },
    Resize { percent: u8 },
    Swap,
    Close { pane: Pane },
    Exit,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout::physical_axis, storage::BrowserData};

    #[test]
    fn split_keeps_tab_ids_on_restore_and_rejects_missing_panes() {
        let data: BrowserData = serde_json::from_str(
            r#"{
          "tabs":[{"id":89,"url":"https://one.example/","title":"One"},
                  {"id":64,"url":"https://two.example/","title":"Two"}],
          "split":{"panes":[89,64],"axis":"vertical","percent":90,"focus":"second"}
        }"#,
        )
        .unwrap();
        let mut data = data.clean();
        let split = data.split.unwrap();
        assert_eq!(split.percent, 75);
        assert_eq!(split.axis, Axis::Vertical);
        assert_eq!(data.tabs[data.active].id, 64);
        data.tabs.pop();
        assert!(data.clean().split.is_none());
    }

    #[test]
    fn restored_split_rejects_service_panels_without_webviews() {
        let data = serde_json::from_str::<BrowserData>(
            r#"{
               "tabs":[{"id":1,"url":"literust://settings","title":"Settings"},
                       {"id":2,"url":"https://page.example/","title":"Page"}],
               "active":1,
               "split":{"panes":[1,2],"percent":50,"focus":"second"}
            }"#,
        )
        .unwrap()
        .clean();
        assert_eq!(data.tabs.len(), 2);
        assert!(
            data.split.is_none(),
            "A service panel has no independent page WebView"
        );
        assert_eq!(data.tabs[data.active].id, 2);
    }

    #[test]
    fn selecting_service_exits_split_and_incompatible_choices_leave_it_unchanged() {
        let mut data = BrowserData {
            tabs: vec![
                Tab::web("https://one.example/"),
                Tab::web("https://two.example/"),
                Tab::internal(storage::SETTINGS),
                Tab::internal(storage::HISTORY),
                Tab::new(),
            ],
            ..BrowserData::default()
        }
        .clean();
        let ids = data.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>();
        let mut split = SplitView::new(ids[0], ids[1]);
        let original = split;
        assert!(split.choose(&data.tabs, Pane::Second, ids[2]).is_none());
        assert!(split.choose(&data.tabs, Pane::Second, ids[0]).is_none());
        assert_eq!(split, original);
        assert!(split.with_selection(&data.tabs, ids[2]).is_none());
        // HISTORY is a page WebView, unlike the service-panel managers.
        assert_eq!(split.choose(&data.tabs, Pane::Second, ids[3]), Some(3));
        assert_eq!(split.panes, [ids[0], ids[3]]);
        assert_eq!(split.focus, Pane::Second);
        let home = split.with_selection(&data.tabs, ids[4]).unwrap();
        assert_eq!(home.panes, [ids[0], ids[4]]);
        // Navigating the active page back/forward to a service panel also exits.
        data.tabs[3] = Tab::internal(storage::DOWNLOADS);
        data.tabs[3].id = ids[3];
        assert!(split.with_selection(&data.tabs, ids[3]).is_none());
    }

    #[test]
    fn physical_rectangles_share_the_available_width_or_height_at_fractional_dpi() {
        let area = Bounds {
            x: 46.0,
            y: 148.0,
            width: 849.5,
            height: 426.25,
        };
        let mut split = SplitView::new(1, 2);
        split.resize(33);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            split.axis = axis;
            let first = split.bounds(area, Pane::First);
            let second = split.bounds(area, Pane::Second);
            let (full, a, b) = match axis {
                Axis::Horizontal => (
                    (area.x, area.width),
                    (first.x, first.width),
                    (second.x, second.width),
                ),
                Axis::Vertical => (
                    (area.y, area.height),
                    (first.y, first.height),
                    (second.y, second.height),
                ),
            };
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                let (full_start, full_size) = physical_axis(full.0, full.1, scale);
                let (first_start, first_size) = physical_axis(a.0, a.1, scale);
                let (second_start, second_size) = physical_axis(b.0, b.1, scale);
                assert_eq!(first_start, full_start);
                assert!(first_start + (first_size as i32) < second_start);
                assert_eq!(
                    second_start + second_size as i32,
                    full_start + full_size as i32
                );
            }
        }
        split.swap();
        assert_eq!(split.focus, Pane::Second);
        assert_eq!(split.tab(split.focus), 1);
    }
}
