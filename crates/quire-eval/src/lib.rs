//! quire-eval: the calculation engine behind Quire.
//!
//! Phase 0 delivered the sheet line model (what each line of a sheet
//! *is*). Phase 1 adds the pipeline over it: [`tokenize`] to tokens,
//! [`parser::parse`] to a statement AST, and [`evaluate_sheet`] to
//! one outcome per line. The contract for all of it is the Semantics
//! section of spec.md.

mod error;
mod eval;
mod format;
mod parser;
mod tokens;
mod units;

pub use error::{ErrKind, QuireError, Span};
pub use eval::{
    LineOutcome, Outcome, SheetStats, evaluate_line, evaluate_sheet, evaluate_sheet_stats,
    explain_sheet_line, sum_evaluated_lines, sum_lines,
};
pub use format::{format_number, format_number_with};
pub use parser::{Expr, FnParam, Stmt, parse, parse_strict};
pub use tokens::{Tok, tokenize};
pub use units::{
    completion_names, is_valid_exchange_rate_snapshot, render, set_exchange_rates, use_test_rates,
};

use std::fmt;

/// What a line of a sheet is, decided by its leading shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Empty or whitespace only.
    Blank,
    /// First non-space characters are `//`.
    Comment,
    /// ATX-style heading: 1-6 `#` then a space, tab, or end of line.
    Heading,
    /// Starts something the engine may evaluate (see `classify`).
    Expression,
    /// Exactly one identifier: the sheet asking what a name is.
    /// Evaluates to its value when bound above, plain text when not.
    Reference,
    /// Anything else: prose the engine leaves alone.
    Text,
}

impl fmt::Display for LineKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            LineKind::Blank => "blank",
            LineKind::Comment => "comment",
            LineKind::Heading => "heading",
            LineKind::Expression => "expression",
            LineKind::Reference => "reference",
            LineKind::Text => "text",
        };
        f.write_str(s)
    }
}

/// One physical line of a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// One-based position in the sheet; blanks count, numbers never skip.
    pub number: usize,
    pub raw: String,
    pub kind: LineKind,
}

impl Line {
    pub fn new(number: usize, raw: impl Into<String>) -> Self {
        let raw = raw.into();
        let kind = classify(&raw);
        Line { number, raw, kind }
    }
}

/// Split a sheet into classified lines.
pub fn parse_sheet(text: &str) -> Vec<Line> {
    text.lines()
        .enumerate()
        .map(|(i, raw)| Line::new(i + 1, raw))
        .collect()
}

/// The structural index of a sheet: assignments and headings, in
/// document order with their one-based line numbers. Feeds the UI's
/// completion, go-to-definition, and outline features.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetIndex {
    /// `(line, name)` for every assignment line, top to bottom.
    pub assignments: Vec<(usize, String)>,
    /// `(line, title)` for every heading, top to bottom (the `#`s
    /// stripped from the title).
    pub headings: Vec<(usize, String)>,
}

pub fn index_sheet(text: &str) -> SheetIndex {
    let mut index = SheetIndex::default();
    for line in parse_sheet(text) {
        match line.kind {
            LineKind::Expression => {
                let t = line.raw.trim();
                // a function definition indexes like an assignment
                // (spec.md "Definition sheets": the outline lists every
                // bound name, and Ctrl+B jumps to any of them); the
                // parser decides the shape
                if let Ok(toks) = crate::tokens::tokenize(t)
                    && let Ok(crate::parser::Stmt::FnDef(name, ..)) = crate::parser::parse(&toks)
                {
                    index.assignments.push((line.number, name));
                    continue;
                }
                // the shared header rule decides the name; the
                // outline lists BOUND names, so digit-led pseudo-
                // assignments (`5 = 3` errors on its own line either
                // way) stay out of the index
                if let Some((name, _)) = crate::parser::split_assignment(t)
                    && name
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                {
                    // `total` and `answer` are keywords the parser
                    // rejects (AssignToKeyword), and `of` carries its
                    // own token that can never bind: none of the three
                    // ever index
                    if name != "total" && name != "answer" && name != "of" {
                        index.assignments.push((line.number, name));
                    }
                }
            }
            LineKind::Heading => {
                let title = line
                    .raw
                    .trim_start()
                    .trim_start_matches('#')
                    .trim()
                    .to_string();
                index.headings.push((line.number, title));
            }
            _ => {}
        }
    }
    index
}

