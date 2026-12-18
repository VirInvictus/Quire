//! Mixed-line evaluation and the reverse-percent phrases (spec.md
//! "Mixed lines" / "Percents"): the recognizers that read a prose
//! line's words back into an expression, plus the word helpers they
//! share.

use super::Outcome;
use super::bridge::Bridged;
use super::bridge::bridge_eval;
use super::scalar::{eval_stmt, record_tags};
use super::{Ctx, Num};
use crate::parser::{parse, parse_strict};
use crate::tokens::Tok;
use crate::tokens::tokenize;
use crate::units::Bridge;

/// Mixed-line evaluation (spec.md "Mixed lines"): a Text line whose
/// prose words strip out to a complete expression answers with that
/// expression's value - `50 apples at 3 each` is `150`. Word
/// operators map (`at`/`of`/`times` multiply, `plus` adds, `minus`
/// subtracts); unknown names drop as prose; anything that does not
/// fully evaluate leaves the line as prose (a missed calculation
/// beats a false error, and mixed failures are silent by design).
pub(crate) fn mixed_line(
    raw: &str,
    tags: &[String],
    ctx: &mut Ctx,
    bridge: &mut Option<Bridge>,
) -> Option<Outcome> {
    // sentence-terminal punctuation is prose glue: a lab-notebook
    // line ends with a period without losing its answer (spec.md
    // "Mixed lines")
    let raw = raw.trim_end_matches(['.', ',', ';', ':', '!', '?']);
    let toks = tokenize(raw).ok()?;
    if toks.is_empty() {
        return None;
    }
    // reserved words keep their errors: `total = 5` must never
    // become a mixed `5`. Tags and line refs carry structured
    // meaning too - dropping them would misread malformed stamps
    // and refs as arithmetic.
    if toks.iter().any(|t| {
        matches!(
            t.tok,
            Tok::Total | Tok::Answer | Tok::Tag(_) | Tok::LineRef(_)
        )
    }) {
        return None;
    }
    // reverse percent phrases preempt the skeleton (spec.md
    // "Reverse percents"): their `of` must never become a multiply
    if let Some(outcome) = reverse_percent(&toks, ctx, bridge) {
        if let Outcome::Value(v) = &outcome {
            record_tags(ctx, tags, Num::S(*v));
        }
        return Some(outcome);
    }
    // the skeleton: drop prose idents, map word operators. A line
    // with no numbers cannot become math.
    let mut kept: Vec<crate::tokens::Token> = Vec::new();
    let mut saw_number = false;
    for t in &toks {
        match &t.tok {
            Tok::Num(_) => saw_number = true,
            // commas are prose glue too (functions in sentences are
            // rare enough to lose their argument separators)
            Tok::Comma => continue,
            Tok::Plus
            | Tok::Minus
            | Tok::Star
            | Tok::Slash
            | Tok::Caret
            | Tok::LParen
            | Tok::RParen => {}
            Tok::Ident(n) => match n.to_lowercase().as_str() {
                "at" | "of" | "times" => {
                    kept.push(crate::tokens::Token {
                        tok: Tok::Star,
                        span: t.span,
                    });
                    continue;
                }
                "plus" => {
                    kept.push(crate::tokens::Token {
                        tok: Tok::Plus,
                        span: t.span,
                    });
                    continue;
                }
                "minus" => {
                    kept.push(crate::tokens::Token {
                        tok: Tok::Minus,
                        span: t.span,
                    });
                    continue;
                }
                // known names survive; unknown names are the prose
                _ => {
                    // functions are NOT prose candidates: numbat's
                    // own fn names (`show`, `count`) are ordinary
                    // English words, and keeping them would poison
                    // sentences
                    let known = ctx.vars.contains_key(n)
                        || ctx.fns.contains_key(n)
                        || bridge.as_ref().is_some_and(|b| b.knows_unit(n))
                        // the date vocabulary rides the skeleton too
                        // (spec.md "Dates": datetime arithmetic
                        // composes with everything else - `tomorrow -
                        // today` answers a duration, it does not
                        // demote to prose)
                        || is_date_word(n);
                    if !known {
                        continue;
                    }
                }
            },
            // anything the scalar tokenizer rejects (prose punctuation)
            _ => continue,
        }
        kept.push(t.clone());
    }
    // a line with no numbers cannot become math - unless the kept
    // skeleton is date words around an operator (`tomorrow - today`,
    // spec.md "Dates": datetime arithmetic composes). A sentence that
    // merely ends in `today` keeps no operator and stays prose.
    let has_date_word = kept
        .iter()
        .any(|t| matches!(&t.tok, Tok::Ident(n) if is_date_word(n)));
    let has_operator = kept.iter().any(|t| {
        matches!(
            t.tok,
            Tok::Plus | Tok::Minus | Tok::Star | Tok::Slash | Tok::Caret
        )
    });
    if !saw_number && !(has_date_word && has_operator) {
        return None;
    }
    // a skeleton carrying a unit or an engine function evaluates
    // through the bridge - sentences with quantities answer (spec.md
    // "Mixed lines"). Refusals fall back to the strict scalar path.
    if kept.iter().any(|t| {
        matches!(&t.tok, Tok::Ident(n) if !ctx.vars.contains_key(n) && !ctx.fns.contains_key(n))
    }) {
        let kinds: Vec<&str> = kept
            .iter()
            .map(|t| match &t.tok {
                Tok::Num(_) => "num",
                // a bound sheet name is a "var" (it never multiplies
                // by accident); everything else kept is a unit or
                // an engine function
                Tok::Ident(n) => {
                    if ctx.vars.contains_key(n) || ctx.fns.contains_key(n) {
                        "var"
                    } else {
                        "unit"
                    }
                }
                _ => "op",
            })
            .collect();
        // the adjacency rule: a number may lean on the unit it
        // measures, units may stand together, operators separate
        // anything - but two value-ish tokens never multiply by
        // accident, and a bound name next to anything stays prose
        let well_formed = !matches!(kinds.first(), Some(&"op"))
            && !matches!(kinds.last(), Some(&"op"))
            && kinds.windows(2).all(|w| {
                matches!(
                    (w[0], w[1]),
                    ("op", _) | (_, "op") | ("num", "unit") | ("unit", "unit")
                )
            });
        if well_formed {
            let skeleton = kept.iter().map(token_text).collect::<Vec<_>>().join(" ");
            match bridge_eval(&skeleton, &kept, ctx, bridge) {
                // mixed failures are silent by design (spec.md "Mixed
                // lines"): any bridge refusal or unit error leaves the
                // line as prose - a missed calculation beats a false
                // error, and mixed lines never grow error cells
                Bridged::Answered(outcome @ (Outcome::Quantity(_) | Outcome::Value(_))) => {
                    if let Outcome::Quantity(v) = &outcome {
                        record_tags(ctx, tags, Num::Q(v.clone()));
                    }
                    return Some(outcome);
                }
                Bridged::Answered(Outcome::Failed(_)) | Bridged::Blank | Bridged::Refused => {}
            }
        }
    }
    // the skeleton must parse and evaluate; anything else is prose.
    // Strict grammar: implicit multiplication lives on the
    // expression path, so a prose remnant like `5 milk` with milk
    // bound stays prose (spec.md "Operators")
    let stmt = parse_strict(&kept).ok()?;
    match eval_stmt(&stmt, tags, ctx, bridge) {
        Ok(Some(num)) => Some(num.outcome()),
        _ => None,
    }
}

