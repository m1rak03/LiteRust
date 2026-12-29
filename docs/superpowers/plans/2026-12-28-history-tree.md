# Time Machine history tree implementation plan

> **For agentic workers:** use test-first independent changes and integrate exact reviewed patches.

**Goal:** build actual branching visit history alongside the existing list.
**Architecture:** bounded persistent forest, runtime per-page cursor with verified native events, standalone graphical component and existing history-page host.
**Tech Stack:** Rust, serde, Wry/WebView2, HTML/CSS/JavaScript, Playwright.
**Spec:** docs/superpowers/specs/2026-12-28-history-tree-design.md

## Global constraints
Use exact Main 807f3f46c23400c38d5f4c0247ee7d27ac27d55f. Preserve flat history, 1500/512 KiB graph, 8 MiB profile cap, private/off/clear barriers. No user data and no staging release before Windows and installer checks.

## Tasks
- [ ] Model `src/history_tree.rs`: RED/GREEN A→B and A→C, repeated URL, pruning, invalid/malformed data, clear and monotonic ID; expose nodes/record/update_title/clear/normalize.
- [ ] UI `ui/history-tree.js`, `ui/history-tree.css`, `tools/test-history-tree.cjs`: mount renderHistoryTree(root,nodes,{language,onVisit}), string-safe ID, tree lines, collapse/search/zoom/pan/keyboard, virtualized maximum and explicit visit only. Chromium RU/EN narrow and 1500-node tests.
- [ ] Cursor `src/history_cursor.rs`: verify start/complete same native ID + scope + target, separate back/forward slots, ambiguity breaks lineage, explicit revisit requires graph identity, invalidation on clear/off/generation; RED/GREEN overlapping, failed, redirected and stale callbacks.
- [ ] Profile `src/storage.rs`: default/malformed isolation, legacy list untouched, graph record and clear, sanitize backup before primary, retain unrelated bookmarks, high water; test restart/recovery and budget.
- [ ] Root host integration `src/lib.rs`, `src/main.rs`, `ui/library.html`: actual Windows NavigationStarting/Completed before load, bounded passive observer, exact scope/epoch ownership, native success/final URL/title, no guesses from Wry callback. Keep native behavior unchanged; all windows update same profile. History page adds bilingual switch/list filter and safe JSON context; tree clicks reopen authoritative visited URL explicitly. TDD integration/owned loopback fixture.
- [ ] Verify Linux Rust/core/format/clippy, full Chromium, exact-head Windows/WebView2 A→B→Back A→C, reload, redirect, SPA/hash and split/overlap, private and clear/off during slow navigation, profile backup and actual update/reinstall/uninstall & SHA. Document limits. Work remains draft until sixteen 0.22.0 tasks and review.
