# 0.22.0 navigation candidate: evidence, upgrade and README plan

Draft only. Do not move either [Russian](navigation-0.22-candidate.ru.md) or [English](navigation-0.22-candidate.en.md) guide to `docs/releases/` yet. Do not change the default download, tag the candidate or publish it. This checklist distinguishes a planned gate from evidence that it passed.

## What has actually run

| Source | Evidence | Does not prove |
|---|---|---|
| C8o `e2d5e0ec4e342cd2b0fd615b1c167022f7d81a39` | [PR Windows/Core/UI passed](https://github.com/m1rak03/LiteRust/actions/runs/52280730845): history, goals, task restore, quote and decision, explicit live bookmark three outcomes, snapshots with restart and stale response. [Push](https://github.com/m1rak03/LiteRust/actions/runs/52280720592) passed Core/UI and all new goal/live/snapshot phases, but failed before activating Decision's Tools button during pointer movement. | Installer, all repeat runs and all 16 complete. |
| [C8o standalone passive layer](https://github.com/m1rak03/LiteRust/actions/runs/52280730820) | Native compositor, exact owner, click/keyboard pass-through and teardown passed. | Freehand strokes, persistence or shipping feature. |
| [C8o #22 native menu](https://github.com/m1rak03/LiteRust/actions/runs/52280730762) | Build and actual UIA launch succeeded; required page hyperlink not exposed. Current draft corrects the first-run Accounts dismissal and retains menu gate. | Native grouping acceptance. |
| [C8o #24 wheel probe](https://github.com/m1rak03/LiteRust/actions/runs/52280730863) | One trusted wheel and root Y=100 on the left owned page, raw Tao events=0. Right/foreign stages did not run. | Physical wheel, automatic section coupling or a passing native source gate. |

## Artifact-only workflow audit

- The caller in `.github/workflows/windows-build.yml` requires **windows, core, ui** on the navigation branch. Only push/manual on `m1rak03/LiteRust:dot/0.22.0-navigation` is eligible. A PR result alone cannot build an installer. The existing Office branch stays separate.
- The reusable `office-candidate-installer.yml` has only `workflow_call`. It checks repository, approved branch, caller workflow, event, hosted Windows runner, `git rev-parse HEAD == GITHUB_SHA` and clean tracked files. Checkout uses that SHA without persisted credentials. The job is read-only. `navigation_candidate_metadata.py` checks the branch and exact Cargo.toml/Cargo.lock 0.22.0; emits three names, not notes or a tag.
- On the **actual built EXE that is packaged**, the navigation leg runs history-tree, cross-window history-clear and navigation-workflows gates. In the latter, work saves and reopens a task from a sealed primary in another process; smart keeps a reviewed window with the draft and checks tab Keep/Close; checkpoint saves, restores scroll separately and explicitly reloads the returned page; evidence requires exact preview before save, then reopens and locates the exact quote. It also checks session, ordinary browser, split/download, VPN/TUN, Office, file/print dialog cancellation and NSIS. No provider, physical printer or personal profile is part of these synthetic gates.
- Packaging rechecks pinned inputs, compares the native-tested browser hash before and after packaging, hashes the installer **before upgrade** and verifies both digests again before sealing. The source ZIP comes from committed blobs and is reproduced independently. The final artifact contains exactly the installer, source ZIP, two-row `SHA256SUMS.txt` and `CANDIDATE.txt` with commit, tree, run and attempt. Synthetic QA diagnostics are separate and may upload on failure; their existence is not a pass. No candidate step pushes Main, creates a release or makes a tag.
- The official release workflow is independent; the Main path filters include Cargo metadata and `docs/releases/*.md`. Its existing navigation coverage is not equivalent to the candidate. Before publication, separately check **the exact final installer that will be distributed** with the navigation gates and 0.21.0 baseline, not merely a branch build with a different SHA. Do not enable publishing to achieve this.

## Outstanding QA and focused corrections

1. **Installer and reviewed close:** C8j packaging reached native browser/Office/navigation checks, then stopped before the lifecycle close because the legacy Windows PowerShell child could not find Get-FileHash. C8r uses exact read-only streaming SHA256 and in-box system modules. Both standard Windows/Core/UI runs passed; the packaged executable also passed the navigation and Office gates, but the lifecycle driver stopped on loss of the original foreground frame. The updated observer permits no second action: after the exact close request, focus loss permanently limits observation to actual destruction, original sibling survival and normal process exit; exact foreground remains mandatory before any review action. C8s passed both standard Windows/Core/UI runs, the packaged executable navigation/Office tests, four exact native closures (retained sibling then final exit twice), and NSIS checks. The final live upgrade fixture exited with a FilePath System.Object[] binding error after the candidate benchmark. The next draft fixes scalar fixture path resolution; the complete upgrade/reinstall/uninstall and sealed artifact remain outstanding.
2. **#22 gate:** a separate actual custom-menu UI Automation job is wired. C8r closed the first-run Accounts panel through the real owned control and reached the owned fixture. It stopped before grouping with an empty COM result. Bounded read-only diagnostics are added without retrying inputs; C8s pinpointed the failure before any source action: the source button did not expose UIA Invoke. The next exact synthetic driver uses one verified physical click on its uniquely named title under the owned toolbar, not an unscoped fallback; genuine menu choice, two source links and durable grouping still need a fresh actual Windows run.
3. **Incomplete scopes:** #3 explicit eligible text revisit is not background price monitoring. #5 named-workspace separate restore deliberately does not carry notes into ordinary workspace; use the original scoped page action. #24 manual/paired section controls are not automatic ordinary-wheel synchronization; its independent raw-wheel probe requires a real attended mouse or separate verified and approved scope. #27 standalone Windows drawing passed, including strokes, Undo, Done and click/key pass-through. The shared surface, bounded profile sidecar, revocable owner and toolbar are still inactive foundations; closed Shadow DOM nested scrolling is a known limitation. C8s also passed the newly shared surface fixture (fresh second surface and irreversible immediate revocation). The next draft wires a synthetic-only browser-path conformance gate for actual Save, Dismiss and same-address Reload. It remains disabled in ordinary operation, and the actual browser mode, explicit reopen and exact cleanup remain outstanding. Do not count a prototype as a completed roadmap promise. C8r and C8s queue/deferred/unfinished phases passed in both standard native runs and the packaged executable; a past-due item badge test is not proof of a future timer wake.
4. **Gate inventory:** standard and packaged jobs must exercise the same independent tasks: work/reopen, goal/reopen, smart, checkpoint/layout, evidence, decision/reopen, live outcomes, snapshot/reopen and the separate queue/reopen launcher. The PR-only attended wheel, menu and draw probes do not imply product acceptance. Preserve exact input ownership, no external resources or automatic site opens, and per-phase logs.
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
