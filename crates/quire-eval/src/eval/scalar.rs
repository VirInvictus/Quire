//! The scalar evaluator: statements, the running total, tags, and
//! the AST walk (spec.md "Results" / "Functions").

use super::{Ctx, Fail, MAX_CALL_DEPTH, MAX_EVAL_STEPS, Num, Outcome, Sum};
use crate::Line;
use crate::error::{ErrKind, QuireError};
use crate::format::format_number;
use crate::parser::{BinOp, Expr, FnParam, Stmt};
use crate::units::Bridge;

pub(crate) fn eval_stmt(
    stmt: &Stmt,
    tags: &[String],
    ctx: &mut Ctx,
    bridge: &mut Option<Bridge>,
) -> Result<Option<Num>, Fail> {
    match stmt {
        Stmt::FnDef(name, params, body, _) => {
            // definitions are visible below, produce no cell, and
            // never touch answer, subtotal, or tags (spec.md
            // "Functions")
            let entry = ctx.fns.entry(name.clone()).or_default();
            // a clause with the same param signature replaces its
            // predecessor (redefinition wins below, like variables)
            if let Some(slot) = entry.iter_mut().find(|(existing, _)| existing == params) {
                *slot = (params.clone(), body.clone());
            } else {
                entry.push((params.clone(), body.clone()));
            }
            Ok(None)
        }
        Stmt::Assign(name, _, e) => {
            let num = eval_expr(e, ctx, bridge)?;
            ctx.vars.insert(name.clone(), num.clone());
            ctx.answer = Some(num.clone());
            ctx.subtotal.push(num.clone());
            record_tags(ctx, tags, num.clone());
            Ok(Some(num))
        }
        // a total reports the subtotal and becomes the answer, but
        // never adds itself to the sum it reports, and it starts a
        // new sum (spec: results "since the previous `total` line").
        // A tagged total is a pure view over the tag sums: it
        // reports and resets nothing.
        Stmt::Expr(Expr::Total(_)) => {
            let num = if tags.is_empty() {
                let num = finish_sum(&ctx.subtotal, bridge)?;
                ctx.subtotal = Sum::S(0.0);
                ctx.tag_sums.clear();
                num
            } else {
                // the union of the requested tags' lines, each line
                // counted once (spec.md "Tags": a `total @a @b` sums
                // the LINES carrying either tag - a line carrying
                // both tags used to be added twice)
                let mut union: std::collections::BTreeMap<usize, Num> = Default::default();
                for tag in tags {
                    if let Some(items) = ctx.tag_sums.get(tag) {
                        for (line, num) in items {
                            union.entry(*line).or_insert_with(|| num.clone());
                        }
                    }
                }
                let mut merged = Sum::S(0.0);
                for (_, num) in union {
                    merged.push(num);
                }
                finish_sum(&merged, bridge)?
            };
            ctx.answer = Some(num.clone());
            if ctx.watch == Some(ctx.line) {
                ctx.explain_steps
                    .push(format!("total = {}", num.outcome().render()));
            }
            Ok(Some(num))
        }
        Stmt::Expr(e) => {
            let num = eval_expr(e, ctx, bridge)?;
            ctx.answer = Some(num.clone());
            ctx.subtotal.push(num.clone());
            record_tags(ctx, tags, num.clone());
            Ok(Some(num))
        }
    }
}

pub(crate) fn record_tags(ctx: &mut Ctx, tags: &[String], num: Num) {
    for tag in tags {
        ctx.tag_sums
            .entry(tag.clone())
            .or_default()
            .push((ctx.line, num.clone()));
    }
}

pub(crate) fn finish_sum(sum: &Sum, bridge: &mut Option<Bridge>) -> Result<Num, Fail> {
    match sum {
        // a subtotal that overflowed f64 fails the line as out of
        // range, exactly like `10^309` - it used to ride into the
        // renderer as infinity and crash the process
        Sum::S(s) if s.is_finite() => Ok(Num::S(*s)),
        Sum::S(_) => Err(Fail::Err(QuireError::new((0, 0), ErrKind::OutOfRange))),
        Sum::Q(items) => sum_by_bridge(items, bridge),
    }
}

/// A subtotal that includes quantities sums through the unit engine:
/// like dimensions add, anything else fails the total line (spec:
/// scalar and quantity results never silently mix).
pub(crate) fn sum_by_bridge(items: &[Num], bridge: &mut Option<Bridge>) -> Result<Num, Fail> {
    let Some(bridge) = bridge else {
        return Err(Fail::Reroute);
    };
    let mut source = String::new();
    for (i, item) in items.iter().enumerate() {
        source.push_str(&format!("let __q{i} = {}\n", item.source()));
    }
    source.push_str(
        &(0..items.len())
            .map(|i| format!("__q{i}"))
            .collect::<Vec<_>>()
            .join(" + "),
    );
    bridge
        .eval(&source)
        .map(Num::Q)
        .map_err(|kind| Fail::Err(QuireError::new((0, 0), kind)))
}

