//! The bridge between the engine and the UI: one answer cell per
//! expression line, formatted and classified, keyed by line number.
//! Deliberately GTK-free so it tests headlessly.

use std::collections::HashMap;

use quire_eval::Outcome;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerCell {
    pub text: String,
    pub is_error: bool,
    /// The error's token span in CHAR offsets within the line, for
    /// the in-sheet red underline. None for values and for errors
    /// without a token position.
    pub error_span: Option<(usize, usize)>,
}

#[derive(Default)]
pub struct Evaluation {
    pub cells: HashMap<u32, AnswerCell>,
    pub lines: Vec<quire_eval::LineOutcome>,
}

/// Per-line answer formats, cycled with Alt+Up/Down (Phase 7).
/// Keyed by line number; the choice travels with the line NUMBER,
/// so it shifts when the sheet's structure shifts (the stable
/// line-ids gate is the real fix).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineFormat {
    Standard,
    Fixed2,
    Hex,
    Bin,
}

/// The first integer an f64 cannot always hold exactly: 2^53. At it
/// and above, `fract() == 0.0` no longer certifies integer-ness
/// (values skip), so hex and bin fall back to the standard rendering.
const EXACT_F64_INTEGER_MAX: f64 = 9_007_199_254_740_992.0;

impl LineFormat {
    pub fn next(self) -> Self {
        match self {
            LineFormat::Standard => LineFormat::Fixed2,
            LineFormat::Fixed2 => LineFormat::Hex,
            LineFormat::Hex => LineFormat::Bin,
            LineFormat::Bin => LineFormat::Standard,
        }
    }

    pub fn previous(self) -> Self {
        match self {
            LineFormat::Standard => LineFormat::Bin,
            LineFormat::Fixed2 => LineFormat::Standard,
            LineFormat::Hex => LineFormat::Fixed2,
            LineFormat::Bin => LineFormat::Hex,
        }
    }
}

/// The error span as CHAR offsets within the line: token spans are
/// byte offsets, and TextIters count chars.
fn char_span(line_raw: &str, span: (usize, usize)) -> Option<(usize, usize)> {
    let clamp = |b: usize| line_raw.get(..b).map(|s| s.chars().count());
    Some((clamp(span.0)?, clamp(span.1)?))
}

/// Test-only convenience: the unformatted cells for a sheet. The
/// app's own paths go through `compute_with_formats_stats` (the
/// formats and the answer-decimals setting ride along there).
#[cfg(test)]
pub fn compute(sheet: &str) -> HashMap<u32, AnswerCell> {
    compute_with_formats(sheet, &Default::default(), None)
}

#[cfg(test)]
fn compute_with_formats(
    sheet: &str,
    formats: &HashMap<u32, LineFormat>,
    max_decimals: Option<u32>,
) -> HashMap<u32, AnswerCell> {
    compute_with_formats_stats(sheet, formats, max_decimals)
        .0
        .cells
}

/// Answer cells, raw outcomes, and stats from the same evaluation.
/// The region model uses the evaluated line kinds and the original
/// lines supply error spans.
pub fn compute_with_formats_stats(
    sheet: &str,
    formats: &HashMap<u32, LineFormat>,
    max_decimals: Option<u32>,
) -> (Evaluation, quire_eval::SheetStats) {
    let raw_lines: Vec<&str> = sheet.lines().collect();
    let (lines, stats) = quire_eval::evaluate_sheet_stats(sheet);
    // the region model reads the evaluation's own line kinds: one
    // pass, no second parse
    let mut region = 0usize;
    let mut region_of: HashMap<u32, usize> = HashMap::new();
    for line in &lines {
        if line.kind == quire_eval::LineKind::Heading {
            region += 1;
        }
        region_of.insert(line.number as u32, region);
    }
    let mut map: HashMap<u32, AnswerCell> = lines
        .iter()
        .filter_map(|line| {
            let format = formats.get(&(line.number as u32)).copied();
            let line_raw = raw_lines.get(line.number - 1).copied().unwrap_or("");
            let cell = match line.outcome.as_ref()? {
                Outcome::Value(v) => AnswerCell {
                    error_span: None,
                    text: match format {
                        None | Some(LineFormat::Standard) => match max_decimals {
                            Some(cap) => quire_eval::format_number_with(*v, cap),
                            None => quire_eval::format_number(*v),
                        },
                        Some(LineFormat::Fixed2) => format!("{v:.2}"),
                        // hex and bin are integer shapes within the
                        // exact f64 integer range; anything else
                        // (negative, fractional, or too large to cast
                        // faithfully) stays on the previous format
                        Some(LineFormat::Hex)
                            if *v >= 0.0 && v.fract() == 0.0 && *v < EXACT_F64_INTEGER_MAX =>
                        {
                            format!("{:#x}", *v as i64)
                        }
                        Some(LineFormat::Bin)
                            if *v >= 0.0 && v.fract() == 0.0 && *v < EXACT_F64_INTEGER_MAX =>
                        {
                            format!("{:#b}", *v as i64)
                        }
                        _ => quire_eval::format_number(*v),
                    },
                    is_error: false,
                },
                // unit-engine values render through the engine's own
                // display (spec.md "Unit expressions"); format cycling
                // does not apply to them
                Outcome::Quantity(v) => AnswerCell {
                    error_span: None,
                    text: quire_eval::render(v),
                    is_error: false,
                },
                Outcome::Failed(e) => AnswerCell {
                    text: e.kind.to_string(),
                    is_error: true,
                    error_span: char_span(line_raw, e.span),
                },
            };
            Some((line.number as u32, cell))
        })
        .collect();
    align_regions(&region_of, &mut map);
    (Evaluation { cells: map, lines }, stats)
}