/// The source form of a kept skeleton token (spec.md "Mixed lines").
pub(crate) fn token_text(t: &crate::tokens::Token) -> String {
    match &t.tok {
        Tok::Num(v) => format!("{v}"),
        Tok::Ident(n) => n.clone(),
        Tok::Plus => "+".to_string(),
        Tok::Minus => "-".to_string(),
        Tok::Star => "*".to_string(),
        Tok::Slash => "/".to_string(),
        Tok::Caret => "^".to_string(),
        Tok::Percent => "%".to_string(),
        Tok::LParen => "(".to_string(),
        Tok::RParen => ")".to_string(),
        _ => String::new(),
    }
}

/// Sheet date vocabulary (spec.md "Dates"): words that route to the
/// unit engine even though no unit shares their name.
pub(crate) fn is_date_word(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "today" | "now" | "tomorrow" | "yesterday"
    )
}

/// An identifier token matching a phrase word, case-insensitively
/// (the date vocabulary's rule). The keyword `of` has its own
/// token, and the phrases must see it as the word.
pub(crate) fn is_word(t: &crate::tokens::Token, word: &str) -> bool {
    match &t.tok {
        Tok::Ident(n) => n.eq_ignore_ascii_case(word),
        Tok::Of => word == "of",
        _ => false,
    }
}

