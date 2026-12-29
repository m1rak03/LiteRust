# Isolated native freehand fixture (#27)

This is **not** shipped browser functionality. It does not save drawings, read
a site, inject page code, listen globally, or change a desktop profile.
The only document is compiled-in synthetic HTML, with no network resources;
its trusted button/key observations are restricted to the local fixture.

The example imports the reusable production foundation in src/pencil_surface.rs; no fixture-specific surface remains. One non-activating native child of the exact WebView2 container holds the
drawing. While active its translucent canvas intercepts pointer input within
its own rectangle. Points are stored separately from the page as normalized
u16 pairs. Budgets: 128 strokes, 256 points/stroke, 4,096 points total. No
pointer capture: an abandoned path is cancelled on leave/cancel/capture
change. A completed path has at least two distinct points. Right-click while
drawing cancels the unfinished path; Undo pops one completed path. Done keeps
the same HWND, colors only the ink and makes it disabled/click-through.
Dismiss destroys it. The native gate then opens a second fresh surface, draws a stroke, delivers a lease revocation, verifies immediate Hide and irreversible invalidation even if the host permit returns true, and destroys that child too. An ownership, focus, or layout change ends the fixture.

Portable checks:
- `python -B tools/test-pencil-draw-driver.py`
- `cargo test --locked --no-default-features --test pencil_draw_fixture_contract --test pencil_surface_model`

The dedicated read-only hosted Windows workflow builds the example with
its native child-layering manifest and exact loader. In a disposable desktop
it must observe two bent pointer strokes in compositor pixels, cancel a third
one, undo only the second, and retain the first. The underlying page must
receive a real click **on an ink pixel** followed by four challenge keys in
passive mode. After an explicit Dismiss the HWND must be gone and its original
pixels must return. It denies unexpected input/order and does not recover
focus, retry a gesture, write to Main, tag or release. Linux model, Chromium
document tests and cross-compilation do not substitute for this gate.
