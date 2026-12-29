//! numbat source generation for sheet functions (spec.md
//! "Functions": engine scope): arity demands, the post-order emit
//! walk, clause compilation, and the expression-to-numbat renderer.

use std::collections::HashMap;

use super::MAX_CALL_DEPTH;
use crate::parser::{BinOp, Expr, FnParam};
use crate::tokens::Tok;
use crate::units::UNIT_RECURSION_ERROR;

// These identifiers belong to the generated numbat source. Quire's
// function and parameter names are ASCII.
const RECURSIVE_FUNCTION_PREFIX: &str = "ϟquire_fn_";
const DEPTH_PARAMETER: &str = "ϟquire_depth";

/// The names a function body calls, for transitive fn seeding.
/// The arity each sheet function is called with on this line, read
/// off the tokens: an ident followed by `(` opens a call whose
/// top-level commas count its arguments (a nested call's commas sit
/// behind deeper parens). One numbat signature compiles per fn name,
/// so a fn demanded at two arities on one line refuses the line.
pub(crate) fn demanded_arities(
    toks: &[crate::tokens::Token],
) -> Result<HashMap<String, usize>, String> {
    struct Open {
        name: String,
        depth: usize,
        commas: usize,
        saw_inner: bool,
    }
    let mut out: HashMap<String, usize> = HashMap::new();
    let mut open: Vec<Open> = Vec::new();
    let mut depth = 0usize;
    let mut prev_ident: Option<String> = None;
    for t in toks {
        let is_inner = open.last().is_some_and(|o| depth == o.depth);
        if is_inner && let Some(o) = open.last_mut() {
            o.saw_inner = true;
        }
        match &t.tok {
            Tok::Ident(n) => prev_ident = Some(n.clone()),
            Tok::LParen => {
                depth += 1;
                let name = prev_ident.take().unwrap_or_default();
                open.push(Open {
                    name,
                    depth,
                    commas: 0,
                    saw_inner: false,
                });
            }
            Tok::RParen => {
                depth = depth.saturating_sub(1);
                if let Some(o) = open.pop()
                    && !o.name.is_empty()
                {
                    let arity = if o.saw_inner { o.commas + 1 } else { 0 };
                    match out.get(&o.name) {
                        Some(existing) if *existing != arity => {
                            return Err(format!(
                                "function {} is called at two arities and stays scalar-only on the unit path",
                                o.name
                            ));
                        }
                        _ => {
                            out.insert(o.name, arity);
                        }
                    }
                }
            }
            Tok::Comma => {
                if is_inner && let Some(o) = open.last_mut() {
                    o.commas += 1;
                }
                prev_ident = None;
            }
            _ => {
                prev_ident = None;
            }
        }
    }
    Ok(out)
}

/// The calls a body makes with their arities, in source order:
/// `(name, args.len())` per `Call` node, recursing through arguments
/// and wrappers. Unlike `collect_callees` this keeps duplicates, so
/// one body calling a fn at two arities is visible to the walk.
fn collect_calls(expr: &Expr, out: &mut Vec<(String, usize)>) {
    match expr {
        Expr::Call(name, args, _) => {
            out.push((name.clone(), args.len()));
            for arg in args {
                collect_calls(arg, out);
            }
        }
        Expr::Neg(_, inner) | Expr::Pct(_, inner) => collect_calls(inner, out),
        Expr::Bin(_, l, r, _) => {
            collect_calls(l, out);
            collect_calls(r, out);
        }
        _ => {}
    }
}

/// How many times a body calls the function being compiled: more
/// than one self-call per body means branching recursion, whose call
/// count grows exponentially. Callee heads are `Call` nodes; wrappers
/// and arguments recurse.
fn count_self_calls(expr: &Expr, name: &str) -> usize {
    match expr {
        Expr::Call(callee, args, _) => {
            let own = usize::from(callee == name);
            own + args
                .iter()
                .map(|a| count_self_calls(a, name))
                .sum::<usize>()
        }
        Expr::Neg(_, inner) | Expr::Pct(_, inner) => count_self_calls(inner, name),
        Expr::Bin(_, l, r, _) => count_self_calls(l, name) + count_self_calls(r, name),
        _ => 0,
    }
}

