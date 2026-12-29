# #24 ordinary wheel source — standalone feasibility only

This is **not** automatic synchronized scrolling in LiteRust. It neither changes
the production manual alignment/section rail nor installs hooks, forwards wheel
messages, registers a second raw-input sink, writes to the page DOM, exposes a
page-to-native binding, captures page text, or scrolls a target pane. The
disposable two-pane fixture serves only two fixed pages over localhost; the
third synthetic owner has no WebView. It uses an isolated observer object only
for the probe.

## Source evidence (locked C8j)

- `tao 0.37.2`: archive SHA-256
  `d5777b06fe6435126ae8d816eba269e050e1e10d302cf5461e9c49eccabc3548`
  equals Cargo.lock. In `src/platform_impl/windows/raw_input.rs:128–160`, the
  default `DeviceEventFilter::Unfocused` registers raw mouse/keyboard with
  `RIDEV_DEVNOTIFY` and not `RIDEV_INPUTSINK`; `Never` would receive background
  input and is prohibited here. `set_device_event_filter` is supported on Windows.
  The fixture selects Unfocused and switches to Always (remove registration)
  on exit. It processes only vertical line-wheel events, never other raw-input
  events or device IDs. In `src/platform_impl/windows/event_loop.rs:2329–2337`,
  WM_INPUT is decoded by GetRawInputData. Lines 2458–2469 translate a signed
  RI_MOUSE_WHEEL delta to DeviceEvent::MouseWheel(LineDelta). This event does
  not name the destination window.
- `wry 0.57.2`: SHA-256
  `a490119196d02a51d0871df7b9119a1f3e46d75b7e90053a801454d5c6b3491c`
  equals Cargo.lock. In `src/webview2/mod.rs:245–295`, child bounds become a
  dedicated native HWND. The fixture verifies actual controller ParentWindow
  handles are distinct native children of its exact owner; no class-name
  guessing or common-parent fallback.
- References: [Win32 WebView2 controller](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller),
  [WM_INPUT](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-input),
  [RegisterRawInputDevices](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerrawinputdevices),
  [Runtime CDP](https://chromedevtools.github.io/devtools-protocol/tot/Runtime/).

## Gate

The native probe must observe exactly one native Tao wheel directed down while
the same visible owning root, focus and hit HWND, and unmodified input are all
confirmed. It samples *both* document-bound isolated objects after each fixed
bounded phase. Both URL/frame/loader identities must still match. Only a trusted
wheel in the same pane, matching direction, actual root displacement, peer
unchanged, and timestamp agreement (700 ms tolerance) passes. Results contain
anonymous counters and scroll offsets of synthetic pages only.

1. Baseline: distinct child HWNDs, two exact isolated objects, zero movement.
2. Left pane: exactly one admitted Tao device event; left trusted wheel and
   root motion; right unchanged.
3. Right pane: corresponding independent proof.
4. An unrelated synthetic top-level owner in the same fixture PID: actual
   native window wheel and raw event(s) observed, all raw events rejected from
   the pair, both panes unchanged. No input is ever directed to another app.
5. Exit only when all the above evidence is observed; no retries, fake
   device event, backend fallback, hidden focus restoration or guessed success.

The standalone Actions job runs an owner/PID/geometry-gated Python test driver
on a disposable GitHub-hosted Windows x64 runner only. It sends actual OS
mouse-wheel input with one Win32 SendInput call **as test automation**. It
never dispatches CDP input or publishes/installs the browser. Windows or a
runner may deliver a legacy wheel event without a raw HID event. In that case
the native fixture prints its isolated result and **fails the feasibility
gate**, even if actual WebView scrolling is observed. This does not establish
physical mouse support or a defect in real hardware. Continue with the
attended fixture, not simulated raw-event injection or an unrelated global
hook. The driver reports a stage-specific timeout or stdout EOF, and cleanup
retries only deleting the freshly allocated fixture temp root for three seconds.
An incidental locked profile cannot replace the primary failure; even cleanup
alone must pass before the driver prints its final PASS.

To perform the distinct physical/attended check on a disposable Windows desktop:
build the exact standalone example (`cargo build --locked --release --example
heading_wheel_probe` and make available the matching pinned WebView2Loader.dll),
launch it with `--attended-synthetic-window`, wait for each named stage printed
to stdout, click the requested **own** synthetic pane/window, and move a
physical wheel down one notch before its 20-second deadline. Do not use other
applications. Document what type of input was used and preserve the exact
binary hash, environment and output; the executable itself makes no physical
HID provenance claim.

Portable tests validate route admission, exact matching and the driver contract.
The optional Chromium test exercises isolated observer mechanics, including an
untrusted synthetic wheel, script-only scroll, real Chromium wheel and observer
disposal. Its CDP-generated wheel is **not** native evidence.

## Nonclaims

Passing this probe would establish a bounded native event/visible WebView
correlation on these two synthetic top-level pages only. It does not establish
heading matching under arbitrary site layout, production integration, real
hardware/trackpad or momentum, nested scrolling, focus/visibility races, or
two-controller actuation. A site can script its own scroll during a real user
gesture; native plus isolated observations are correlation, not mathematical
causality. The production rail must remain independent and unchanged. If
runtime correlation cannot be proved, keep #24 automatic coupling unaccepted.
