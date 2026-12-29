# #22: verify the actual native link command (Windows)

A Windows operator, an unlocked disposable desktop, a clean test account and an unpacked candidate with WebView2 are required. Use the expected executable SHA-256 from the independent build record. Do not use a personal browsing profile. No installer, admin, OS-wide input injection, debug ports, manually delivered application events, mocks, registry changes or external service is needed. The harness starts one ordinary real executable with fresh temporary LOCALAPPDATA and an ephemeral 127.0.0.1 fixture; it never installs the candidate. Decline the run if the expected hash is unavailable.

    node tools/test-link-origin-operator-windows.cjs C:\candidate\literust-browser.exe <expected-exe-sha256>

Use an interactive console (not piped stdin/stdout). Follow the printed prompts in the exact order. On the stale link the custom item must initially be visible; wait for the fixture's own navigation. If the runtime dismisses that menu rather than leaving the old item selectable, report **dismissed on navigation**, not **selected a stale callback**. If any required UI observation is absent, enter FAIL instead of attesting to a checkpoint. In particular do not use any shortcut, fallback menu item or generic group command. If the candidate offers a welcome prompt, dismiss it normally without changing defaults. Keep all tabs open. For a test record, capture the console transcript, OS/WebView2 versions, expected executable hash/build reference, and what happened to the old menu. The ten-minute runner timeout is not an acceptance signal.

| Evidence | Who verifies it |
|---|---|
|Actual WebView2 menu, named command selection twice, absence on plain text/editable/subframe targets, ordinary popup has no related command, ordered A/B preview, Escape then explicit confirmation|Operator in the original candidate window; no page JS synthesizes these actions|
|Exact source → replacement → ordinary popup → A → B requests, no request for dismissed or stale targets|Owned loopback HTTP server|
|Before approval, no group; after approval and normal exit, exactly A/B share the new named blue group; popup, source and new tab remain outside|Normal DPAPI opening of the newly created fixture profile, not a user profile|
|Rejected HTTP requests (without retaining their contents), reordered/missing requests, extra unexpected targets, wrong membership and unrelated popup rejected by these oracles; fixture navigation and ordinary popup|Portable fixture test in Chromium, **not** native menu evidence|

The separate [scoped UIA positive gate](link-origin-uia-gate.md) requires two native selections and durable grouping. Neither it nor a portable preflight replaces these attended negative checks.

This is an attended acceptance, not an unattended CI gate or automatic proof of COM event delivery. It does not distinguish a delayed callback from native dismissal if the old menu disappears. The callback-serial unit test covers the stale-receipt rejection separately. A failing guard or unsupported WebView2 version must fail this run; never substitute the built-in open-in-new-tab command.

    node tools/test-link-origin.cjs
    node tools/test-link-origin-operator-fixture.cjs

For portable tests, install Playwright/Chromium as for the existing UI suite or set LITERUST_TEST_BROWSER_EXECUTABLE to the local Chromium executable.