/// Classification rules (spec.md, "Line kinds"):
///
/// - blank and comment shapes come first;
/// - 1-6 `#` then space/tab/end is a heading (`#tag` is not);
/// - a line is an Expression if it starts with a digit, `.digit`,
///   `$digit`, or `(`; or with `+`/`-` *glued* to more content
///   (`-5` is signed, `- 5` is a markdown bullet); or leads with the
///   keyword `total`; or is a variable statement (`name = ...`,
///   single `=`, not `==`); or leads with an identifier immediately
///   followed by `*`, `/`, `^`, or `(` (a reference line, `milk * 2`);
/// - a line that is exactly one identifier is a Reference: the sheet
///   asking what that name is worth (evaluated leniently, see
///   eval/);
/// - everything else is Text.
///
/// Leading whitespace is insignificant. Classification is shape-only:
/// an Expression line the parser rejects errors on its own line and
/// never affects its neighbours. Identifier-led lines keep `+`/`-`
/// for prose ("War and Peace - part 1" is a sentence): a missed
/// calculation beats a false error.
fn classify(raw: &str) -> LineKind {
    // both ends: a trailing space must not un-reference a bare name
    let t = raw.trim();
    if t.is_empty() {
        return LineKind::Blank;
    }
    if t.starts_with("//") {
        return LineKind::Comment;
    }
    if is_heading(t) {
        return LineKind::Heading;
    }
    if is_expression(t) {
        return LineKind::Expression;
    }
    if is_reference(t) {
        return LineKind::Reference;
    }
    LineKind::Text
}

fn is_heading(t: &str) -> bool {
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return false;
    }
    matches!(t[hashes..].chars().next(), None | Some(' ') | Some('\t'))
}

fn is_expression(t: &str) -> bool {
    let b = t.as_bytes();
    match b[0] {
        c if c.is_ascii_digit() => true,
        b'(' => true,
        b'.' | b'$' => b.get(1).is_some_and(|&c| c.is_ascii_digit()),
        b'+' | b'-' => b.get(1).is_some_and(|&c| !c.is_ascii_whitespace()),
        // a line reference (&N, digits glued to the &) is an expression
        b'&' => b.get(1).is_some_and(|&c| c.is_ascii_digit()),
        _ => is_word_expression(t),
    }
}

