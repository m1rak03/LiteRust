# LiteRust security alpha cycle implementation plan

> **For agentic workers:** Use independent test-first development and an independent review per patch. Each release must remain separately testable.

**Goal:** Produce ten sequential substantive security and resilience prereleases, 0.20.0-alpha.11 through alpha.20, following the previous ten stabilization alphas. Stable 0.20.0 is separate and not authorized here.

**Architecture:** Isolate audit work by subsystem, stage only confirmed fixes with local synthetic regressions, and integrate one coherent reviewed set on the current verified Main. The version is derived from Cargo.toml with the matching local Cargo.lock entry; each PR uses the existing Windows, core, UI and release gates. No public release is considered done until the published files have been downloaded and their digests verified.

**Tech stack:** Rust 1.89 minimum, WebView2/Windows, NSIS, PowerShell, Chromium Playwright, Python/Git release verification.

## Scope and verification

- Preserve legitimate navigation, private-mode behavior, old profile formats, installer upgrade and release artifact gates. No new product features, no public third-party vulnerability tests, no actual private profiles or tokens. Use generated fixtures and loopback as appropriate.
- Reproduce the defect against the exact existing commit; document an observed failure, not a speculative finding. Apply the narrow fix, confirm the failure disappears, review false positives and compatibility. Include independent local checks and platform-appropriate CI; don't claim a native scenario from a Linux test.
- Run full Rust/format/lint, metadata, static/IPC, Chromium UI and relevant security fixtures, existing Windows WebView2, upgrade and install/uninstall. Verify exact code tree at PR head and after guarded merge. Build/release automation must remain fail-closed; actual public assets must match manifest.
- Record version, branch, commit/tree, exact checks and limitations for each alpha. If the queue is shorter than ten substantive changes, continue auditing and add meaningful hardening/test coverage; never publish an empty version. If discovered issues require urgent grouping, group them with their related fixes rather than defer security.

## Independent audit lanes and tentative sequence

The proposed ordering below is a triage plan, not an assertion that each item is a proven bug. Assign actual versions only when patches have been reproduced/reviewed against the current base. Do not fix unrelated code merely to satisfy a release count.

| Lane | Proposed scope | Files to examine | Acceptance |
| --- | --- | --- | --- |
| A | Address and private input boundaries | `src/security.rs`, `src/omnibox.rs`, `src/navigation.rs` | Normal HTTP(S)/search still works; local file paths and unsafe local inputs do not go to remote services; invalid inputs fail safely. |
| B | Privileged IPC and document lifetime | `src/main.rs`, renderer bridges, UI fixtures | Stale asynchronous replies cannot cross tab/document/private boundaries; legitimate commands still work. |
| C | Profile recovery and persistence | `src/local_profiles.rs`, `src/storage.rs`, `src/protected_data.rs` | Existing user data survives denied access and collisions; no stale data restoration, use synthetic temporary paths. |
| D | Download, notes, import and file display | `src/main.rs`, `src/notes.rs`, `src/import.rs`, `ui/` | Explicit deletions persist; bounded imports and user-visible names; avoid deceptive display, preserve actual paths. |
| E | Proxy/VPN configuration and diagnostics privacy | `src/vpn.rs`, `src/network_block.rs`, `src/diagnostics.rs`, `src/vpn_*` | No raw secrets in diagnostics; malformed security fields fail closed; existing valid configurations preserved. |
| F | Supply-chain and release integrity | `.github/workflows/`, `tools/`, packaging, lockfiles | Least privilege, exact reviewed source/artifacts, known supported upstream fixes where justified, preserve installer safety. |

## Each alpha checklist

- [ ] Inspect actual prior release/tag/main, record base. Work in dedicated branch.
- [ ] Review and reproduce one or more confirmed related issues in its assigned lane. Add regression first and observe its failure on the base.
- [ ] Apply minimal defensive change, rerun regression and compatibility cases. Review scope and security boundaries independently.
- [ ] Set package version and local lock entry, write accurate bilingual release notes, run relevant local and full existing checks. Save exact diff and evidence.
- [ ] Create exact reviewed PR and wait for all required push/PR jobs. Fix failures in the same alpha, not with an empty future version.
- [ ] Guard merge on exact head/base, verify exact Main tree and all required Windows/installer/release jobs. Verify tag targets this exact merge and prerelease is not draft.
- [ ] Download actual installer, source ZIP, SHA256SUMS. Verify size, digest, manifest. Report only verified changes, with limits, and update interactive cycle map.

Repeat until alpha.20; final consolidated roadmap and audit. Do not publish stable 0.20.0 as part of this cycle.
