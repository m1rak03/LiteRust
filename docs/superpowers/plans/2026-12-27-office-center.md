# Office Center 0.21.0 Implementation Plan
> Use isolated Dot agents, incremental red/green verification and integration review.

**Goal:** A local Office service tab with genuinely editable documents, revision-bound PDF/print preview, sheets/CSV and explicitly limited interoperable Office exports.

**Architecture:** A trusted toolbar-only service with typed versioned documents and a separate native preview WebView. Existing ordinary web printing must remain unchanged. Document data never enters web content or URL. Local file dialogs are explicit; no silent printer job or network.

## Acceptance gates (not yet accepted)
- [ ] Register service identity, tab restoration/title, split exclusion; normal web Ctrl+P unaffected.
- [ ] P1 local structured editor with title/paragraph/headings/runs, basic formatting and undo; save/open .lrdoc, bounded versioned format, explicit save ack to exact revision, draft remains on failure.
- [ ] P2 dedicated print source tied to document session/revision, immutable preview, explicit native dialog/PDF, no unrelated web tab source. Validate A4 Cyrillic fixture and PDF extracted content; separate Windows native test; no physical printer action.
- [ ] P3 sheets with bounded text/numbers/formulas and inert CSV import unless explicitly enabled; persistence via owner-selected files; genuine round-trip and formula tests.
- [ ] P4 genuine DOCX/XLSX export validated by independent readers; limited subset stated, no macros, no claim full Office compatibility; imports separately verified or visibly unavailable.
- [ ] P5 UX, localization, accessible keyboard, theme, save/reopen, explicit dirty guard across tab/window/profile/close, update/installer regression.
- [ ] Integrated Windows/Core/UI with exact commit, independent review and owner testing before stable release.

Fixture: «Заявление», «Проверка печати № 71» + second paragraph; save, close, reopen offline; open ordinary «ДРУГАЯ СТРАНИЦА» tab, prepare preview, switch tabs and back, verify only intended document in A4 PDF. Previous ordinary page PDF and Ctrl+P regressions stay green.
