//! Adversarial corpus: the engine evaluates anything without
//! panicking. Every expression line yields an outcome; every other
//! line yields none. Errors are values, never crashes. Two
//! expression-shaped lines legitimately answer nothing: a function
//! definition registers and stays silent, and a line carrying a `&N`
//! reference may stay blank when its target never answers (spec.md
//! "Line references").

use quire_eval::{LineKind, Stmt, Tok, evaluate_sheet, parse_strict, tokenize, use_test_rates};

#[test]
fn nasty_sheets_never_panic() {
    // currency corpus lines convert against the engine's test rates,
    // so conversion failures stay offline and deterministic
    use_test_rates();
    let mut cases: Vec<String> = [
        "",
        "\n\n\n",
        "   ",
        "// only a comment",
        "2 +",
        "+",
        "* 2",
        "2 * * 3",
        "((((",
        "))))",
        "()",
        "(())",
        "1.2.3",
        ".....",
        "2 3 4",
        "= = =",
        "total total",
        "of of of",
        "2 of 3",
        "total * total",
        "answer answer",
        "%%%%%",
        "1e999",
        "milk milk milk",
        "milk = = 3",
        "x = (y = 2)",
        "5 %%% 2",
        "0 / 0",
        "2^10000",
        "\u{0662} + \u{0662}",
        "\u{1F680} * 3",
        "\u{200F}total\u{200F}",
        "x = 2^(2^(2^(2^(2^2))))",
        // Phase 7 line references: invalid targets, overflow, cycles
        "&0",
        "&99999999999999",
        "&1 + &1",
        "1 + &0",
        // Phase 8 tags and dated snapshots in hostile shapes
        "@",
        "100 @",
        "@2026-99-99",
        "x = 1 @2026-13-45",
        "@2026-02-30",
        // Phase 7 function definitions at the grammar edges
        "f(-1, -1) = 0",
        "f(,) = 0",
        "f(x x) = 0",
        "f(1.5) = 0",
        "fi(x, x) = x",
        // the -> arrow owns its two bytes (the v1.5.5 panic case) and
        // conversions fail cleanly on unknown units
        "->",
        "-> ->",
        "->€",
        "5->",
        "5 -> EUR",
        "5 -> Nope",
        // units and unicode through the bridge
        "5 kg + µg",
        "2 °C + 3 °C",
        // paste-hostile numerics: grouping, hex-shaped fragments
        "1,000",
        "0x",
        "0b2",
        "1_000",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    // a caret chain under the depth guard
    cases.push("2".to_string() + &"^2".repeat(30));
    // unary chains past the depth guard
    cases.push("-".repeat(5000) + "5");
    // parentheses past the depth guard
    cases.push(format!("{}1{}", "(".repeat(5000), ")".repeat(5000)));
    // a very long literal: refused at lex time, not panicked on
    cases.push("9".repeat(10_000));

    for (i, sheet) in cases.iter().enumerate() {
        for line in evaluate_sheet(sheet) {
            let raw = sheet.lines().nth(line.number - 1).unwrap_or("");
            if line.kind == LineKind::Expression {
                assert!(
                    line.outcome.is_some() || answers_nothing(raw),
                    "case {i}: expression line {} produced no outcome",
                    line.number
                );
            } else {
                assert!(
                    line.outcome.is_none(),
                    "case {i}: non-expression line {} produced an outcome",
                    line.number
                );
            }
        }
    }
}

/// True for the expression-shaped lines that register intent instead
/// of asking the sheet a question: function definitions, and lines
/// whose `&N` target never answers. Detected through the engine's
/// own tokens, so a prose line that merely mentions `&` stays
/// answerable.
fn answers_nothing(raw: &str) -> bool {
    let toks = match tokenize(raw) {
        Ok(toks) => toks,
        // a line the tokenizer refuses always reports an error
        // outcome, never a silent registration
        Err(_) => return false,
    };
    toks.iter().any(|t| matches!(t.tok, Tok::LineRef(_)))
        || parse_strict(&toks)
            .ok()
            .is_some_and(|stmt| matches!(stmt, Stmt::FnDef(..)))
}
