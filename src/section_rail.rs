//! Opt-in section steps in the trusted Split toolbar. Page scrolling never
//! drives this control. No stored contents, queue, replay, or periodic poll.
use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Previous,
    Next,
}

impl Direction {
    pub fn adjacent(self, current: usize, len: usize) -> Option<usize> {
        let index = match self {
            Self::Previous => current.checked_sub(1)?,
            Self::Next => current.checked_add(1)?,
        };
        (current < len && index < len).then_some(index)
    }
}
#[derive(Default)]
pub struct Gate {
    pub enabled: bool,
    last: Option<Instant>,
}
impl Gate {
    pub fn admit(&mut self, at: Instant) -> bool {
        if !self.enabled
            || self
                .last
                .is_some_and(|last| at.saturating_duration_since(last) < Duration::from_millis(300))
        {
            return false;
        }
        self.last = Some(at);
        true
    }
}
#[derive(Debug, Default, Copy, Clone, Eq, PartialEq)]
pub enum Progress {
    #[default]
    Idle,
    SourceDispatched,
    SourceConfirmed,
    TargetDispatched,
    TargetRefused,
    Complete,
}
impl Progress {
    pub fn interrupted(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Idle|Self::Complete=>None,
            Self::SourceDispatched=>Some(("Результат перехода в первой панели не подтверждён. Проверьте обе панели.", "The first pane’s move wasn't confirmed. Check both panes.")),
            Self::SourceConfirmed=>Some(("Только исходная панель подтвердила переход. Вторая команда не отправлена.", "Only the source pane confirmed the move. The other pane was not sent a move.")),
            Self::TargetRefused=>Some(("Исходная панель подтвердила переход. Вторая панель отклонила его.", "The source pane confirmed the move. The other pane refused it.")),
            Self::TargetDispatched=>Some(("Исходная панель подтвердила переход, результат второй неизвестен. Проверьте обе панели.", "The source pane confirmed the move; the other pane’s result is unknown. Check both panes.")),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_neighbour_or_no_step() {
        assert_eq!(Direction::Previous.adjacent(1, 3), Some(0));
        assert_eq!(Direction::Next.adjacent(1, 3), Some(2));
        assert_eq!(Direction::Previous.adjacent(0, 3), None);
        assert_eq!(Direction::Next.adjacent(2, 3), None);
        assert_eq!(Direction::Previous.adjacent(3, 3), None);
    }
    #[test]
    fn dispatch_without_reply_never_claims_both_moved() {
        for phase in [
            Progress::SourceDispatched,
            Progress::SourceConfirmed,
            Progress::TargetDispatched,
        ] {
            assert!(phase.interrupted().is_some());
        }
        assert!(Progress::Complete.interrupted().is_none());
    }
}
