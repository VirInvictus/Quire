//! Evaluator: top-down sheet evaluation with per-line outcomes.
//!
//! State flows downward only: an assignment is visible to lines below,
//! never above. A failed line is contained: it shows its own error and
//! leaves variables, `answer`, and the running total untouched.
//!
//! Two engines cooperate (spec.md "Unit expressions"): the scalar
//! engine owns everything that has always evaluated, and the unit
//! bridge (units.rs, an embedded numbat) takes only the lines the
//! scalar path declines. Quantity results bind like any result.

use std::collections::HashMap;

use numbat::value::Value as UnitValue;

use crate::error::{ErrKind, QuireError};
use crate::format::format_number;
use crate::parser::{Expr, FnParam, parse};
use crate::tokens::{Tok, tokenize};
use crate::units::{self, Bridge};
use crate::{Line, LineKind};

/// What one line produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Value(f64),
    /// A unit-engine value (e.g. a quantity written as `5.3 kg`).
    Quantity(UnitValue),
    Failed(QuireError),
}

impl Outcome {
    /// The answer-cell text: the formatted value or the error message.
    pub fn render(&self) -> String {
        match self {
            Outcome::Value(v) => format_number(*v),
            Outcome::Quantity(v) => units::render(v),
            Outcome::Failed(e) => e.kind.to_string(),
        }
    }

    /// A standalone sheet expression that retains the answer's full
    /// numeric precision and units, if one can be represented.
    pub fn as_sheet_expression(&self) -> Option<String> {
        match self {
            Outcome::Value(value) if value.is_finite() => Some(units::scalar_source(*value)),
            Outcome::Quantity(value @ UnitValue::Quantity(quantity)) => {
                let magnitude = quantity.unsafe_value().to_f64();
                if !magnitude.is_finite() {
                    return None;
                }
                if quantity.unit().is_scalar() {
                    return Some(units::scalar_source(magnitude));
                }
                let expression = units::quantity_sheet_source(value)?;
                let Outcome::Quantity(UnitValue::Quantity(reparsed)) = evaluate_line(&expression)?
                else {
                    return None;
                };
                (reparsed.unit() == quantity.unit()
                    && reparsed.unsafe_value().to_f64().to_bits() == magnitude.to_bits())
                .then_some(expression)
            }
            _ => None,
        }
    }
}

/// A stored result: a scalar on the sheet's own engine, or a unit
/// value from the bridge.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Num {
    S(f64),
    Q(UnitValue),
}

impl Num {
    /// The parseable source this binding seeds into the unit engine.
    pub(crate) fn source(&self) -> String {
        match self {
            Num::S(v) => units::scalar_source(*v),
            Num::Q(v) => units::value_source(v),
        }
    }

    pub(crate) fn outcome(&self) -> Outcome {
        match self {
            Num::S(v) => Outcome::Value(*v),
            Num::Q(v) => Outcome::Quantity(v.clone()),
        }
    }
}

/// The running subtotal behind `total`. Scalar sums stay on the fast
/// f64 path (the historical behavior, byte for byte); the first
/// quantity promotes the sum to a list the unit engine adds at the
/// `total` line, dimension-safely.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sum {
    S(f64),
    Q(Vec<Num>),
}

impl Default for Sum {
    fn default() -> Self {
        Sum::S(0.0)
    }
}

impl Sum {
    pub(crate) fn push(&mut self, num: Num) {
        match (self, num) {
            (Sum::S(s), Num::S(v)) => *s += v,
            (sum, num) => {
                let mut items = match std::mem::replace(sum, Sum::S(0.0)) {
                    Sum::S(s) => vec![Num::S(s)],
                    Sum::Q(items) => items,
                };
                items.push(num);
                *sum = Sum::Q(items);
            }
        }
    }
}

/// Why a scalar evaluation handed the line over to the unit bridge.
pub(crate) enum Fail {
    Err(QuireError),
    Reroute,
    /// A `&N` reference with no result yet (spec.md "Line
    /// references"): the whole line answers blank until the target
    /// produces a value.
    Null,
}

impl From<QuireError> for Fail {
    fn from(e: QuireError) -> Self {
        Fail::Err(e)
    }
}

/// The message for a line that needs the unit path but names a part
/// of the grammar it does not support yet (`total`, `answer`,
/// percent).
pub(crate) const NO_UNIT_SUPPORT: &str =
    "units cannot mix with `answer`, `total`, or percent in this line yet";

/// One classified line plus, for expression lines, what it produced.
#[derive(Debug, Clone, PartialEq)]
pub struct LineOutcome {
    pub number: usize,
    pub kind: LineKind,
    pub outcome: Option<Outcome>,
}

#[derive(Default)]
pub(crate) struct Ctx {
    pub(crate) vars: HashMap<String, Num>,
    pub(crate) fns: HashMap<String, Vec<(Vec<FnParam>, Expr)>>,
    pub(crate) answer: Option<Num>,
    pub(crate) subtotal: Sum,
    /// Per-tag contributions behind `total @tag` (spec.md "Tags"):
    /// sheet-wide, reset only by a plain `total`; `total @tag` is a
    /// pure view. Each entry keeps (line, value) pairs in sheet
    /// order, so a multi-tag total takes the UNION of the tags'
    /// lines instead of adding a twice-tagged line twice.
    pub(crate) tag_sums: HashMap<String, Vec<(usize, Num)>>,
    /// Live function-call depth, for the recursion cap (spec.md
    /// "Functions": a cycle fails the calling line).
    pub(crate) depth: u8,
    /// Evaluation steps consumed so far; capped to stop runaway
    /// computation (a deep recursion passes the depth cap but burns
    /// real time without it).
    pub(crate) steps: u64,
    /// Line outcomes so far, for `&N` resolution (spec.md "Line
    /// references"): populated as the sheet evaluates, so a ref can
    /// only ever see lines above it.
    pub(crate) outcomes: HashMap<usize, Outcome>,
    /// The one-based line being evaluated.
    pub(crate) line: usize,
    /// True inside a function-call frame: `&N` is sheet-positional
    /// and bodies refuse it (spec.md "Line references"), exactly as
    /// they refuse `total`'s sheet position.
    pub(crate) in_fn_body: bool,
    /// When watching a line (the breakdown popover), its operations
    /// record human-readable steps here, bottom-up.
    pub(crate) watch: Option<usize>,
    pub(crate) explain_steps: Vec<String>,
    /// The &N line numbers that missed their targets this pass; the
    /// first pass replays if any of these targets produced an outcome
    /// after the miss. Targets that stayed blank give a replay nothing
    /// new to seed (spec.md "Line references").
    pub(crate) saw_unresolved_targets: std::collections::HashSet<u32>,
}

// the eval.rs seams: tags, mixed-line recognizers, the unit
// bridge, numbat code generation, and the scalar evaluator
mod bridge;
mod codegen;
mod mixed;
mod scalar;
mod tags;

use bridge::{Bridged, declined_line, translate_date_phrases, unit_line};
use mixed::{is_date_word, mixed_line};
use scalar::{eval_stmt, finish_sum, parse_sheet_lines};
use tags::split_tags;

/// The step-by-step breakdown of one sheet line (the Ctrl+click
/// popover, spec.md "The breakdown"): the line's scalar operations,
/// bottom-up, as `operands = value` strings, evaluated in the full
/// sheet context so variables and references resolve. None when the
/// scalar engine does not reduce the line into operations
/// (quantities, definitions, prose) or the line is out of range.
pub fn explain_sheet_line(text: &str, line_no: usize) -> Option<Vec<String>> {
    let lines = parse_sheet_lines(text);
    let mut watch = StatsCell::default();
    let (_, steps) = evaluate_inner(&lines, Some(line_no), &mut watch);
    if steps.is_empty() {
        return None;
    }
    Some(steps)
}

/// Whole-sheet passes settle `&N` forward references: each pass
/// seeds the next with its outcomes, so a reference fills in one
/// link per pass until the rendered answers stop changing (spec.md
/// "Line references"). The cap bounds volatile sheets; genuine
/// cycles settle blank on their own (no cycle member is ever
/// seeded, so none ever answers).
const MAX_EVAL_PASSES: usize = 8;

/// The per-line step budget (spec.md "Evaluation semantics"): every
/// expression node evaluation costs one step and sibling calls share
/// the budget through the call frames, so exponentially branching
/// recursion stops in a fraction of a second. The ceiling sits two
/// orders of magnitude above the hostile corpus's worst legitimate
/// line (a 5000-deep unary chain) and far above every shipped
/// sheet's consumption.
const MAX_EVAL_STEPS: u64 = 500_000;
const MAX_CALL_DEPTH: u8 = 200;

/// How a sheet's evaluation went: the line count, the fixed-point
/// loop's pass count, and whether the cap was exhausted (answers
/// still changing through every allowed pass). The debug surface for
/// the "catch what we can't see" mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetStats {
    pub lines: usize,
    pub passes: usize,
    pub capped: bool,
}

pub fn evaluate_sheet(text: &str) -> Vec<LineOutcome> {
    evaluate_inner(&parse_sheet_lines(text), None, &mut StatsCell::default()).0
}

/// Evaluate with the fixed-point loop's statistics alongside the
/// outcomes: `passes` is 1 for sheets without forward references and
/// grows one link per unresolved chain depth; `capped` is true when
/// the loop ran out of passes while answers were still changing.
pub fn evaluate_sheet_stats(text: &str) -> (Vec<LineOutcome>, SheetStats) {
    let mut stats = StatsCell::default();
    let (out, _) = evaluate_inner(&parse_sheet_lines(text), None, &mut stats);
    (
        out,
        SheetStats {
            lines: sheet_lines_len(text),
            passes: stats.passes,
            capped: stats.capped,
        },
    )
}

fn sheet_lines_len(text: &str) -> usize {
    text.lines().count()
}

