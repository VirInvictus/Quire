# Roadmap

Open work is listed first. See [the spec](spec.md) for current behavior
and [patchnotes](patchnotes.md) for release-by-release history.
Items marked **[D]** require an explicit decision before implementation.

## Open work

- [ ] **Display polish (Phase 3).** The 1x display pass was verified.
  Review 2x with Brandon using actual desktop scaling: `GDK_SCALE` does not
  apply on Wayland. Recheck the tour, rate cells, and region alignment.
  This is a polish check, not a release gate.
- [ ] **Date and budget depth.** Calendar math and offline budget and
  portfolio templates have shipped. Further depth stays on the post-1.0 queue.

### Phase 10: Rendered preview

- [ ] **[D]** Keep the answers column as the preview by default.
  Do not embed WebKitGTK without a new decision; its install size and
  helper processes are disproportionate for a calculator. If a rendered
  view is ever justified, compare WebKitGTK 6.0 plus `pulldown-cmark` (mask
  math lines before rendering and keep theme and scroll position in sync)
  with a native Pango view. Pandoc stays an export path, not a bundled engine.

## Soulver 4 parity register

"Shipped" refers to the Quire behavior described here, not exact parity
with every Soulver edge case.

| Soulver 4 | Quire status |
|---|---|
| Variables / definition sheets | Shipped (Phases 1, 8) |
| Percent forms | Shipped (Phases 1, 7) |
| Totals / subtotals | Shipped (Phase 1); headings and plain totals bound plain math |
| Comments / headings / markdown structure | Shipped (Phases 0, 3) |
| Line highlighting | Shipped: reference and answer highlighting, plus the cursor-line band in v1.4.0 |
| Tags workflow | Shipped (Phase 8); tag sums are sheet-wide and reset only on a plain `total`, not on headings or tagged totals |
| Functions | Shipped (Phases 7, 8), including recursion and literal matching |
| Units | Shipped (Phase 6, additive numbat bridge) |
| Currency (manual snapshots) | Shipped (Phases 6, 9): offline-first ECB reference rates and manually entered snapshots, not live prices |
| Calendar / date math | Shipped (Phase 6, Jiff-backed date support) |
| Trip planning | Shipped (Phase 9, trip sheet template) |
| Autocomplete | Shipped (Phase 4, Tab completion) |
| Line numbers | Shipped (Phase 4, optional) |
| Agent-friendly CLI | Shipped (v1.4.0): `quire-cli` reads a sheet and prints answers as text or JSON |
| Budgets / portfolios | Shipped (Phase 9, offline templates and sheet primitives) |
| Rendered preview / sharing | Deferred; see [Phase 10](#phase-10-rendered-preview) |

## Completed phases

| Phase | What shipped |
|---|---|
| 0 | Workspace, project docs, and basic sheet-line classification |
| 1 | Evaluator with variables, percent forms, section totals, and errors with spans |
| 2 | GTK window, live evaluation, and separate results column |
| 3 | JetBrains Mono, paired themes, and markdown-aware sheet styling; the 2x check stays open |
| 4 | File open/save, recents, clean-sheet reload, editor toggles, and completion |
| 5 | Meson install, distribution metadata, MIME handling, icons, and tagged releases |
| 6 | Unit expressions, currency, and date math through the additive numbat bridge |
| 7 | Reverse percentage language, user functions, and stable line references |
| 8 | Sheet-wide tags, recurring amounts, definition-sheet workflow, and result formatting |
| 9 | Offline budget and portfolio primitives, with budget, portfolio, trip, and science templates |

## Release milestones

- **v0.1.0:** First tagged release with a built tarball.
- **v1.0.0:** Completed the Phase 6 to 9 baseline.
- **v1.1.0 to v1.2.0:** Added stress sheets and brought unit-aware calculations to mixed prose lines.
- **v1.3.0 to v1.3.1:** Added forward-reference passes and follow-up fixes.
- **v1.4.0:** Added the cursor-line band and `quire-cli`.
- **v1.5.0 to v1.5.3:** Added evaluation stats, diagnostics, and mortgage and freelance templates, then polished the tour.
- **v1.5.4 to v1.5.6:** Hardened reference passes, grammar, and result semantics.
- **v1.5.7 to v1.5.9:** Updated GTK styling, rejected invalid numeric results, and hardened CLI output and stats.
- **v1.5.10 to v1.5.12:** Repaired the script-test net and large-value rendering, repaired the unit-bridge family (datetimes, line references, mixed lines, bridged functions), and enforced the step budget and spec-exact clause selection.
- **v1.5.13 to v1.5.14:** Repaired the editor's input handlers over pure cursor helpers, hardened the document lifecycle and desktop integration, and validated the currency cache path.
- **v1.6.0:** Shipped quire-cli beside the app in installs and tarballs, with offline currency parity and a JSON error flag; surfaced editor I/O errors and indexed function definitions.
- **v1.7.0:** Added the caret-focus reference highlight: the caret's line bands its &N targets and a referenced line tints the tokens pointing at it.
- **v1.8.0:** Added the live selection sum: two or more selected answers show their dimension-checked sum in the header.
- **v1.9.0:** Amended the Numbers grammar: underscore separators and hex/binary literals parse on both engine paths.
- **v1.10.0:** The two dev torture sheets left the template menu; they show under QUIRE_DEBUG=1.
- **v1.11.0:** Refactor batch: eval.rs split into submodules, typed FnParam parameters, shared date/assignment helpers, QuireView removed.
- **v1.11.1 (2026-12-28):** Added save conflict protection and strict UTF-8 validation on open and reload.
- **v1.11.2 (2026-12-28):** Preserved quantity precision in calculations and reported unavailable exchange rates.
- **v1.11.3 (2026-12-28):** Grouped automatic line reference renumbering with the edit in undo history.

## Deliberately skipped (markdown-app research, 2026-10-05)

Recorded so future sessions do not re-litigate: smart punctuation and
typographic quotes (hostile to literal math input), typewriter and
focus/Hemingway modes (prose-drafting aids; revisit only by request),
image paste and asset management, footnote and grid-table editor UIs,
spellcheck in v1 (the path if ever wanted: libspelling with math lines
excluded), pandoc as a bundled engine, and WebKitGTK as a preview pane
(see [Phase 10](#phase-10-rendered-preview)).
