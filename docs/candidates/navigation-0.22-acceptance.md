# 0.22.0 navigation candidate: evidence, upgrade and README plan

Draft only. Do not move either [Russian](navigation-0.22-candidate.ru.md) or [English](navigation-0.22-candidate.en.md) guide to `docs/releases/` yet. Do not change the default download, tag the candidate or publish it. This checklist distinguishes a planned gate from evidence that it passed.

## What has actually run

| Source | Evidence | Does not prove |
|---|---|---|
|Development map v51 (28 Dec 2026, 11:58 MSK)|0.21.0 stable; five 0.21.1 verification alphas; 3/71 accepted. Earlier C5: 10/10 real history scenarios twice. C6d delivered the dialog callback but failed the representation check.|Acceptance of the other 15 navigation ideas or a 0.22 installer.|
|C6e `feca1281a8126ccee4a124561f842c198fcf64c2`|[Push](https://github.com/m1rak03/LiteRust/actions/runs/52260984093) and [PR](https://github.com/m1rak03/LiteRust/actions/runs/52260991532): Windows, Core and UI green, including **native history tree and native cross-window clear** in both. These results postdate the map. The Office packaging job was skipped; both runs list only the standalone runtime artifact, not an installer.|Running the combined navigation code; an EXE artifact is not an installation or upgrade.|
|Local group tree `0b9af9dfe8718f55ffc12cf560de6c1e38896bb0` (C6e + group patch `dc325682ae0f8c8666f175ac8fd7f145702424ab5e6c41182fb803044b0d3ae0`)|The map records 428/428 local Rust tests, eight affected Chromium suites and Windows GNU cross-check/strict Clippy. This review verified the tree and patch identity and reran the three offline candidate-contract tests.|Windows/WebView2 execution of this tree, an x64 installer, or all 16 features accepted. Chromium is not WebView2; a cross-build does not show a menu, restore scroll or exercise a Windows dialog.|

## Artifact-only workflow audit at the group tree

- The caller in `.github/workflows/windows-build.yml` requires **windows, core, ui** on the navigation branch. Only push/manual on `m1rak03/LiteRust:dot/0.22.0-navigation` is eligible. A PR result alone cannot build an installer. The existing Office branch stays separate.
- The reusable `office-candidate-installer.yml` has only `workflow_call`. It checks repository, approved branch, caller workflow, event, hosted Windows runner, `git rev-parse HEAD == GITHUB_SHA` and clean tracked files. Checkout uses that SHA without persisted credentials. The job is read-only. `navigation_candidate_metadata.py` checks the branch and exact Cargo.toml/Cargo.lock 0.22.0; emits three names, not notes or a tag.
- On the **actual built EXE that is packaged**, the navigation leg runs history-tree, cross-window history-clear and navigation-workflows gates. In the latter, work saves and reopens a task from a sealed primary in another process; smart keeps a reviewed window with the draft and checks tab Keep/Close; checkpoint saves, restores scroll separately and explicitly reloads the returned page; evidence requires exact preview before save, then reopens and locates the exact quote. It also checks session, ordinary browser, split/download, VPN/TUN, Office, file/print dialog cancellation and NSIS. No provider, physical printer or personal profile is part of these synthetic gates.
- Packaging rechecks pinned inputs, compares the native-tested browser hash before and after packaging, hashes the installer **before upgrade** and verifies both digests again before sealing. The source ZIP comes from committed blobs and is reproduced independently. The final artifact contains exactly the installer, source ZIP, two-row `SHA256SUMS.txt` and `CANDIDATE.txt` with commit, tree, run and attempt. Synthetic QA diagnostics are separate and may upload on failure; their existence is not a pass. No candidate step pushes Main, creates a release or makes a tag.
- The official release workflow is independent; the Main path filters include Cargo metadata and `docs/releases/*.md`. Its existing navigation coverage is not equivalent to the candidate. Before publication, separately check **the exact final installer that will be distributed** with the navigation gates and 0.21.0 baseline, not merely a branch build with a different SHA. Do not enable publishing to achieve this.

## Outstanding QA and focused corrections

1. **Installed-browser review/close conflict:** `test-office-candidate-upgrade-windows.ps1` opens the synthetic HTTP page and waits for its DPAPI history node and server hit. Its next `CloseMainWindow() + WaitForExit(15000)` issues a close request but never chooses Close in the new window review. `window_close_host.rs` treats a live web page without confirmed edits as unknown; `window_close.rs` requires review. Predicted by source, not observed on this Windows build. Fix the disposable test only: require the existing production review in the owned foreground candidate and an explicit enabled Close on that exact review, then verify normal process exit and the saved visit. Never auto-accept arbitrary prompts, kill the browser to count a pass, or suppress the production warning. Preserve all old SHA/upgrade/reinstall/uninstall assertions and the Office branch behavior.
2. **#22 and gate inventory:** the attended [native menu protocol](../link-origin-windows-acceptance.md) is not invoked by the unattended job and cannot be replaced by the Chromium menu preview. Require a signed-off result for the exact artifact/EXE hash or an independent native proof that exercises the actual command. The portable `test-link-origin-operator-fixture.cjs` exists but is not called by the audited caller. Add it in UI in a separate test-only change. Never wire an interactive prompt that needs a human into unattended CI.
3. **Unproven cases:** run native Split View checkpoint layout/group/focus, distinct reading/deferred/decision records across restart with the correct source, due badge in the active normal window, private/history-off isolation, quote mismatch/duplicate and snapshot difference, and stale-operation cancellation. For #24 test both directions, absent/duplicate headings and unchanged ordinary wheel behavior. For #27 verify the separate annotation round-trip without editing the page; a future on-page overlay needs its own real Windows ownership, input, focus and teardown evidence. Do not mark roadmap promises complete by passing smaller slices.
4. **When new phases land:** use one explicit inventory for the launcher and the standard/packaged gates, enforce it with a negative contract test, and preserve per-phase logs. Currently both use four logical phases (work includes reopen), but one site enumerates four names and the other relies on launcher default `all`; the assignment can drift. The current job’s green color cannot certify unwired scripts. The packaged compiler is pinned to 1.101.0 while regular CI uses the stable toolchain; record both actual versions, rather than assuming equivalence.
5. **Version identity:** after every integration, record the new commit and tree, rerun all three required jobs and all packaged checks at that commit. Independently match the candidate’s manifest and evidence to the same Actions run/attempt. Preserve actionable failures and retest the corrected commit.

## Upgrade and integrity for testers / Обновление и проверка

Stable baseline: [official 0.21.0](https://github.com/m1rak03/LiteRust/releases/tag/v0.21.0). GitHub release metadata confirms `LiteRust-0.21.0-Setup-x64.exe`, **334044893 bytes**, SHA-256 **b857af726781910e7885023fcefc264d85ec40aa23e49ff3f1d1327c52f9c10b**. This is the old installer, not a digest for a future 0.22.0 file. No candidate payload hash is supplied here.

Use a disposable Windows 10/11 x64 account or VM with WebView2, never your everyday profile. Once a verified candidate artifact exists, take all four files from the same trusted run/attempt and check its commit and tree against the build record. Do not launch an installer on a missing or mismatched hash. Do not install a candidate downloaded under a generic standalone EXE or QA-log artifact name.

Для проверки используйте одноразовый профиль Windows или виртуальную машину, а не основной компьютер с личными данными. Возьмите EXE, ZIP, манифест и CANDIDATE.txt из одного проверенного запуска. В PowerShell в папке с этими файлами команда ниже проверяет обе строки, оба имени и оба SHA-256. При ошибке **не запускайте установщик**. Контрольная сумма подтверждает совпадение байтов, но сама по себе не подтверждает источник загрузки.

~~~powershell
$names = @('LiteRust-0.22.0-Setup-x64.exe', 'literust-browser-0.22.0-source.zip')
$rows = @(Get-Content -LiteralPath './SHA256SUMS.txt' -ErrorAction Stop)
if ($rows.Count -ne 2) { throw 'Expected exactly two checksums' }
foreach ($name in $names) {
    $h = (Get-FileHash -LiteralPath $name -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
    if (@($rows | Where-Object { $_ -ceq "$h  $name" }).Count -ne 1) {
        throw "Missing or mismatched checksum: $name"
    }
}
'Both files match the manifest'
~~~

Required hosted test: start with the downloaded and pinned official stable installer, seed synthetic settings/bookmark/flat history, open the real stable application, then update while it is running. Verify registration and extracted payload bytes, settings/bookmark/legacy history in its protected primary, one real installed-candidate loopback visit with no invented legacy parent, graceful reviewed close, byte-exact closed-profile reinstall, restart and live uninstall with profile preserved and registrations removed. Preserve run, attempt, logs and EXE/ZIP hashes. These are release conditions, not a promise that an update has already been tested.

## README edits to make only after acceptance

1. Add a short Navigation/Навигация section in README.md and README.en.md beside Office Center: History → Tree, Tools → Work center, Tools → Quotes and snapshots. Preserve the existing Ctrl+P and Office documentation.
2. Link to the two guides, with actual accepted scope and known limitations. In both languages describe #24 as manual alignment and #27 as a separate note unless new code **and** its native evidence justify more.
3. Only after an approved published release, link its actual release, installer and matching checksum manifest; include the real upgrade baseline, commit and verified run. Check both README links from the final source tree. Do not count unaccepted tasks or substitute a roadmap prototype for shipped behavior.
