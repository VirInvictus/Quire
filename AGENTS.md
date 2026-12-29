# AGENTS.md

Guidance for coding agents working in Quire. Overrides the global
`~/.zcode/AGENTS.md` where they conflict.

## What this is

Quire: a Soulver-style notepad calculator for Linux. Plain-text
sheets, per-line live results in a right-hand column. Portfolio piece,
public, MIT.

## Document revisions

Open and monitor reload validate UTF-8 before changing the buffer or
file binding. The binding carries the GIO ETag from the last read or save.
Saving back to that file passes its ETag to GIO. A conflict leaves the
buffer and binding intact and points to Save As.

## Entry points and current scope

- The desktop app starts in `crates/quire/src/main.rs`. The window
  owns document commands and the page owns buffer editing, reference
  marks, evaluation, and answer rendering.
- The answers column and selection sum share one evaluation. Selection
  changes sum the stored outcomes using ordered, exclusive GTK bounds.
- Copy as Expression reads the stored outcome instead of the formatted
  cell. It checks that quantity expressions recover the stored units
  and magnitude before offering them in the editor menu.
- `crates/quire-cli/src/main.rs` reads a UTF-8 sheet from a path or
  stdin and renders it as text or JSON. File operands retain their OS
  representation through filesystem access.
- Both frontends use `crates/quire-eval`. Its `eval/mod.rs` owns the
  fixed-point loop and shared evaluation state. Scalar evaluation,
  mixed prose, tags, unit routing, and function code generation live
  in adjacent modules.
- See [spec.md](spec.md) for behavior, [roadmap.md](roadmap.md) for open
  work and decisions, and [patchnotes.md](patchnotes.md) for releases.

## Stack

- Rust 2024 workspace: `crates/quire-eval` (engine with no GTK or
  I/O dependencies), `crates/quire` (GTK4 app), and
  `crates/quire-cli` (headless CLI). The locked workspace requires
  Rust 1.92 and GTK 4.14. The GTK floor comes from `vir-gtk` enabling
  `gtk4/v4_14`. Recheck the locked Rust graph and unified GTK
  features when bumping dependencies, and build on the stated floor.
- The engine embeds `numbat` (default-features off: no network code,
  no plotly) as the unit layer behind spec.md "Unit expressions".
  See `crates/quire-eval/src/units.rs` for the bridge implementation.
  - The GUI seeds the rates cache at startup. The GUI and CLI use the
    same locked `numbat-exchange-rates` parser to validate snapshots.
    A background refresh updates only the file for the next launch.
    The first offline currency read fixes numbat's rate state for
    the process, so Quire guards cold reads and setters together.
  - The prelude loads once per process into a thread-local master
    `Context`; every evaluation pass clones it. Never interpret the
    prelude per pass (30-170 ms).
  - numbat answers `let` statements with `Continue`, not a value:
    assignment lines compile to `let name = rest` plus a trailing
    `name` reference.
  - Statement seeds separate with newlines; numbat has no `;`.
  - `knows_unit` probes `1 <name>`: prefixed forms (`kg`) are not
    registry names. Numbat's missing-ECB-rates error also identifies
    a currency unit and keeps it out of the scalar prose fallback.
  - numbat's error Display is short multi-line detail; the bridge
    collapses it to one compact line for the answers column.
- Plain GTK4, NO libadwaita. Styling goes through `vir-gtk` (a git
  dependency tracked on `main`, pinned by Cargo.lock; 1.4.3 is the
  floor - see the Alert gotcha below).
  `portal::init` + `connect_dark_changed` + resplice on every
  dark/light flip: `base_css` at the crate tier, the app sheet at the
  app tier via `palette.replace_tokens(APP_CSS)`.
- Editor surface: `sourceview5` 0.11 (needs the
  `gtksourceview5-devel` system package; CI's Ubuntu ships
  GtkSourceView 5.12, so NO version-gated features: the v5_16
  feature once red-ran CI).
- Packaging uses Meson 0.64 or later to wrap Cargo. `meson.build`
  at the root installs the binary, `data/`'s desktop file and
  metainfo, the `data/icons/hicolor` set, `data/mime/quire.xml`, and
  the gschema (compiled at install). `gnome.post_install` skips
  itself under DESTDIR, so the release job compiles the staged
  schemas by hand. The app's runtime extraction (fonts, lang,
  schemes, schema) is independent of the install; both alone are a
  working Quire. Tag-gated `release.yml` (pinned fedora:44) cuts the
  GitHub release and attaches the tarball.