/// A literal clause's variable slots bind the call's arguments
/// positionally; inside the guarded fn those arguments carry the
/// general clause's parameter names, so the clause's own variable
/// names rename to their positional counterparts (a `Call` head is a
/// function name, never a parameter).
fn rename_slot_params(expr: &Expr, slots: &[FnParam], gparams: &[String]) -> Expr {
    match expr {
        Expr::Name(n, span) => match slots.iter().position(|s| s.name() == Some(n.as_str())) {
            Some(i) => Expr::Name(gparams[i].clone(), *span),
            None => expr.clone(),
        },
        Expr::Neg(span, inner) => {
            Expr::Neg(*span, Box::new(rename_slot_params(inner, slots, gparams)))
        }
        Expr::Pct(span, inner) => {
            Expr::Pct(*span, Box::new(rename_slot_params(inner, slots, gparams)))
        }
        Expr::Bin(op, l, r, span) => Expr::Bin(
            *op,
            Box::new(rename_slot_params(l, slots, gparams)),
            Box::new(rename_slot_params(r, slots, gparams)),
            *span,
        ),
        Expr::Call(name, args, span) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|a| rename_slot_params(a, slots, gparams))
                .collect(),
            *span,
        ),
        _ => expr.clone(),
    }
}

/// The unit-path emit order for one line's transitive function set:
/// a post-order depth-first walk from `name`, so every callee's
/// definition precedes its caller (numbat resolves a body's names at
/// the fn's own definition). The visited set keeps the walk
/// deterministic and the on-stack set detects cycles: numbat
/// registers a fn before elaborating its body, so self-recursion
/// compiles but a cycle through other functions cannot seed. The
/// walk also settles each fn's demanded arity; an Err carries the
/// user-facing reason the line cannot seed.
pub(crate) fn fn_emit_order(
    name: &str,
    fns: &HashMap<String, Vec<(Vec<FnParam>, Expr)>>,
    demands: &mut HashMap<String, usize>,
    visited: &mut std::collections::BTreeSet<String>,
    on_stack: &mut std::collections::BTreeSet<String>,
    order: &mut Vec<String>,
) -> Result<(), String> {
    if on_stack.contains(name) {
        return Err(format!(
            "function {name} is mutually recursive and stays scalar-only on the unit path"
        ));
    }
    if !visited.insert(name.to_string()) {
        return Ok(());
    }
    on_stack.insert(name.to_string());
    let result = (|| {
        if let Some(clauses) = fns.get(name) {
            let mut calls: Vec<(String, usize)> = Vec::new();
            for (_, body) in clauses {
                collect_calls(body, &mut calls);
            }
            for (callee, arity) in &calls {
                if !fns.contains_key(callee) {
                    continue;
                }
                match demands.get(callee) {
                    Some(existing) if *existing != *arity => {
                        return Err(format!(
                            "function {callee} is called at two arities and stays scalar-only on the unit path"
                        ));
                    }
                    Some(_) => {}
                    None => {
                        demands.insert(callee.clone(), *arity);
                    }
                }
            }
            for (callee, _) in &calls {
                if !fns.contains_key(callee) {
                    continue;
                }
                // numbat registers a fn before elaborating its body,
                // so a body calling itself compiles; only a cycle
                // through OTHER functions cannot seed
                if callee == name {
                    continue;
                }
                fn_emit_order(callee, fns, demands, visited, on_stack, order)?;
            }
        }
        Ok(())
    })();
    on_stack.remove(name);
    result?;
    order.push(name.to_string());
    Ok(())
}

/// The free sheet-variable idents of a function body: `Name` sites
/// that are not the clause's own parameters (parameters shadow, so
/// `twice(x) = x * 2` captures nothing even when a sheet variable
/// `x` exists). Callee heads are `Call` nodes and never appear here.
pub(crate) fn collect_free_names(
    expr: &Expr,
    params: &[FnParam],
    out: &mut std::collections::BTreeSet<String>,
) {
    match expr {
        Expr::Name(n, _) if !params.iter().any(|p| p.name() == Some(n.as_str())) => {
            out.insert(n.clone());
        }
        Expr::Neg(_, inner) | Expr::Pct(_, inner) => collect_free_names(inner, params, out),
        Expr::Bin(_, l, r, _) => {
            collect_free_names(l, params, out);
            collect_free_names(r, params, out);
        }
        Expr::Call(_, args, _) => {
            for arg in args {
                collect_free_names(arg, params, out);
            }
        }
        _ => {}
    }
}

