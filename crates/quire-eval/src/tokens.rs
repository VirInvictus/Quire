//! Tokenizer: one line of a sheet into spans-carrying tokens.
//!
//! A `//` starts a comment that runs to the end of the line, so the
//! tokenizer simply stops there; line-leading comments were already
//! classified as Comment lines before this ever runs.

use crate::error::{ErrKind, QuireError, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Num(f64),
    Ident(String),
    Total,
    Answer,
    Of,
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    LParen,
    RParen,
    Equals,
    /// Argument separator in a call (`f(a, b)`).
    Comma,
    /// `&N`: a reference to sheet line N's result (spec.md "Line
    /// references"). Lines above only.
    LineRef(u32),
    /// `@name` trailing an expression line (spec.md "Tags").
    Tag(String),
    /// `@YYYY-MM-DD` trailing an assignment (spec.md "Dated
    /// snapshots"); documentation metadata, never an expression part.
    DateStamp(String),
    /// The unit engine's conversion arrow, `->` (spec.md "Unit
    /// expressions"). No scalar grammar uses it: a line carrying it
    /// fails the scalar parse and routes to the bridge, which reads
    /// the raw text.
    Arrow,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// `YYYY-MM-DD` with one- or two-digit month and day. The one
/// shared shape check for dated snapshots: the tokenizer's `@` stamp
/// (spec.md "Dated snapshots") and the tag splitter's stamp form
/// (spec.md "Tags") both validate through this.
pub(crate) fn is_date_shape(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 3
        && (1..=4).contains(&parts[0].len())
        && parts[1].len() <= 2
        && parts[2].len() <= 2
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
}

pub fn tokenize(src: &str) -> Result<Vec<Token>, QuireError> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' | b'\r' => i += 1,
            b'/' if b.get(i + 1) == Some(&b'/') => break,
            b'/' => {
                out.push(Token {
                    tok: Tok::Slash,
                    span: (i, i + 1),
                });
                i += 1;
            }
            // `0x`/`0b` prefixes: a hex or binary literal when digits
            // follow, a malformed-number error when a digit-shaped
            // run follows that the base cannot read, and a plain `0`
            // operand otherwise (`0 bytes`, `0 + 1` keep working)
            c if c == b'0' && matches!(b.get(i + 1), Some(b'x') | Some(b'b')) => {
                let start = i;
                let hex = matches!(b.get(i + 1), Some(b'x'));
                let base = if hex { 16 } else { 2 };
                i += 2;
                let digits_start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                let bad = || QuireError::new((start, i), ErrKind::BadNumber);
                let digits = &src[digits_start..i];
                // the decimal separator rule is shared (spec.md
                // "Numbers"): edges (`0x1_`) and runs (`0x__1`) are
                // malformed, matching numbat's own refusal, so both
                // engine paths fail identically
                if digits.starts_with('_') || digits.ends_with('_') || digits.contains("__") {
                    return Err(bad());
                }
                let digits = digits.replace('_', "");
                // no digits at all (`0x`, `0b` alone) is malformed;
                // a letter after `0b` (`0banana`) reads as a literal
                // attempt and fails honestly rather than demoting to
                // a bare `0` plus an unknown name
                if digits.is_empty() || !digits.chars().all(|d| d.is_digit(base)) {
                    return Err(bad());
                }
                let v = u64::from_str_radix(&digits, base).map_err(|_| bad())? as f64;
                if !v.is_finite() {
                    return Err(bad());
                }
                out.push(Token {
                    tok: Tok::Num(v),
                    span: (start, i),
                });
            }
            c if c.is_ascii_digit()
                || (c == b'.' && b.get(i + 1).is_some_and(|&d| d.is_ascii_digit())) =>
            {
                let start = i;
                let mut dots = 0;
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' || b[i] == b'_') {
                    if b[i] == b'.' {
                        dots += 1;
                    }
                    i += 1;
                }
                // Keep an exponent-shaped suffix with the number so
                // the prose and unit paths cannot reinterpret it.
                if matches!(b.get(i), Some(b'e' | b'E')) {
                    let mut exponent_start = i + 1;
                    if matches!(b.get(exponent_start), Some(b'+' | b'-')) {
                        exponent_start += 1;
                    }
                    let digits = b[exponent_start..]
                        .iter()
                        .take_while(|byte| byte.is_ascii_digit())
                        .count();
                    if digits != 0 {
                        return Err(QuireError::new(
                            (start, exponent_start + digits),
                            ErrKind::BadNumber,
                        ));
                    }
                }
                let text = &src[start..i];
                let bad = || QuireError::new((start, i), ErrKind::BadNumber);
                if dots > 1 || text.ends_with('.') {
                    return Err(bad());
                }
                // underscore separators live BETWEEN digits: edges
                // (`1_`), runs (`1__2`), and dot-adjacency (`1._5`,
                // `1_.5`) are malformed
                if text.contains('_')
                    && (text.starts_with('_')
                        || text.ends_with('_')
                        || text.contains("__")
                        || text.contains("_.")
                        || text.contains("._"))
                {
                    return Err(bad());
                }
                let v: f64 = text.replace('_', "").parse().map_err(|_| bad())?;
                if !v.is_finite() {
                    return Err(bad());
                }
                out.push(Token {
                    tok: Tok::Num(v),
                    span: (start, i),
                });
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                let tok = match &src[start..i] {
                    "total" => Tok::Total,
                    "answer" => Tok::Answer,
                    "of" => Tok::Of,
                    w => Tok::Ident(w.to_string()),
                };
                out.push(Token {
                    tok,
                    span: (start, i),
                });
            }
            b'+' => push(&mut out, &mut i, Tok::Plus),
            // `$` glued before a digit is decoration (spec.md
            // "Recurring amounts"): classification has accepted
            // `$`-led lines since Phase 0, and the tokenizer skips
            // the byte. A `$` anywhere else is a bad character.
            b'$' if b.get(i + 1).is_some_and(|&c| c.is_ascii_digit()) => i += 1,
            b'-' if b.get(i + 1) == Some(&b'>') => {
                // a two-byte token: push() is single-byte only, and
                // routing the arrow through it advanced the cursor
                // three bytes for two and recorded a one-byte span -
                // corrupting the identifier after an unspaced
                // `->EUR` and panicking on a multi-byte `->€`
                out.push(Token {
                    tok: Tok::Arrow,
                    span: (i, i + 2),
                });
                i += 2;
            }
            b'-' => push(&mut out, &mut i, Tok::Minus),
            b'*' => push(&mut out, &mut i, Tok::Star),
            b'^' => push(&mut out, &mut i, Tok::Caret),
            b'%' => push(&mut out, &mut i, Tok::Percent),
            b'&' => {
                let start = i;
                i += 1;
                let digits = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if i == digits {
                    let ch = src[start..].chars().next().unwrap();
                    return Err(QuireError::new(
                        (start, start + ch.len_utf8()),
                        ErrKind::BadChar(ch),
                    ));
                }
                let n: u32 = src[digits..i]
                    .parse()
                    .map_err(|_| QuireError::new((start, i), ErrKind::BadNumber))?;
                out.push(Token {
                    tok: Tok::LineRef(n),
                    span: (start, i),
                });
            }
            b',' => push(&mut out, &mut i, Tok::Comma),
            b'(' => push(&mut out, &mut i, Tok::LParen),
            b')' => push(&mut out, &mut i, Tok::RParen),
            b'=' => push(&mut out, &mut i, Tok::Equals),
            b'@' => {
                let start = i;
                i += 1;
                // a digit after the @ begins a date stamp (spec.md
                // "Dated snapshots"); an identifier begins a tag.
                if b.get(i).is_some_and(|c| c.is_ascii_digit()) {
                    let ds = i;
                    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'-') {
                        i += 1;
                    }
                    let text = &src[ds..i];
                    if !is_date_shape(text) {
                        return Err(QuireError::new((start, start + 1), ErrKind::BadChar('@')));
                    }
                    out.push(Token {
                        tok: Tok::DateStamp(text.to_string()),
                        span: (start, i),
                    });
                    continue;
                }
                let name_start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                if i == name_start
                    || !src[name_start..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                {
                    let ch = src[start..].chars().next().unwrap();
                    return Err(QuireError::new(
                        (start, start + ch.len_utf8()),
                        ErrKind::BadChar(ch),
                    ));
                }
                out.push(Token {
                    tok: Tok::Tag(src[name_start..i].to_string()),
                    span: (start, i),
                });
            }
            _ => {
                let ch = src[i..].chars().next().unwrap();
                let kind = ErrKind::BadChar(ch);
                return Err(QuireError::new((i, i + ch.len_utf8()), kind));
            }
        }
    }
    Ok(out)
}