- No third-party dependencies beyond what spec.md Architecture lists
  without asking first.

## Commands

From the repo root:

- `cargo build` / `cargo test` (workspace-wide)
- `cargo test -p quire-eval` for engine-only
- `cargo fmt` before committing
- `meson setup builddir --prefix=/usr` + `meson install -C builddir`
  for the full desktop install (never commits; builddir/ and stage/
  are gitignored, and the release job is the rehearsed version of
  this flow)

## VERSION

`VERSION` at the repo root and the workspace `version` in `Cargo.toml`
are one version carried twice: bump both in the same commit. Releases
tag `vX.Y.Z` with the matching patchnotes entry as the tag message,
verbatim, via `--cleanup=verbatim`. **Tag as you go** (Brandon,
2026-10-07, after 0.1.0 sat frozen through ten shipped features):
landed features bump minor, fixes bump patch - never leave value
accumulating under Unreleased.

## Docs flow (keep this in every landed chunk)

- `patchnotes.md`: every landed chunk appends a bullet under the
  unreleased version.
- `roadmap.md`: tick boxes the moment work ships; decision gates
  marked [D] get an explicit prompt before the work lands.
- `spec.md`: semantics changes update the spec FIRST or in the same
  commit; the spec is the contract.
- `README.md`: user-facing reality (features that exist, build
  requirements) updates when it changes, not "eventually".
- This file: agent-facing reality (stack facts, gotchas, status prose)
  updates in the same commit when it changes.

## Release flow

Commit and push verified work (the standing push grant in the global
file; force-pushes still need approval), wait for CI to go green, then
tag per the VERSION section above: annotated `vX.Y.Z`, the patchnotes
entry verbatim, `--cleanup=verbatim` (the global git-habit rules carry
the full procedure). The tag-gated `release.yml` cuts the GitHub release
and attaches the tarball. Keep the tag-as-you-go cadence: never leave
value accumulating under Unreleased.

## Hard-won rendering and language gotchas

- A GtkSourceView `.lang` needs a ROOT context whose id matches the
  language id, or the file loads, `language("quire")` returns Some,
  and the highlight engine silently does nothing.
- `extended="true"` regexes treat a bare `#` as a comment start: a
  header rule written `#{1,6}` degenerates to match-every-line. Keep
  such rules plain single-line matches.
- A `<match>` context styles only the matched span. Whole-line
  styling needs a `<start>`/`<end>` pair (the semi-highlighted-token
  bug).
- The Gutter widget ignores CSS backgrounds, and the view's
  below-text layer is clipped to the text window: the answers column
  tone and hairline are painted by the renderer widget's own
  `snapshot` before the line loop.
- GtkSourceGutterLines are 0-based buffer indices; engine sheet line
  numbers are 1-based.
- TextView CSS `line-height` clips glyph ascenders at any value: do
  not set it. Set the caret with the scheme's `cursor` style, not
  CSS. Prefer whole-pixel font sizes (20px): fractional font metric
  heights put every baseline off-pixel and GSK shaves glyph tops.
- Pixel-snap custom text draws (`align_cell` returns f32; round it).
- The renderer reads cell colors from the scheme (`quire:result` /
  `quire:error`); palette hexes are the fallback path.
