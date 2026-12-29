# Patchnotes

Newest first.

## v1.13.0 (2026-12-29): Copy answers as reusable sheet expressions

- Added (#80): the editor context menu can copy supported scalar and
  quantity answers as sheet syntax, preserving their stored precision
  and units. Ctrl+C still copies the displayed answer when there is
  no text selection.

## v1.12.0 (2026-12-29): Preserve the offline currency cache and report refresh results

- Added (#77): the manual currency refresh shows progress and reports
  success or failure, including whether a prior cache is still usable.
- Fixed (#82): refreshing after an offline currency calculation is safe.
  A background refresh saves rates for the next launch.
- Fixed (#84): the GUI and CLI use the engine's snapshot validation.
  Empty, unreadable, or invalid rates cannot replace a working cache.

## v1.11.6 (2026-12-29): Bound recursion in unit calculations

- Fixed (#66): linear self-recursion on the unit path fails the
  calling line when it exceeds 200 calls. Shorter calls keep their
  clause matching and unit dimensions.

## v1.11.5 (2026-12-29): Keep selection sums in sync with displayed answers

- Fixed (#76): a selection ending at the start of the next line
  excludes that line's answer in either selection direction.
- Changed (#81): the header sums the outcomes already used by the
  answers column. Moving the selection skips sheet evaluation, and
  editing the sheet refreshes both together.

## v1.11.4 (2026-12-29): Fix forward references and CLI paths, and verify build requirements

- Fixed (#69): a forward reference can use the answer from a later prose line.
- Fixed (#70): quire-cli opens Linux paths that contain non-UTF-8 bytes.
  The sheet itself still requires UTF-8.
- Fixed (#73, #79): documented Rust 1.92, GTK 4.14, and Meson 0.64 as
  the build minimums and aligned the Meson manifest with the install hooks.
- Changed (#78): kept the release chronology in patchnotes and focused
  the roadmap and agent guide on planning and current behavior.

## v1.11.3 (2026-12-28): Keep reference renumbering in undo history

- Fixed (#74): automatic line reference renumbering stays with the edit
  that moved the targets. Undo and redo restore both together and retain
  earlier editor history.

## v1.11.2 (2026-12-28): Preserve quantity precision and reject missing currency rates

- Fixed (#71): quantity variables, line references, and totals, including
  the selection sum, use the stored magnitude and units at full precision.
- Fixed (#72): explicit currency expressions and assignments report a rate
  error when rates are unavailable. The failed lines contribute no values
  to later calculations.

## v1.11.1 (2026-12-28): Protect sheet files from silent data loss

- Fixed (#68): saving a sheet that changed on disk reports the conflict
  and keeps your unsaved edits in the buffer. Use Save As to keep both copies.
- Fixed (#75): opening or reloading a file with invalid UTF-8 reports the
  encoding error and preserves the current sheet.

## v1.11.0 (2026-12-18)

- Internal (#48, #50): the evaluator split along its natural seams
  (tags, mixed-line recognizers, unit bridge, numbat code
  generation, scalar walk), function parameters became a typed
  `FnParam` enum instead of strings re-parsed per dispatch, and the
  date-shape and assignment-header rules each live in one shared
  helper. The unused `QuireView` GObject subclass is gone; the
  editor is a plain `sourceview5::View`. Behavior is unchanged
  except one corner the spec always intended: a function slot whose
  text parses as a non-finite float (`inf`, `nan`) was a literal
  pattern before and is a name now. The full suite, script sheets,
  and templates pass unchanged.

## v1.10.0 (2026-12-18)

- Changed (#51): the two dev torture sheets (Stress Test, Error
  Zoo) no longer appear in the template menu; they show only under
  `QUIRE_DEBUG=1`. The six user-facing templates are unchanged.

## v1.9.0 (2026-12-18)

- Added (#47): numbers read with underscore digit separators
  (`420_000`, `1_000.50`) and hex/binary literals (`0x215c`,
  `0b1010`) on both the scalar and unit paths, so the hex and
  binary answer formats round-trip. Malformed forms (`1_`, `0x`,
  `0b2`) fail cleanly as malformed numbers; a space keeps
  `0 bytes` a plain zero plus a unit. Numbers glued to
  underscore-led names (`2_x`) read as malformed separators now,
  where they were implicit multiplication before.

## v1.8.0 (2026-12-18)

- Added (#46): selecting two or more answered lines shows their
  dimension-checked sum live in the header. Scalars and quantities
  sum exactly like `total` (a scalar/quantity mix promotes the same
  way), a mixed-dimension selection shows nothing rather than lying,
  and the indicator hides when the selection drops below two
  answered lines. Presentation only: the sheet is never touched.

## v1.7.0 (2026-12-18)

- Added (#45): the editor traces the reference graph around the
  caret. A line carrying `&N` tokens bands each target line `N`,
  and a caret on line `N` tints the `&N` tokens on the lines
  referencing it - both directions, in the palette's accent, hidden
  whenever the caret's line has no reference in play. Presentation
  only: the tags never enter undo history and never rewrite the
  sheet.

## v1.6.0 (2026-12-18)

- Added (#40): `quire-cli` reads the same offline ECB cache the GUI
  keeps (currency sheets answer without the app), JSON failed lines
  carry `"error":true` so scripts never string-match error text, and
  the CLI gains `--version`, `--` end-of-options handling, a trailing
  newline on `--help`, and real stdin I/O error messages.
- Added (#42): the Meson install and the GitHub release tarball ship
  `quire-cli` beside `quire`, verified in the release job.
- Improved (#41): failed open, recent-open, drag-and-drop, and Save
  As operations report the error on the title bar instead of failing
  silently; Outline and Recent menu labels render underscores
  literally; `Ctrl+C` copies answer values without the region
  alignment's padding spaces; and the Outline indexes function
  definitions (never `total`/`answer`, which bind nothing).

## v1.5.14 (2026-12-18)

- Fixed (#31): the currency cache no longer reads GSettings before
  the schema installs (startup could abort on an uninstalled schema
  when a cached rates file existed), and a rates fetch validates
  before it touches the cache: a 10-second timeout, non-success
  statuses rejected, the body checked for the ECB envelope and rate
  entries, and the write lands through a temp file and atomic rename.
  A captive portal or ECB outage can no longer overwrite a working
  offline cache with an error page.
- Fixed (#32): the last-folder preference persists again (the write
  used set_string against a maybe-string key, which GIO rejected
  silently), and Save As no longer proposes `budget.quire.quire` for
  an already-saved sheet.
- Fixed (#33): saving a sheet no longer self-reloads it (cursor and
  undo history survive Ctrl+S; an external write to a clean sheet
  still reloads), loading a sheet clears stale per-line format
  overrides and restores the cursor band, New and New from template
  update the title, re-enabling follow-refs rebuilds its mark table
  so the first edit renumbers accurately, and the error-highlight
  memo compares sorted spans.
- Fixed (#35): the dark/light flip now updates the style scheme, the
  cursor band, and the answers column, not just CSS; the bundled
  scheme and language extraction compares file CONTENTS instead of
  lengths, so same-length updates (a hex color change) reach the
  extracted copies.
- Fixed (#36): Quire opens a sheet passed on the command line or
  from a file manager (`Exec=quire %f`, HANDLES_OPEN), re-activating
  a running instance raises the existing window instead of spawning
  a second one or stacking signal handlers, and the one-time process
  setup moved to startup.
- Fixed (#38): quire.lang styles trailing `//` comments as comments
  (not blue variables), stops highlighting identifier-plus-prose
  lines as math, and colors identifiers on `&N`-led expression lines.

## v1.5.13 (2026-12-18)

- Fixed (#28): Ctrl+clicking a task checkbox toggles the character
  inside the brackets again; the click used to delete the `[` and
  corrupt the line into `- x ] item`.
- Fixed (#29): Ctrl+B (go to definition) no longer hangs when the
  cursor sits on the sheet's first identifier, and finds the word
  wherever the cursor sits in or beside it instead of failing to
  match on every later line.
- Fixed (#30): Tab completion works on the identifier immediately
  before the cursor anywhere on a line (`5 kil<Tab>`,
  `x = groc<Tab>`, `(groc<Tab>`), no longer corrupts text when
  trailing spaces precede the cursor, and never triggers on a bare
  number.
- Refactored (#49): the answers column computes in one pass (the
  O(N^2) line scan and the redundant re-parse are gone), and
  `QUIRE_DEBUG=1` reports stats from the same evaluation that
  displayed the answers. The cursor, completion, and checkbox
  offset logic moved into GTK-free helpers with headless tests
  (the `refs.rs` pattern).

## v1.5.12 (2026-12-18)

- Fixed (#23): function clause selection follows spec.md exactly -
  literal-pattern clauses match before general ones and the nearest
  definition wins, so a general clause defined first no longer
  swallows the base case (`fact(n)` before `fact(0)` now answers
  120) and a redefinition under a new parameter name wins below.
  Repeated literal patterns in one clause are distinct slots
  (`f(0, 0) = 1` parses) while duplicate bindable names still fail,
  and `total(x) = x` reports "cannot assign to `total`" instead of
  an unrelated parse error.
- Fixed (#22): evaluation enforces its per-line step budget.
  Exponentially branching recursion such as `fib(45)` now fails its
  own line as "computation budget exceeded" in a fraction of a
  second instead of freezing the app, and branching-recursive
  functions refuse the unit path (the unit engine has no step cap of
  its own); normal sheets sit orders of magnitude under the cap.

## v1.5.11 (2026-12-18)

- Fixed (#24): a datetime stored in a variable or referenced with
  `&N` now seeds the unit engine as a parseable `datetime(...)` call,
  so `diff = end - start` and `&1 + 1 day` answer instead of failing
  with syntax errors.
- Fixed (#25): `&N` substitution on unit lines is parenthesized (so
  `2 / &1` over a rate keeps its dimension and `sqrt(&1^2)` over -5
  answers 5), ignores `&N` inside trailing comments, and follows the
  scalar path's blank default: a reference to prose or a cycle stays
  blank instead of showing a red error, and a self-reference reports
  the same "is this line" message in one pass.
- Fixed (#26): mixed prose lines never grow error cells on bridge
  failures (a missed calculation beats a false error), and digit-led
  mixed lines carry their `@tags` into tag totals.
- Fixed (#27): user functions called on unit lines capture sheet
  variables from their bodies, whatever order the definitions were
  written in, and literal-pattern clauses compile to one guarded
  definition on the unit path - `fact(5) * 2 kg` answers `240 kg` -
  while literal-only functions refuse the unit path with a clear
  message instead of the engine's raw parse error.

## v1.5.10 (2026-12-18)

- Security (#21): the ECB HTTP client moved to Rustls 0.23 and its
  TLS dependencies resolved to patched versions (landed on main
  after v1.5.9; released with this tag).
- Fixed (#34): a large finite number no longer displays as "inf"
  when the answer-decimals setting is active, and the Hex and Bin
  formats fall back to the standard rendering at and above 2^53
  instead of silently clamping to 0x7fffffffffffffff.
- Fixed (#39): the line-reference script suite now exercises a
  genuine backward reference and a genuine two-hop chain, the script
  runner pins expectations on mixed prose lines and reports exact
  source line numbers for repeated lines, and the adversarial corpus
  covers Phase 6-9 hostile inputs.
- Removed (#37): the probe11 debugging example, which hardcoded a
  developer home-directory path; quire-cli supersedes it.
- Documentation (#43): spec.md, README.md, and AGENTS.md reconciled
  with shipped behavior - unit addition keeps the right-hand unit,
  datetimes render the zone abbreviation, the dated-snapshot
  contract matches the code, and the reference shelf cites only
  clones still on disk.
- Documentation: put open roadmap decisions first and reconcile the
  Soulver parity register with shipped behavior (#44).

## v1.5.9 (2026-12-02)

- Fixed (#13): `quire-cli` exits quietly when a downstream command
  closes its output pipe. Other stdout errors report a diagnostic
  and exit with status 1.
- Fixed (#15): `quire-cli --stats` reports the passes from the same
  sheet evaluation that produced the plain-text or JSON output.

## v1.5.8 (2026-12-02)

- Fixed (#12): unit-engine functions such as `sqrt(-1)` now show
  "result out of range" when they produce infinity or NaN. Failed
  assignments leave the previous binding, `answer`, and subtotals
  intact. Overflowing quantity totals report the same error.
- Fixed (#14): scientific notation such as `1e3` or `1e-3 m` now shows
  "malformed number" on expression lines. The number is checked
  before unit or mixed-line evaluation can change its meaning.

## v1.5.7 (2026-12-02)

- Updated vir-gtk from 1.4.3 to 1.5.0 (`d37ef6e`). Pressing a
  button now shows a raised background tone in place of the red
  flash (vir-gtk issue #1). The lock update landed on November 20.

## v1.5.6 (2026-11-16)

- Fixed: a `total` that overflows (`9..9` at 308 digits, twice) no
  longer crashes the whole app. The scalar subtotal accumulated
  straight into infinity, and the answer renderer's e-notation parse
  panicked on it - `total` now fails its own line as "result out of
  range", exactly like `1e308 * 10` always did, and the renderer
  guards non-finite values as defense in depth.
- Fixed: `tomorrow` and `yesterday` compose in expressions. The bare
  words worked alone (`deadline = tomorrow`), but the inline
  translation only knew `today` and `now`, so `x = tomorrow - today`
  failed on an unknown name and the spec's own example - `tomorrow -
  today` answers a duration - demoted to prose. Both words now
  translate (parenthesized, so `2 * tomorrow` reads right), and the
  mixed-line skeleton keeps date vocabulary around an operator: a
  sentence that merely ends in `today` still stays prose, and
  `today + 30 days` as a bare line answers the datetime instead of
  the bare `30 days` it silently demoted to.
- Fixed: `total @a @b` sums lines, not tag instances. A line carrying
  both tags was added once per tag, doubling it in the multi-tag
  view; the spec always said a multi-tag total "sums lines carrying
  either tag", so the view now takes the union of the tags' lines
  and counts each line once (`total @work @tax` over a line tagged
  `@work @tax` and a line tagged `@work` is the sum of the two
  lines).
- Fixed: `quire-cli --json` emits RFC 8259 escapes. Control
  characters rode Rust's `\u{...}` string-literal syntax, which no
  standard JSON parser accepts; they escape as `\uXXXX` now, so
  `jq` and friends parse the output on sheets carrying hostile text.

## v1.5.5 (2026-11-16)

- Fixed: the conversion arrow `->` no longer corrupts the tokenizer.
  The two-byte token rode the single-byte push helper, which advanced
  the cursor three bytes for two and recorded a one-byte span: an
  unspaced `5 kg ->g` read `g`'s identifier wrong, and `->` followed
  by any multi-byte character (`->€`) landed the cursor mid-character
  and panicked the process on the char-boundary read. The arrow now
  owns its two bytes; a genuinely bad character after it is the
  honest, contained error.
- Fixed: unary plus parses. Classification has called `+7` an
  Expression since Phase 0 and the spec's operator list includes it,
  but the grammar only ever knew unary minus, so `+7` failed with
  "expected a value, found `+`". Plus is now identity at the same
  precedence, depth-capped exactly like minus - and the mixed-line
  skeleton takes it too, so `+ 2` answers 2 the way `- 2` always
  answered -2.
- Fixed: function-definition parameter lists parse strictly. The old
  loop silently swallowed every token it did not recognize, so
  `f(-1) = 0` registered the pattern `1` (dispatch corrupted: the
  clause could never match its own argument) and `f(a + b) = 1`
  quietly extracted `[a, b]`. Each comma-separated slot is now a name
  or a literal - and literals may be negative, so `f(-1) = 0` is a
  working clause. Anything else is a syntax error on the defining
  line.

## v1.5.4 (2026-11-16)

- Fixed: three bugs in the line-reference re-pass machinery, found by
  a deep engine audit. A forward reference sitting above a function
  call stayed permanently blank: the call frame took ownership of the
  sheet's missed-reference set and dropped it on return, so the pass
  loop never learned anything was left to resolve. Frames now hand
  the set back merged, on the error path as much as the success path.
- Fixed: a reference cycle (`&2` / `&1`) burned all eight passes and
  reported a false CAP HIT. Settling demanded both an unchanged answer
  column and no missed targets, but a pass that renders exactly what
  the last pass rendered can never produce a different next pass: the
  fingerprint alone ends the loop now, as the spec always said
  ("passes stop as soon as the rendered answers stop changing"). The
  pass-0 fast path keeps its guard, so dangling refs still settle in
  one pass.
- Fixed: a reference to a FAILED line inside a bridge-routed line
  (`&1 -> kg` under a dimension clash) masked the real error as
  "line N has no result" and re-armed the loop to the cap. A failed
  target now poisons the ref with its own error, exactly as the
  scalar path always did (spec.md "Poisoning"), and the sheet settles
  in one pass.

## v1.5.3 (2026-10-09)

- A current screenshot replaces the v0.1.0-era one: the welcome tour
  as it ships today - checklists, spoken and reverse percents, the
  breathing answers column - now embedded in the README and shipped
  in the AppStream metadata.

## v1.5.2 (2026-10-08)

- Fixed: pressing Enter above a block of line references could
  leave them stale or drag one backward. On the Mortgage template,
  two Enters above the headline turned &25/&26/&27/&28 into
  &26/&27/&28/&27 instead of &27/&28/&29/&30 - the summary lines
  then answered with the wrong derivation rows. Root cause: when
  references target CONSECUTIVE lines, the renumbering plan chains
  (each relabel's new label is the next mark's existing key), and
  the plan was applied sequentially into a label-keyed table, so
  every step silently evicted the next mark. The plan is now applied
  as the simultaneous rename it always meant to be, through a shared
  helper both the app and the tests exercise. Found by Brandon on
  the Mortgage template the same night it shipped; diagnosed by a
  three-agent research wave that converged on the same four lines of
  page.rs from three directions.

## v1.5.1 (2026-10-08)

- Typing and answering land in the same frame now. The evaluation
  idle ran at a priority a full frame behind the echo paint (the
  structural cause of a slight split between typing and seeing),
  and per-burst cost had crept to ~90 ms on the welcome sheet.
  Three fixes: evaluation moved onto the view's frame clock (update
  phase, so answers paint with the text), knows_unit probes are
  memoized per process (the stress sheet's 24 prose words cost
  33 ms in master-clone probes alone; now 0.12 ms for the whole
  sheet), and the re-pass flag only fires when a missed reference
  points at a line that can still answer (dangling refs stop
  forcing a wasted confirm pass). The outline menu is no longer
  rebuilt per keystroke, and error highlights skip rebuilds when
  the error set is unchanged.

## v1.5.0 (2026-10-08)

- The template menu grows into a small library: a Mortgage
  walkthrough whose top-of-sheet headline cites its own derivation
  through forward references (monthly payment, everything you pay,
  what the bank keeps, the payoff date - all resolved from the
  algebra below), and a Freelance invoice where the relative
  percent forms do the discount and the VAT (`subtotal - 5%`,
  then `* 21%`).
- The welcome sheet is a richer first impression: a compound-
  interest line worth keeping, and a Where-to-go-next section
  pointing at the template menu (plain text by design - the menu is
  one click away, and clickable cross-document links would drag in
  file resolution for no calculation gain).
- The debug mode: `evaluate_sheet_stats` and `quire-cli --stats`
  report the fixed-point pass count and whether a sheet ever
  exhausted the pass cap; `QUIRE_DEBUG=1` makes the app eprint
  per-burst diagnostics (lines, passes, cap, elapsed time, column
  width, over-cap answers, error count). The full run over all 21
  shipped sheets: everything settles, zero cap hits, fastest path
  everywhere forward references are absent.
- Template-authoring lessons now pinned by the suite: two-word
  names never bind as assignments, `total` cannot be an assignment
  name (it is the keyword), and a template's forward references
  must be counted against the final layout.

## v1.4.0 (2026-10-08)

- The caret's line carries a subtle band: a full-height background
  tag in the palette's raised card tone, following every caret move
  and repaint on theme flips. Implemented as a plain TextTag after
  the reserved snapshot-layer hook turned out to be unexposed in
  sourceview5 0.11 - zero custom paint, and tag applications sit
  outside the undo stream, so moving around never pollutes undo
  history.
- `quire-cli` joins the workspace: a sheet in, its answers column
  out. Plain text mirrors the sheet's shape with the answer column
  right-aligned; `--json` emits one object per line with the raw
  text and the answer. Stdlib-only by house rules, and it rides the
  same engine, so sentences-with-units work at the terminal too
  (`the stock measures 2 mol/L` answers `2 molar`).
- The Error Zoo's Units that fight section now teaches what it
  exhibits: adding Mass to Length fails with the clash named, while
  multiplying units composes (`2 kg * 3 m` is `6 kg*m` - torque
  territory, not a bug).

## v1.3.1 (2026-10-08)

- The answers column breathes: it sizes to its widest visible
  answer (between 168px and 320px) instead of a fixed width that
  clipped every date and any large number. Measured with the same
  widget-font layout the cells draw with, recomputed once per
  evaluation burst; past the 320px ceiling answers ellipsize and
  the hover tooltip carries the full text, as before. Verified on
  the desktop: the tour's date cells render in full.

## v1.3.0 (2026-10-08)

- Forward line references resolve: `&67` on line 65 answers with
  line 67's result. The spec always promised references to "any
  line, above or below", but the engine evaluated one strict
  top-down pass, so anything pointing downward stayed blank
  forever. The sheet now re-evaluates - whole-sheet passes seeded
  with the previous pass's results, stopping when the rendered
  answers stop changing (a cap of 8 bounds it) - so chains resolve
  one link per pass and a summary line at the top of a section can
  cite the derivation at the bottom. Cycles never ignite: no line
  in a circular chain is ever seeded, so a cycle stays blank
  rather than showing a wrong number, and sheets without forward
  references still cost exactly one pass. Unit lines resolve
  forward too (`&2 kg * 2` over `3 kg` answers `6 kg`). The starter
  sheet's Line references section demos it live: a backward ref and
  a forward ref, both answering.
- A research wave (three agents: engine design, reference-app
  semantics, app blast radius) drove the design. The interesting
  negative result: iteration-as-cycles (a Newton's-method guess
  referencing itself) does NOT work under re-pass evaluation -
  cycles never ignite and seeds reset each pass - so converging
  iterations stay with recursive functions, where they are already
  sound.

## v1.2.0 (2026-10-08)

- Sentences carry units through the engine: the mixed-line skeleton
  evaluates through the unit engine when it holds one - `the stock
  solution measures 2 mol/L` answers `2 molar`, `the sample weighs
  0.101 g` answers `0.101 g`, trailing periods and commas are glue.
  The surviving words must sit the way numbers and units sit in
  math: a number may lean on its unit, units may stand together,
  and a bound name next to anything stays prose. This is the
  feature that makes a lab notebook read like a lab notebook.
- The Complex Sample is rewritten as that lab notebook: sentences
  carry the numbers, derivations keep their own lines when they
  deserve the room, and everything referenced later is bound with
  `=` in the paper's notation. Building it surfaced two name
  collisions (numbat claims `mean`, `std`, and the word `second`
  is the seconds unit) and the notebook words around them.

## v1.1.0 (2026-10-08)

- Two dev torture sheets join the template menu, built to stress and
  confuse the renderer on purpose. The Stress Test loads layout
  edges: wrapped long lines, a 45-character answer next to short
  ones, region-alignment padding, tab-led lines, blank forward
  references, very long names and tag runs, and unicode prose. The
  Error Zoo loads every contained failure family at once - division
  by zero, out-of-range powers, malformed numbers, unbalanced
  parens, unknown functions and names, dead references, recursion
  depth, arity clashes, fighting units, keyword misuse, and hostile
  text - each error caged to its own line while the sheet keeps
  computing past the last cage. If a cell overlaps, an error leaks,
  or anything misbehaves, the sheet names the finding.
- Two better error messages fell out of building the zoo: unit
  dimension clashes now surface the engine's own wording (`3 kg +
  5 m` names Mass versus Length instead of "unknown name kg"), and
  a bare period word in dead algebra reads as the unit it is, with
  numbat's suggested fix attached.
- Finding, documented: the recursion cap (200 levels) costs about
  10 KB of stack per level in debug builds - fine on the app's
  8 MB main thread, over the budget of Rust's default 2 MB test
  threads, so heavy template computes in the suite run under a
  big-stack harness.

## v1.0.0 (2026-10-08)

- 1.0: Phases 6 through 9 are complete and the Soulver-depth surface
  is whole - arithmetic with implicit multiplication, every
  percentage form including the reverse questions in words,
  functions with recursion and dimension-checked unit paths,
  self-updating line references, dates, recurring amounts, currency,
  units, math functions, tags, mixed lines, completion, and the
  template menu.
- Ctrl+click a math line and it explains itself: a popover shows the
  line's operations bottom-up, each as `operands = value`, evaluated
  in full sheet context so variables, references, and function
  bodies resolve. A relative percent reads in the sheet's words
  (`200 + 15% (of 200) = 230`). Unit lines and prose do not break
  down.
- Task lists: a list line may open with a GFM checkbox
  (`- [ ] plan the trip`); Ctrl+clicking the box toggles it as a
  plain user edit undo reverses. Checkboxes never enter the math.
- The region model: within each heading region, scalar answers
  align on the decimal point - integer answers pad so their implied
  dot sits where the region's fractional dots are. Quantities,
  errors, hex and bin keep their shapes.
- Definition sheets read as a table: the Outline popover lists every
  bound name beneath the headings; picking one lands on its line,
  with the answers column as the values and trailing comments as
  the notes.
- The template menu grows to four: budget (now with budget-vs-
  actual paired `*_actual` variables and a variance section where
  positive means under budget), portfolio, trip (dates for the
  countdown, rates for per-day costs, currency for the spend), and
  a Complex Sample - a scientist's worksheet running the ideal gas
  law, Arrhenius activation energy, triplicate statistics with a
  sample standard deviation, a dilution, Henderson-Hasselbalch pH,
  projectile range, and combinatorics through recursive functions.
- Two engine primitives the new sheets demanded: the prelude's math
  functions route to the unit engine (`sqrt(144)` is 12,
  `sin(30 deg)` is 0.5 - before, `log(100)` silently answered 100
  through the mixed skeleton), and quantity totals finish inside
  expressions (`whole = total` over money answers `990 EUR`). Date
  words call their functions mid-line too: `today + 30 days`.

## v0.10.0 (2026-10-08)

- Tab completion reaches the engine: completing a word now offers
  the sheet's names above the cursor plus units and their aliases
  (`hours`, `kilometer`) and prelude variables - the unique-match
  rule is unchanged, so Tab still inserts only when one candidate
  remains. Three numbat edges are documented in the engine:
  prefixed symbols (`kg`) and typechecker constants (`pi`) evaluate
  fine when typed but are not candidates, and currency codes can
  never safely be ones (the currencies module bakes the exchange
  rates into its unit values at load time, so it may only ever load
  on demand).
- The Phase 6 spec amendment pass: a doc-drift audit found seventeen
  drifts and the contract now tells the truth everywhere. Three were
  code fixes - percent-bodied functions refuse the unit path (the
  spec always said so; the code silently seeded them with plain
  division, changing their meaning), line references in function
  bodies are refused (sheet-positional like `total`; a body ref
  would silently re-aim when lines shift), and a currencies pre-load
  that briefly NaN'd every conversion was reverted for the load-time
  reason above. The rest were words: Currency gained its own spec
  section (the cross-reference had dangled since Phase 6), the Tags
  Summing and Functions Recursion bullets no longer contradict their
  own later amendments, the Testing section describes the per-
  feature corpora, and the Expression shape lists the `&N` rule.

## v0.9.0 (2026-10-08)

- Implicit multiplication, kalker's rule: a number, bare name, or
  `(` directly after a value multiplies - `2pi`, `3(4 + 5)`,
  `(1 + 2)(3 + 4)`, `2 3` - at the same precedence as `*`,
  left-associative (`1/2pi` is `(1/2)*pi`), with power binding
  tighter and `name(` staying a function call. The starter sheet
  gained a "Math, the way you jot it" section, and the ambiguities
  corpus ships as its own folder (`tests/scripts/ambiguities/`).
- Two riders the parser change forced, both userspace-preserving:
  the mixed-line skeleton now parses with implicit multiplication
  off, so a prose remnant like `I paid $5 for milk` with milk bound
  stays prose exactly as before; and the unit fallback generalized -
  a scalar failure on any name the unit engine knows hands the line
  to the bridge, because value-unit shapes parse on the scalar path
  now. Near-miss errors surface from the first unknown name instead
  of the parser (an honest error either way).

## v0.8.0 (2026-10-08)

- Reverse percent questions answer in words: `220 is 10% on what` is
  200, `180 is 10% off what` is 200, `20 is 10% of what` is 200, and
  `30 is what percent of 200` is 0.15 (`what %` reads the same). The
  find-the-percent answer is the percent itself in Quire's
  percent-is-its-fraction convention, so it composes like any value
  (`answer * 200` is 30). The value and the percent sides may be any
  expressions (`2 * 20 is 10% of what` is 400), the words match
  case-insensitively, and a near-miss keeps the old behavior (an
  honest error on expression lines, silence on prose). These phrases
  previously grew red error cells; they were the roadmap's last
  missing percent forms.

## v0.7.0 (2026-10-08)

- Recurring amounts: `$1200/month`, `950 / month`, `60/quarter`
  answer as rate quantities - the answer keeps the written period
  (`1200 /month`), rates add across periods, join totals and tag
  sums dimension-checked, convert explicitly (`1200/month -> 1/day`
  is `39.4259 /day`), and multiply by durations into plain amounts
  (`950/month * 12 months` is `11400`). Periods: day, week, month,
  quarter (three months, registered into the engine at startup),
  year, singular or plural; a quarter is 91.31 days, a month
  30.4368. The gate decided Soulver's own model over the old
  "normalize to per-day" sketch: a forgotten `/month` in a budget
  now fails its total loudly instead of under-counting silently.
- `$` before a number is decoration everywhere: `$5.60 * 3` is 16.8
  and `$1200/month` is a plain rate. Classification had accepted
  `$`-led lines since Phase 0; the tokenizer now backs it (a stray
  `$` still errors). Currency remains ISO-code syntax
  (`50 USD -> EUR`); `$` never names one.
- Two riders the feature surfaced: arithmetic over quantity-valued
  variables routes to the unit engine on the touch alone (`bag * 2`
  works; the budget template's leftover line needs it), and the
  answers column renders through the engine's display path, which it
  had bypassed - datetime cells had shown the engine's debug form
  since 0.6.0, and bare rates now read `950 /month` rather than
  `950 month⁻¹`.
- The budget template migrated to rates (its income mixes `/month`
  and `/year`; sums over mixed periods display in the largest
  period involved), and the starter sheet gained a Recurring amounts
  section.

## v0.6.0 (2026-10-07)

- Self-updating line references: `&N` follows its target when lines
  shift. Insert, delete, or paste above a reference and the token is
  rewritten in place so it still names its line; a ref whose target
  line is deleted follows the line that takes its place; undo and
  redo revert cleanly. Loading a sheet never rewrites anything (refs
  read as authored until a line actually moves), and the `&N` text
  inside comments, prose, and function bodies is never touched: only
  refs the engine resolves participate. Menu toggle: "Follow line
  references", on by default; off restores the purely positional
  reading.
- How it works (the fourth attempt; the first three cascaded into
  `&11 -> &111 -> &1112` and were stripped in 0.5.1): every
  referenced line carries an invisible right-gravity GtkTextMark
  that rides every edit inside the buffer's btree, so the sheet's
  structure is tracked by the editor itself, never by diffing text.
  The debounced pass reads the marks and renumbers only what
  drifted, in one batched splice with the evaluation handler
  blocked and the edit marked irreversible: the pipeline cannot
  re-read its own output, and undo or redo of the user's edit
  converges the digits back instead of fighting the rewrite. The
  convergence logic is a GTK-free pure module (refs.rs, 20 table
  tests: inserts, deletes, pastes, chained refs, colliding marks,
  forward refs, hand-retyped digits, the undo round-trip).
- The welcome sheet's reference tour line reflects the new
  behavior.

## v0.5.1 (2026-10-07)

- The &N renumber cascade fix: pressing Enter or Backspace near a
  `&N` reference caused the refs to cascade into garbage (`&11`
  becoming `&111`, then `&1112`, then merging with the next line).
  Two bugs compounded: the renumber pass used `buffer.set_text()`
  (replacing the entire buffer, resetting scroll and cursor), and
  the re-entry guard was missing (each targeted edit fired
  `changed`, which queued another renumber pass on the intermediate
  text). The fix: targeted per-token edits (only the shifted refs
  are rewritten, in place, back to front) and a re-entry guard that
  blocks the evaluation pass during application. Verified live:
  inserting a header above `&1 * 3` renumbers to `&2 * 3` with the
  viewport stable.

## v0.5.0 (2026-10-07)

- Mixed-line evaluation: prose lines whose words strip to a
  complete expression answer with it - `50 apples at 3 each` is
  `150`, `2 coffees plus 1 tea` is `3`. Word operators map
  (`at`/`of`/`times` multiply, `plus` adds, `minus` subtracts),
  unknown names drop as prose, and failures stay silent: mixed
  lines never grow error cells. spec.md gained the Mixed lines
  section; the tour demos the shape.
- Multi-clause functions with literal-pattern matching: `fact(0) = 1`
  and `fact(n) = n * fact(n - 1)` make recursive functions work -
  clauses with literal parameters match before variable ones, and
  redefining a clause replaces its predecessor (like variables).
  Forward line references: `&N` pointing below or at a not-yet-
  answered line is blank (no cell) instead of erroring - the line
  fills in when the target produces a value. spec.md gained the
  Mixed lines section and the Functions recursion-and-clauses
  clause; the tour gained a Recursion section.

## v0.4.1 (2026-10-07)

- The &N renumbering wiring lands: 0.4.0 shipped the renumber
  primitive and claimed references follow their targets, but the
  primitive had no caller - the claim was premature. The buffer now
  diffs every change against the previous text and rewrites moved
  refs in place, verified live (a header inserted above `&1 * 3`
  renumbers to `&2 * 3`, answer unchanged). The rewrite also keeps
  the `&` prefix (an early live test produced bare `3 * 3`).

## v0.4.0 (2026-10-07)

- Line references: `&N` in an expression answers with sheet line
  N's result - lines above only, a failed referenced line poisons
  the referencing line, and a no-result line fails with "has no
  result". References work in scalar and unit expressions alike
  (they translate to the referenced value), and their results join
  `answer`, totals, and tags. The app renumbers `&N` tokens in
  memory when insertions and deletions shift lines, as part of the
  same edit; the sheet on disk only ever shows what you typed or
  approved. spec.md gained the Line references section.
- Token-level error highlighting: each failed line underlines the
  exact token that failed in red, in the sheet itself - hover the
  cell for the full message, see the underline for the location.
  Cleared and reapplied on every evaluation pass.
- Mixed-line evaluation: prose lines whose words strip to a
  complete expression answer with it - `50 apples at 3 each` is
  `150`, `2 coffees plus 1 tea` is `3`. Word operators map
  (`at`/`of`/`times` multiply, `plus` adds, `minus` subtracts),
  unknown names drop as prose, and failures stay silent: mixed
  lines never grow error cells. `total`/`answer`, tags, and line
  references never enter a mixed skeleton. spec.md gained the
  Mixed lines section; the tour demos the shape.

## v0.3.0 (2026-10-07)

- Functions reach the unit engine: unit lines call user functions
  and numbat dimension-checks them - `twice(x) = x * 2` makes
  `twice(2 kg)` answer `4 kg`. Only the functions a line calls are
  seeded, definitions whose bodies use `total`/`answer`/percent
  stay scalar-only, and function names colliding with numbat
  builtins (`double` is a prelude constant) fail just the calling
  lines. The bridge also went stateless: every unit evaluation
  clones the pristine master context, so mid-sheet redefinitions of
  functions and variables apply immediately.

## v0.2.0 (2026-10-07)

- Hovering a line shows its answer in full: the answers column clips
  long text, and a clipped error is a useless error - numbat's
  messages never fit. The tooltip is the whole cell text (errors and
  long answers alike), the whole line is the hover target, and the
  column keeps its size.
- Currency, offline-first: `50 USD -> EUR` converts through the
  unit engine, backed by an ECB daily reference-rate snapshot.
  The app fetches the ECB XML on demand (attohttpc, rustls - the
  same client numbat's own fetch uses), caches it under
  `~/.cache/quire/ecb.xml`, and seeds the engine from the cache at
  startup: once fetched, currency works offline forever after. The
  refresh interval is a GSettings key (24h default) with a menu
  item to force a fetch; the engine's rates are set-once per
  process, so a refresh applies from the next launch. A sheet
  without rates sees unknown names, never a hang - and the
  starter sheet carries the syntax as an uncomment line so an
  offline first run stays error-free.
- An answer-decimals setting: the menu's "Answer decimals" radio
  (Full, 0-4) fixes how many decimal places scalar answers show,
  persisted in GSettings and applied live - `14.5` at two places
  reads `14.50`, trailing zeros kept. A setting that would zero a
  value out keeps the full rendering instead, so `1/3` with a
  zero-decimal setting still reads `0.333333333333`. spec.md's
  Results section notes the rule.
- Result-format cycling: Alt+Up/Down on a line cycles its answer
  between the standard rendering, fixed two decimals (the
  allocation-lines fix - `41.4519906323` becomes `41.45`), hex, and
  binary. View-only, per line; the sheet stays clean and the choice
  shifts with edits until the stable-ids gate lands. spec.md's
  Results section notes the feature.
- Tags land (Phase 8 pulled forward): an expression line may end
  with `@tag` labels, and `total @tag` sums that group - the
  keystone for budgets and portfolios. Tagged results count toward
  the plain total as well; `total @a @b` sums the union of two
  tags; tagged totals are pure views that reset nothing, while
  headings and plain totals clear the tag sums. Tags ride the unit
  engine (`5 kg @bulk` totals as `5 kg`), and `@` followed by
  anything that is not an identifier stays an error, saving `@` +
  date for Phase 9's dated snapshots. spec.md gained the Tags
  section; corpus in `tests/scripts/tags.quire`.
- The plugin question was asked and ruled: budgets, portfolios, and
  future extensions are sheet primitives, not plugins - the spec's
  no-plugin non-goal stands (months of platform tax before one
  feature ships, and numbat's module system already serves as the
  unit-layer extension seam); revisit only if a real extension need
  appears post-1.0.
- The currency ruling is in: the no-network non-goal is now "no
  live prices, ever" with an optional offline-first daily
  reference-rate fetch (ECB XML cached under ~/.cache/quire, stale
  cache fully functional). The ECB layer through numbat's
  `set_exchange_rates` seam is greenlit for Phase 6; conversion
  support lands with it.
- Phase 6 opens: the unit layer. quire-eval embeds numbat (MIT OR
  Apache-2.0, built with its network-fetch and plotting features
  off) as the engine for expression lines the scalar path declines:
  `5 kg + 300 g` answers `5300 g`, `2 hours + 30 minutes` answers
  `150 min`. Quantity results bind like any result - toward
  `answer`, toward totals, visible to lines below - and `total`
  sums like-dimensioned quantities through the engine, refusing a
  mixed sum on the total line only. `bag + 300 g` stays prose (the
  identifier-led rule covers quantities too); `(bag) + 300 g` asks
  for the arithmetic. The scalar engine is untouched and the whole
  existing corpus passes byte-identical; the unit corpus lands as
  `tests/scripts/units.quire`. spec.md gained the "Unit
  expressions" section (amended first, per the contract). The
  embedded engine loads its prelude once per process and clones it
  per keystroke pass (~1 ms); currency waits on the no-network
  non-goal ruling, dates ride a later chunk.

## v0.1.0 (2026-10-06)

- Initial skeleton: two-crate cargo workspace (`quire-eval` engine +
  `quire` app stub), the sheet line model with classification tests,
  and the standard doc set (spec, roadmap, this file).
- Roadmap expanded to task level from reference-repo research
  (notecalc3, kalker, numbat, gnome-text-editor, gtksourceview,
  gnome-calculator); the Phase 2 results column is pinned to a
  right-edge GtkSourceGutterRenderer.
- Phase 1 engine: tokenizer, recursive-descent parser, and evaluator
  for the full spec Semantics set (arithmetic, the four percent
  forms, variables, `answer`, heading-or-total bounded `total`,
  span-carrying errors, comma-grouped 12-significant-digit
  formatting). Table tests, file-driven `.quire` script sheets with
  golden answers and error assertions, an adversarial corpus, and
  house-shaped CI.
- Markdown-surface research applied to the roadmap: a custom `quire`
  GtkSourceView language spec and scheme pair for Phase 3, contextual
  list continuation and a heading-jump popover for Phase 4, a gated
  Phase 8 preview decision with researched options, and a recorded
  deliberately-skipped list. Apostrophe and Marker cloned as
  references.
- Phase 2 window and live results: GTK4 app on vir-gtk Kanagawa
  theming (dark/light portal flips), GtkSourceView editor with
  bundled JetBrains Mono, and the answers column as a right-gutter
  GutterRenderer: per-line values in the palette heading tone, errors
  in red, idle-coalesced live re-evaluation. Verified on-desktop with
  screenshots; the debugging pass fixed 0-based gutter numbering and
  a Pango width/translate clip bug.
- Phase 3 typography and the markdown surface: a custom `quire`
  GtkSourceView language spec (fork of the in-tree markdown lang plus
  `//` comments and whole math-line styling) and the quire-dark /
  quire-light scheme pair in Kanagawa Dragon and Lotus tones,
  selected by the portal dark/light state. The sheet now renders
  three voices: dimmed italic comments, blue math lines, and bold
  yellow answers; the answers column reads its colors from the
  scheme, and the column tone plus hairline are drawn by the
  renderer across the full column height. Verified on-desktop with
  screenshots at 1x.
- The semi-highlighted math tokens fixed: the quire.lang math-line
  context is a start/end context now (a plain match styled only the
  matched span, which lit `groceries` but left `= 42.50` gray).
  Toggle-able line numbers added to the Phase 4 roadmap on request.
- Typography fixes from Brandon's first live session, round two:
  the 1px glyph-top shave turned out to be pixel snapping at 15px
  (JetBrains Mono's fractional 19.8px line height makes every
  baseline land off-pixel) - the sheet now renders at 20px, which
  lands clean and reads better anyway, and the answers renderer
  pixel-snaps its draw position. Bare identifier lines are also
  highlighted as references now (the quire.variable style), matching
  the evaluation added above.
- Token-level sheet coloring per Brandon's design: variables render
  blue, numbers and operators in the default foreground (the brief
  whole-line blue overshoot lasted one commit). The math-line context
  is a zero-width-lookahead start/end region so the identifier
  sub-context can see past the line's opening token. README.md and
  AGENTS.md brought current with the shipped reality, and the docs
  flow is now written into AGENTS.md as a checklist.
- Phase 4 document backbone: single-window model with new / open /
  save / save-as (FileDialog), dirty tracking with an
  unsaved-changes guard, recent-sheets menu, window-size and
  last-folder persistence in GSettings (schema compiled at startup
  into the user data dir), file monitoring that reloads clean sheets,
  and a toggle-able line-numbers gutter (menu + Ctrl+L). Live
  session caught the silent GSettings bind no-op (the BindingBuilder
  must be .build()-ed).
- Save round-trip verified live (Ctrl+S through the FileDialog,
  file lands with the sheet contents, recents and title update) and
  the first-press crash fixed: the `last-folder` key is a maybe-string
  (`ms`), and reading a nothing-variant through the plain string
  getter panicked - it now goes through the typed variant API as
  Option<String>.
- Three user-facing fixes from Brandon's first live session: TextView
  `line-height` clipped glyph ascenders on every line (the property is
  dropped; GTK clips whenever it is set), the caret was invisible on
  the dark canvas (the scheme now carries a `cursor` style), and bare
  identifier lines now evaluate as references - `groceries` on its own
  line shows its value when bound above and stays plain text when not
  (spec.md amended; unbound bare names never error).
- Phase 4 completion: drag-and-drop opening, a heading-jump outline
  button rebuilt from the engine's sheet index, Tab completion of
  variable names (unique-match rule), Ctrl+C copying the current
  line's answer, and Ctrl+B jumping to a variable's definition.
  Verified on-desktop: Tab completion live-typed and confirmed.
- The unsaved-changes Discard button works. The dead button was a
  vir-gtk bug: an Alert's response state lived only as long as the
  caller's Alert value, so the fire-and-forget present in the close
  guard dropped it before any click could answer (the dialog closed
  and nothing else happened; only saving made the window closable).
  Fixed upstream in vir-gtk 1.4.3, which anchors the response state to
  the dialog window; Quire's lockfile pins the new revision. Verified
  on-desktop: dirty sheet, close, Discard ends the window; the
  regression test lives in vir-gtk.
- Auto list continuation on Enter closes Phase 4. Enter on a list
  line continues it: bullets repeat as-is, `1.` / `1)` numbering
  increments, and indentation carries over. Enter on an empty item
  (just a marker) exits the list, and Enter on a math line, heading,
  comment, or reference stays a plain newline so the sheet keeps
  evaluating. The decision is a pure function with table tests
  (`lists.rs`); the Enter hook refuses modified keys and selections.
- Phase 5 packaging: a real hicolor icon set (the answers-column
  tile, Brandon's pick from three rendered candidates, replacing the
  placeholder logo), a desktop file, AppStream metainfo
  (appstreamcli-validated on every push and in the release job), a
  shared-mime-info package registering `.quire` sheets, and a Meson
  wrapper (the house shape) that installs all of it: the binary into
  bindir, the desktop entry, icons, mime package, and the GSettings
  schema compiled at install. The app stays self-contained: fonts,
  the language spec, and the schemes still extract to the user dirs
  at startup, so a bare `cargo build` and an installed Quire are
  equally whole. The tag-gated release job builds in a pinned
  fedora:44 container, runs the full checks, stages the install
  tree, and attaches `quire-vX.Y.Z-x86_64.tar.zst` to the GitHub
  release it creates from the tag's verbatim message.