/// A line that is exactly one identifier (`groceries`, `answer`):
/// classified Reference, evaluated leniently (eval/). The keyword
/// `total` never reaches here; it is an Expression first.
fn is_reference(t: &str) -> bool {
    let mut chars = t.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Word-led lines: the keyword `total`, assignments, and reference
/// lines. A reference is an identifier immediately followed (spaces
/// allowed) by a multiplication-family operator or a group; `+`/`-`
/// and bare identifiers stay prose.
fn is_word_expression(t: &str) -> bool {
    if t == "total" || t.starts_with("total ") || t.starts_with("total\t") {
        return true;
    }
    if is_assignment(t) {
        return true;
    }
    let ident_end = t
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(t.len());
    if ident_end == 0 {
        return false;
    }
    matches!(
        t[ident_end..].trim_start().chars().next(),
        Some('*') | Some('/') | Some('^') | Some('(')
    )
}

fn is_assignment(t: &str) -> bool {
    // the shared header rule (parser.rs split_assignment): identifier
    // head, single `=`, `==` never counts
    crate::parser::split_assignment(t).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use LineKind as K;

    #[test]
    fn digit_led_pseudo_assignments_stay_out_of_the_index() {
        // `5 = 3` errors on its own line either way; the outline
        // must not list a digit-led name as a definition
        let idx = index_sheet("5 = 3\n2x = 5\nreal = 7\n");
        let names: Vec<&str> = idx.assignments.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(names, vec!["real"]);
    }

    #[test]
    fn classifies_lines() {
        let cases: &[(&str, LineKind)] = &[
            ("", K::Blank),
            ("   ", K::Blank),
            ("\t\t", K::Blank),
            ("// a note", K::Comment),
            ("  // indented note", K::Comment),
            ("# Title", K::Heading),
            ("###### deep", K::Heading),
            ("#", K::Heading),
            ("  ## indented heading", K::Heading),
            ("#\tTabbed", K::Heading),
            ("#tag", K::Text),
            ("####### seven hashes", K::Text),
            ("3 + 4", K::Expression),
            ("  12 * (2 + 1)", K::Expression),
            (".5 + 1", K::Expression),
            ("$5.60 * 3", K::Expression),
            ("(1 + 2) * 3", K::Expression),
            ("-5", K::Expression),
            ("+7", K::Expression),
            ("&1 + 1", K::Expression),
            ("&", K::Text),
            ("total", K::Expression),
            ("total * 2", K::Expression),
            ("rate = 12", K::Expression),
            ("  rate  =  12", K::Expression),
            ("_private = 1", K::Expression),
            ("milk * 2", K::Expression),
            ("milk / price", K::Expression),
            ("milk(2)", K::Expression),
            // `- ` and `+ ` with a space read as markdown bullets.
            ("- 5", K::Text),
            ("+ 7", K::Text),
            ("- buy milk", K::Text),
            // `==` is not assignment; prose stays prose.
            ("rate == 12", K::Text),
            ("a sentence = not an assignment", K::Text),
            ("$ rate", K::Text),
            // `+`/`-` after a name stays prose: a missed calculation
            // beats a false error cell.
            ("milk + 2", K::Text),
            ("War and Peace - part 1", K::Text),
            ("A note (important)", K::Text),
            ("Notes on the renovation", K::Text),
            // a bare identifier is the sheet asking what a name is
            ("groceries", K::Reference),
            ("answer", K::Reference),
            ("_x", K::Reference),
        ];

        let index = index_sheet("# Plan\nmilk = 3.50\n\n## Later\nx_1 = milk * 2\n");
        assert_eq!(
            index.assignments,
            vec![(2, "milk".to_string()), (5, "x_1".to_string())]
        );
        assert_eq!(
            index.headings,
            vec![(1, "Plan".to_string()), (4, "Later".to_string())]
        );
        for (raw, want) in cases {
            assert_eq!(Line::new(1, *raw).kind, *want, "line {raw:?}");
        }
    }

    #[test]
    fn sheet_lines_are_numbered_without_skipping_blanks() {
        let sheet = parse_sheet("milk = 3.50\n\nmilk * 2\n");
        let numbers: Vec<_> = sheet.iter().map(|l| l.number).collect();
        assert_eq!(numbers, vec![1, 2, 3]);
        let kinds: Vec<_> = sheet.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, vec![K::Expression, K::Blank, K::Expression]);
    }
}

#[cfg(test)]
mod index_tests {
    use super::index_sheet;

    #[test]
    fn function_definitions_index_beside_assignments() {
        let sheet = "milk = 3.50\nfact(n) = n * fact(n - 1)\nfact(0) = 1\n";
        let index = index_sheet(sheet);
        assert_eq!(
            index.assignments,
            vec![
                (1, "milk".to_string()),
                (2, "fact".to_string()),
                (3, "fact".to_string()),
            ]
        );
    }

    #[test]
    fn keywords_never_index() {
        // total/answer are rejected with AssignToKeyword and `of`
        // carries its own token: none of the three ever bind, so the
        // outline must not offer them
        let sheet = "total = 5\nanswer = 5\nof = 5\nmilk = 3.50\n";
        let index = index_sheet(sheet);
        assert_eq!(index.assignments, vec![(4, "milk".to_string())]);
    }
}
