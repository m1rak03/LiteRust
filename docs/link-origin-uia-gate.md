# #22: independent Windows native-menu gate (positive path)

This independent read-only CI job builds the ordinary candidate plus a separate, nonshipping Windows UI Automation driver. It never calls a LiteRust event handler, invokes a command ID, uses CDP/JavaScript, changes the production UI or simulates a provenance receipt. The source page is script-free. Its four permitted HTTP requests, in order, are source (route `replacement`), ordinary popup, A and B. A duplicate, unexpected path, or different order fails. The fixture never uses the user profile.

The driver places the still-suspended candidate in a fresh unnamed kill-on-close job before resuming it. After acquiring the candidate's own foreground root, it will only operate on that root or an owner-linked popup whose process is in this job. Each target must still belong to the scoped UIA subtree and be enabled and visible before use. Focus loss, menu not exposed, unexpected controls, disabled confirmation and missing checkpoints are failures. There is no global input, focus stealing, desktop tree search, generic menu-item fallback or "operator pass" substitution.

The sequence is: invoke the ordinary popup; from the source use `IUIAutomationElement3::ShowContextMenu` on Related A then Related B and `InvokePattern` on the exactly named native `MenuItem` inside a real menu; open the B tab menu; verify only A and B, in order; cancel the preview; independently read the normal DPAPI fixture profile with no group; reopen the preview, confirm a random group name with default blue; independently read exactly A and B assigned while popup/source/newtab stay outside; close through normal window review; recheck requests and durable state **after clean process exit**. The separate attended [negative acceptance](link-origin-windows-acceptance.md) still covers stale/dismissed menu, subframe and editable negatives. The automated positive lane does not claim to observe late callbacks or cover those negatives.

## Prerequisites, interpretation, and reproduction

- An unlocked disposable interactive Windows x64 runner with foreground activation for the **candidate**; nothing else may steal its foreground. Never run this on a personal desktop. Windows service/session 0, locked or inaccessible desktops are not substitutes.
- An installed WebView2 runtime with the app’s context-menu APIs and native UIA providers for the default menu, renderer and toolbar; candidate-owned popup ownership and UIA Invoke/Value/ShowContextMenu are required. The toolbar must expose its normal accessibility IDs, both list members and the named custom command. Restricted nested job assignment, provider sandbox restrictions or a menu exposed only as an unrelated unowned window cause failure, not fallback.
- A prebuilt ordinary candidate + pinned matching WebView2Loader, Windows PowerShell/DPAPI, Node 22+, and Rust for the standalone driver. Build/setup may fetch normal dependencies; use a prepared, egress-restricted test desktop for network isolation beyond the fixture's own exact loopback contract. No remote page is a fixture input.
- Start from a fresh checkout. Record exact tree/build reference, candidate/driver hashes, OS and installed WebView2 runtime version. This job records the EXE hash of its build, not an independent signature. In PowerShell:

```powershell
cargo build --locked --manifest-path tools/link-origin-uia/Cargo.toml --target-dir target/uia
node tools/test-link-origin-uia-preflight.cjs
node tools/test-link-origin-uia-windows.cjs C:\candidate\literust-browser.exe <build-sha256> target\uia\debug\literust-link-origin-uia.exe
```

A GNU cross-check, PE file, request oracle, or Chromium test is **not** a real native pass. Until this job reaches the final Windows PASS on the exact candidate, report native selection/grouping **unverified**. If the interactive runner cannot expose the scoped item, keep the attended run and record the exact failed step, OS and runtime; do not broaden ownership or mark green.

References: [Microsoft: UIA ShowContextMenu can fall back to a parent](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement3-showcontextmenu); [Microsoft: custom items in the WebView2 default menu](https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/context-menus). That is why invoking ShowContextMenu alone never counts as a selection.