/// One function's compiled unit-path source (spec.md "Functions":
/// engine scope). `Skip` leaves the fn unseeded (no clause translated);
/// `ScalarOnly` refuses the line with a clean message when a
/// literal-clause fn's dispatch cannot be reproduced as one numbat
/// `fn`.
pub(crate) enum FnSource {
    Emit(String),
    Skip,
    ScalarOnly(String),
}

/// Compile a function's clauses to numbat `fn` definitions, faithful
/// to the scalar selector's walk for the line's call: the demand
/// arity filters the clauses first (other arities are unreachable
/// for this call), literal-pattern clauses test before variable-only
/// ones, and within each partition the nearest definition wins. So
/// the guard chain runs the literal clauses LATEST first and the
/// last general clause is the final `else`. Clauses translate one by
/// one (spec.md "Functions": definitions whose BODIES use `total`,
/// `answer`, or percent stay scalar-only), so a clause the unit path
/// cannot express drops out alone and the rest still seed.
/// Literal-pattern clauses (`fact(0) = 1` beside
/// `fact(n) = n * fact(n - 1)`) compile to ONE guarded `fn`, and the
/// compile refuses the unit path cleanly when that guard cannot
/// reproduce the scalar dispatch: a reachable literal clause whose
/// body cannot translate, or no general clause to fall through to
/// (the scalar path's no-matching-clause outcome has no guard form).
pub(crate) fn compile_fn_clauses(
    name: &str,
    clauses: &[(Vec<FnParam>, Expr)],
    demand: Option<usize>,
) -> FnSource {
    let is_literal = |slot: &FnParam| matches!(slot, FnParam::Literal(_));
    let clauses: Vec<&(Vec<FnParam>, Expr)> = match demand {
        Some(arity) => clauses.iter().filter(|(p, _)| p.len() == arity).collect(),
        None => clauses.iter().collect(),
    };
    let mut lits: Vec<(&Vec<FnParam>, &Expr)> = Vec::new();
    let mut dropped_literal = false;
    let mut general = None;
    for (params, body) in &clauses {
        if params.iter().all(|s| !is_literal(s)) {
            // nearest definition wins: the LAST general clause shadows
            // earlier ones, exactly as the selector searches the
            // general partition latest-first
            general = Some((params, body));
            continue;
        }
        match numbat_source(body, name) {
            Some(_) => lits.push((params, body)),
            None => dropped_literal = true,
        }
    }
    let Some((gparams, general_body)) = general else {
        // no general clause in the reachable set: the scalar path's
        // no-matching-clause outcome has no guard form. A fn with no
        // literal clauses either has nothing to seed; a literal-clause
        // fn refuses cleanly.
        return if lits.is_empty() {
            FnSource::Skip
        } else {
            FnSource::ScalarOnly(format!(
                "function {name} has literal-pattern clauses and stays scalar-only on the unit path"
            ))
        };
    };
    // the general clause's bindable names, positionally aligned with
    // its slots (the general partition is names-only by construction)
    let gnames: Vec<String> = gparams
        .iter()
        .map(|p| {
            p.name()
                .expect("general clause params are names")
                .to_string()
        })
        .collect();
    let gsource = numbat_source(general_body, name);
    // a reachable literal clause the unit path cannot express, or a
    // shadowing general clause without a translatable body, would
    // change which body answers: refuse instead
    if !lits.is_empty() && (dropped_literal || gsource.is_none()) {
        return FnSource::ScalarOnly(format!(
            "function {name} has literal-pattern clauses and stays scalar-only on the unit path"
        ));
    }
    let Some(gsource) = gsource else {
        return FnSource::Skip;
    };
    // A depth cap bounds linear recursion. Branching would multiply
    // the work at each depth, so those functions stay scalar-only.
    let general_calls = count_self_calls(general_body, name);
    if general_calls > 1
        || !lits.is_empty()
            && clauses
                .iter()
                .any(|(_, body)| count_self_calls(body, name) > 1)
    {
        return FnSource::ScalarOnly(format!(
            "function {name} has branching recursion and stays scalar-only on the unit path"
        ));
    }
    let recursive = general_calls == 1
        || lits
            .iter()
            .any(|(_, body)| count_self_calls(body, name) == 1);
    // the guard chain: one nest per reachable literal clause, built
    // FORWARD so the LAST-defined literal ends up outermost - tested
    // first, matching the selector's latest-first walk over the
    // literal partition. Each clause's conditions nest so EVERY slot
    // must match (AND, like the scalar path's clause matching) and
    // any failure continues the outer chain, which only the exhausted
    // chain replaces with the general body.
    let mut acc = format!("({gsource})");
    for (params, body) in lits.iter() {
        // the clause's variable slots bind positionally inside the
        // guarded fn: rename them to the general clause's parameter
        // names before compiling the branch
        let renamed = rename_slot_params(body, params, &gnames);
        let Some(body_source) = numbat_source(&renamed, name) else {
            return FnSource::ScalarOnly(format!(
                "function {name} has literal-pattern clauses and stays scalar-only on the unit path"
            ));
        };
        let conds: Vec<String> = params
            .iter()
            .zip(gnames.iter())
            .filter_map(|(slot, gname)| match slot {
                FnParam::Literal(v) => Some(format!("{gname} == {v}")),
                FnParam::Name(_) => None,
            })
            .collect();
        let mut nest = format!("({body_source})");
        for cond in conds.iter().rev() {
            nest = format!("if {cond} then {nest} else {acc}");
        }
        acc = format!("({nest})");
    }
    if !recursive {
        return FnSource::Emit(format!("fn {name}({}) = {acc}\n", gnames.join(", ")));
    }
    // Keep the sheet-facing signature. Self-calls enter the private
    // definition with one fewer call remaining.
    let mut parameters = vec![format!("{DEPTH_PARAMETER}: Scalar")];
    parameters.extend(gnames.iter().cloned());
    let mut initial_arguments = vec![MAX_CALL_DEPTH.to_string()];
    initial_arguments.extend(gnames.iter().cloned());
    let internal_name = format!("{RECURSIVE_FUNCTION_PREFIX}{name}");
    let parameters = parameters.join(", ");
    let initial_arguments = initial_arguments.join(", ");
    let public_parameters = gnames.join(", ");
    FnSource::Emit(format!(
        "fn {internal_name}({parameters}) = if {DEPTH_PARAMETER} >= 1 && \
         {DEPTH_PARAMETER} <= {MAX_CALL_DEPTH} then {acc} else error(\"{UNIT_RECURSION_ERROR}\")\n\
         fn {name}({public_parameters}) = {internal_name}({initial_arguments})\n"
    ))
}

