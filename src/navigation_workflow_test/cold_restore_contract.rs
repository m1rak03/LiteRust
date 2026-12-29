//! Portable oracle consumed by the owned Windows fixture, not product code.
//! Generation numbers are assigned at actual make_view entry, not from a
//! synthetic list, before the fallible controller creation. next_generation=3
//! therefore also excludes attempted, but failed or already removed, views.
pub const ACTIVE_ID: u64 = 24;
pub const PEER_ID: u64 = 5;
pub const PARKED_ID: u64 = 101;
pub const PARKED_WORKSPACE: u32 = 1;
pub const PIN_IDS: [u64; 2] = [2, 3];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageStamp {
    pub window: u64,
    pub tab: u64,
    pub generation: u64,
    pub navigation: u64,
    pub workspace: u32,
}
#[derive(Clone, Copy, Debug)]
pub struct ObservedPage {
    pub stamp: PageStamp,
    pub foreground: bool,
    pub visible: bool,
    pub internal: bool,
}
pub fn cohort(
    window: u64,
    active: u64,
    next_generation: u64,
    pages: &[ObservedPage],
) -> Option<[PageStamp; 2]> {
    if window == 0 || active != ACTIVE_ID || next_generation != 3 || pages.len() != 2 {
        return None;
    }
    let exact = |tab, generation| {
        pages
            .iter()
            .find(|p| {
                p.stamp.tab == tab
                    && p.stamp.generation == generation
                    && p.stamp.window == window
                    && p.stamp.workspace == 0
                    && p.stamp.navigation != 0
                    && p.foreground
                    && p.visible
                    && p.internal
            })
            .map(|p| p.stamp)
    };
    Some([exact(ACTIVE_ID, 1)?, exact(PEER_ID, 2)?])
}
pub fn receipt_matches(expected: PageStamp, actual: PageStamp, ready: bool) -> bool {
    ready && expected == actual
}

pub enum OwnerEvent {
    Ready,
    Initialize,
    Unexpected,
}
#[derive(Default)]
pub struct Events(u8);
impl Events {
    pub fn failed(&self) -> bool {
        self.0 == 3
    }
    pub fn complete(&self) -> bool {
        self.0 == 2
    }
    pub fn observe(&mut self, event: OwnerEvent) {
        self.0 = match (self.0, event) {
            (0, OwnerEvent::Ready) => 1,
            (1, OwnerEvent::Initialize) => 2,
            _ => 3,
        };
    }
}
