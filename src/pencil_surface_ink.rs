//! The bounded, per-surface transient ink model used by the native child and
//! its portable tests. No DOM, input hooks, persistence or source identity.
use crate::pencil_drawing::{Color, Point, Width, MAX_POINTS, MAX_STROKES, MAX_STROKE_POINTS};

#[derive(Clone, Copy)]
pub struct Style {
    pub color: Color,
    pub width: Width,
}
#[derive(Clone)]
pub struct CapturedStroke {
    style: Style,
    points: Vec<Point>,
}
impl CapturedStroke {
    pub fn style(&self) -> Style {
        self.style
    }
    pub fn points(&self) -> &[Point] {
        &self.points
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Draw,
    Passive,
    Revoked,
}
pub struct Ink {
    phase: Phase,
    style: Style,
    paths: Vec<CapturedStroke>,
    pending: Option<CapturedStroke>,
    total: usize,
}
impl Ink {
    pub fn new(style: Style) -> Self {
        Self {
            phase: Phase::Draw,
            style,
            paths: Vec::new(),
            pending: None,
            total: 0,
        }
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn paths(&self) -> &[CapturedStroke] {
        &self.paths
    }
    pub fn pending(&self) -> Option<&CapturedStroke> {
        self.pending.as_ref()
    }
    pub fn set_style(&mut self, style: Style) -> bool {
        if self.phase != Phase::Draw || self.pending.is_some() {
            return false;
        }
        self.style = style;
        true
    }
    pub fn begin(&mut self, point: Point) -> bool {
        if self.phase != Phase::Draw
            || self.pending.is_some()
            || self.paths.len() >= MAX_STROKES
            || self.total + 2 > MAX_POINTS
        {
            return false;
        }
        self.pending = Some(CapturedStroke {
            style: self.style,
            points: vec![point],
        });
        true
    }
    pub fn extend(&mut self, point: Point) {
        let Some(stroke) = self.pending.as_mut() else {
            return;
        };
        if stroke.points.last() == Some(&point) {
            return;
        }
        if stroke.points.len() >= MAX_STROKE_POINTS
            || self.total + stroke.points.len() >= MAX_POINTS
        {
            self.pending = None;
            return;
        }
        stroke.points.push(point);
    }
    pub fn finish(&mut self, point: Point) -> Option<usize> {
        self.extend(point);
        let path = self.pending.take()?;
        let n = path.points.len();
        if n < 2 {
            return None;
        }
        self.total += n;
        self.paths.push(path);
        Some(n)
    }
    pub fn cancel(&mut self) -> bool {
        self.pending.take().is_some()
    }
    pub fn undo(&mut self) -> bool {
        if self.phase != Phase::Draw || self.pending.is_some() {
            return false;
        }
        if let Some(stroke) = self.paths.pop() {
            self.total -= stroke.points.len();
            true
        } else {
            false
        }
    }
    pub fn done(&mut self) -> bool {
        if self.phase != Phase::Draw || self.pending.is_some() || self.paths.is_empty() {
            return false;
        }
        self.phase = Phase::Passive;
        true
    }
    pub fn revoke(&mut self) {
        self.phase = Phase::Revoked;
        self.pending = None;
        self.paths.clear();
        self.total = 0;
    }
}
