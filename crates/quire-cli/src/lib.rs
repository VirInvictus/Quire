//! The `quire-cli` binary's rendering: a sheet plus its answers
//! column as plain text or JSON, for terminals and agents. Pure
//! functions over the engine; the binary is the thin part.

use quire_eval::{LineOutcome, Outcome, SheetStats, evaluate_sheet, evaluate_sheet_stats};

/// Render a sheet and report its fixed-point statistics.
pub fn render_with_stats(sheet: &str, json: bool) -> (String, SheetStats) {
    render_with(sheet, json, evaluate_sheet_stats)
}

fn render_with(
    sheet: &str,
    json: bool,
    evaluate: impl FnOnce(&str) -> (Vec<LineOutcome>, SheetStats),
) -> (String, SheetStats) {
    let (outcomes, stats) = evaluate(sheet);
    let out = if json {
        format_json(sheet, &outcomes)
    } else {
        format_column(sheet, &outcomes)
    };
    (out, stats)
}

/// The whole sheet with its answers column as text: raw lines padded
/// to the widest line, the rendered answer two spaces right of it.
/// Lines without answers (prose, headings, blanks) print alone, so
/// the output round-trips the sheet's shape.
pub fn render_column(sheet: &str) -> String {
    format_column(sheet, &evaluate_sheet(sheet))
}

fn format_column(sheet: &str, outcomes: &[LineOutcome]) -> String {
    let raws: Vec<&str> = sheet.lines().collect();
    let width = raws.iter().map(|r| r.chars().count()).max().unwrap_or(0);
    let mut out = String::new();
    for (line, raw) in outcomes.iter().zip(&raws) {
        match line.outcome.as_ref().map(|o| o.render()) {
            Some(answer) => {
                out.push_str(&format!("{:<width$}  {}\n", raw, answer, width = width));
            }
            None => {
                out.push_str(raw);
                out.push('\n');
            }
        }
    }
    out
}

/// The same evaluation as JSON: one object per line with `n`, `raw`,
/// and `answer` (omitted when the line has no result). Hand-rolled
/// escaping keeps the crate stdlib-only.
pub fn render_json(sheet: &str) -> String {
    format_json(sheet, &evaluate_sheet(sheet))
}

fn format_json(sheet: &str, outcomes: &[LineOutcome]) -> String {
    let raws: Vec<&str> = sheet.lines().collect();
    let mut out = String::from("{\"lines\":[");
    for (i, line) in outcomes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let raw = raws.get(i).copied().unwrap_or("");
        out.push_str(&format!(
            "{{\"n\":{},\"raw\":\"{}\"",
            line.number,
            escaped(raw)
        ));
        if let Some(o) = &line.outcome {
            out.push_str(&format!(",\"answer\":\"{}\"", escaped(&o.render())));
            // agents and scripts must not string-match error text to
            // detect failures: the discriminator rides the object
            if matches!(o, Outcome::Failed(_)) {
                out.push_str(",\"error\":true");
            }
        }
        out.push('}');
    }
    out.push_str("]}\n");
    out
}

fn escaped(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // RFC 8259 section 7: a control character escapes as
            // exactly \uXXXX, four hex digits - the Rust-style
            // \u{...} is not JSON and every standard parser rejects
            // the output
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "milk = 3.50\nmilk * 2\n\njust words\n";

    #[test]
    fn stats_evaluate_the_sheet_once_in_each_output_mode() {
        for json in [false, true] {
            let mut calls = 0;
            let (_, stats) = render_with("&2 + 1\n5\n", json, |sheet| {
                calls += 1;
                evaluate_sheet_stats(sheet)
            });
            assert_eq!(calls, 1, "json={json}");
            assert_eq!(stats.passes, 3);
        }
    }

    #[test]
    fn column_preserves_the_sheet_shape() {
        let out = render_column(SHEET);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 4);
        // prose lines print alone; math lines get the answer column
        assert!(lines[0].starts_with("milk = 3.50"));
        assert!(lines[0].ends_with("3.5"));
        assert!(lines[2].is_empty());
        assert!(lines[3].starts_with("just words"));
        assert!(!lines[3].contains("=>"));
    }

    #[test]
    fn json_rounds_the_same_cells() {
        let out = render_json(SHEET);
        assert!(
            out.contains("\"raw\":\"milk = 3.50\",\"answer\":\"3.5\""),
            "{out}"
        );
        assert!(out.contains("\"raw\":\"just words\"}"), "{out}");
        assert!(!out.contains("\\u"), "{out}");
    }

    #[test]
    fn json_reports_non_finite_bridge_results_as_line_errors() {
        let out = render_json("7\nx = exp(1000)\nanswer\ntotal");
        assert_eq!(
            out,
            concat!(
                "{\"lines\":[{\"n\":1,\"raw\":\"7\",\"answer\":\"7\"},",
                "{\"n\":2,\"raw\":\"x = exp(1000)\",\"answer\":\"result out of range\",\"error\":true},",
                "{\"n\":3,\"raw\":\"answer\",\"answer\":\"7\"},",
                "{\"n\":4,\"raw\":\"total\",\"answer\":\"14\"}]}\n"
            )
        );
    }

    #[test]
    fn json_flags_failed_lines_and_leaves_values_untouched() {
        let out = render_json("1 / 0\n2 + 2\n");
        assert!(
            out.contains("\"raw\":\"1 / 0\",\"answer\":\"division by zero\",\"error\":true"),
            "{out}"
        );
        assert!(
            out.contains("\"raw\":\"2 + 2\",\"answer\":\"4\"}"),
            "{out}: value lines carry no error flag"
        );
    }

    #[test]
    fn json_escapes_quotes_and_control_characters() {
        let out = render_json("note: said \"hello\"\n");
        assert!(out.contains("said \\\"hello\\\""), "{out}");
    }

    #[test]
    fn json_escapes_control_characters_as_json() {
        // RFC 8259 section 7: exactly \\uXXXX, four hex digits - the
        // Rust-style \\u{...} made every standard parser reject the
        // output
        let out = render_json("a\u{1}b = 5\n");
        assert!(out.contains("\\u0001"), "{out}");
        assert!(!out.contains("\\u{"), "{out}");
        // the short forms stay short-form
        let out = render_json("a\tb = 5\n");
        assert!(out.contains("\\t"), "{out}");
    }
}
