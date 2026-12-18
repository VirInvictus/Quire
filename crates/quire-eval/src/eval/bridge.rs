//! The unit bridge's line handlers: unit fallback, the declined
//! line's funnel, date-word translation, and the numbat source
//! compiler entry (spec.md "Unit expressions").

use super::codegen::{
    FnSource, collect_free_names, compile_fn_clauses, demanded_arities, fn_emit_order,
};
use super::mixed::{is_date_word, mixed_line};
use super::scalar::record_tags;
use super::{Ctx, Fail, NO_UNIT_SUPPORT, Num, Outcome};
use crate::error::{ErrKind, QuireError};
use crate::parser::split_assignment;
use crate::tokens::Tok;
use crate::units::Bridge;

/// The unit fallback (spec.md "Unit expressions" routing): a scalar
/// failure on an unbound name the bridge knows - a unit, a period,
/// or a date word - hands the raw line to the bridge, which reads it
/// natively and answers with a quantity. Implicit multiplication
/// lets value-unit shapes parse on the scalar path now, so this
/// catches what the parse-failed route used to. Keyword- and
/// percent-carrying lines stay scalar (the routing rule). A bridge
/// refusal reports `Refused` so the caller's scalar funnel -
/// mixed-line silence included - stands untouched, and an unresolved
/// `&N` reports `Blank` so the line answers nothing this pass
/// instead of wearing the scalar error.
pub(crate) fn unit_line(
    raw: &str,
    toks: &[crate::tokens::Token],
    e: &QuireError,
    tags: &[String],
    ctx: &mut Ctx,
    bridge: &mut Option<Bridge>,
) -> Bridged {
    let ErrKind::UnknownName(name) = &e.kind else {
        return Bridged::Refused;
    };
    let known = bridge
        .as_ref()
        .is_some_and(|b| b.knows_unit(name) || b.knows_function(name) || is_date_word(name));
    if !known
        || toks
            .iter()
            .any(|t| matches!(t.tok, Tok::Total | Tok::Answer | Tok::Of | Tok::Percent))
    {
        return Bridged::Refused;
    }
    match bridge_eval(raw, toks, ctx, bridge) {
        // the bridge read the line and found a real unit error (a
        // dimension clash, a bad conversion): that message beats the
        // scalar path's "unknown name". Only an unknown-identifier
        // refusal comes back as `Refused` - the line carries a name
        // the bridge cannot seed, and the mixed skeleton keeps its
        // shot
        Bridged::Answered(Outcome::Quantity(v)) => {
            record_tags(ctx, tags, Num::Q(v.clone()));
            Bridged::Answered(Outcome::Quantity(v))
        }
        other => other,
    }
}

/// Whether a bridge failure means "a name the engine does not know"
/// (fall back to the scalar funnel) rather than a real unit error
/// (surface it). numbat words the former "Unknown identifier".
fn bridge_error_is_unknown(e: &QuireError) -> bool {
    matches!(&e.kind, ErrKind::Unit(message) if message.contains("nknown"))
}

/// Soulver-style date phrases translate to numbat datetime calls:
/// `3 weeks from today` is `today() + 3 weeks`. Case-insensitive
/// tails; anything unmatched returns the line unchanged.
pub(crate) fn translate_date_phrases(body: &str) -> String {
    let trimmed = body.trim();
    let lower = trimmed.to_lowercase();
    for (tail, template) in [
        (" from today", "today() + {expr}"),
        (" from now", "now() + {expr}"),
        (" ago", "today() - {expr}"),
    ] {
        if lower.strip_suffix(tail).is_some() {
            let head = &trimmed[..trimmed.len() - tail.len()];
            return template.replace("{expr}", head.trim());
        }
    }
    match lower.as_str() {
        "tomorrow" => "today() + 1 day".to_string(),
        "yesterday" => "today() - 1 day".to_string(),
        "today" => "today()".to_string(),
        "now" => "now()".to_string(),
        _ => trimmed.to_string(),
    }
}