- Sheet token design (Brandon's spec): variables render blue
  (`quire:variable`), numbers and operators render in the default
  foreground. The math-line context is a zero-width-lookahead
  start/end region: a consuming start would eat the identifiers
  before the identifier sub-context ever runs.
- A `vir_gtk::widgets::Alert` must be pinned at 1.4.3 or newer: 1.4.2
  held the response state only through the caller's Alert value, so
  the fire-and-forget build-wire-present-drop shape (what the close
  guard does) shipped dead buttons. 1.4.3 anchors the state to the
  dialog window; dropping the Alert value after `present` is safe.
- Self-updating refs (refs.rs and page.rs) use GtkTextMarks for line
  identity. Apply digit splices in `end-user-action` before GTK closes
  the undo group, with the evaluation handler blocked to avoid a
  cascade. Rebuild the marks from the buffer after GTK replays undo
  or redo. Loads also rebuild the marks because `set_text` collapses
  them to offset 0.
- Recurrence phrases ride the unit bridge (spec.md "Recurring
  amounts"): `quarter` registers at startup beside the prelude
  (`@aliases(quarters)` + `unit quarter: Time = 3 months`), and the
  unit fallback (`unit_line`) hands ANY scalar failure on a
  bridge-known name to the bridge - units, periods, date words - no
  whitelist, no slash gate (implicit multiplication made
  value-unit shapes parse, so the failures surface at evaluation).
  A bridge refusal falls back to the scalar funnel so the mixed
  lines' silence stands. Quantity-valued NAMES route on the touch
  alone (no unit word needed in the line; `bag * 2` works) -
  arithmetic over rate variables is how the budget template's
  leftover line lives.
- `$` before a digit is decoration twice over: the tokenizer skips
  the byte, and bridge source prep strips it textually BEFORE the
  &N translation (a stored money rate may legitimately
  re-introduce a `$` the engine reads natively).
- units::render polishes the engine's numerator-less rate display
  (`1200 month⁻¹`) into the sheet's own form (`1200 /month`).
  Bindings, totals, tag sums, and &N refs use units::value_source
  to seed the full stored magnitude with its unit expression. Sums
  over mixed periods display in the largest period involved.
- The keyword `of` tokenizes to its own `Tok::Of`, never an
  Ident - any word-level matcher (the reverse-percent phrases, the
  mixed skeleton) must accept both spellings. The reverse-percent
  recognizer runs BEFORE the mixed skeleton (its word-operator
  `of` would otherwise multiply the phrase into nonsense).
- The tokenizer's `push()` helper is SINGLE-BYTE: a multi-byte
  token (`->`) must push its own span and advance its own length,
  or the cursor lands mid-character (the v1.5.5 `->€` panic) or
  eats the next identifier (unspaced `->EUR` read `UR`).
- Function parameter lists use strict grammar. Each comma-separated
  slot becomes `FnParam::Name` or `FnParam::Literal(f64)`; literals
  can carry a leading minus. Clause dispatch matches literal slots
  by numeric value and binds only the named slots.
- Unary plus parses at unary minus's precedence, with the same
  depth guard (a `+` chain recurses like a paren chain); the mixed
  skeleton takes both signs, so `+ 2` answers 2 exactly as
  `- 2` answers -2 - the adversarial corpus's `+ 2` silence case
  graduated when this landed.
- tag_sums keeps (line, value) pairs, not bare sums: a multi-tag
  total is the UNION of the tags' lines through a BTreeMap keyed by
  line (a twice-tagged line counts once, spec.md "Tags"). Single-tag
  totals rebuild the Sum in sheet order, byte-identical with the old
  incremental push.
- The mixed skeleton's no-numbers gate admits a date-word-plus-
  operator skeleton (`tomorrow - today` answers the duration, spec
  "Dates"); a sentence that merely ends in `today` keeps no
  operator and stays prose. translate_date_words wraps
  tomorrow/yesterday translations in parens, or `2 * tomorrow`
  would leak the `+ 1 day` into the multiplier.
- Scalar overflow fails the line: finish_sum and the expression-
  form total both reject a non-finite subtotal as OutOfRange, and
  format_number/format_number_with guard non-finite as defense in
  depth (the renderer used to panic on `"inf".split_once('e')`).
- Bridge::eval rejects non-finite quantities as OutOfRange before
  assignments, references, or totals can store them. The tokenizer
  rejects a decimal glued to an exponent marker and digits as
  BadNumber before any fallback can discard or reinterpret it.
- apply_ref_plan applies relabels through refs::apply_relabels - a
  SIMULTANEOUS rename (pull every relabeled entry before
  reinserting). The mortgage template's consecutive derivation refs
  chain the relabel plan; a sequential keyed apply collapses the
  mark table onto one orphaned mark (Brandon's &26/&27/&28/&27 bug,
  v1.5.2).
- numbat resolves a seeded fn body's names at the fn's OWN
  definition: a body calling a fn defined later in the emitted source
  fails with "Unknown identifier", which the bridge refuses and the
  scalar error then masks (the v1.5.11 transitive-capture bug looked
  like `unknown name kg`). bridge_eval seeds callees before callers
  through fn_emit_order's post-order walk - alphabetical or sheet
  order both fail; the definition order in the SHEET is irrelevant.
  The same walk refuses what that engine cannot seed: mutually
  recursive definition cycles (self-recursion compiles - numbat
  registers the fn before its body) and one fn called at two arities
  on one line (one numbat signature per name; the guard compiles the
  demanded arity under the selector's literal-first,
  nearest-definition rule - the guard chain folds the literal
  clauses FORWARD so the latest-defined one is outermost). The guard
  also refuses branching self-recursion. A linear recursive function
  gets a private numbat definition with a remaining-call argument,
  plus a wrapper that preserves its sheet signature. Exhausting the
  200-call allowance fails the calling line.
- The debug surface: evaluate_sheet_stats (lines, passes, capped)
  and quire-cli --stats on the CLI side; QUIRE_DEBUG=1 on the app
  side eprints per-burst lines/passes/cap/elapsed/column-px/over-
  cap/errors and refit_column counts over-cap answers. The full run
  over all 21 sheets: everything settles, zero cap hits.
- evaluate_sheet is a FIXED-POINT loop now (MAX_EVAL_PASSES = 8):
  each pass seeds the next with its outcomes so forward `&N`
  resolves. Settling compares exact source for quantities and
  rendered strings for other outcomes, including minute-stable
  datetimes. Pass 0 replays if a missed target recorded in
  `Ctx.saw_unresolved_targets` went on to produce an outcome.
  That includes answered prose and leaves blank cycles alone.
  every later pass settles on the fingerprint alone (v1.5.4:
  the old `&& !answerable` conjunct kept
  every stable failure pointed at an Expression line burning the
  cap). A failed target poisons the ref with its own error on both
  arms - scalar and bridge - and inserts nothing: the target
  answered, no re-pass can help. Function-call frames CLONE the
  target set and merge it back after the body (a take would strand
  a forward ref above a call line, permanently blank); bodies
  refuse refs, but the merge is the frame's contract. Every other
  piece of sheet state restarts per pass. Genuinely cyclic sheets
  settle blank with no extra machinery (no cycle member is ever
  seeded).
- The recursion cap (200 quire-call levels) costs roughly 10 KB of
  stack PER LEVEL in debug builds. The app's 8 MB main thread is
  fine; Rust's default 2 MB test threads are NOT - heavy template
  or engine computes in tests run under with_big_stack
  (templates.rs). If evaluation ever moves off the main thread,
  give that thread a fat stack or lower the cap.
- Implicit multiplication (kalker's rule) lives on the expression
  path ONLY: `parser::parse_strict` is the mixed skeleton's
  grammar, so prose remnants never gain products. Because
  value-unit shapes (`5 kg + 300 g`) parse on the scalar path now,
  `unit_line` in eval/bridge.rs catches UnknownName failures on
  bridge-known names - the parse-failed route alone no longer
  reaches every unit line. Honest near-miss errors therefore
  surface from the first unknown name, not the parser.

## House rules that bite here

- spec.md is the contract: semantics changes update spec.md first.
- Never assume an installed font: the app bundles JetBrains Mono
  (SIL OFL 1.1, `crates/quire/resources/fonts/` with the license
  text) and installs it under `~/.local/share/fonts/Quire/` at
  startup, before GTK builds its font map. The language spec and
  schemes extract to `~/.local/share/quire/` the same way.
- Documents are plain UTF-8 files; no sidecars, no lock-in.
- Sheets are user data: the app never writes a sheet the user did not
  ask to save.

## Reference shelf (read-only, not ours)

Kept in `~/.gitrepos/` for Quire's benefit; never edit them, never
commit anything into them. A clone is removed once the last open
roadmap box citing it closes (2026-10-08 audit: gnome-text-editor,
gnome-calculator, and Marker were removed as absorbed; re-clone from
upstream if a closed citation ever reopens):

- `numbat` (MIT OR Apache-2.0): the embedded engine
  (`Context::new(BuiltinModuleImporter::default())`,
  `set_exchange_rates`). Kept as the semantics check for the
  dependency; its citations closed with Phases 6 and 8, but it is
  Cargo-linked, not just a shelf clone.
- `gtksourceview` (LGPL-2.1+, linked): the right-gutter renderer API
  behind the answers column; the markdown.lang fork source.

(2026-12-18 sweep: `notecalc3` and `Apostrophe` were found already
absent from disk while still listed as shelf entries. notecalc3's
last citation, the Phase 7 region-alignment box, closed with Phase
7; Apostrophe's Phase 7 citation closed with it, and the Phase 10
gate text names its own options without Apostrophe. Re-clone from
upstream if a closed citation ever reopens; AGPL code must never be
copied or translated into MIT-licensed Quire.)

(2026-10-08 second sweep: `kalker` removed - its last citation, the
Phase 7 implicit-multiplication box, shipped and ticked; re-clone
from upstream if an ambiguities question ever reopens it.)
