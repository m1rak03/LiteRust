//! Standalone probe's admission oracle, never used by the browser.
#[derive(Clone, Copy, Debug)]
pub struct Native {
    pub owner: bool,
    pub focus: Option<usize>,
    pub hit: Option<usize>,
    pub modified: bool,
    pub lines: f32,
}

pub fn admit(n: Native) -> Option<(usize, i32)> {
    let i = n.focus?;
    (n.owner
        && i < 2
        && n.hit == Some(i)
        && !n.modified
        && n.lines.is_finite()
        && n.lines.abs() > 0.0
        && n.lines.abs() <= 8.0)
        .then_some((i, if n.lines < 0.0 { 1 } else { -1 }))
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub trusted: u32,
    pub rejected: u32,
    pub y: i32,
    pub direction: i32,
}

pub fn unchanged(before: &[Sample; 2], after: &[Sample; 2]) -> bool {
    before == after
}

pub fn exact_match(before: &[Sample; 2], after: &[Sample; 2], claim: (usize, i32)) -> bool {
    let (i, direction) = claim;
    if i >= 2 || !matches!(direction, -1 | 1) {
        return false;
    }
    let old = before[i];
    let new = after[i];
    before[1 - i] == after[1 - i]
        && old.trusted.checked_add(1) == Some(new.trusted)
        && old.rejected == new.rejected
        && new.direction == direction
        && (i64::from(new.y) - i64::from(old.y)).signum() == i64::from(direction)
}