/// Pass bookkeeping shared by the entry points: the fixed-point
/// loop's pass count and whether it ran out while answers still
/// changed.
#[derive(Default)]
struct StatsCell {
    passes: usize,
    capped: bool,
}

fn evaluate_inner(
    lines: &[Line],
    watch: Option<usize>,
    stats: &mut StatsCell,
) -> (Vec<LineOutcome>, Vec<String>) {
    // one bridge per sheet: it holds only name sets and clones the
    // pristine master per eval, so passes share it safely
    let mut bridge = Bridge::new();
    let mut seeds: HashMap<usize, Outcome> = HashMap::new();
    let mut prev: Option<Vec<Option<String>>> = None;
    let mut out = Vec::new();
    let mut steps = Vec::new();

    for pass in 0..MAX_EVAL_PASSES {
        let (pass_out, ctx) = run_pass(lines, watch, seeds, &mut bridge);
        out = pass_out;
        steps = ctx.explain_steps;
        stats.passes = pass + 1;

        // Preserve quantity precision in convergence as well as in
        // seeds. Datetimes carry volatile sub-second instants, so keep
        // their minute-stable display as the comparison.
        let fingerprint: Vec<Option<String>> = out
            .iter()
            .map(|line| {
                line.outcome.as_ref().map(|outcome| match outcome {
                    Outcome::Quantity(value @ UnitValue::Quantity(_)) => units::value_source(value),
                    other => other.render(),
                })
            })
            .collect();
        let settled = if pass == 0 {
            // Replay only if a missed target supplied a result later in
            // this pass. This includes mixed prose and leaves cycles blank.
            !ctx.saw_unresolved_targets
                .iter()
                .any(|&target| ctx.outcomes.contains_key(&(target as usize)))
        } else {
            prev.as_deref() == Some(&fingerprint[..])
        };
        // the ONLY state carried across passes: everything else
        // (answer, totals, tags, variables) restarts fresh, exactly
        // as a single-pass sheet behaves
        seeds = ctx.outcomes;
        if settled {
            break;
        }
        if pass + 1 == MAX_EVAL_PASSES {
            stats.capped = true;
        }
        prev = Some(fingerprint);
    }
    (out, steps)
}

/// One top-down sweep over pre-parsed lines, seeded with the
/// previous pass's outcomes.
fn run_pass(
    lines: &[Line],
    watch: Option<usize>,
    seeds: HashMap<usize, Outcome>,
    bridge: &mut Option<Bridge>,
) -> (Vec<LineOutcome>, Ctx) {
    let mut ctx = Ctx {
        watch,
        outcomes: seeds,
        ..Ctx::default()
    };
    let mut out = Vec::new();
    for line in lines {
        ctx.line = line.number;
        // one budget per line: a runaway line fails alone, and the
        // next line starts fresh (spec.md containment). Depth resets
        // with it - a failing line that unwound through `?` skips its
        // own decrements, and the residual count would otherwise
        // starve innocent lines' call depth.
        ctx.steps = 0;
        ctx.depth = 0;
        let outcome = match line.kind {
            LineKind::Expression => eval_line(&line.raw, &mut ctx, bridge),
            LineKind::Text => mixed_line(&line.raw, &[], &mut ctx, bridge),
            LineKind::Reference => eval_reference(&line.raw, &mut ctx, bridge),
            LineKind::Heading => {
                // headings section the plain math; tag sums are
                // sheet-wide views (spec.md "Tags")
                ctx.subtotal = Sum::S(0.0);
                None
            }
            _ => None,
        };
        if let Some(outcome) = &outcome {
            ctx.outcomes.insert(line.number, outcome.clone());
        }
        out.push(LineOutcome {
            number: line.number,
            kind: line.kind,
            outcome,
        });
    }
    (out, ctx)
}

/// The dimension-checked sum of the answered lines in
/// `start_line..=end_line` (either order): scalars stay on the f64
/// path, quantities sum through the bridge exactly like `total`, a
/// scalar/quantity mix promotes the same way. `None` when fewer
/// than two answered lines are in range, when the mix cannot sum
/// (a mixed-dimension selection never lies), or when the sum
/// overflows. Failed lines are skipped, not poisoned - a selection
/// is a view, not a subtotal.
pub fn sum_lines(text: &str, start_line: usize, end_line: usize) -> Option<Outcome> {
    sum_evaluated_lines(&evaluate_sheet(text), start_line, end_line)
}

/// Sum an inclusive range of one-based line numbers from a prior evaluation.
/// Uses the same dimension, precision, and omission rules as [`sum_lines`].
pub fn sum_evaluated_lines(
    lines: &[LineOutcome],
    start_line: usize,
    end_line: usize,
) -> Option<Outcome> {
    let (start, end) = if start_line <= end_line {
        (start_line, end_line)
    } else {
        (end_line, start_line)
    };
    let mut sum = Sum::default();
    let mut count = 0usize;
    for line in lines {
        if line.number < start || line.number > end {
            continue;
        }
        match line.outcome.as_ref() {
            // unanswered lines (prose, headings, blanks) sit BETWEEN
            // answered ones in real sheets: skipped, never poisoned
            None => continue,
            Some(Outcome::Value(v)) => sum.push(Num::S(*v)),
            Some(Outcome::Quantity(v)) => sum.push(Num::Q(v.clone())),
            Some(Outcome::Failed(_)) => continue,
        }
        count += 1;
    }
    if count < 2 {
        return None;
    }
    let mut bridge = match &sum {
        Sum::S(_) => None,
        Sum::Q(_) => Bridge::new(),
    };
    finish_sum(&sum, &mut bridge).ok().map(|num| num.outcome())
}

/// Evaluate a single line against a fresh context. Table-test and
/// app convenience; sheets go through `evaluate_sheet`. An unbound
/// reference has nothing to say context-free, so it surfaces here as
/// a `NoAnswer`-shaped error.
pub fn evaluate_line(raw: &str) -> Option<Outcome> {
    let mut ctx = Ctx::default();
    let mut bridge = Bridge::new();
    match crate::parse_sheet(raw).first().map(|l| l.kind) {
        Some(LineKind::Reference) => {
            // context-free, an unbound reference needs a named error
            let miss = match tokenize(raw).ok().as_deref().and_then(|t| t.first()) {
                Some(t) if matches!(t.tok, Tok::Answer) => ErrKind::NoAnswer,
                Some(t) => match &t.tok {
                    Tok::Ident(n) => ErrKind::UnknownName(n.clone()),
                    _ => ErrKind::UnexpectedEol {
                        expected: "a value",
                    },
                },
                None => ErrKind::UnexpectedEol {
                    expected: "a value",
                },
            };
            Some(
                eval_reference(raw, &mut ctx, &mut bridge)
                    .unwrap_or_else(|| Outcome::Failed(QuireError::new((0, 0), miss))),
            )
        }
        _ => eval_line(raw, &mut ctx, &mut bridge),
    }
}

/// A bare identifier line: the sheet asking what a name is worth.
/// Bound above -> its value, counted like any expression result
/// (toward `answer`, the totals, and later lines). Unbound -> no cell
/// at all; prose stays prose and bare names never error.
fn eval_reference(raw: &str, ctx: &mut Ctx, bridge: &mut Option<Bridge>) -> Option<Outcome> {
    let toks = tokenize(raw).ok()?;
    if toks.len() != 1 {
        return None;
    }
    let num = match &toks[0].tok {
        Tok::Ident(name) => match ctx.vars.get(name) {
            Some(num) => num.clone(),
            None if bridge.is_some() && is_date_word(name) => {
                // bare date vocabulary answers through the engine
                let source = translate_date_phrases(name);
                return match bridge.as_mut().unwrap().eval(&source) {
                    Ok(v) => {
                        let num = Num::Q(v);
                        ctx.answer = Some(num.clone());
                        ctx.subtotal.push(num.clone());
                        Some(num.outcome())
                    }
                    Err(kind) => Some(Outcome::Failed(QuireError::new((0, 0), kind))),
                };
            }
            None => return None,
        },
        Tok::Answer => ctx.answer.clone()?,
        _ => return None,
    };
    ctx.answer = Some(num.clone());
    ctx.subtotal.push(num.clone());
    Some(match num {
        Num::S(v) => Outcome::Value(v),
        Num::Q(_) => {
            let _ = bridge;
            num.outcome()
        }
    })
}

