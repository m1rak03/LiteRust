# Live bookmark: check on revisit (#3)

Save a selection as a **live bookmark**, then open **Quotes and snapshots**.
Each card starts with checking **off**. Review the displayed address and enable
only if it is non-sensitive. This is an exact literal check, **not** a price
tracker. A match elsewhere in the eligible text may not be the original item.

The toolbar address bar must navigate to the exact saved address in the
foreground, or the user must explicitly select its already-loaded tab. It never
opens, scrolls, reloads, or polls a site for you. An optional toolbar badge opens
the records; selecting new text and comparing it is still a separate action.

- Windows only. Requires a foreground normal window, history enabled, same
  workspace, ordinary single-tab layout, current native WebView2 controller
  and document; redirects during an address-bar visit are not accepted.
- Query strings, fragments, shortened sources, credentials, local/IP/port
  addresses and non-simple or recognizable sensitive paths are not eligible.
  No generic URL filter can recognize an arbitrary secret in a public-looking
  address. Do not enable checks for signed/private links.
- At most four enabled records per exact source. One read per native document
  and at most one read per window in eight seconds. No retry or timer, even
  when the rate limit, focus or setup prevents a check.
- A bounded isolated-world call on the retained root document returns only
  per-record booleans or unknown. Native frame/loader equality is required
  before and after the call. Forms, editables, hidden text and frames are not
  sources. Off-screen or uncertain rendering cannot establish absence. The
  badge is session-only, reflects the check (not subsequent live DOM updates),
  and resets on leaving the document. Only the opt-in flag is saved.
- Native acceptance still needs a real Windows/WebView2 run. Linux Rust tests,
  isolated Chromium fixtures and a Windows GNU cross-check are not that run.
