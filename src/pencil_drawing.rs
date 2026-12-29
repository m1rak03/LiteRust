//! Local, explicit pencil drawings. This model does not read a page, synthesize
//! input, access the network or filesystem, or load itself from a user profile.
//! Persist only a successful candidate, after a host-owned transaction/CAS.
//! The viewport is a positional reference, NOT a semantic anchor in page text.
use crate::page_evidence::Page;
use serde::de::{value::MapAccessDeserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeSet;
use std::{fmt, marker::PhantomData};

pub const MAX_STROKES: usize = 128;
pub const MAX_POINTS: usize = 4096;
pub const MAX_STROKE_POINTS: usize = 256;
pub const MAX_DRAWING_BYTES: usize = 96 * 1024;
pub const MAX_STORE_BYTES: usize = 256 * 1024;
pub const MAX_DRAWINGS: usize = 128;
const MAX_REVISION: u64 = (1 << 53) - 1;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Invalid,
    Limit,
    Changed,
    NotFound,
}

// Serde's derived struct visitor also admits positional arrays. Do not
// silently reinterpret such legacy/future data as our named v1 objects.
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
            type Value = T;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named pencil record")
            }
            fn visit_map<A: MapAccess<'de>>(self, m: A) -> Result<T, A::Error> {
                T::deserialize(MapAccessDeserializer::new(m))
            }
        }
        d.deserialize_map(Object(PhantomData)).map(Self)
    }
}
fn bounded<'de, D: Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    struct Items<T, const N: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for Items<T, N> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most {N} entries")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut v = Vec::new();
            while v.len() < N {
                let Some(item) = seq.next_element()? else {
                    return Ok(v);
                };
                v.push(item);
            }
            if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom("pencil list limit"));
            }
            Ok(v)
        }
    }
    d.deserialize_seq(Items::<T, N>(PhantomData))
}
fn named_viewport<'de, D: Deserializer<'de>>(d: D) -> Result<Viewport, D::Error> {
    Ok(Named::<Viewport>::deserialize(d)?.0)
}
fn named_strokes<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Stroke>, D::Error> {
    Ok(bounded::<D, Named<Stroke>, MAX_STROKES>(d)?
        .into_iter()
        .map(|s| s.0)
        .collect())
}
fn points<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Point>, D::Error> {
    bounded::<D, Point, MAX_STROKE_POINTS>(d)
}
fn drawings<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<&'de RawValue>, D::Error> {
    bounded::<D, &'de RawValue, MAX_DRAWINGS>(d)
}

/// Physical client rect and zoom/scroll at sampling. Scroll is in *integral*
/// CSS pixels, zoom in basis points (100% = 10000). Host must decline an
/// unrepresentable position, not silently round or substitute a neutral value.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub dpi: u16,
    pub zoom_bp: u32,
    pub scroll_x: i32,
    pub scroll_y: i32,
}
impl Viewport {
    fn valid(self) -> bool {
        (-65535..=65535).contains(&self.left)
            && (-65535..=65535).contains(&self.top)
            && (2..=32768).contains(&self.width)
            && (2..=32768).contains(&self.height)
            && (48..=768).contains(&self.dpi)
            && (2500..=50000).contains(&self.zoom_bp)
            && self.scroll_x.unsigned_abs() <= 16_777_216
            && self.scroll_y.unsigned_abs() <= 16_777_216
    }
    /// Convert surface-relative physical pixel centers. Outside points are
    /// rejected, never clamped onto the edge (which would produce false lines).
    pub fn normalize(self, x: i32, y: i32) -> Option<Point> {
        if !self.valid()
            || !(0..self.width as i32).contains(&x)
            || !(0..self.height as i32).contains(&y)
        {
            return None;
        }
        fn axis(n: i32, dim: u32) -> u16 {
            ((n as u64 * 65535 + (dim as u64 - 1) / 2) / (dim as u64 - 1)) as u16
        }
        Some(Point(axis(x, self.width), axis(y, self.height)))
    }
    pub fn pixel(self, p: Point) -> Option<(i32, i32)> {
        fn axis(n: u16, dim: u32) -> i32 {
            ((n as u64 * (dim as u64 - 1) + 32767) / 65535) as i32
        }
        self.valid()
            .then(|| (axis(p.0, self.width), axis(p.1, self.height)))
    }
}