fn eval_line(raw: &str, ctx: &mut Ctx, bridge: &mut Option<Bridge>) -> Option<Outcome> {
    let (body, tags, _stamp) = split_tags(raw);
    let mut raw = body.as_str();
    let toks = match tokenize(raw) {
        Ok(t) => t,
        Err(e) => {
            // sentence-terminal punctuation is prose glue (spec.md
            // "Mixed lines"): a lab-notebook line may end in a
            // period. One retry with the glue stripped; a genuine
            // bad character stands.
            let trimmed = raw.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            if trimmed.len() == raw.len() {
                return Some(Outcome::Failed(e));
            }
            match tokenize(trimmed) {
                Ok(t) => {
                    raw = trimmed;
                    t
                }
                Err(_) => return Some(Outcome::Failed(e)),
            }
        }
    };
    if toks.is_empty() {
        // classification guarantees expression-shaped lines carry
        // tokens; this is the defensive net, not a real path
        return Some(Outcome::Failed(QuireError::new(
            (0, 0),
            ErrKind::UnexpectedEol {
                expected: "an expression",
            },
        )));
    }
    let stmt = match parse(&toks) {
        Ok(s) => s,
        Err(e) => return declined_line(raw, &toks, &tags, ctx, bridge, Fail::Err(e)),
    };
    Some(match eval_stmt(&stmt, &tags, ctx, bridge) {
        Ok(Some(num)) => num.outcome(),
        Ok(None) => return None, // a function definition: no cell
        // a blank &N ref: the line answers nothing until the target
        // produces a value (spec.md "Line references")
        Err(Fail::Null) => return None,
        // classify-by-failure: an unknown name may be prose, and the
        // prose-stripped skeleton may still answer
        Err(Fail::Err(e)) if matches!(e.kind, ErrKind::UnknownName(_)) => {
            // a scalar failure on a name the unit engine knows - a
            // unit, a period, a date word - hands the line to the
            // bridge (implicit multiplication lets value-unit shapes
            // parse now, so the failure surfaces here instead of at
            // the parse). Not bridge-known, or the bridge refused:
            // the mixed skeleton keeps its shot. An unresolved `&N`
            // answers nothing this pass.
            match unit_line(raw, &toks, &e, &tags, ctx, bridge) {
                Bridged::Answered(outcome) => outcome,
                Bridged::Blank => return None,
                Bridged::Refused => {
                    mixed_line(raw, &tags, ctx, bridge).unwrap_or(Outcome::Failed(e))
                }
            }
        }
        Err(Fail::Err(e)) => Outcome::Failed(e),
        Err(Fail::Reroute) => {
            // the unit bridge refused; the mixed skeleton gets one
            // more shot before the honest error stands
            declined_line(
                raw,
                &toks,
                &tags,
                ctx,
                bridge,
                Fail::Err(QuireError::new(
                    (0, 0),
                    ErrKind::Unit(NO_UNIT_SUPPORT.into()),
                )),
            )?
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrKind;
    use crate::use_test_rates;

    fn show(src: &str) -> String {
        evaluate_line(src).expect("a result").render()
    }

    fn err_of(src: &str) -> ErrKind {
        match evaluate_line(src) {
            Some(Outcome::Failed(e)) => e.kind,
            Some(Outcome::Value(v)) => panic!("expected error, got {v}"),
            Some(Outcome::Quantity(v)) => panic!("expected error, got {v}"),
            None => panic!("expected error, got no cell"),
        }
    }

    #[test]
    fn nonfinite_slot_texts_are_names_now() {
        // `inf`/`nan` parse as f64, so the string params treated
        // them as literal patterns that never matched (and a fn with
        // only that clause panicked the bridge compile); FnParam
        // makes them bindable names, which is what spec.md
        // "Functions" always said
        let lines = evaluate_sheet("f(inf) = inf * 2\nf(3)\n");
        assert_eq!(lines[1].outcome, Some(Outcome::Value(6.0)));
        let lines = evaluate_sheet("g(nan) = 1\ng(4)\n");
        assert_eq!(lines[1].outcome, Some(Outcome::Value(1.0)));
    }

    #[test]
    fn arithmetic_table() {
        assert_eq!(show("2 + 2"), "4");
        assert_eq!(show("1 + 2 * 3"), "7");
        assert_eq!(show("(1 + 2) * 3"), "9");
        assert_eq!(show("-2^2"), "-4");
        assert_eq!(show("2^3^2"), "512");
        assert_eq!(show("2^-3"), "0.125");
        assert_eq!(show("7 / 2"), "3.5");
        assert_eq!(show("--5"), "5");
        assert_eq!(show("10 - 4 - 3"), "3");
        assert_eq!(show(".5 + 1"), "1.5");
    }

    #[test]
    fn percent_table() {
        assert_eq!(show("15%"), "0.15");
        assert_eq!(show("200 + 15%"), "230");
        assert_eq!(show("200 - 10%"), "180");
        assert_eq!(show("15% of 200"), "30");
        assert_eq!(show("200 * 15%"), "30");
        // percent on the left of + stays a plain value (NoteCalc rule)
        assert_eq!(show("15% + 200"), "200.15");
        // relative only when the RHS is directly a percent
        assert_eq!(show("200 + (10% of 50)"), "205");
    }

    #[test]
    fn error_table() {
        assert_eq!(err_of("10 / 0"), ErrKind::DivideByZero);
        assert_eq!(err_of("milk"), ErrKind::UnknownName("milk".into()));
        assert_eq!(err_of("answer"), ErrKind::NoAnswer);
        assert_eq!(
            err_of("2 +"),
            ErrKind::UnexpectedEol {
                expected: "a value"
            }
        );
        // `2 3` multiplies now (implicit); a stray closer trails
        assert_eq!(err_of("2 )"), ErrKind::TrailingTokens);
        assert_eq!(err_of("()"), ErrKind::EmptyParens);
        // `$5` is decoration now (see dollar_prefix_is_decoration);
        // the error table keeps a stray-`$` case
        assert_eq!(err_of("$ rate"), ErrKind::BadChar('$'));
        assert_eq!(err_of("1.2.3"), ErrKind::BadNumber);
        assert_eq!(err_of("2^10000"), ErrKind::OutOfRange);
        assert_eq!(err_of("total = 5"), ErrKind::AssignToKeyword("total"));
    }

    #[test]
    fn dollar_prefix_is_decoration() {
        assert_eq!(show("$5.60 * 3"), "16.8");
        assert_eq!(show("$1200"), "1,200");
        // a `$` anywhere but before a digit stays a bad character
        assert_eq!(err_of("$ rate"), ErrKind::BadChar('$'));
        assert_eq!(err_of("$"), ErrKind::BadChar('$'));
    }

    #[test]
    fn recurrence_phrases_answer_as_rates() {
        // the written period stays in the answer (spec.md "Recurring
        // amounts"); the engine's year prints as its short alias
        assert_eq!(show("$1200/month"), "1200 /month");
        assert_eq!(show("950 / month"), "950 /month");
        assert_eq!(show("1200/months"), "1200 /month");
        assert_eq!(show("45/week"), "45 /week");
        assert_eq!(show("12/day"), "12 /day");
        assert_eq!(show("60/quarter"), "60 /quarter");
        assert_eq!(show("5000/year"), "5000 /yr");
    }

    #[test]
    fn rates_add_across_periods() {
        assert_eq!(show("950/month + 50/month"), "1000 /month");
        // the sum displays in the largest period involved
        assert_eq!(show("950/month + 365/year"), "11765 /yr");
    }

    #[test]
    fn per_day_is_an_explicit_conversion() {
        assert_eq!(show("1200/month -> 1/day"), "39.4259 /day");
    }

    #[test]
    fn rate_times_duration_is_a_plain_amount() {
        assert_eq!(show("950/month * 12 months"), "11400");
        // a bare multiplier leaves the rate a rate
        assert_eq!(show("950/month * 12"), "11400 /month");
    }

    #[test]
    fn rates_bind_tag_total_and_reference() {
        let sheet = "\
rent = 950/month @fixed
internet = 45/month @fixed
total @fixed
&3 * 2
";
        let lines = evaluate_sheet(sheet);
        let values: Vec<_> = lines
            .iter()
            .map(|l| l.outcome.as_ref().map(|o| o.render()))
            .collect();
        assert_eq!(
            values,
            vec![
                Some("950 /month".to_string()),
                Some("45 /month".to_string()),
                Some("995 /month".to_string()),
                Some("1990 /month".to_string()),
            ]
        );
    }

    #[test]
    fn rates_compose_with_stamps() {
        let sheet = "rent = $1200/month @ 2026-10-01 @rent\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[0].outcome.as_ref().unwrap().render(), "1200 /month");
    }

    #[test]
    fn scalar_in_a_rate_total_fails_loudly() {
        let sheet = "\
rent = 950/month
milk = 3.5
total
";
        let lines = evaluate_sheet(sheet);
        let text = lines[2].outcome.as_ref().unwrap().render();
        // the engine words bare-rate mismatches as a failed
        // constraint (money rates word them left/right hand side);
        // both name the dimension and fail this line only
        assert!(text.contains("Time"), "{text}");
    }

    #[test]
    fn bound_period_name_wins_over_the_phrase() {
        let sheet = "month = 12\n950/month\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[1].outcome.as_ref().unwrap().render(), "79.1666666667");
    }

    #[test]
    fn phrase_silence_survives_a_bridge_refusal() {
        // the bridge cannot seed the unknown, so today's scalar
        // funnel stands: the line keeps its unknown-month error,
        // exactly as before the hook existed
        assert_eq!(
            err_of("950/month + shipping"),
            ErrKind::UnknownName("month".into())
        );
    }

    #[test]
    fn keyword_and_nonslash_lines_never_route_to_rates() {
        // Quire keywords keep the scalar funnel (the routing rule)
        assert_eq!(
            err_of("total / month"),
            ErrKind::UnknownName("month".into())
        );
        // no slash, no phrase: a bare period word reads as the unit
        // it is, and the bridge's dimension clash names the problem
        // (with a suggested fix) instead of "unknown name"
        match err_of("(month) + 1") {
            ErrKind::Unit(message) => assert!(message.contains("Time"), "{message}"),
            other => panic!("expected a unit error, got {other:?}"),
        };
    }

    #[test]
    fn sentences_carry_units_through_the_engine() {
        // one number leaning on its unit, inside a sentence
        assert_eq!(show("the stock measures 2 mol/L"), "2 molar");
        assert_eq!(show("the sample weighs 0.101 g"), "0.101 g");
        // sentence punctuation is prose glue
        assert_eq!(show("the sample weighs 0.101 g."), "0.101 g");
        // two numbers never multiply by accident
        let lines = evaluate_sheet("we ran it at 300 K, then 310 K\n");
        assert!(lines[0].outcome.is_none());
        // a bound name next to anything stays prose (the 5-milk rule)
        let sheet = "milk = 3.50\nwe bought 5 milk\n";
        assert!(evaluate_sheet(sheet).last().unwrap().outcome.is_none());
        // failures stay silent
        assert!(
            evaluate_sheet("the sqrt of missing_thing\n")[0]
                .outcome
                .is_none()
        );
    }

    #[test]
    fn dollar_amounts_demote_in_prose() {
        // the mixed-line rule, now seeing `$` amounts too
        assert_eq!(show("I paid $5 for milk"), "5");
    }

    #[test]
    fn arithmetic_over_quantity_variables_routes() {
        // rate variables carry no unit word, and the arithmetic must
        // route anyway (the budget template's leftover line)
        let sheet = "\
paycheck = 2400/month
rent = 950/month
leftover = paycheck - rent
";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[2].outcome.as_ref().unwrap().render(), "1450 /month");
    }

    #[test]
    fn unit_variables_compute_without_unit_words() {
        // the same routing gap, pre-recurrence: `bag * 2` used to
        // die on "units cannot mix with..." because no unit word
        // appeared in the line
        let sheet = "bag = 5 kg\nbag * 2\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[1].outcome.as_ref().unwrap().render(), "10 kg");
    }

    #[test]
    fn reverse_percent_phrases() {
        // find the base: the divisor rides the relative-percent
        // rules for off and on
        assert_eq!(show("20 is 10% of what"), "200");
        assert_eq!(show("180 is 10% off what"), "200");
        assert_eq!(show("220 is 10% on what"), "200");
        assert_eq!(show("41 is 17% on what"), "35.0427350427");
        // find the percent: the fraction (a percent is its fraction)
        assert_eq!(show("30 is what percent of 200"), "0.15");
        assert_eq!(show("20 is what % of 200"), "0.1");
        assert_eq!(show("20 IS WHAT Percent OF 80"), "0.25");
    }

    #[test]
    fn reverse_percents_admit_expressions_and_compose() {
        // the value side may be an expression
        assert_eq!(show("2 * 20 is 10% of what"), "400");
        // the answer composes like any value
        let sheet = "\
30 is what percent of 200
answer * 200
";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[1].outcome.as_ref().unwrap().render(), "30");
        // a variable may carry the question's value
        let sheet = "budget = 90\nbudget is 10% off what\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[1].outcome.as_ref().unwrap().render(), "100");
    }

    #[test]
    fn phrase_misses_keep_the_old_paths() {
        // a near-miss on an expression line keeps its honest error
        // (the first unknown name, now that the line parses)
        assert_eq!(
            err_of("20 is 10% of somewhere"),
            ErrKind::UnknownName("is".into())
        );
        // prose that merely contains `is` stays prose
        let lines = evaluate_sheet("rent is due soon\n");
        assert!(lines[0].outcome.is_none());
    }

    #[test]
    fn implicit_multiplication_evaluates() {
        assert_eq!(show("3(4 + 5)"), "27");
        assert_eq!(show("2 3"), "6");
        assert_eq!(show("(1 + 2)(3 + 4)"), "21");
        assert_eq!(show("2 -3"), "-1");
        let sheet = "x = 7\n2x\n1/2x\n2^3x\n";
        let lines = evaluate_sheet(sheet);
        let values: Vec<_> = lines[1..]
            .iter()
            .map(|l| l.outcome.as_ref().unwrap().render())
            .collect();
        assert_eq!(values, vec!["14", "3.5", "56"]);
        // value-unit shapes route through the engine as before
        assert_eq!(show("5 kg + 300 g"), "5300 g");
    }

    #[test]
    fn implicit_mult_keeps_calls_and_prose() {
        let sheet = "double(x) = x * 2\ndouble(21)\ndouble(21)(2)\n";
        let lines = evaluate_sheet(sheet);
        // the definition line: no cell
        assert!(lines[0].outcome.is_none());
        assert_eq!(lines[1].outcome.as_ref().unwrap().render(), "42");
        assert_eq!(lines[2].outcome.as_ref().unwrap().render(), "84");
        // a prose remnant with a bound name stays silent (the mixed
        // skeleton parses strict)
        let sheet = "milk = 3.50\nI paid $5 for milk\n";
        let lines = evaluate_sheet(sheet);
        assert!(lines[1].outcome.is_none());
    }

    #[test]
    fn percent_bodies_stay_scalar_only() {
        // the scalar path reads the relative percent as always
        let sheet = "p(x) = x + 10%\np(2)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[1].outcome.as_ref().unwrap().render(), "2.2");
        // the unit path refuses the body (spec.md "Functions"): a
        // relative percent cannot ride the bridge, so seeding one
        // would silently change its meaning
        let sheet = "p(x) = x + 10%\np(2 kg)\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[1].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::Unit(_) | ErrKind::UnknownName(_))
        ));
    }

    #[test]
    fn line_refs_are_refused_in_function_bodies() {
        // sheet-positional like `total` (spec.md "Line references"):
        // a body ref would silently re-aim when lines shift
        let sheet = "base = 10\nf(x) = &1 + x\nf(5)\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[2].outcome,
            Some(Outcome::Failed(e))
                if e.kind.to_string().contains("function bodies cannot use line references")
        ));
    }

    #[test]
    fn math_functions_route_to_the_engine() {
        assert_eq!(show("sqrt(144)"), "12");
        assert_eq!(show("log10(1000)"), "3");
        assert_eq!(show("2 * abs(-3)"), "6");
        assert_eq!(show("sin(30 deg)"), "0.5");
        // unknown functions still demote in mixed lines
        assert_eq!(show("foo(2)"), "2");
    }

    #[test]
    fn embedded_date_words_call_the_functions() {
        // `today + 30 days` composes like the phrase forms
        let lines = evaluate_sheet("leave = today + 30 days\n");
        assert!(matches!(&lines[0].outcome, Some(Outcome::Quantity(_))));
        let lines = evaluate_sheet("gap = now() - today\n");
        assert!(matches!(&lines[0].outcome, Some(Outcome::Quantity(_))));
    }

    #[test]
    fn quantity_totals_finish_inside_expressions() {
        // a quantity subtotal finishes through the bridge wherever
        // `total` appears - in an assignment as much as on its own
        // line (spec: totals sum dimension-safely)
        let sheet = "rent = 950/month\nfood = 320/month\nwhole = total\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[2].outcome.as_ref().unwrap().render(), "1270 /month");
        // the trip shape: money amounts, then the per-day split
        // (a rate divided by a duration is honestly month⁻², not a
        // per-day figure - only amounts split per day)
        let sheet = "rent = 950 EUR\nfood = 320 EUR\nwhole = total\nper_day = whole / 30 days\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[2].outcome.as_ref().unwrap().render(), "1270 €");
        assert_eq!(lines[3].outcome.as_ref().unwrap().render(), "42.3333 €/day");
    }

    #[test]
    fn explain_sheet_line_walks_bottom_up() {
        let text = "rent = 950\n3 * 4 + rent / 2\n";
        // the operations record in evaluation order, bottom-up
        assert_eq!(
            explain_sheet_line(text, 2),
            Some(vec![
                "3 * 4 = 12".to_string(),
                "950 / 2 = 475".to_string(),
                "12 + 475 = 487".to_string(),
            ])
        );
        // relative percent reads in the sheet's words
        let text = "200 + 15%\n";
        assert_eq!(
            explain_sheet_line(text, 1),
            Some(vec!["200 + 15% (of 200) = 230".to_string()])
        );
        // a total line explains as one step
        let text = "5\n10\ntotal\n";
        assert_eq!(
            explain_sheet_line(text, 3),
            Some(vec!["total = 15".to_string()])
        );
        // quantities, prose, and out-of-range lines explain as None
        assert_eq!(explain_sheet_line("5 kg + 300 g\n", 1), None);
        assert_eq!(explain_sheet_line("just words\n", 1), None);
        assert_eq!(explain_sheet_line("2 + 2\n", 9), None);
    }

    #[test]
    fn unknown_names_in_expressions_demote_to_prose() {
        // classify-by-failure: the math answers, the words demote
        assert_eq!(show("2 bloognorch"), "2");
        assert_eq!(show("2 tickets to the show"), "2");
    }

    #[test]
    fn trailing_comments_change_nothing() {
        assert_eq!(show("2 + 2 // quick sum"), "4");
        assert_eq!(show("3.5 * 2 //= 7 must not leak"), "7");
    }

    #[test]
    fn sheet_state_flows_downward_only() {
        let sheet = "\
milk = 3.50
milk * 2
(answer) + 1
total
# Section
total
";
        let lines = evaluate_sheet(sheet);
        let values: Vec<_> = lines
            .iter()
            .map(|l| l.outcome.as_ref().map(|o| o.render()))
            .collect();
        assert_eq!(
            values,
            vec![
                Some("3.5".to_string()),  // milk = 3.50
                Some("7".to_string()),    // milk * 2
                Some("8".to_string()),    // (answer) + 1, parenthesized per spec
                Some("18.5".to_string()), // total: 3.5 + 7 + 8
                None,                     // # Section resets
                Some("0".to_string()),    // total
            ]
        );
    }

    #[test]
    fn reassignment_reads_nearest_binding_above() {
        let sheet = "x = 2\nx * 10\nx = 3\nx * 10\n";
        let lines = evaluate_sheet(sheet);
        let rendered: Vec<_> = lines
            .iter()
            .filter_map(|l| l.outcome.as_ref().map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["2", "20", "3", "30"]);
    }

    #[test]
    fn bare_references_are_lenient() {
        // bound: the value, counted like any expression result
        let sheet = "milk = 3.50\nmilk\nanswer\ntotal\n";
        let lines = evaluate_sheet(sheet);
        let rendered: Vec<_> = lines
            .iter()
            .map(|l| l.outcome.as_ref().map(|o| o.render()))
            .collect();
        assert_eq!(
            rendered,
            vec![
                Some("3.5".to_string()),  // milk = 3.50
                Some("3.5".to_string()),  // milk (reference)
                Some("3.5".to_string()),  // answer (reference)
                Some("10.5".to_string()), // total: 3.5 + 3.5 + 3.5
            ]
        );

        // unbound: no cell at all, and nothing after it is poisoned
        let sheet = "2 + 2\nghost\nanswer\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(lines[1].outcome, None);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("4".to_string())
        );
    }

    #[test]
    fn failed_lines_are_contained() {
        let sheet = "ok = 5\nbad = 1 / 0\nok * 2\ntotal\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[1].outcome,
            Some(Outcome::Failed(QuireError::new(
                (8, 9),
                ErrKind::DivideByZero
            )))
        );
        // the failure did not touch variables, answer, or subtotal
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("10".to_string())
        );
        assert_eq!(
            lines[3].outcome.as_ref().map(|o| o.render()),
            Some("15".to_string())
        );
    }

    #[test]
    fn unit_lines_route_to_the_unit_engine() {
        // the scalar parse declines `5 kg` (trailing identifier) and
        // the line names a known unit: the unit engine takes it and
        // the rendering is the engine's own notation
        assert_eq!(show("5 kg + 300 g"), "5300 g");
    }

    #[test]
    fn unit_bindings_flow_like_any_result() {
        // `bag + 300 g` stays prose (the identifier-led rule covers
        // quantities too); parenthesizing asks for the arithmetic
        let sheet = "bag = 5 kg\n(bag) + 300 g\nbag\ntotal\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(
            rendered,
            vec![
                "5 kg".to_string(),    // the binding stores the quantity
                "5300 g".to_string(),  // the parenthesized unit line
                "5 kg".to_string(),    // bare reference
                "15300 g".to_string(), // total: the assign, the sum, and the reference
            ]
        );
    }

    #[test]
    fn mixed_totals_fail_and_stay_contained() {
        let sheet = "bag = 5 kg\nmilk = 3.5\ntotal\ntotal\n";
        let lines = evaluate_sheet(sheet);
        // scalar and quantity never silently mix (spec.md)
        assert!(matches!(
            &lines[2].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::Unit(_))
        ));
        // the failed total left the sum untouched, so it fails again
        assert!(matches!(
            &lines[3].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::Unit(_))
        ));
    }

    #[test]
    fn scalar_engine_stays_alone_without_units() {
        // no unit names anywhere: byte-identical legacy behavior
        // (unknown-name lines now fall to the mixed skeleton, so the
        // pure-error case is a bare unbound reference)
        assert_eq!(show("2 + 2"), "4");
        assert_eq!(
            err_of("bloognorch"),
            ErrKind::UnknownName("bloognorch".into())
        );
    }

    #[test]
    fn functions_define_call_and_shadow() {
        let sheet = "double(x) = x * 2
double(21)
area(w, h) = w * h
area(3, 4)
n = 10
double(n)
";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        // the definitions produce no cells; the calls do
        assert_eq!(rendered, vec!["42", "12", "10", "20"]);
    }

    #[test]
    fn function_scoping_and_limits() {
        // params shadow sheet variables; redefinition wins below;
        // arity mismatches fail the calling line; recursion is capped
        let sheet = "x = 100
double(x) = x * 2
double(5)
double(x) = x + 1
double(5)
double(1, 2)
loop(x) = loop(x)
loop(1)
";
        let lines = evaluate_sheet(sheet);
        let rendered: Vec<Option<String>> = lines
            .into_iter()
            .map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(
            rendered,
            vec![
                Some("100".to_string()), // x = 100
                None,                    // the definition: no cell
                Some("10".to_string()),  // param shadows the sheet variable
                None,                    // redefinition: no cell
                Some("6".to_string()),   // the redefined body wins below
                Some("`double` expects 1 argument, got 2".to_string()),
                None, // the recursive definition: no cell
                Some("expression nested too deeply".to_string()),
            ]
        );
    }

    #[test]
    fn unit_lines_strip_sheet_comments_before_the_bridge() {
        // the engine's comment char is `#`; a trailing `//` comment
        // must never reach numbat as division (Brandon hit this by
        // uncommenting the tour's currency line)
        use_test_rates();
        let sheet = "50 USD -> EUR // 46.5 \u{20ac}\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["50 \u{20ac}".to_string()]);
    }

    #[test]
    fn date_phrases_translate_and_answer() {
        let sheet = "tomorrow\n3 weeks from today\n90 minutes from now\n6 months ago\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        // every phrase answers a datetime render (dates vary with
        // the clock; pin the SHAPE, not the value)
        assert_eq!(rendered.len(), 4, "{rendered:?}");
        for text in &rendered {
            assert!(
                text.starts_with("20") && text.len() >= 16,
                "not a datetime render: {text:?} in {rendered:?}"
            );
        }
    }

    #[test]
    fn unit_lines_call_user_functions() {
        // `twice`, not `double`: numbat's prelude claims `double` as
        // a constant, and the spec's sharp edge applies to function
        // names too
        let sheet = "twice(x) = x * 2\ntwice(2 kg)\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["4 kg".to_string()]);
    }

    #[test]
    fn unit_lines_see_mid_sheet_redefinitions() {
        // the redefinition is dimension-sound (x + 1 would refuse a
        // Mass argument - numbat checks bridged functions)
        let sheet = "twice(x) = x * 2\ntwice(2 kg)\ntwice(x) = x * 3\ntwice(2 kg)\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["4 kg".to_string(), "6 kg".to_string()]);
    }

    #[test]
    fn line_refs_resolve_above_only() {
        let sheet = "5 + 5\n&1 * 3\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["10".to_string(), "30".to_string()]);
    }

    #[test]
    fn mixed_lines_evaluate_the_math_and_stay_silent_on_failure() {
        // word operators map; prose drops; the answer joins the sheet
        let sheet = "50 apples at 3 each\n2 coffees plus 1 tea\n6 apples minus 1 apple\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(
            rendered,
            vec!["150".to_string(), "3".to_string(), "5".to_string()]
        );
        // pure prose stays prose: no numbers, no cell
        let sheet = "this line is only words\n";
        assert!(
            evaluate_sheet(sheet)
                .into_iter()
                .all(|l| l.outcome.is_none())
        );
        // pure prose stays silent, never an error cell
        let sheet = "apples and pears\n";
        assert!(
            evaluate_sheet(sheet)
                .into_iter()
                .all(|l| l.outcome.is_none())
        );
        // a dangling word operator fails the line: never a silent
        // guess (the honest error surfaces from the first unknown
        // name now that implicit multiplication parses the line)
        let lines = evaluate_sheet("3 pears plus\n");
        assert!(matches!(
            &lines[0].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::UnknownName(_))
        ));
    }

    #[test]
    fn forward_refs_resolve_once_the_target_answers() {
        // a ref to a line below settles through the re-pass loop:
        // pass 1 is blank, pass 2 carries the target's value up
        let sheet = "&2 + 1\n10\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[0].outcome.as_ref().map(|o| o.render()),
            Some("11".to_string())
        );
        assert_eq!(
            lines[1].outcome.as_ref().map(|o| o.render()),
            Some("10".to_string())
        );
    }

    #[test]
    fn forward_references_to_answered_prose_resolve() {
        for (sheet, expected) in [
            ("&2 * 2\nI bought 4 apples\n", "8"),
            ("&2 * 2 -> g\nThe bag weighs 4 kg\n", "8000 g"),
        ] {
            let (lines, stats) = evaluate_sheet_stats(sheet);
            assert_eq!(
                lines[0].outcome.as_ref().map(Outcome::render).as_deref(),
                Some(expected),
                "{sheet}"
            );
            assert_eq!(stats.passes, 3, "{sheet}");
        }

        let (lines, stats) = evaluate_sheet_stats("&2 * 2\nI bought apples\n");
        assert!(lines[0].outcome.is_none());
        assert_eq!(stats.passes, 1);
    }

    #[test]
    fn forward_ref_chains_resolve_one_link_per_pass() {
        let sheet = "&2 + 1\n&3 + 1\n7\n";
        let lines = evaluate_sheet(sheet);
        let rendered: Vec<_> = lines
            .iter()
            .map(|l| l.outcome.as_ref().map(|o| o.render()))
            .collect();
        assert_eq!(
            rendered,
            vec![
                Some("9".to_string()),
                Some("8".to_string()),
                Some("7".to_string()),
            ]
        );
    }

    #[test]
    fn mutual_cycles_stay_blank() {
        // a cycle never ignites: no member is ever seeded, so none
        // ever answers (the blank default is the cycle semantics)
        let sheet = "&2 + 1\n&1 + 1\n";
        let lines = evaluate_sheet(sheet);
        assert!(lines[0].outcome.is_none());
        assert!(lines[1].outcome.is_none());
    }

    #[test]
    fn forward_ref_to_prose_stays_blank() {
        // a target that never produces a result keeps the blank
        // default (spec.md "Line references")
        let sheet = "&2 + 1\njust words\n";
        let lines = evaluate_sheet(sheet);
        assert!(lines[0].outcome.is_none());
        assert!(lines[1].outcome.is_none());
    }

    #[test]
    fn bridge_lines_resolve_forward_refs_too() {
        let sheet = "(&2) * 2\n3 kg\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[0].outcome.as_ref().map(|o| o.render()),
            Some("6 kg".to_string())
        );
    }

    #[test]
    fn volatile_lines_terminate_the_loop() {
        // a now() line renders minute-stable, so the fingerprint
        // settles instead of burning the pass cap
        let sheet = "&2\nnow\n";
        let lines = evaluate_sheet(sheet);
        assert!(lines[0].outcome.is_some());
        assert!(matches!(&lines[1].outcome, Some(Outcome::Quantity(_))));
    }

    #[test]
    fn self_reference_errors() {
        // &1 on line 1 names itself: an honest error, not a blank
        let lines = evaluate_sheet("&1 + 1\n");
        assert!(matches!(
            &lines[0].outcome,
            Some(Outcome::Failed(e))
                if e.kind.to_string().contains("is this line")
        ));
    }

    #[test]
    fn line_refs_poison_and_bridge() {
        // a failed referenced line poisons the referencing line
        let sheet = "1 / 0\n&1 + 1\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[1].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::DivideByZero)
        ));
        // quantities resolve through the bridge
        let sheet = "2 kg\n&1 * 3\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["2 kg".to_string(), "6 kg".to_string()]);
    }

    #[test]
    fn stable_cycles_settle_without_capping() {
        // a cycle settles blank as soon as the rendered answers stop
        // changing (spec.md "Line references"): the misses recur every
        // pass, but a pass that renders what the last pass rendered
        // can never produce a different next pass, so the fingerprint
        // alone ends the loop - not the cap
        let (_, stats) = evaluate_sheet_stats("&2 + 1\n&1 + 1\n");
        assert!(!stats.capped, "{} passes", stats.passes);
        assert!(stats.passes <= 3, "{} passes", stats.passes);
        let lines = evaluate_sheet("&2 + 1\n&1 + 1\n");
        assert!(lines[0].outcome.is_none());
        assert!(lines[1].outcome.is_none());
    }

    #[test]
    fn forward_ref_above_a_call_resolves() {
        // the call frame must not swallow the caller's missed targets:
        // line 2's forward ref sits above line 3's call, and the pass
        // loop can only fill it in if the miss survives the call
        let sheet = "\
f(x) = x * 2
&4
f(10)
42
";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[1].outcome.as_ref().map(|o| o.render()),
            Some("42".to_string())
        );
        let (_, stats) = evaluate_sheet_stats(sheet);
        assert!(!stats.capped, "{} passes", stats.passes);
    }

    #[test]
    fn bridge_ref_to_failed_line_propagates_and_settles() {
        // a failed target poisons the bridge ref with ITS error (spec
        // "Poisoning"), and the target has answered, so the sheet
        // settles in one pass instead of burning the cap on a ref
        // that can never resolve
        let sheet = "2 kg + 2 m\n&1 -> kg\n";
        let (failed, stats) = evaluate_sheet_stats(sheet);
        assert!(matches!(
            &failed[1].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::Unit(_))
        ));
        assert_eq!(stats.passes, 1, "a stable failure needs no re-pass");
        assert!(!stats.capped);
    }

    #[test]
    fn unary_plus_answers() {
        // classification has called `+7` an Expression since Phase 0;
        // the parser caught up (spec.md "Expression shape")
        assert_eq!(show("+7"), "7");
        assert_eq!(show("+-5"), "-5");
        assert_eq!(show("5 + +3"), "8");
        // the mixed skeleton takes `+` now too: `- 2` answered -2 all
        // along, and `+` was the one sign it refused - a `+` bullet
        // that strips to math answers, per the mixed-lines contract
        let sheet = "+ 2\n- 2\n";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["2".to_string(), "-2".to_string()]);
    }

    #[test]
    fn negative_literal_clauses_match() {
        // the corruption case: `f(-1) = 0` used to register the
        // pattern `1` (the minus was swallowed), so f(-1) silently
        // fell through to the general clause
        let sheet = "\
f(-1) = 0
f(n) = n
f(-1)
f(5)
";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["0".to_string(), "5".to_string()]);
    }

    #[test]
    fn malformed_param_lists_fail_their_own_line() {
        // `f(a + b) = 1` used to quietly extract `[a, b]`; now the
        // defining line says what is wrong with it
        let lines = evaluate_sheet("f(a + b) = 1\n");
        assert!(matches!(
            &lines[0].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::UnexpectedTok { .. })
        ));
    }

    #[test]
    fn arrow_into_multibyte_text_is_a_contained_error() {
        // `->€` used to advance the tokenizer's cursor into the
        // middle of the character and panic the process on the
        // char-boundary read; the honest BadChar error contains
        let lines = evaluate_sheet("50 USD ->€\n");
        assert!(matches!(
            &lines[0].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::BadChar('€'))
        ));
    }

    #[test]
    fn subtotal_overflow_fails_the_total_not_the_process() {
        // two largest-finite literals sum past f64::MAX: the total
        // used to carry infinity into the renderer and panic the
        // process; now it fails as out of range, like `10^309`
        let big = "9".repeat(308);
        let sheet = format!("{big}\n{big}\ntotal\n");
        let lines = evaluate_sheet(&sheet);
        assert!(matches!(
            &lines[2].outcome,
            Some(Outcome::Failed(e)) if e.kind == ErrKind::OutOfRange
        ));
        // the expression form of total reads the same subtotal
        let sheet = format!("{big}\n{big}\ntotal * 2\n");
        let lines = evaluate_sheet(&sheet);
        assert!(matches!(
            &lines[2].outcome,
            Some(Outcome::Failed(e)) if e.kind == ErrKind::OutOfRange
        ));
    }

    #[test]
    fn non_finite_bridge_results_leave_sheet_state_untouched() {
        for bad in ["exp(1000)", "ln(0)", "sqrt(-1)", "sqrt(-1 m^2)"] {
            let sheet = format!("x = 7 @a\nx = {bad} @a\ntotal @a\nanswer\nx\ntotal\n1 + 1");
            let lines = evaluate_sheet(&sheet);
            assert!(
                matches!(&lines[1].outcome, Some(Outcome::Failed(e)) if e.kind == ErrKind::OutOfRange),
                "{bad}: {:?}",
                lines[1].outcome
            );
            for (i, expected) in [(2, 7.0), (3, 7.0), (4, 7.0), (5, 21.0), (6, 2.0)] {
                assert_eq!(lines[i].outcome, Some(Outcome::Value(expected)), "{bad}");
            }
        }

        let lines = evaluate_sheet("7\nx = exp(1000)\nx\nanswer\ntotal");
        assert_eq!(lines[2].outcome, None);
        assert_eq!(lines[3].outcome, Some(Outcome::Value(7.0)));
        assert_eq!(lines[4].outcome, Some(Outcome::Value(14.0)));
    }

    #[test]
    fn non_finite_quantity_totals_fail_as_out_of_range() {
        let sheet = "10^308 m @a\n10^308 m @a\ntotal @a\ntotal * 2\ntotal";
        let lines = evaluate_sheet(sheet);
        for line in &lines[..2] {
            assert!(matches!(line.outcome, Some(Outcome::Quantity(_))));
        }
        for line in &lines[2..] {
            assert!(
                matches!(&line.outcome, Some(Outcome::Failed(e)) if e.kind == ErrKind::OutOfRange),
                "{:?}",
                line.outcome
            );
        }
    }

    #[test]
    fn scientific_literals_fail_before_sheet_routing() {
        for input in [
            "1e3",
            "1E3",
            "1e-3",
            "1E+3 m",
            ".5e2",
            "1e3 m",
            "1e3m",
            "sqrt(1e3)",
            "x = 1e3",
        ] {
            assert_eq!(err_of(input), ErrKind::BadNumber, "{input}");
        }
        let input = "x = 1E+3 m";
        let error = tokenize(input).expect_err("exponent notation is malformed");
        assert_eq!(&input[error.span.0..error.span.1], "1E+3");
        let lines = evaluate_sheet("7\nx = 1e3\nx\nanswer\ntotal");
        assert_eq!(lines[2].outcome, None);
        assert_eq!(lines[3].outcome, Some(Outcome::Value(7.0)));
        assert_eq!(lines[4].outcome, Some(Outcome::Value(14.0)));
        assert_eq!(show("2pi"), "6.28319");
        assert_eq!(show("2 tickets"), "2");
        assert_eq!(show("1.5 + .5"), "2");
        assert_eq!(show("2e"), "5.43656");
        let lines = evaluate_sheet("e3 = 4\n2 * e3");
        assert_eq!(lines[1].outcome, Some(Outcome::Value(8.0)));
    }

    #[test]
    fn compound_date_words_answer_the_duration() {
        // spec.md "Dates": `tomorrow - today` answers a duration; it
        // used to demote to prose (bare text line) or fail on the
        // unknown word (assignment form). The render is the engine's
        // own duration notation (seconds), DST-dependent in exact
        // value - the fix pins that the line ANSWERS as a quantity
        let lines = evaluate_sheet("tomorrow - today\n");
        assert!(matches!(&lines[0].outcome, Some(Outcome::Quantity(_))));
        let lines = evaluate_sheet("x = tomorrow - today\n");
        assert!(matches!(&lines[0].outcome, Some(Outcome::Quantity(_))));
        // a date word surviving the skeleton upgrades the answer: it
        // used to demote `today` and answer the bare `30 days`
        let lines = evaluate_sheet("today + 30 days\n");
        assert!(matches!(&lines[0].outcome, Some(Outcome::Quantity(_))));
    }

    #[test]
    fn multi_tag_totals_take_the_union_of_lines() {
        // a line carrying both tags is one line: `total @a @b` used
        // to add it twice
        let sheet = "\
a = 100 @work @tax
b = 50 @work
total @work @tax
";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("150".to_string())
        );
        // the same line through both tags alone
        let sheet = "rent = 950 @fixed @housing\ntotal @fixed @housing\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[1].outcome.as_ref().map(|o| o.render()),
            Some("950".to_string())
        );
    }

    #[test]
    fn recursive_functions_with_literal_clauses() {
        // literal clauses match before general ones; recursion is
        // depth-capped so a missing base case fails instead of hanging
        let sheet = "\
fact(0) = 1
fact(n) = n * fact(n - 1)
fact(5)
";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(rendered, vec!["120".to_string()]);
    }

    #[test]
    fn runaway_computation_hits_the_budget() {
        // exponential recursion: without memoisation this burns
        // millions of calls; the per-line budget stops it and fails
        // only the calling line (spec.md "Evaluation semantics")
        let sheet = "\
2 + 2
fib(0) = 0
fib(1) = 1
fib(n) = fib(n - 1) + fib(n - 2)
fib(30)
42
";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[4].outcome,
            Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::BudgetExceeded)
        ));
        // the failed line leaves the rest of the sheet intact
        assert_eq!(
            lines[0].outcome.as_ref().map(|o| o.render()),
            Some("4".to_string())
        );
        assert_eq!(
            lines[5].outcome.as_ref().map(|o| o.render()),
            Some("42".to_string())
        );
    }

    #[test]
    fn normal_sheets_stay_well_under_the_budget() {
        // a heavy-but-normal sheet answers without budget failures
        let sheet = "\
a = 10
b = a * 2
c = b + a
total @nothing
f(x) = x * 2
f(c)
5 kg + 300 g
26.2 miles -> km
";
        let lines = evaluate_sheet(sheet);
        assert!(lines.iter().all(|l| {
            l.outcome
                .as_ref()
                .is_none_or(|o| !matches!(o, Outcome::Failed(_)))
        }));
        // the hostile corpus's worst legitimate shapes (a 5000-deep
        // unary chain, a caret chain) sit orders of magnitude under
        // the cap
        for sheet in [
            format!("{}5", "-".repeat(5000)),
            "2".to_string() + &"^2".repeat(30),
        ] {
            for line in evaluate_sheet(&sheet) {
                assert!(
                    !matches!(
                        &line.outcome,
                        Some(Outcome::Failed(e)) if matches!(e.kind, ErrKind::BudgetExceeded)
                    ),
                    "line {} hit the budget",
                    line.number
                );
            }
        }
    }

    #[test]
    fn tag_totals_are_pure_views() {
        let sheet = "\
rent = 1200 @housing
groceries = 250 @food
total @housing
total @food
total @housing @food
total
total @housing
";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(
            rendered,
            vec![
                "1,200".to_string(), // the view, before any reset
                "250".to_string(),   // the other tag
                "1,200".to_string(), // the first tagged total again
                "250".to_string(),
                "1,450".to_string(), // the union of two tags
                "1,450".to_string(), // the plain total includes tagged lines
                "0".to_string(),     // the plain total reset the tag sums
            ]
        );
    }

    #[test]
    fn tags_are_sheet_wide_across_headings() {
        // headings section the plain math, but tag sums accumulate
        // across them: the budget pattern is categories in sections
        // with the views at the end
        let sheet = "\
5 kg @bulk
# Aisle
3 kg @bulk
total @bulk
total
";
        let rendered: Vec<_> = evaluate_sheet(sheet)
            .into_iter()
            .filter_map(|l| l.outcome.map(|o| o.render()))
            .collect();
        assert_eq!(
            rendered,
            vec![
                "5 kg".to_string(), // the first tagged unit line
                "3 kg".to_string(), // the second, after the heading
                "8 kg".to_string(), // the view spans the headings
                "3 kg".to_string(), // the plain total is section-bounded
            ]
        );
    }

    #[test]
    fn datetime_variables_compose_on_the_bridge() {
        // a stored datetime seeds as a datetime(...) call, not its
        // display form, so its arithmetic answers (spec.md "Dates":
        // datetimes are unit-engine values); the DST-variable
        // duration renders in numbat's own notation, so only the
        // shape is pinned
        let sheet = "start = today\nend = tomorrow\ndiff = end - start\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(&lines[0].outcome, Some(Outcome::Quantity(_))));
        assert!(matches!(&lines[2].outcome, Some(Outcome::Quantity(_))));
        let lines = evaluate_sheet("(today) + 3 days\n");
        assert!(matches!(&lines[0].outcome, Some(Outcome::Quantity(_))));
    }

    #[test]
    fn datetime_line_refs_resolve() {
        // a &N ref to a datetime line seeds the parseable source
        let sheet = "tomorrow\n&1 + 1 day\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(&lines[1].outcome, Some(Outcome::Quantity(_))));
    }

    #[test]
    fn bridge_refs_keep_precedence() {
        // substitutions are parenthesized: `2 / &1` over a rate
        // divides by the whole quantity, and a negative literal
        // squared through a ref stays positive
        let sheet = "1200/month\n2 / &1\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[1].outcome.as_ref().map(|o| o.render()),
            Some("0.00166667 month".to_string())
        );
        let sheet = "-5\nsqrt(&1^2)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[1].outcome.as_ref().map(|o| o.render()),
            Some("5".to_string())
        );
    }

    #[test]
    fn bridge_refs_ignore_comments() {
        // a &N inside a trailing comment is the user's prose
        let sheet = "5 kg // see &99\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[0].outcome.as_ref().map(|o| o.render()),
            Some("5 kg".to_string())
        );
    }

    #[test]
    fn bridge_refs_to_prose_and_cycles_stay_blank() {
        // the scalar path's blank default holds on the bridge too
        // (spec.md "Line references"); the cycle settles without
        // capping
        let sheet = "1 kg + &2\njust words\n";
        let lines = evaluate_sheet(sheet);
        assert!(lines[0].outcome.is_none());
        let (_, stats) = evaluate_sheet_stats("1 kg + &2\n1 kg + &1\n");
        assert!(!stats.capped, "{} passes", stats.passes);
        let lines = evaluate_sheet("1 kg + &2\n1 kg + &1\n");
        assert!(lines[0].outcome.is_none());
        assert!(lines[1].outcome.is_none());
    }

    #[test]
    fn bridge_self_reference_errors() {
        // the scalar path's message, settled in one pass
        let lines = evaluate_sheet("1 kg + &1\n");
        assert!(matches!(
            &lines[0].outcome,
            Some(Outcome::Failed(e))
                if e.kind.to_string().contains("is this line")
        ));
        let (_, stats) = evaluate_sheet_stats("1 kg + &1\n");
        assert_eq!(stats.passes, 1);
    }

    #[test]
    fn bridge_failed_target_poison_survives() {
        // a failed target's own error propagates (the v1.5.4
        // poisoning rule, preserved through the blank-default change)
        let sheet = "2 kg + 2 m\n&1 -> kg\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[1].outcome,
            Some(Outcome::Failed(e)) if e.kind.to_string().contains("Mass")
        ));
    }

    #[test]
    fn mixed_lines_stay_silent_on_bridge_failures() {
        // a missed calculation beats a false error: prose carrying
        // quantities that fail dimension rules grows no cell
        // (spec.md "Mixed lines"). Honest errors on Expression lines
        // stand.
        let sheet = "Add 5 kg plus 3 m\n";
        let lines = evaluate_sheet(sheet);
        assert!(lines[0].outcome.is_none());
        let sheet = "We got 5 m / 0\n";
        let lines = evaluate_sheet(sheet);
        assert!(lines[0].outcome.is_none());
        let sheet = "3 kg + 5 m\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[0].outcome,
            Some(Outcome::Failed(e)) if e.kind.to_string().contains("Mass")
        ));
    }

    #[test]
    fn mixed_expression_lines_carry_tags() {
        // a digit-led mixed line is an Expression line: its tags
        // ride like any result (spec.md "Tags", "Mixed lines")
        let sheet = "50 apples at 3 each @food\ntotal @food\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[0].outcome.as_ref().map(|o| o.render()),
            Some("150".to_string())
        );
        assert_eq!(
            lines[1].outcome.as_ref().map(|o| o.render()),
            Some("150".to_string())
        );
    }

    #[test]
    fn bridged_functions_capture_sheet_variables() {
        // a body's free idents seed before the fn definitions, in
        // both definition orders, and parameters shadow sheet
        // variables (spec.md "Functions")
        let sheet = "k = 2\nscale(x) = x * k\nscale(5 kg)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("10 kg".to_string())
        );
        let sheet = "k = 2\ndouble2(x) = scale(x)\nscale(x) = x * k\ndouble2(3 kg)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[3].outcome.as_ref().map(|o| o.render()),
            Some("6 kg".to_string())
        );
        let sheet = "x = 10\ntwice(x) = x * 2\ntwice(5 kg)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("10 kg".to_string())
        );
    }

    #[test]
    fn literal_clauses_guard_on_the_unit_path() {
        // literal-pattern clauses compile to one guarded fn:
        // fact(0) = 1 beside fact(n) = n * fact(n - 1) answers on a
        // unit-bearing line, and a literal-only function refuses the
        // unit path with the bridge's own message, never numbat's
        // raw parser error (spec.md "Functions")
        let sheet = "fact(0) = 1\nfact(n) = n * fact(n - 1)\nfact(5) * 2 kg\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("240 kg".to_string())
        );
        let sheet = "step(0) = 0\nstep(1) = 10\nstep(1) * 3 kg\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[2].outcome,
            Some(Outcome::Failed(e))
                if e.kind.to_string().contains("scalar-only")
        ));
    }

    #[test]
    fn literal_clauses_conjoin_multi_slot_guards() {
        // a clause with two literal slots matches only when ALL its
        // slots match, on the unit path as on the scalar path
        let sheet = "f(0, 1) = 5\nf(a, b) = a + b\nf(0, 7) * 2 kg\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("14 kg".to_string())
        );
        let sheet = "f(0, 1) = 5\nf(a, b) = a + b\nf(0, 1) * 2 kg\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("10 kg".to_string())
        );
    }

    #[test]
    fn untranslatable_clauses_do_not_sink_their_function() {
        // a clause the unit path cannot express (percent in the body)
        // drops out alone: the translatable general clause still
        // seeds, so the call answers (spec.md "Functions": the
        // clause-level scalar-only rule)
        let sheet = "f(x) = x + 10 %\nf(x, y) = x + y\nf(2 kg, 3 kg)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("5 kg".to_string())
        );
    }

    #[test]
    fn literal_clauses_rename_variable_slots() {
        // a mixed-slot literal clause's variable names bind
        // positionally inside the guarded fn: f(0, w) = w + 5 answers
        // through the general clause's parameter names
        let sheet = "f(0, w) = w + 5\nf(n, m) = n * m\nf(0, 10) * 2 kg\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("30 kg".to_string())
        );
    }

    #[test]
    fn guard_selection_matches_the_scalar_path() {
        // both engines select literal-first, nearest definition first
        // (spec.md "Functions"): a literal clause defined after the
        // general wins on both paths, and the latest general is the
        // guard's else
        let sheet = "f(x) = x + 1\nf(0) = 99\nf(0)\nf(0) * 2 kg\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("99".to_string())
        );
        assert_eq!(
            lines[3].outcome.as_ref().map(|o| o.render()),
            Some("198 kg".to_string())
        );
        let sheet = "f(0) = 5\nf(x) = x + 1\nf(y) = y * 2\nf(0) * 3 kg\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[3].outcome.as_ref().map(|o| o.render()),
            Some("15 kg".to_string())
        );
    }

    #[test]
    fn clause_selection_is_literal_first_nearest_definition() {
        // spec.md "Functions": literals before variables, nearest
        // definition first - a general clause defined first no longer
        // swallows the base case, and a renamed redefinition wins
        let sheet = "fact(n) = n * fact(n - 1)\nfact(0) = 1\nfact(5)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("120".to_string())
        );
        let sheet = "f(x) = x + 1\nf(y) = y * 10\nf(5)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("50".to_string())
        );
    }

    #[test]
    fn keyword_named_definitions_report_the_keyword() {
        let lines = evaluate_sheet("total(x) = x\n");
        assert!(matches!(
            &lines[0].outcome,
            Some(Outcome::Failed(e))
                if e.kind.to_string().contains("cannot assign to `total`")
        ));
        let lines = evaluate_sheet("answer(x) = x\n");
        assert!(matches!(
            &lines[0].outcome,
            Some(Outcome::Failed(e))
                if e.kind.to_string().contains("cannot assign to `answer`")
        ));
    }

    #[test]
    fn multi_arity_functions_stay_scalar_only_on_the_unit_path() {
        // one numbat signature per fn: a line demanding two arities
        // of the same fn refuses cleanly
        let sheet = "f(x) = x + 1\nf(a, b) = a + b\nf(2) * f(2 kg, 3 kg)\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[2].outcome,
            Some(Outcome::Failed(e)) if e.kind.to_string().contains("two arities")
        ));
    }

    #[test]
    fn guard_literal_order_matches_the_scalar_path() {
        // overlapping literal patterns: the scalar selector walks the
        // literal partition latest-first, so the nearest literal wins
        // on both paths (the guard folds forward so the last-defined
        // clause is outermost)
        let sheet = "f(0, x) = 100 + x\nf(x, 0) = x + 200\nf(a, b) = a + b\nkg * f(0, 0)\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[3].outcome.as_ref().map(|o| o.render()),
            Some("200 kg".to_string())
        );
        let scalar =
            evaluate_sheet("f(0, x) = 100 + x\nf(x, 0) = x + 200\nf(a, b) = a + b\nf(0, 0)\n");
        assert_eq!(
            scalar[3].outcome.as_ref().map(|o| o.render()),
            Some("200".to_string())
        );
    }

    #[test]
    fn branching_recursion_stays_scalar_only_on_the_unit_path() {
        // numbat's VM has no step or depth cap and the scalar budget
        // cannot see bridge work: a body calling its own fn more than
        // once per invocation must never seed (the fib-freeze shape)
        let sheet = "fib(0) = 0\nfib(1) = 1\nfib(n) = fib(n - 1) + fib(n - 2)\nkg * fib(45)\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[3].outcome,
            Some(Outcome::Failed(e))
                if e.kind.to_string().contains("branching recursion")
        ));
        // linear self-recursion still compiles
        let sheet = "fact(0) = 1\nfact(n) = n * fact(n - 1)\nfact(5) * 2 kg\n";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(|o| o.render()),
            Some("240 kg".to_string())
        );
    }

    #[test]
    fn linear_unit_recursion_respects_the_call_depth_limit() {
        let sheet = "\
weigh(0, x) = x
weigh(n, x) = weigh(n - 1, x) + x
weigh(199, 2 kg)
limit = 200
weigh(limit, 2 kg)
weigh(2, 2 kg)
";
        let lines = evaluate_sheet(sheet);
        assert_eq!(
            lines[2].outcome.as_ref().map(Outcome::render).as_deref(),
            Some("400 kg")
        );
        assert!(
            matches!(
                &lines[4].outcome,
                Some(Outcome::Failed(error)) if error.kind == ErrKind::NestTooDeep
            ),
            "{:?}",
            lines[4].outcome
        );
        assert_eq!(
            lines[5].outcome.as_ref().map(Outcome::render).as_deref(),
            Some("6 kg")
        );
    }

    #[test]
    fn mutually_recursive_functions_stay_scalar_only_on_the_unit_path() {
        // numbat registers a fn before elaborating its body, so a
        // definition cycle through other fns cannot seed: the line
        // refuses cleanly instead of numbat's unknown-identifier
        let sheet = "a(n) = b(n - 1)\nb(n) = a(n - 1)\na(4 kg)\n";
        let lines = evaluate_sheet(sheet);
        assert!(matches!(
            &lines[2].outcome,
            Some(Outcome::Failed(e)) if e.kind.to_string().contains("scalar-only")
        ));
    }

    #[test]
    fn new_number_forms_answer_on_the_unit_path() {
        // the bridge reads raw text and numbat parses the same forms:
        // pin the unit-path answers the feature changed
        let sheet = "0xff m\n";
        let lines = evaluate_sheet(sheet);
        let out = lines[0].outcome.as_ref().expect("hex rides the unit path");
        assert_eq!(out.render(), "255 m");
        let sheet = "1_000 kg\n";
        let lines = evaluate_sheet(sheet);
        let out = lines[0]
            .outcome
            .as_ref()
            .expect("separators ride the unit path");
        assert_eq!(out.render(), "1000 kg");
    }

    #[test]
    fn copied_expressions_keep_values_and_units() {
        for (input, expected) in [
            ("2400", "2400"),
            ("1 / 3", "0.3333333333333333"),
            ("(1 / 3) kg", "0.3333333333333333 * (kg)"),
            ("3 m / (2 s)^2", "0.75 * (m * s^(-2))"),
            ("2 / month", "2 * (month^(-1))"),
        ] {
            let displayed = evaluate_line(input).unwrap();
            let expression = displayed.as_sheet_expression().unwrap();
            assert_eq!(expression, expected);
            assert_eq!(evaluate_line(&expression), Some(displayed));
        }
        for input in ["1 / 0", "today"] {
            assert!(
                evaluate_line(input)
                    .unwrap()
                    .as_sheet_expression()
                    .is_none()
            );
        }
    }

    #[test]
    fn sum_lines_sums_scalars_and_quantities() {
        let sheet = "rent = 950\ngroceries = 250\ntransit = 70\n";
        let out = sum_lines(sheet, 1, 3).expect("three scalars sum");
        assert_eq!(out.render(), "1,270");
        // quantities through the bridge, either range order
        let sheet = "5 kg\n300 g\n";
        let out = sum_lines(sheet, 2, 1).expect("compatible quantities sum");
        assert_eq!(out.render(), "5300 g");
    }

    #[test]
    fn reused_quantities_keep_their_magnitudes() {
        for expression in [
            "1.2345678912345 m",
            "1.2345678912345 m/s^2",
            "1.2345678912345/month",
        ] {
            let sheet =
                format!("sample = {expression}\nsample - {expression}\n&1 - {expression}\n");
            let lines = evaluate_sheet(&sheet);
            for line in &lines[1..] {
                let Some(Outcome::Quantity(UnitValue::Quantity(quantity))) = &line.outcome else {
                    panic!("{expression}: {:?}", line.outcome);
                };
                assert_eq!(quantity.unsafe_value().to_f64(), 0.0, "{expression}");
            }
        }
    }

    #[test]
    fn quantity_totals_match_inline_arithmetic_without_display_rounding() {
        let sheet = "1.2345678912345 m\n-1.234569 m\ntotal\n1.2345678912345 m - 1.234569 m\n";
        let lines = evaluate_sheet(sheet);
        let inline = lines[3].outcome.as_ref().expect("inline arithmetic");
        assert_eq!(inline.render(), "-0.00000110877 m");
        assert_eq!(lines[2].outcome.as_ref(), Some(inline));
        assert_eq!(sum_lines(sheet, 1, 2).as_ref(), Some(inline));
    }

    #[test]
    fn forward_references_keep_settling_below_display_precision() {
        let sheet = concat!(
            "&2 - 1.2345678912345 m\n&6\n# Sum\n",
            "1.2345678912345 m\n&7\ntotal\n&8\n&9\n0.000000001 m\n",
        );
        let (lines, stats) = evaluate_sheet_stats(sheet);
        assert!(!stats.capped);
        let Some(Outcome::Quantity(UnitValue::Quantity(delta))) = &lines[0].outcome else {
            panic!("unresolved quantity: {:?}", lines[0].outcome);
        };
        assert!((delta.unsafe_value().to_f64() - 1e-9).abs() < 1e-15);
    }

    #[test]
    fn sum_lines_omits_what_cannot_sum() {
        // mixed dimensions never lie: no sum rather than a wrong one
        let sheet = "5 kg\n3 m\n";
        assert!(sum_lines(sheet, 1, 2).is_none());
        // fewer than two answered lines: nothing to show
        assert!(sum_lines("5 kg\nsome words\n", 1, 2).is_none());
        assert!(sum_lines("5 kg\n", 1, 1).is_none());
        // failed lines are skipped, not poisoned
        let sheet = "5 kg\n3 kg + 2 m\n7 kg\n";
        let out = sum_lines(sheet, 1, 3).expect("two good kg lines sum");
        assert_eq!(out.render(), "12 kg");
    }

    #[test]
    fn sum_lines_skips_what_sits_between() {
        // prose, headings, and blanks between answered lines are
        // skipped, not sum-killers (the real budget shape)
        let sheet = "rent = 950\nsome words about rent\n\ngroceries = 250\ntransit = 70\n";
        let out = sum_lines(sheet, 1, 5).expect("three answered lines sum");
        assert_eq!(out.render(), "1,270");
        // an overflow sum omits the indicator instead of showing inf
        let sheet = "9.5^999\n9.5^999\n";
        assert!(sum_lines(sheet, 1, 2).is_none());
    }
}