/// Embedded date vocabulary becomes its function call: `today + 30
/// days` is `today() + 30 days` on the bridge. Word-boundary scan;
/// a word already followed by `(` is left alone, and this runs only
/// on the line body, never on the `let` seeds.
pub(crate) fn translate_date_words(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < source.len() {
        let c = source[i..].chars().next().unwrap();
        if c.is_ascii_alphabetic() || c == '_' {
            let end = source[i..]
                .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
                .map(|l| i + l)
                .unwrap_or(source.len());
            let word = &source[i..end];
            let called = source[end..].starts_with('(');
            let repl = match word.to_lowercase().as_str() {
                "today" if !called => Some("today()"),
                "now" if !called => Some("now()"),
                // parenthesized: a bare `tomorrow` must not leak its
                // `+ 1 day` into neighboring operators (`2 * tomorrow`
                // would otherwise read `2 * today() + 1 day`)
                "tomorrow" if !called => Some("(today() + 1 day)"),
                "yesterday" if !called => Some("(today() - 1 day)"),
                _ => None,
            };
            out.push_str(repl.unwrap_or(word));
            i = end;
        } else {
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

/// A line the scalar path declined: routing happens in order - a
/// blank &N ref answers nothing yet; the unit bridge takes unit and
/// date lines; the mixed-line skeleton takes prose with embedded
/// math; everything else keeps the original failure (spec: a missed
/// calculation beats a false error).
pub(crate) fn declined_line(
    raw: &str,
    toks: &[crate::tokens::Token],
    tags: &[String],
    ctx: &mut Ctx,
    bridge: &mut Option<Bridge>,
    fail: Fail,
) -> Option<Outcome> {
    if matches!(fail, Fail::Null) {
        // a blank &N ref: the line answers nothing yet
        return None;
    }
    let routable = !toks
        .iter()
        .any(|t| matches!(t.tok, Tok::Total | Tok::Answer | Tok::Of | Tok::Percent))
        && (toks.iter().any(
            |t| matches!(&t.tok, Tok::LineRef(n) if ctx.outcomes.contains_key(&(*n as usize))),
        ) || bridge.as_ref().is_some_and(|b| {
            toks.iter().any(|t| {
                matches!(&t.tok, Tok::Ident(n) if b.knows_unit(n) || b.knows_function(n) || is_date_word(n))
            })
        })
        // arithmetic over quantity-valued names (spec.md "Unit
        // expressions" routing): the names are bound, the bridge
        // seeds them - `leftover = paycheck - rent` over rate
        // variables routes on the touch alone
        || toks
            .iter()
            .any(|t| matches!(&t.tok, Tok::Ident(n) if matches!(ctx.vars.get(n), Some(Num::Q(_))))));
    if routable {
        return match bridge_eval(raw, toks, ctx, bridge) {
            Bridged::Answered(Outcome::Quantity(v)) => {
                record_tags(ctx, tags, Num::Q(v.clone()));
                Some(Outcome::Quantity(v))
            }
            // the bridge read the line: its outcome stands, whatever
            // it is
            Bridged::Answered(other) => Some(other),
            // an unresolved &N: the line answers nothing this pass,
            // and the re-pass fills it in if the target ever answers
            Bridged::Blank => None,
            // the bridge could not seed the line: the caller's own
            // failure stands, and the mixed skeleton keeps its shot
            Bridged::Refused => match fail {
                Fail::Err(e) => {
                    Some(mixed_line(raw, tags, ctx, bridge).unwrap_or(Outcome::Failed(e)))
                }
                Fail::Reroute => Some(Outcome::Failed(QuireError::new(
                    (0, 0),
                    ErrKind::Unit(NO_UNIT_SUPPORT.into()),
                ))),
                Fail::Null => None,
            },
        };
    }
    match fail {
        // last resort: the mixed-line skeleton. Pure prose stays
        // silent; digit-led prose ("2 tickets to the show") can now
        // answer with its leading math
        Fail::Err(e) => Some(mixed_line(raw, tags, ctx, bridge).unwrap_or(Outcome::Failed(e))),
        Fail::Reroute => Some(Outcome::Failed(QuireError::new(
            (0, 0),
            ErrKind::Unit(NO_UNIT_SUPPORT.into()),
        ))),
        Fail::Null => None,
    }
}

/// `$` glued before a digit is decoration (spec.md "Recurring
/// amounts"); the bridge reads raw source, so the compiled text
/// drops the byte. A `$` anywhere else stays: it is a genuine bad
/// character there, and the engine's own message is honest.
pub(crate) fn strip_dollar_decoration(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' && chars.peek().is_some_and(|n| n.is_ascii_digit()) {
            continue;
        }
        out.push(c);
    }
    out
}

/// The bridge's verdict on a line: it answered (a quantity, or an
/// honest unit error the caller surfaces), the line carries an
/// unresolved `&N` and stays blank this pass (the re-pass fills it
/// in if the target ever answers, spec.md "Line references"), or it
/// carries a name the bridge cannot seed and the caller's own
/// fallback stands (spec.md "Unit expressions" routing).
pub(crate) enum Bridged {
    Answered(Outcome),
    Blank,
    Refused,
}

pub(crate) fn bridge_eval(
    raw: &str,
    toks: &[crate::tokens::Token],
    ctx: &mut Ctx,
    bridge: &mut Option<Bridge>,
) -> Bridged {
    let Some(bridge) = bridge else {
        return Bridged::Answered(Outcome::Failed(QuireError::new(
            (0, 0),
            ErrKind::Unit(NO_UNIT_SUPPORT.into()),
        )));
    };

    // The engine's comment character is `#`, the sheet's is `//`:
    // the scalar tokenizer strips comments before parsing, so the
    // compiled line must too, or numbat reads `// 46.5` as division.
    // The split runs FIRST: a `&N` inside a trailing comment is the
    // user's prose, never a reference.
    let body = raw.split("//").next().unwrap_or(raw);

    // `&N` refs translate to the referenced line's value as
    // parseable source, parenthesized so substitution never changes
    // the line's precedence or dimensions (`2 / &1` over a rate
    // divides by the whole quantity). The `$` decoration strips
    // before the scan, and textually: a rendered money rate
    // (`1200 $/month`) may legitimately re-introduce a `$` the
    // engine reads natively, so the order is not cosmetic.
    let mut translated = strip_dollar_decoration(body);
    let mut scan = 0usize;
    while let Some(at) = translated[scan..].find('&') {
        let at = scan + at;
        let digits: String = translated[at + 1..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if digits.is_empty() {
            scan = at + 1;
            continue;
        }
        let end = at + 1 + digits.len();
        let n: u32 = digits.parse().unwrap_or(u32::MAX);
        // self-reference: the scalar path's message, settled in one
        // pass (spec.md "Line references")
        if (n as usize) == ctx.line {
            return Bridged::Answered(Outcome::Failed(QuireError::new(
                (at, end),
                ErrKind::BadLineRef(format!(
                    "line {n} is this line; a reference must point elsewhere"
                )),
            )));
        }
        let replacement = match ctx.outcomes.get(&(n as usize)) {
            Some(Outcome::Value(v)) => format!("({v})"),
            Some(Outcome::Quantity(v)) => {
                format!("({})", crate::units::value_source(v))
            }
            // a failed target poisons the ref (spec.md "Line
            // references"): the target answered, so no re-pass can
            // change anything - surface its error instead of a false
            // "no result", and leave the unresolved set alone
            Some(Outcome::Failed(e)) => return Bridged::Answered(Outcome::Failed(e.clone())),
            // no result yet: the line answers blank this pass, and
            // the re-pass fills it in from below if the target ever
            // answers - the scalar path's blank default (spec.md
            // "Line references"), never a red error cell
            None => {
                ctx.saw_unresolved_targets.insert(n);
                return Bridged::Blank;
            }
        };
        translated.replace_range(at..end, &replacement);
        scan = at + replacement.len();
    }
    let raw = &translated;
    if raw.trim().is_empty() {
        // a pure-comment body reaching the bridge means the scalar
        // path never saw tokens for it; nothing to evaluate
        return Bridged::Answered(Outcome::Failed(QuireError::new(
            (0, 0),
            ErrKind::UnexpectedEol {
                expected: "an expression",
            },
        )));
    }
    let mut source = String::new();
    // function definitions seed as numbat `fn`s, but ONLY the ones
    // the line calls (transitively): seeding everything would let a
    // single fn named after a numbat builtin poison every routed
    // line. Bodies must be pure arithmetic (no `total`/`answer`),
    // and numbat's dimension checking makes them work on quantities
    // for free (spec.md "Functions": engine scope). numbat resolves
    // a body's names at the fn's own definition, so the emit order
    // is a post-order walk from the line's calls: callees first,
    // deterministically through the sorted token and callee sets.
    // The walk also settles each fn's demanded arity (the line's own
    // calls first, then every body's calls) so one numbat signature
    // compiles per fn, and refuses what that engine cannot seed:
    // mutual recursion, and one fn called at two arities.
    let mut demands = match demanded_arities(toks) {
        Ok(demands) => demands,
        Err(reason) => {
            return Bridged::Answered(Outcome::Failed(QuireError::new(
                (0, 0),
                ErrKind::Unit(reason),
            )));
        }
    };
    let mut emit_order: Vec<String> = Vec::new();
    let mut visited: std::collections::BTreeSet<String> = Default::default();
    let mut on_stack: std::collections::BTreeSet<String> = Default::default();
    for t in toks {
        if let Tok::Ident(n) = &t.tok
            && ctx.fns.contains_key(n)
            && let Err(reason) = fn_emit_order(
                n,
                &ctx.fns,
                &mut demands,
                &mut visited,
                &mut on_stack,
                &mut emit_order,
            )
        {
            return Bridged::Answered(Outcome::Failed(QuireError::new(
                (0, 0),
                ErrKind::Unit(reason),
            )));
        }
    }
    // a body may read sheet variables (spec.md "Functions": the body
    // also sees sheet variables defined above): collect the free
    // idents of every seeded body, excluding its own parameters, so
    // the capture resolves - `scale(x) = x * k` with `k = 2` seeded
    // above answers `10 kg` on a unit line. The seeds precede the
    // `fn` definitions so numbat resolves them lexically.
    let mut body_free: std::collections::BTreeSet<String> = Default::default();
    for name in &emit_order {
        if let Some(clauses) = ctx.fns.get(name) {
            for (params, body) in clauses {
                collect_free_names(body, params, &mut body_free);
            }
        }
    }
    for name in &body_free {
        let Some(num) = ctx.vars.get(name) else {
            continue;
        };
        source.push_str(&format!("let {name} = {}\n", num.source()));
    }
    for name in &emit_order {
        if let Some(clauses) = ctx.fns.get(name) {
            match compile_fn_clauses(name, clauses, demands.get(name).copied()) {
                FnSource::Emit(fn_source) => source.push_str(&fn_source),
                // literal-pattern clauses that cannot ride the unit
                // path refuse the line with the bridge's own message,
                // never numbat's raw parser error (spec.md "Functions")
                FnSource::ScalarOnly(reason) => {
                    return Bridged::Answered(Outcome::Failed(QuireError::new(
                        (0, 0),
                        ErrKind::Unit(reason),
                    )));
                }
                FnSource::Skip => {}
            }
        }
    }
    let mut referenced = std::collections::BTreeSet::new();
    for t in toks {
        if let Tok::Ident(n) = &t.tok
            && ctx.vars.contains_key(n)
        {
            referenced.insert(n.clone());
        }
    }
    for name in &referenced {
        let Some(num) = ctx.vars.get(name) else {
            continue;
        };
        source.push_str(&format!("let {name} = {}\n", num.source()));
    }

    // An assignment line becomes a numbat `let` so the sheet can
    // store the quantity it produces (`=` in numbat is comparison).
    // A trailing reference to the name turns the let back into a
    // value: numbat answers `let` statements with Continue, and the
    // sheet wants the stored quantity as the line's result.
    let assignment = split_assignment(raw);
    match &assignment {
        Some((name, rest)) => source.push_str(&format!(
            "let {name} = {}\n{name}",
            translate_date_words(&translate_date_phrases(rest))
        )),
        None => source.push_str(&translate_date_words(&translate_date_phrases(raw))),
    }

    match bridge.eval(&source) {
        Ok(v) => {
            let num = Num::Q(v.clone());
            if let Some((name, _)) = &assignment {
                ctx.vars.insert(name.clone(), num.clone());
            }
            ctx.answer = Some(num.clone());
            ctx.subtotal.push(num);
            Bridged::Answered(Outcome::Quantity(v))
        }
        Err(kind) => {
            let e = QuireError::new((0, 0), kind);
            // an unknown-identifier refusal means "a name the bridge
            // cannot seed": the caller's fallback stands (the mixed
            // skeleton, the scalar error). Anything else is a real
            // unit error and surfaces on its own line.
            if bridge_error_is_unknown(&e) {
                Bridged::Refused
            } else {
                Bridged::Answered(Outcome::Failed(e))
            }
        }
    }
}
