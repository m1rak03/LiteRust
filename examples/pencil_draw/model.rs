//! Isolated fixture geometry. No IPC, paths, URLs, DOM, persistence or input hooks.
pub const MAX_POINTS: usize = 256;
pub const MAX_STROKES: usize = 128;
pub const MAX_TOTAL: usize = 4096;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QPoint {
    pub x: u16,
    pub y: u16,
}
impl QPoint {
    pub fn from_px(x: i32, y: i32, w: i32, h: i32) -> Option<Self> {
        if !(2..=16_384).contains(&w)
            || !(2..=16_384).contains(&h)
            || !(0..w).contains(&x)
            || !(0..h).contains(&y)
        {
            return None;
        }
        let q = |v: i32, n: i32| ((v * 65535 + (n - 1) / 2) / (n - 1)) as u16;
        Some(Self {
            x: q(x, w),
            y: q(y, h),
        })
    }
    pub fn pixel(self, w: i32, h: i32) -> (i32, i32) {
        let p = |v: u16, n: i32| (i32::from(v) * (n - 1) + 32767) / 65535;
        (p(self.x, w), p(self.y, h))
    }
}
#[derive(Default)]
pub struct Ink {
    pub paths: Vec<Vec<QPoint>>,
    pub pending: Option<Vec<QPoint>>,
    points: usize,
    pub passive: bool,
}
impl Ink {
    pub fn begin(&mut self, p: QPoint) -> bool {
        if self.passive
            || self.pending.is_some()
            || self.paths.len() >= MAX_STROKES
            || self.points + 2 > MAX_TOTAL
        {
            return false;
        }
        self.pending = Some(vec![p]);
        true
    }
    pub fn extend(&mut self, p: QPoint) {
        let Some(line) = &mut self.pending else {
            return;
        };
        if line.last() == Some(&p) {
            return;
        }
        if line.len() >= MAX_POINTS || self.points + line.len() >= MAX_TOTAL {
            self.pending = None;
            return;
        }
        line.push(p);
    }
    pub fn finish(&mut self, p: QPoint) -> Option<usize> {
        self.extend(p);
        let line = self.pending.take()?;
        let n = line.len();
        if n < 2 {
            return None;
        }
        self.points += n;
        self.paths.push(line);
        Some(n)
    }
    pub fn cancel(&mut self) -> bool {
        self.pending.take().is_some()
    }
    pub fn undo(&mut self) -> bool {
        if self.passive || self.pending.is_some() {
            return false;
        }
        if let Some(line) = self.paths.pop() {
            self.points -= line.len();
            true
        } else {
            false
        }
    }
    pub fn done(&mut self) -> bool {
        if self.passive || self.pending.is_some() {
            return false;
        }
        self.passive = true;
        true
    }
}
