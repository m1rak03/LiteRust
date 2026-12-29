//! Strict local fixture geometry oracle; never used by LiteRust product.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl ScreenRect {
    pub(crate) fn coords(self) -> [i32; 4] {
        [self.left, self.top, self.right, self.bottom]
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct NativeGeometry {
    // Own root, left/right WebView parent HWNDs, separate own foreign root.
    pub rects: [ScreenRect; 4],
    pub dpi: [u32; 4],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CssGeometry {
    pub width: u32,
    pub height: u32,
    pub dpr: f64,
    pub zoom: f64,
    pub raster_scale: f64,
    pub visual_scale: f64,
    pub bounds: ScreenRect,
    pub raw_pixels: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CssFingerprint {
    pub width: u32,
    pub height: u32,
    pub dpr_ppm: u32,
    pub raster_ppm: u32,
}
#[cfg(test)]
mod tests {
    use super::*;
    fn r(x: i32, y: i32, w: i32, h: i32) -> ScreenRect {
        ScreenRect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }
    fn fixture(dpi: u32) -> NativeGeometry {
        NativeGeometry {
            rects: [
                r(30, 60, 680, 350),
                r(35, 65, 330, 330),
                r(370, 65, 330, 330),
                r(760, 60, 310, 210),
            ],
            dpi: [dpi; 4],
        }
    }
    fn css(dpi: u32, px: i32) -> CssGeometry {
        let scale = f64::from(dpi) / 96.;
        CssGeometry {
            width: (f64::from(px) / scale).round() as u32,
            height: (330. / scale).round() as u32,
            dpr: scale,
            zoom: 1.,
            raster_scale: scale,
            visual_scale: 1.,
            bounds: r(0, 0, px, 330),
            raw_pixels: true,
        }
    }
    #[test]
    fn exact_owned_geometry_rejects_unknown_dpi_clipping_overlap_and_movement() {
        let g = fixture(96);
        assert!(admit_native(g));
        for other in [
            NativeGeometry {
                dpi: [0, 96, 96, 96],
                ..g
            },
            NativeGeometry {
                dpi: [96, 144, 96, 96],
                ..g
            },
            NativeGeometry {
                rects: [g.rects[0], r(22, 65, 330, 330), g.rects[2], g.rects[3]],
                ..g
            },
            NativeGeometry {
                rects: [g.rects[0], g.rects[1], r(340, 65, 330, 330), g.rects[3]],
                ..g
            },
            NativeGeometry {
                rects: [g.rects[0], g.rects[1], g.rects[2], r(670, 60, 310, 210)],
                ..g
            },
            NativeGeometry {
                rects: [g.rects[0], g.rects[1], g.rects[2], r(32700, 60, 310, 210)],
                ..g
            },
        ] {
            assert!(!admit_native(other), "invalid geometry admitted: {other:?}")
        }
        assert!(event_at(g, g, 1, 35, 65));
        assert!(!event_at(g, g, 1, 365, 65)); // right boundary is exclusive
        assert!(!event_at(g, g, 1, 370, 65)); // opposite pane
        assert!(!event_at(g, g, 3, 50, 100)); // not own foreign window
        let moved = NativeGeometry {
            rects: [g.rects[0], r(36, 65, 330, 330), g.rects[2], g.rects[3]],
            ..g
        };
        assert!(admit_native(moved));
        assert!(!event_at(g, moved, 1, 50, 100));
        assert!(!event_at(g, fixture(120), 1, 50, 100));
        assert!(!event_at(g, g, 4, 50, 100));
    }
    #[test]
    fn raw_controller_css_dpr_and_zoom_must_match_exact_native_scale() {
        for d in [96, 120, 144, 192] {
            let native = r(35, 65, 330, 330);
            let c = css(d, 330);
            assert!(admit_css(d, native, c).is_some(), "CSS scale {d}");
            for invalid in [
                CssGeometry { dpr: f64::NAN, ..c },
                CssGeometry { dpr: 1.75, ..c },
                CssGeometry { zoom: 1.1, ..c },
                CssGeometry {
                    raster_scale: 0.,
                    ..c
                },
                CssGeometry {
                    visual_scale: 1.5,
                    ..c
                },
                CssGeometry {
                    raw_pixels: false,
                    ..c
                },
                CssGeometry {
                    bounds: r(1, 0, 330, 330),
                    ..c
                },
                CssGeometry {
                    bounds: r(0, 0, 329, 330),
                    ..c
                },
                CssGeometry {
                    width: c.width + 8,
                    ..c
                },
                CssGeometry { height: 0, ..c },
            ] {
                if invalid != c {
                    assert!(admit_css(d, native, invalid).is_none(), "{invalid:?}")
                }
            }
        }
        assert!(admit_css(144, r(35, 65, 331, 330), css(144, 331)).is_some());
        assert!(admit_css(0, r(35, 65, 330, 330), css(96, 330)).is_none());
    }
}

impl ScreenRect {
    fn valid(self) -> bool {
        self.coords()
            .iter()
            .all(|v| (*v >= i32::from(i16::MIN)) && (*v <= i32::from(i16::MAX)))
            && self.left < self.right
            && self.top < self.bottom
    }
    fn inside(self, inner: Self) -> bool {
        self.left <= inner.left
            && self.top <= inner.top
            && self.right >= inner.right
            && self.bottom >= inner.bottom
    }
    fn disjoint(self, other: Self) -> bool {
        self.right <= other.left
            || other.right <= self.left
            || self.bottom <= other.top
            || other.bottom <= self.top
    }
    fn point(self, x: i32, y: i32) -> bool {
        self.left <= x && x < self.right && self.top <= y && y < self.bottom
    }
}
fn allowed_dpi(d: u32) -> bool {
    (48..=768).contains(&d)
}
pub(crate) fn admit_native(g: NativeGeometry) -> bool {
    let [root, left, right, foreign] = g.rects;
    allowed_dpi(g.dpi[0])
        && g.dpi.iter().all(|d| *d == g.dpi[0])
        && g.rects.iter().all(|r| r.valid())
        && root.inside(left)
        && root.inside(right)
        && left.disjoint(right)
        && root.disjoint(foreign)
}
pub(crate) fn event_at(
    before: NativeGeometry,
    now: NativeGeometry,
    target: usize,
    x: i32,
    y: i32,
) -> bool {
    before == now && admit_native(now) && (1..=3).contains(&target) && now.rects[target].point(x, y)
}
pub(crate) fn admit_css(dpi: u32, screen: ScreenRect, c: CssGeometry) -> Option<CssFingerprint> {
    if !allowed_dpi(dpi)
        || !screen.valid()
        || !c.raw_pixels
        || c.width == 0
        || c.height == 0
        || c.width > 65535
        || c.height > 65535
    {
        return None;
    }
    let scale = f64::from(dpi) / 96.;
    let same = |v: f64, w: f64| v.is_finite() && (v - w).abs() <= 0.000_001;
    if !same(c.dpr, scale)
        || !same(c.raster_scale, scale)
        || !same(c.zoom, 1.)
        || !same(c.visual_scale, 1.)
    {
        return None;
    }
    let w = screen.right - screen.left;
    let h = screen.bottom - screen.top;
    if c.bounds
        != (ScreenRect {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        })
    {
        return None;
    }
    // CSS viewport dimensions are integers. Allow at most one CSS pixel
    // rounding, never a second independent scale or an incorrect HWND size.
    if (f64::from(c.width) * scale - f64::from(w)).abs() > scale + 0.000_001
        || (f64::from(c.height) * scale - f64::from(h)).abs() > scale + 0.000_001
    {
        return None;
    }
    Some(CssFingerprint {
        width: c.width,
        height: c.height,
        dpr_ppm: (c.dpr * 1_000_000.).round() as u32,
        raster_ppm: (c.raster_scale * 1_000_000.).round() as u32,
    })
}