fn push(out: &mut Vec<Token>, i: &mut usize, tok: Tok) {
    out.push(Token {
        tok,
        span: (*i, *i + 1),
    });
    *i += 1;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrKind;

    #[test]
    fn arrow_is_one_two_byte_token() {
        let out = tokenize("a -> b").expect("tokenizes");
        assert_eq!(out[1].tok, Tok::Arrow);
        assert_eq!(out[1].span, (2, 4));
        assert_eq!(out[2].tok, Tok::Ident("b".into()));
        assert_eq!(out[2].span, (5, 6));
    }

    #[test]
    fn unspaced_arrow_keeps_the_next_identifier() {
        // the cursor must land exactly after `>`: routing the arrow
        // through the single-byte push() advanced one byte further
        // and read `UR` out of `EUR`
        assert_eq!(
            tokenize("2 ->EUR")
                .expect("tokenizes")
                .into_iter()
                .map(|t| t.tok)
                .collect::<Vec<_>>(),
            vec![Tok::Num(2.0), Tok::Arrow, Tok::Ident("EUR".into())]
        );
    }

    #[test]
    fn arrow_before_multibyte_text_is_a_clean_error() {
        // `->€`: the old three-byte advance landed mid-character and
        // panicked on the char-boundary read; a bad character is the
        // honest, contained error
        let err = tokenize("50 USD ->€").expect_err("€ is a bad character");
        assert_eq!(err.kind, ErrKind::BadChar('€'));
    }

    #[test]
    fn underscore_separators_live_between_digits() {
        let toks = tokenize("420_000 + 1_000.25").expect("tokenizes");
        assert_eq!(toks[0].tok, Tok::Num(420_000.0));
        assert_eq!(toks[0].span, (0, 7));
        assert_eq!(toks[2].tok, Tok::Num(1_000.25));
        // malformed shapes fail cleanly with BadNumber
        for src in ["1_", "1__2", "1._5", "1_.5", "_5"] {
            // `_5` is an identifier (leading `_` names bind); the
            // number scanner never starts on `_`
            if src == "_5" {
                let toks = tokenize(src).expect("identifier");
                assert_eq!(toks[0].tok, Tok::Ident("_5".into()));
                continue;
            }
            let err = tokenize(src).expect_err(src);
            assert_eq!(err.kind, ErrKind::BadNumber, "{src}");
        }
    }

    #[test]
    fn hex_and_binary_literals_parse() {
        let toks = tokenize("0x215c + 0b1010").expect("tokenizes");
        assert_eq!(toks[0].tok, Tok::Num(8_540.0));
        assert_eq!(toks[0].span, (0, 6));
        assert_eq!(toks[2].tok, Tok::Num(10.0));
        // hex digits include e: the exponent check cannot eat them
        let toks = tokenize("0x1e3").expect("tokenizes");
        assert_eq!(toks[0].tok, Tok::Num(483.0));
        // separators ride inside the digits
        let toks = tokenize("0xFF_00").expect("tokenizes");
        assert_eq!(toks[0].tok, Tok::Num(65_280.0));
    }

    #[test]
    fn malformed_bases_fail_and_plain_zero_keeps_working() {
        // `0x` and `0b` alone, and `0b2` (a digit the base cannot
        // read), fail cleanly
        for src in ["0x", "0b", "0b2", "0banana"] {
            let err = tokenize(src).expect_err(src);
            assert_eq!(err.kind, ErrKind::BadNumber, "{src}");
        }
        // a space separates `0` from a unit-shaped word
        let toks = tokenize("0 bytes").expect("tokenizes");
        assert_eq!(toks[0].tok, Tok::Num(0.0));
        assert_eq!(toks[1].tok, Tok::Ident("bytes".into()));
        // `1e3` stays refused (scientific notation) with separators
        let err = tokenize("1_000e3").expect_err("exponent-shaped");
        assert_eq!(err.kind, ErrKind::BadNumber);
        // the number-side reading of the glue: `2_x` was implicit
        // multiplication before the feature (Num(2), Ident(_x)) and
        // is now a malformed separator edge - pinned deliberately
        let err = tokenize("2_x").expect_err("separator edge");
        assert_eq!(err.kind, ErrKind::BadNumber);
        // capital forms are not literals (spec names lowercase; a
        // `0X`-glued line reads as before: 0 plus an unknown name)
        let toks = tokenize("0X1F").expect("tokenizes");
        assert_eq!(toks[0].tok, Tok::Num(0.0));
        assert_eq!(toks[1].tok, Tok::Ident("X1F".into()));
    }
}