/// The region model (spec.md "Results"): within each heading region,
/// scalar answers share a decimal-point column. Integer answers pad
/// on the right so their implied dot sits where the fractional
/// answers' dots are; the renderer's right alignment then lines every
/// dot in the region up. Only plain number texts pad - quantities,
/// errors, hex and bin keep their shapes.
fn align_regions(region_of: &HashMap<u32, usize>, cells: &mut HashMap<u32, AnswerCell>) {
    let mut max_frac: HashMap<usize, usize> = HashMap::new();
    for (num, cell) in cells.iter() {
        if cell.is_error {
            continue;
        }
        let Some(frac) = scalar_frac(&cell.text) else {
            continue;
        };
        if frac > 0 {
            let slot = max_frac.entry(region_of[num]).or_insert(0);
            if frac > *slot {
                *slot = frac;
            }
        }
    }
    for (num, cell) in cells.iter_mut() {
        if cell.is_error {
            continue;
        }
        let Some(frac) = scalar_frac(&cell.text) else {
            continue;
        };
        let Some(max) = max_frac.get(&region_of[num]) else {
            continue;
        };
        if *max == 0 {
            continue;
        }
        // an integer pads one extra column for its implied dot
        let pad = if frac == 0 { *max + 1 } else { *max - frac };
        if pad > 0 {
            cell.text.push_str(&" ".repeat(pad));
        }
    }
}