/// Render a function body as numbat source, when it translates:
/// arithmetic, names, and calls do; `total` and `answer` do not
/// (their meaning is sheet-positional, numbat has none), and percent
/// does not either - a relative percent cannot ride the bridge, so
/// percent bodies stay scalar-only (spec.md "Functions").
fn numbat_source(expr: &Expr, function: &str) -> Option<String> {
    Some(match expr {
        Expr::Num(n) => format!("{n}"),
        Expr::Name(n, _) => n.clone(),
        Expr::Total(_) | Expr::Answer(_) | Expr::Pct(..) | Expr::LineRef(..) => return None,
        Expr::Neg(_, inner) => format!("(-{})", numbat_source(inner, function)?),
        Expr::Bin(op, l, r, _) => format!(
            "({} {} {})",
            numbat_source(l, function)?,
            match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Pow => "^",
            },
            numbat_source(r, function)?
        ),
        Expr::Call(name, args, _) => {
            let mut arguments = args
                .iter()
                .map(|argument| numbat_source(argument, function))
                .collect::<Option<Vec<_>>>()?;
            if name == function {
                arguments.insert(0, format!("{DEPTH_PARAMETER} - 1"));
                format!(
                    "{RECURSIVE_FUNCTION_PREFIX}{name}({})",
                    arguments.join(", ")
                )
            } else {
                format!("{name}({})", arguments.join(", "))
            }
        }
    })
}