/// Current trusted top-level identity (not page input, not serialized). Epoch
/// MUST advance on any leave/return, mode change, viewport change, or privacy
/// transition, even if all other values subsequently compare equal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner<'a> {
    pub page: Page<'a>,
    pub frame: &'a str,
    pub loader: &'a str,
    pub epoch: u64,
    pub viewport: Viewport,
}
impl Owner<'_> {
    pub(crate) fn valid(self) -> bool {
        let p = self.page;
        let token = |s: &str| !s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control);
        p.eligible
            && p.request != 0
            && p.window != 0
            && p.view != 0
            && p.navigation != 0
            && token(self.frame)
            && token(self.loader)
            && self.epoch != 0
            && self.viewport.valid()
            && source_ok(p.url)
    }
}
/// Copy only the validated, bounded admission stamp. This is independent of
/// the lifetime of the live window's Page strings; do not keep a cached
/// borrowed Owner, self-reference the owning window or persist these tokens.
struct Stamp {
    request: u64,
    window: u64,
    workspace: u32,
    tab: u64,
    view: u64,
    navigation: u64,
    url: String,
    frame: String,
    loader: String,
    epoch: u64,
    viewport: Viewport,
}
impl Stamp {
    fn new(o: Owner<'_>) -> Self {
        Self {
            request: o.page.request,
            window: o.page.window,
            workspace: o.page.workspace,
            tab: o.page.tab,
            view: o.page.view,
            navigation: o.page.navigation,
            url: o.page.url.to_owned(),
            frame: o.frame.to_owned(),
            loader: o.loader.to_owned(),
            epoch: o.epoch,
            viewport: o.viewport,
        }
    }
    fn as_owner(&self) -> Owner<'_> {
        Owner {
            page: Page {
                request: self.request,
                window: self.window,
                workspace: self.workspace,
                tab: self.tab,
                view: self.view,
                navigation: self.navigation,
                url: &self.url,
                eligible: true,
            },
            frame: &self.frame,
            loader: &self.loader,
            epoch: self.epoch,
            viewport: self.viewport,
        }
    }
}
fn source_ok(source: &str) -> bool {
    // Source is explicitly reviewed by the user; a path can itself be sensitive.
    // Never strip a query/fragment then silently attach to a different page.
    !source.contains(['?', '#', '\\'])
        && crate::storage::valid_web_url(source)
        && url::Url::parse(source).is_ok_and(|url| url.as_str() == source)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point(pub u16, pub u16);
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    Graphite,
    Blue,
    Amber,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Width {
    Thin,
    Medium,
    Thick,
}
impl Width {
    pub fn dip(self) -> u8 {
        match self {
            Self::Thin => 2,
            Self::Medium => 4,
            Self::Thick => 6,
        }
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    color: Color,
    width: Width,
    #[serde(deserialize_with = "points")]
    points: Vec<Point>,
}
impl Stroke {
    pub fn color(&self) -> Color {
        self.color
    }
    pub fn width(&self) -> Width {
        self.width
    }
    pub fn points(&self) -> &[Point] {
        &self.points
    }
}
fn check_points(points: &[Point]) -> Result<(), Error> {
    if points.len() > MAX_STROKE_POINTS {
        return Err(Error::Limit);
    }
    if points.len() < 2 || points.windows(2).any(|p| p[0] == p[1]) {
        return Err(Error::Invalid);
    }
    Ok(())
}
#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Drawing {
    id: u64,
    workspace: u32,
    source: String,
    #[serde(deserialize_with = "named_viewport")]
    viewport: Viewport,
    #[serde(deserialize_with = "named_strokes")]
    strokes: Vec<Stroke>,
}
impl Drawing {
    fn validate(&self, revision: u64) -> Result<(), Error> {
        if self.id == 0
            || self.id > revision
            || !source_ok(&self.source)
            || !self.viewport.valid()
            || self.strokes.is_empty()
        {
            return Err(Error::Invalid);
        }
        if self.strokes.len() > MAX_STROKES {
            return Err(Error::Limit);
        }
        let mut n = 0;
        for s in &self.strokes {
            check_points(&s.points)?;
            n += s.points.len();
            if n > MAX_POINTS {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }
    fn belongs(&self, o: Owner<'_>) -> bool {
        self.workspace == o.page.workspace
            && self.source == o.page.url
            && self.viewport == o.viewport
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire<'a> {
    version: u8,
    revision: u64,
    #[serde(borrow, deserialize_with = "drawings")]
    drawings: Vec<&'a RawValue>,
}
struct Parsed<'a> {
    revision: u64,
    drawings: Vec<(Drawing, &'a RawValue)>,
}
impl<'a> Parsed<'a> {
    fn read(raw: Option<&'a [u8]>) -> Result<Self, Error> {
        let Some(raw) = raw else {
            return Ok(Self {
                revision: 0,
                drawings: Vec::new(),
            });
        };
        if raw.len() > MAX_STORE_BYTES {
            return Err(Error::Limit);
        }
        let Named(wire): Named<Wire<'a>> =
            serde_json::from_slice(raw).map_err(|_| Error::Invalid)?;
        if wire.version != 1 || !(1..=MAX_REVISION).contains(&wire.revision) {
            return Err(Error::Invalid);
        }
        if wire.drawings.len() > MAX_DRAWINGS {
            return Err(Error::Limit);
        }
        let mut ids = BTreeSet::new();
        let mut drawings = Vec::with_capacity(wire.drawings.len());
        for r in wire.drawings {
            if r.get().len() > MAX_DRAWING_BYTES {
                return Err(Error::Limit);
            }
            let Named(d): Named<Drawing> =
                serde_json::from_str(r.get()).map_err(|_| Error::Invalid)?;
            d.validate(wire.revision)?;
            if !ids.insert(d.id) {
                return Err(Error::Invalid);
            }
            drawings.push((d, r));
        }
        Ok(Self {
            revision: wire.revision,
            drawings,
        })
    }
    fn next(&self) -> Result<u64, Error> {
        (self.revision < MAX_REVISION)
            .then_some(self.revision + 1)
            .ok_or(Error::Limit)
    }
}
fn candidate(revision: u64, drawings: Vec<&RawValue>) -> Result<Vec<u8>, Error> {
    if drawings.len() > MAX_DRAWINGS {
        return Err(Error::Limit);
    }
    let out = serde_json::to_vec(&Wire {
        version: 1,
        revision,
        drawings,
    })
    .map_err(|_| Error::Invalid)?;
    if out.len() > MAX_STORE_BYTES {
        return Err(Error::Limit);
    }
    Ok(out)
}

/// A transient drawing, not serializable or clonable. A rejected identity
/// permanently dismisses it. Opaque previous bytes include unknown formatting;
/// callers must distinguish a missing member from unreadable/corrupt bytes.
pub struct Draft {
    owner: Option<Stamp>,
    expected: Option<Vec<u8>>,
    id: Option<u64>,
    strokes: Vec<Stroke>,
}
impl Draft {
    /// Explicit start is always blank, including when saved records exist.
    pub fn begin(owner: Owner<'_>, prior: Option<&[u8]>) -> Result<Self, Error> {
        if !owner.valid() {
            return Err(Error::Unavailable);
        }
        Parsed::read(prior)?;
        Ok(Self {
            owner: Some(Stamp::new(owner)),
            expected: prior.map(<[u8]>::to_vec),
            id: None,
            strokes: Vec::new(),
        })
    }
    /// Explicit user selection only. Do not call in response to a navigation.
    pub fn open_explicit(owner: Owner<'_>, raw: &[u8], id: u64) -> Result<Self, Error> {
        if !owner.valid() {
            return Err(Error::Unavailable);
        }
        let s = Parsed::read(Some(raw))?;
        let (d, _) = s
            .drawings
            .into_iter()
            .find(|(d, _)| d.id == id && d.belongs(owner))
            .ok_or(Error::NotFound)?;
        Ok(Self {
            owner: Some(Stamp::new(owner)),
            expected: Some(raw.to_vec()),
            id: Some(id),
            strokes: d.strokes,
        })
    }
    pub(crate) fn dismiss(&mut self) {
        self.owner = None;
        self.id = None;
        self.expected = None;
        self.strokes.clear();
    }
    fn check<'live>(&mut self, now: Option<Owner<'live>>) -> Result<Owner<'live>, Error> {
        if self.owner.as_ref().map(Stamp::as_owner) == now && now.is_some() {
            return now.ok_or(Error::Unavailable);
        }
        self.dismiss();
        Err(Error::Unavailable)
    }
    pub(crate) fn validate(&mut self, now: Option<Owner<'_>>) -> Result<(), Error> {
        self.check(now).map(drop)
    }
    pub fn strokes(&mut self, now: Option<Owner<'_>>) -> Result<&[Stroke], Error> {
        self.check(now)?;
        Ok(&self.strokes)
    }
    pub fn undo(&mut self, now: Option<Owner<'_>>) -> Result<bool, Error> {
        self.check(now)?;
        Ok(self.strokes.pop().is_some())
    }
    pub fn add(
        &mut self,
        now: Option<Owner<'_>>,
        color: Color,
        width: Width,
        points: &[Point],
    ) -> Result<(), Error> {
        self.check(now)?;
        check_points(points)?;
        if self.strokes.len() >= MAX_STROKES
            || points.len() + self.strokes.iter().map(|s| s.points.len()).sum::<usize>()
                > MAX_POINTS
        {
            return Err(Error::Limit);
        }
        self.strokes.push(Stroke {
            color,
            width,
            points: points.to_vec(),
        });
        Ok(())
    }
    fn compare<'live>(
        &mut self,
        now: Option<Owner<'live>>,
        actual: Option<&[u8]>,
    ) -> Result<Owner<'live>, Error> {
        let owner = self.check(now)?;
        if self.expected.as_deref() != actual {
            return Err(Error::Changed);
        }
        Ok(owner)
    }
    /// Prepare only; retain strokes on failure and until an explicit commit. No host bytes are changed. Commit under the profile's
    /// existing exclusive mutation guard; do not queue a blind later write.
    pub fn prepare_save(
        &mut self,
        now: Option<Owner<'_>>,
        actual: Option<&[u8]>,
    ) -> Result<(u64, Vec<u8>), Error> {
        let o = self.compare(now, actual)?;
        let s = Parsed::read(actual)?;
        let existing = self.id;
        let id = existing.unwrap_or(s.revision + 1);
        let d = Drawing {
            id,
            workspace: o.page.workspace,
            source: o.page.url.to_owned(),
            viewport: o.viewport,
            strokes: self.strokes.clone(),
        };
        d.validate(id)?;
        if let Some(id) = existing {
            let (original, _) = s
                .drawings
                .iter()
                .find(|(v, _)| v.id == id && v.belongs(o))
                .ok_or(Error::NotFound)?;
            if *original == d {
                return Ok((id, actual.ok_or(Error::NotFound)?.to_vec()));
            }
        }
        let next = s.next()?;
        let raw = serde_json::value::to_raw_value(&d).map_err(|_| Error::Invalid)?;
        if raw.get().len() > MAX_DRAWING_BYTES {
            return Err(Error::Limit);
        }
        let mut rows: Vec<_> = s
            .drawings
            .iter()
            .map(|(v, r)| {
                if existing == Some(v.id) {
                    raw.as_ref()
                } else {
                    *r
                }
            })
            .collect();
        if existing.is_none() {
            rows.push(raw.as_ref());
        }
        Ok((id, candidate(next, rows)?))
    }
    /// Deletion must also advance revision, including removal of the last
    /// record; never delete the watermark and then accidentally reuse an ID.
    pub fn prepare_delete(
        &mut self,
        now: Option<Owner<'_>>,
        actual: Option<&[u8]>,
    ) -> Result<Vec<u8>, Error> {
        let o = self.compare(now, actual)?;
        let s = Parsed::read(actual)?;
        let id = self.id.ok_or(Error::NotFound)?;
        if !s.drawings.iter().any(|(d, _)| d.id == id && d.belongs(o)) {
            return Err(Error::NotFound);
        }
        candidate(
            s.next()?,
            s.drawings
                .iter()
                .filter(|(d, _)| d.id != id)
                .map(|(_, r)| *r)
                .collect(),
        )
    }
}