/// The fractional width of a plain number text (`1,270.50` -> 2), or
/// None for anything else (quantities, hex, bin, errors).
fn scalar_frac(text: &str) -> Option<usize> {
    let (int, frac) = match text.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (text, None),
    };
    if !int
        .strip_prefix('-')
        .unwrap_or(int)
        .chars()
        .all(|c| c.is_ascii_digit() || c == ',')
    {
        return None;
    }
    match frac {
        Some(f) if f.chars().all(|c| c.is_ascii_digit()) => Some(f.len()),
        Some(_) => None,
        None => Some(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_match_expression_lines_only() {
        let sheet = "milk = 3.50\n\nmilk * 2\n# head\noops = 1 / 0\n";
        let map = compute(sheet);
        assert_eq!(map.len(), 3);
        assert_eq!(map[&1].text, "3.5");
        assert!(!map[&1].is_error);
        // region alignment: the region's only decimal (3.5) gives the
        // integer a two-space pad (digit + implied dot column)
        assert_eq!(map[&3].text, "7  ");
        assert!(map[&5].is_error);
        assert_eq!(map[&5].text, "division by zero");
    }

    #[test]
    fn empty_sheet_has_no_cells() {
        assert!(compute("").is_empty());
    }

    #[test]
    fn regions_share_a_decimal_column() {
        let sheet = "# A\n120\n3.5\n\n## B\n7\n2.25\n5000 g\n";
        let map = compute(sheet);
        // region A: max frac is 1, so the integer pads two (digit +
        // implied dot column)
        assert_eq!(map[&2].text, "120  ");
        assert_eq!(map[&3].text, "3.5");
        // region B: max frac is 2
        assert_eq!(map[&6].text, "7   ");
        assert_eq!(map[&7].text, "2.25");
        // quantities keep the engine's shape
        assert_eq!(map[&8].text, "5000 g");
    }

    #[test]
    fn forward_ref_on_65_resolves_once_67_answers() {
        // the report that drove fixed-point evaluation: &67 on line
        // 65 used to stay blank forever under the single-pass engine
        let mut lines: Vec<String> = vec![String::new(); 64];
        lines.push("&67 * 2".to_string());
        lines.push(String::new());
        lines.push("21".to_string());
        let map = compute(&lines.join("\n"));
        assert_eq!(map.get(&65).map(|c| c.text.as_str()), Some("42"));
        assert_eq!(map.get(&67).map(|c| c.text.as_str()), Some("21"));
    }

    #[test]
    fn integer_only_regions_do_not_pad() {
        let map = compute_with_formats("10\n20\n", &Default::default(), None);
        assert_eq!(map[&1].text, "10");
        assert_eq!(map[&2].text, "20");
    }

    #[test]
    fn decimal_caps_round_the_standard_rendering() {
        let sheet = "pct = 3540 / 8540 * 100\nfine = 1 / 3\n";
        let cells = compute_with_formats(sheet, &Default::default(), Some(2));
        assert_eq!(cells[&1].text, "41.45");
        // the lossy guard: a zero-decimal cap cannot zero out 1/3
        let cells = compute_with_formats(sheet, &Default::default(), Some(0));
        assert_eq!(cells[&2].text, "0.333333333333");
    }

    #[test]
    fn format_cycling_covers_the_shapes() {
        let sheet = "whole = 8540\npct = 40 * whole / 100\nneg = -3\n";
        // standard
        let formats = Default::default();
        let cells = compute_with_formats(sheet, &formats, None);
        assert_eq!(cells[&2].text, "3,416");
        // fixed two decimals: the portfolio allocation case
        let mut formats = HashMap::new();
        formats.insert(2, LineFormat::Fixed2);
        let cells = compute_with_formats(sheet, &formats, None);
        assert_eq!(cells[&2].text, "3416.00");
        // hex and bin apply to non-negative integers
        formats.insert(1, LineFormat::Hex);
        formats.insert(2, LineFormat::Bin);
        let cells = compute_with_formats(sheet, &formats, None);
        assert_eq!(cells[&1].text, "0x215c");
        assert_eq!(cells[&2].text, "0b110101011000");
        // negatives keep their previous format when hex/bin cannot apply
        formats.insert(3, LineFormat::Hex);
        let cells = compute_with_formats(sheet, &formats, None);
        assert_eq!(cells[&3].text, "-3");
        // the cycle order is Standard -> Fixed2 -> Hex -> Bin
        assert_eq!(LineFormat::Standard.next(), LineFormat::Fixed2);
        assert_eq!(LineFormat::Fixed2.next(), LineFormat::Hex);
        assert_eq!(LineFormat::Hex.next(), LineFormat::Bin);
        assert_eq!(LineFormat::Bin.next(), LineFormat::Standard);
        assert_eq!(LineFormat::Standard.previous(), LineFormat::Bin);
    }

    #[test]
    fn stats_share_the_display_evaluation() {
        // the debug surface reports the same evaluation that built
        // the cells: identical cells, and the stats describe the
        // sheet (one pass here, no cap)
        let sheet = "1 + 1\n# H\n2 * 2\n";
        let (evaluation, stats) = compute_with_formats_stats(sheet, &Default::default(), None);
        let cells = evaluation.cells;
        assert_eq!(evaluation.lines[0].outcome, Some(Outcome::Value(2.0)));
        // the cells are the formatted values the renderer would show
        assert_eq!(cells[&1].text, "2");
        assert_eq!(cells[&3].text, "4");
        assert_eq!(stats.lines, 3);
        assert_eq!(stats.passes, 1);
        assert!(!stats.capped);
    }

    #[test]
    fn hex_bin_fall_back_past_exact_integer_range() {
        // 1e20 used to saturate the `v as i64` cast to i64::MAX and
        // read 0x7fffffffffffffff; it falls back to standard now
        let sheet = "big = 10^20\nlast = 9007199254740991\n";
        let mut formats = HashMap::new();
        formats.insert(1, LineFormat::Hex);
        formats.insert(2, LineFormat::Bin);
        let cells = compute_with_formats(sheet, &formats, None);
        assert_eq!(cells[&1].text, "100,000,000,000,000,000,000");
        // 2^53 - 1 is the last exactly-hexable count
        assert_eq!(
            cells[&2].text,
            "0b11111111111111111111111111111111111111111111111111111"
        );
    }
}