pub(crate) fn eval_expr(e: &Expr, ctx: &mut Ctx, bridge: &mut Option<Bridge>) -> Result<Num, Fail> {
    // the step budget: one step per expression node, checked before
    // the work (spec.md "Evaluation semantics")
    ctx.steps += 1;
    if ctx.steps > MAX_EVAL_STEPS {
        return Err(Fail::Err(QuireError::new((0, 0), ErrKind::BudgetExceeded)));
    }
    let num = match e {
        Expr::Num(n) => Num::S(*n),
        Expr::Call(name, args, span) => {
            let Some(clauses) = ctx.fns.get(name).cloned() else {
                return Err(Fail::Err(QuireError::new(
                    *span,
                    ErrKind::UnknownName(name.clone()),
                )));
            };
            ctx.depth += 1;
            if ctx.depth > MAX_CALL_DEPTH {
                ctx.depth -= 1;
                return Err(Fail::Err(QuireError::new(*span, ErrKind::NestTooDeep)));
            }
            // evaluate the arguments once
            let arg_values: Vec<Num> = args
                .iter()
                .map(|a| eval_expr(a, ctx, bridge))
                .collect::<Result<_, _>>()?;
            // clause selection (spec.md "Functions"): literal-param
            // clauses before variable-only clauses, nearest definition
            // first - a later clause shadows an earlier one of its
            // kind, so a renamed redefinition wins below
            let arg_matches = |params: &[FnParam]| {
                params.iter().zip(&arg_values).all(|(p, v)| match p {
                    FnParam::Literal(literal) => matches!(v, Num::S(x) if *x == *literal),
                    FnParam::Name(_) => true,
                })
            };
            let mut chosen: Option<(&Vec<FnParam>, &Expr)> = None;
            // the literal partition: any clause carrying a literal
            // pattern, latest first
            for (params, body) in clauses.iter().rev() {
                if params.len() != args.len()
                    || !params.iter().any(|p| matches!(p, FnParam::Literal(_)))
                    || !arg_matches(params)
                {
                    continue;
                }
                chosen = Some((params, body));
                break;
            }
            if chosen.is_none() {
                // the general partition: variable-only clauses, latest
                // first
                for (params, body) in clauses.iter().rev() {
                    if params.len() == args.len()
                        && params.iter().all(|p| matches!(p, FnParam::Name(_)))
                    {
                        chosen = Some((params, body));
                        break;
                    }
                }
            }
            let mut result: Option<Num> = None;
            if let Some((params, body)) = chosen {
                // the call frame: params shadow sheet variables; the
                // body sees the sheet's variables, functions, and
                // answer, but a zero subtotal (`total` in a body reads
                // zero, spec)
                let mut frame = Ctx {
                    vars: ctx.vars.clone(),
                    fns: ctx.fns.clone(),
                    answer: ctx.answer.clone(),
                    subtotal: Sum::S(0.0),
                    tag_sums: Default::default(),
                    depth: ctx.depth,
                    steps: ctx.steps,
                    outcomes: ctx.outcomes.clone(),
                    line: ctx.line,
                    in_fn_body: true,
                    watch: ctx.watch,
                    explain_steps: std::mem::take(&mut ctx.explain_steps),
                    // a clone, never a take: targets the caller missed
                    // before this call must survive it, or a forward
                    // ref above a call line settles permanently blank
                    saw_unresolved_targets: ctx.saw_unresolved_targets.clone(),
                };
                for (param, value) in params.iter().zip(&arg_values) {
                    // a literal pattern (including a negative one:
                    // `-1` is not a bindable name) binds nothing
                    let Some(name) = param.name() else {
                        continue;
                    };
                    frame.vars.insert(name.to_string(), value.clone());
                }
                let body_result = eval_expr(body, &mut frame, bridge);
                // the body's own steps belong to the watched line too
                ctx.explain_steps.append(&mut frame.explain_steps);
                // sibling calls share the budget: the frame's
                // consumption returns to the caller on the error path
                // as much as the success path, or branching recursion
                // never accumulates
                ctx.steps = frame.steps;
                // union anything the frame recorded (bodies refuse
                // refs, but the merge is the frame's contract), on the
                // error path as much as the success path
                ctx.saw_unresolved_targets
                    .extend(frame.saw_unresolved_targets);
                result = Some(body_result?);
            }
            ctx.depth -= 1;
            match result {
                Some(n) => n,
                None => {
                    // no clause matched on arity: report the mismatch
                    let expected = clauses.first().map(|(p, _)| p.len());
                    let kind = expected.map_or(ErrKind::UnknownName(name.clone()), |arity| {
                        ErrKind::CallArity {
                            name: name.clone(),
                            expected: arity,
                            got: args.len(),
                        }
                    });
                    return Err(Fail::Err(QuireError::new(*span, kind)));
                }
            }
        }
        Expr::Name(n, span) => ctx
            .vars
            .get(n)
            .cloned()
            .ok_or_else(|| QuireError::new(*span, ErrKind::UnknownName(n.clone())))?,
        Expr::LineRef(n, span) => {
            if ctx.in_fn_body {
                // sheet-positional like `total` (spec.md "Line
                // references"): a body cannot hold a ref, or a line
                // shift would silently re-aim it
                return Err(Fail::Err(QuireError::new(
                    *span,
                    ErrKind::BadLineRef("function bodies cannot use line references".into()),
                )));
            }
            if (*n as usize) == ctx.line {
                return Err(Fail::Err(QuireError::new(
                    *span,
                    ErrKind::BadLineRef(format!(
                        "line {n} is this line; a reference must point elsewhere"
                    )),
                )));
            }
            let found = ctx.outcomes.get(&(*n as usize)).cloned();
            match found {
                Some(Outcome::Value(v)) => Num::S(v),
                Some(Outcome::Quantity(v)) => Num::Q(v),
                Some(Outcome::Failed(e)) => return Err(Fail::Err(e)),
                // no result yet: the re-pass loop will fill this in
                // from below if the target ever answers
                None => {
                    ctx.saw_unresolved_targets.insert(*n);
                    return Err(Fail::Null);
                }
            }
        }
        // a quantity subtotal finishes through the bridge wherever
        // `total` appears - in an expression as much as on its own
        // line (spec: a total that includes quantity results sums
        // them dimension-safely)
        Expr::Total(_) => match &ctx.subtotal {
            // the expression-form total reads the same overflowing
            // subtotal, so it fails the same way (spec: a non-finite
            // result is an error, never a value)
            Sum::S(s) if s.is_finite() => Num::S(*s),
            Sum::S(_) => {
                return Err(Fail::Err(QuireError::new((0, 0), ErrKind::OutOfRange)));
            }
            Sum::Q(_) => finish_sum(&ctx.subtotal, bridge)?,
        },
        Expr::Answer(span) => ctx
            .answer
            .clone()
            .ok_or_else(|| QuireError::new(*span, ErrKind::NoAnswer))?,
        Expr::Neg(span, inner) => {
            let Num::S(v) = eval_expr(inner, ctx, bridge)? else {
                return Err(Fail::Reroute);
            };
            Num::S(finite(-v, *span)?)
        }
        // standalone percent is x / 100
        Expr::Pct(span, inner) => {
            let Num::S(v) = eval_expr(inner, ctx, bridge)? else {
                return Err(Fail::Reroute);
            };
            Num::S(finite(v / 100.0, *span)?)
        }
        Expr::Bin(op, l, r, span) => {
            let (Num::S(a), Num::S(b)) = (eval_expr(l, ctx, bridge)?, eval_expr(r, ctx, bridge)?)
            else {
                return Err(Fail::Reroute);
            };
            let v = match op {
                // relative percent: `a + b%` is `a + a*b/100`; since a
                // percent already evaluates to b/100, the relative
                // delta is simply a * b
                BinOp::Add if is_pct(r) => a + a * b,
                BinOp::Sub if is_pct(r) => a - a * b,
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => {
                    if b == 0.0 {
                        return Err(Fail::Err(QuireError::new(*span, ErrKind::DivideByZero)));
                    }
                    a / b
                }
                BinOp::Pow => a.powf(b),
            };
            if ctx.watch == Some(ctx.line) {
                // the breakdown popover: one readable step per
                // operation, bottom-up
                let fmt = |v: f64| format_number(v);
                let step = match (op, is_pct(r)) {
                    (BinOp::Add, true) => format!(
                        "{} + {}% (of {}) = {}",
                        fmt(a),
                        fmt(b * 100.0),
                        fmt(a),
                        fmt(v)
                    ),
                    (BinOp::Sub, true) => format!(
                        "{} - {}% (of {}) = {}",
                        fmt(a),
                        fmt(b * 100.0),
                        fmt(a),
                        fmt(v)
                    ),
                    _ => {
                        let sym = match op {
                            BinOp::Add => "+",
                            BinOp::Sub => "-",
                            BinOp::Mul => "*",
                            BinOp::Div => "/",
                            BinOp::Pow => "^",
                        };
                        format!("{} {sym} {} = {}", fmt(a), fmt(b), fmt(v))
                    }
                };
                ctx.explain_steps.push(step);
            }
            Num::S(finite(v, *span)?)
        }
    };
    Ok(num)
}

pub(crate) fn is_pct(e: &Expr) -> bool {
    matches!(e, Expr::Pct(..))
}

pub(crate) fn finite(v: f64, span: crate::error::Span) -> Result<f64, QuireError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(QuireError::new(span, ErrKind::OutOfRange))
    }
}

pub(crate) fn parse_sheet_lines(text: &str) -> Vec<Line> {
    crate::parse_sheet(text)
}