/// Reverse percent phrases (spec.md "Reverse percents"): the line
/// rewrites to its arithmetic and answers through the scalar
/// engine. `N is P% of what` divides out the percent; `off` and
/// `on` ride the relative-percent rules (`(1 - P%)`, `(1 + P%)`);
/// `N is what percent of M` answers the fraction N/M. Strict
/// shapes: anything else returns None and the caller's path -
/// usually the mixed skeleton's silence - stands.
pub(crate) fn reverse_percent(
    toks: &[crate::tokens::Token],
    ctx: &mut Ctx,
    bridge: &mut Option<Bridge>,
) -> Option<Outcome> {
    let is_at = toks.iter().position(|t| is_word(t, "is"))?;
    if is_at == 0 {
        return None;
    }
    let head = &toks[..is_at];
    let rest = &toks[is_at + 1..];
    // synthesized tokens borrow the `is` span: a failure in the
    // rewritten arithmetic points into the phrase
    let at = toks[is_at].span;
    let plain = |tok: Tok| crate::tokens::Token { tok, span: at };
    let group = |inner: &[crate::tokens::Token]| -> Vec<crate::tokens::Token> {
        let mut out = vec![plain(Tok::LParen)];
        out.extend(inner.iter().cloned());
        out.push(plain(Tok::RParen));
        out
    };
    // `(head)` + body, evaluated as one statement
    let mut eval_wrap = |body: Vec<crate::tokens::Token>| -> Option<Outcome> {
        let mut rewritten = vec![plain(Tok::LParen)];
        rewritten.extend(head.iter().cloned());
        rewritten.push(plain(Tok::RParen));
        rewritten.extend(body);
        let stmt = parse(&rewritten).ok()?;
        match eval_stmt(&stmt, &[], ctx, bridge) {
            Ok(Some(num)) => Some(num.outcome()),
            _ => None,
        }
    };

    // find the base: `N is P% of|off|on what`
    if rest.len() >= 3 {
        let n = rest.len();
        let op = &rest[n - 2];
        let what = &rest[n - 1];
        let pct = &rest[..n - 2];
        let of_family = is_word(what, "what")
            && !pct.is_empty()
            && matches!(pct.last().map(|t| &t.tok), Some(Tok::Percent));
        if of_family {
            // each shape owns its whole, balanced body: `of` divides
            // by the percent; `off`/`on` divide by `(1 - P%)` /
            // `(1 + P%)`, riding the relative-percent rules
            let mut body: Vec<crate::tokens::Token> = vec![plain(Tok::Slash)];
            let matched = if is_word(op, "of") {
                true
            } else if is_word(op, "off") || is_word(op, "on") {
                body.push(plain(Tok::LParen));
                body.push(plain(Tok::Num(1.0)));
                body.push(plain(if is_word(op, "off") {
                    Tok::Minus
                } else {
                    Tok::Plus
                }));
                true
            } else {
                false
            };
            if matched {
                body.extend(group(pct));
                if !is_word(op, "of") {
                    body.push(plain(Tok::RParen));
                }
                return eval_wrap(body);
            }
        }
    }

    // find the percent: `N is what percent of M` (`what % of`)
    if rest.len() >= 4
        && is_word(&rest[0], "what")
        && (is_word(&rest[1], "percent") || matches!(rest[1].tok, Tok::Percent))
        && is_word(&rest[2], "of")
    {
        let mut body = vec![plain(Tok::Slash)];
        body.extend(group(&rest[3..]));
        return eval_wrap(body);
    }

    None
}
