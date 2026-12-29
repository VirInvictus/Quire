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

## Where this stands (updated 2026-12-28, v1.11.1)

v1.11.0 is the refactor batch (#48, #50): eval.rs split into
eval/{mod,tags,mixed,bridge,codegen,scalar}.rs (mod.rs holds the
shared state and the fixed-point loop plus the whole test module),
`Stmt::FnDef` parameters became `FnParam::Name | Literal(f64)` with
zero string-to-f64 re-parsing, `is_date_shape` lives in tokens.rs
and `split_assignment` in parser.rs (lib.rs's is_assignment and the
bridge's let seeding both ask them), and the empty QuireView
subclass is gone - the editor is a plain sourceview5::View.

v1.10.0 moves the two dev torture sheets out of the template menu
(#51): they show only under QUIRE_DEBUG=1, while templates.rs
menu_templates() filters the menu and the test net keeps running
the full TEMPLATES list so the gated sheets stay covered.

v1.9.0 amends the Numbers grammar (#47): underscore digit
separators between digits and 0x/0b literals (parsed through u64;
a 0x/0b prefix with no readable digits is BadNumber, while a space
keeps `0 bytes` a plain zero plus a unit - the hex check runs
BEFORE the decimal scan so hex `e` digits cannot trip the exponent
refusal). spec.md Numbers amended in the same commit.
v1.8.0 adds the live selection sum (#46): quire_eval::sum_lines
(dimension-checked, scalar/quantity like total, None under two
answered lines or on a mixed-dimension selection) observed through
selection-bound mark moves and reported to a headerbar subtitle
label styled in APP_CSS. v1.7.0 adds the caret-focus reference highlight (#45): a pure
planner (refs::ref_highlight - target lines + referencing token
spans in CHARS) feeds two TextTags (full-height accent band on
targets, token tint on referencing spans) refreshed alongside the
cursor band with a RefHighlight signature memo; colors ride the
palette accent and flip with apply_theme. The welcome sheet's Line
references section carries the tour comment.
v1.6.0 closes the CLI/GUI parity batch: quire-cli reads the offline
ECB cache, JSON failed lines carry `"error":true`, the CLI gains
--version and `--` handling with honest stdin errors, and the meson
install and release tarball ship quire-cli beside quire. On the GUI
side, open/recent/save-as failures report on the title bar, menu
labels escape GTK mnemonics, Ctrl+C copies answer values without
alignment padding, and index_sheet indexes function definitions
while excluding the total/answer keywords.
v1.5.14 hardens the document lifecycle and desktop integration: the
currency cache validates fetched XML and writes atomically,
settings::install precedes every settings::get (startup no longer
aborts on an uninstalled schema), the file monitor filters events
and skips its own writes (a save no longer self-reloads; an external
write still reloads), load() clears per-sheet state, the dark/light
flip restyles scheme + band + answers through page.apply_theme, the
app opens command-line files (HANDLES_OPEN + Exec=quire %f) and
re-activates the single window, and quire.lang styles trailing
comments, drops +-prose from math lines, and colors &N-led lines.
v1.5.13 fixes the three GUI input bugs (the Ctrl+click checkbox
off-by-one, the Ctrl+B hang and word extraction, Tab completion's
line-start-only rule and trailing-space corruption) by extracting
the pure cursor, completion, and checkbox-offset helpers into
GTK-free modules with headless tests (the refs.rs pattern), and
makes the answers column single-pass with the debug stats sharing
that evaluation.
v1.5.12 enforces the per-line step budget (exponential recursion
fails its own line as "computation budget exceeded" in a fraction of
a second instead of freezing the app) and makes clause selection
spec-exact: literal patterns before general clauses, nearest
definition wins, repeated literal patterns are distinct slots, and
keyword-named definitions report the keyword. The bridge guard
follows the same rule.
v1.5.11 repairs the unit-bridge family: datetimes seed as parseable
`datetime(...)` calls (stored datetime variables and `&N` refs to
datetime lines compose), `&N` substitution parenthesizes, skips
comments, and follows the scalar path's blank default (prose targets
and cycles stay blank; self-refs report the scalar message in one
pass), mixed prose lines never grow bridge-error cells and digit-led
mixed lines carry tags, and bridged functions capture sheet variables
(callees emit before callers) while literal-pattern clauses compile to
one guarded definition or refuse the unit path cleanly.
v1.5.10 repairs the script-test net (a genuine backward reference and
two-hop chain in line-refs.quire, mixed-line expectations in the
runner, a Phase 6-9 hostile corpus), stops large finite values
reading "inf" under an answer-decimals setting or saturating in
Hex/Bin at and above 2^53, removes the probe11 example and its
hardcoded
home path, and reconciles spec/README/AGENTS drift with shipped
behavior (unit addition keeps the right-hand unit, `5300 g`; datetime
rendering is the zone abbreviation; the dated-snapshot contract
matches split_tags; the reference shelf cites only clones still on
disk).
v1.5.9 handles CLI stdout errors and reuses the results of one
evaluation for both CLI output and statistics.
v1.5.8 rejects non-finite bridge quantities and malformed
scientific literals before they can affect sheet state.
v1.5.7 pins vir-gtk 1.5.0. Pressed buttons use the shared raised
background tone in place of the red flash.

v1.5.6 shipped the audit's third tranche - result
semantics (an overflowing total fails OutOfRange instead of
crashing the renderer; tomorrow/yesterday compose inline and the
mixed skeleton keeps date words around an operator; multi-tag
totals take the union of the tags' lines; quire-cli --json escapes
RFC 8259-clean). Before it, v1.5.5: the grammar front-end (the
`->` arrow token owns its two bytes; unary plus parses, in the
expression path and the mixed skeleton alike; function parameter
lists are strict grammar with negative literal patterns). Before
that, v1.5.4: the first tranche - three fixes in the
line-reference re-pass machinery (call frames no longer swallow
the missed-reference set; the fixed-point loop settles on the
rendered fingerprint alone from pass 1, so cycles stop burning
the cap; a failed target poisons a bridge ref with its own error
instead of masking as "no result"). Before that, v1.5.3 and the
phases it carried: Phases 6-9 are complete, and the full
Soulver-depth surface is live on the starter page - mixed lines now
carry units through the engine, so a lab-notebook sentence with one
number and one unit answers on its own line: arithmetic with implicit multiplication
(`2pi`, `3(4+5)`; the mixed skeleton parses strict), percents
including the reverse questions in words, variables, totals, tags,
mixed lines, functions with recursion and multi-clause matching,
line references that follow their target lines (the follow-refs
toggle, default on; GtkTextMark identity plus the pure refs.rs
convergence module: the fourth attempt, after three cascade-stripped
ones), dates (jiff-backed), recurring amounts (rate quantities
through the numbat bridge; `$` is decoration), currency (ECB,
offline-first; its own spec section since the amendment pass),
units (numbat embed), Tab completion over sheet and engine names,
dated snapshots, templates, answer-decimals setting, format cycling,
hover tooltips, and token-level error highlighting. The app renders
sheets at 20px JetBrains Mono in Kanagawa Dragon/Lotus through
vir-gtk, with the custom `quire` language spec, scheme pair,
renderer-drawn answers column, token-level error underlining, and
hover tooltips. Packaging: Meson wrapper, desktop file, AppStream
metainfo, hicolor icons, mime package, tag-gated release CI with
server-side verbatim notes.

Post-1.0 queue: dates depth, budget/portfolio depth, the Phase 10
preview gate (recorded default: never), and Brandon's display
passes - the tour's new sections, the rate cells, and the region
alignment deserve eyes; they gate polish, not the release. (The
agent-friendly CLI shipped in v1.4.0 as `quire-cli`.)

## Stack

- Rust 2024 workspace: `crates/quire-eval` (engine with no GTK or
  I/O dependencies), `crates/quire` (GTK4 app), and
  `crates/quire-cli` (headless CLI).
- The engine embeds `numbat` (default-features off: no network code,
  no plotly) as the unit layer behind spec.md "Unit expressions".
  This raises the workspace Rust floor to numbat's 1.88. Bridge
  facts that bite (crates/quire-eval/src/units.rs):
  - The prelude loads once per process into a thread-local master
    `Context`; every evaluation pass clones it. Never interpret the
    prelude per pass (30-170 ms).
  - numbat answers `let` statements with `Continue`, not a value:
    assignment lines compile to `let name = rest` plus a trailing
    `name` reference.
  - Statement seeds separate with newlines; numbat has no `;`.
  - `knows_unit` probes `1 <name>`: prefixed forms (`kg`) are not
    registry names.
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
- Packaging is Meson wrapping cargo (the house shape): `meson.build`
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
- Programmatic sheet-text rewrites have exactly one sanctioned
  shape (the self-updating refs in refs.rs + page.rs): identity in
  GtkTextMarks, never text diffs; splices applied with the
  evaluation handler blocked inside begin_irreversible_action. A
  rewrite that fires `changed` re-enters this pipeline and cascades
  (three stripped attempts prove it). set_text collapses every mark
  to offset 0: every load path must rebuild the mark set (load()
  does).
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
  &N translation (a rendered money rate may legitimately
  re-introduce a `$` the engine reads natively).
- units::render polishes the engine's numerator-less rate display
  (`1200 month⁻¹`) into the sheet's own form (`1200 /month`). The
  displayed form must stay parseable source: totals, tag sums, and
  &N refs re-feed rendered values to the engine. Sums over mixed
  periods display in the LARGEST period involved (numbat's choice).
- The keyword `of` tokenizes to its own `Tok::Of`, never an
  Ident - any word-level matcher (the reverse-percent phrases, the
  mixed skeleton) must accept both spellings. The reverse-percent
  recognizer runs BEFORE the mixed skeleton (its word-operator
  `of` would otherwise multiply the phrase into nonsense).
- The tokenizer's `push()` helper is SINGLE-BYTE: a multi-byte
  token (`->`) must push its own span and advance its own length,
  or the cursor lands mid-character (the v1.5.5 `->€` panic) or
  eats the next identifier (unspaced `->EUR` read `UR`).
- Function-def param lists are strict grammar (v1.5.5): each
  comma-separated slot is an Ident or a literal Num, optionally
  `-`-prefixed, stored as its text (`"-1"`). The old loop
  `_ => continue`d every unrecognized token, silently corrupting
  dispatch. Clause-literal binding skips anything that parses as
  f64 (the old first-char-digit test missed `-1`).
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
  also refuses branching self-recursion (a body calling its own fn
  more than once): numbat's VM has no step or depth cap and the
  scalar budget cannot see bridge work, so the exponential-fib shape
  must never seed; linear self-recursion compiles fine.
- The debug surface: evaluate_sheet_stats (lines, passes, capped)
  and quire-cli --stats on the CLI side; QUIRE_DEBUG=1 on the app
  side eprints per-burst lines/passes/cap/elapsed/column-px/over-
  cap/errors and refit_column counts over-cap answers. The full run
  over all 21 sheets: everything settles, zero cap hits.
- evaluate_sheet is a FIXED-POINT loop now (MAX_EVAL_PASSES = 8):
  each pass seeds the next with its outcomes so forward `&N`
  resolves. Settling compares RENDERED strings (Outcome::render) -
  never derived PartialEq, because datetime instants flap per pass
  while their render is minute-stable. Pass 0 settles only when
  nothing answerable was missed (Ctx.saw_unresolved_targets, set
  exactly where a `&N` misses a target that could still answer -
  the scalar LineRef None arm and the bridge's no-result site);
  every later pass settles on the fingerprint ALONE, because a
  pass that renders what the last pass rendered re-seeds the next
  one identically (v1.5.4: the old `&& !answerable` conjunct kept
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
- Every landed chunk updates the docs (see "Docs flow"): patchnotes
  bullet, roadmap ticks, spec on semantics, README on user-facing
  reality, this file on agent-facing reality. All five were current
  as of 2026-12-18.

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
