//! Result formatting per spec.md: integer parts grouped in threes
//! with `,`; up to 12 significant digits; trailing zeros trimmed;
//! whole results print without a decimal part.

/// Format with exactly `max_decimals` decimal places (the app's
/// answer-decimals setting): the value rounds to that many places
/// and the rendering PADS to all of them - `14.5` at two places
/// reads `14.50`, `7` reads `7.00`. A value the setting would zero
/// out keeps the 12-significant rendering instead (the guard
/// against lossy display: `1/3` with a zero-decimal setting must
/// not read as zero).
pub fn format_number_with(x: f64, max_decimals: u32) -> String {
    // a non-finite value keeps the plain rendering (see
    // format_number); the rounding path would print "inf" through
    // the grouping helper as text
    if !x.is_finite() {
        return format_number(x);
    }
    // one clamp, used for both the scale and the padding: a setting
    // above 12 would pad the display with places the scale never kept
    let decimals = max_decimals.min(12);
    let scale = 10f64.powi(decimals as i32);
    // every f64 at or above 2^53 is an exact integer with no
    // fractional part to round away, and anything large enough to
    // overflow `x * scale` sits far above that line: 1e307 * 100 is
    // inf, and an inf rounded value printed "inf" as the answer
    let rounded = if x.abs() >= (1u64 << 53) as f64 {
        x
    } else {
        (x * scale).round() / scale
    };
    if x != 0.0 && rounded == 0.0 {
        return format_number(x);
    }
    let body = format!("{:.*}", decimals as usize, rounded.abs());
    let (int_part, frac_part) = match body.split_once('.') {
        Some((int_part, frac_part)) => (int_part, Some(frac_part)),
        None => (body.as_str(), None),
    };
    let out = match frac_part {
        Some(frac) => format!("{}.{frac}", group(int_part)),
        None => group(int_part),
    };
    if rounded < 0.0 {
        format!("-{out}")
    } else {
        out
    }
}

/// Format a finite value for an answer cell.
pub fn format_number(x: f64) -> String {
    // a non-finite value renders plainly and returns: the e-notation
    // parse below would panic (`"inf".split_once('e')` is None) - the
    // engine fails overflowing totals on its own now (OutOfRange),
    // and this is the defense in depth for anything that slips through
    if !x.is_finite() {
        return x.to_string();
    }
    if x == 0.0 {
        // catches -0.0 too: negative zero is not a useful answer
        return "0".to_string();
    }
    let neg = x < 0.0;
    // `{:.11e}` gives one leading digit plus 11 fraction digits:
    // exactly 12 significant, already rounded, carry into the exponent
    // included.
    let sci = format!("{:.11e}", x.abs());
    let (mantissa, exp) = sci.split_once('e').expect("e-notation always present");
    let exp: i32 = exp.parse().expect("exponent is an integer");
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    debug_assert_eq!(digits.len(), 12);

    let body = if exp >= 0 {
        let int_end = (exp as usize + 1).min(digits.len());
        let mut int_part: String = digits[..int_end].to_string();
        int_part.push_str(&"0".repeat(exp as usize + 1 - int_end));
        let frac = digits[int_end..].trim_end_matches('0');
        if frac.is_empty() {
            group(&int_part)
        } else {
            format!("{}.{}", group(&int_part), frac)
        }
    } else {
        let zeros = (-exp - 1) as usize;
        let frac_full = format!("{}{digits}", "0".repeat(zeros));
        let frac = frac_full.trim_end_matches('0');
        if frac.is_empty() {
            "0".to_string()
        } else {
            format!("0.{frac}")
        }
    };
    if neg { format!("-{body}") } else { body }
}

/// Insert `,` every three digits counting from the right.
fn group(int_part: &str) -> String {
    let bytes = int_part.as_bytes();
    let mut out = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{format_number as f, format_number_with as fw, group};

    #[test]
    fn formats_whole_and_grouped() {
        assert_eq!(f(0.0), "0");
        assert_eq!(f(-0.0), "0");
        assert_eq!(f(4.0), "4");
        assert_eq!(f(100.0), "100");
        assert_eq!(f(1234567.89), "1,234,567.89");
        assert_eq!(f(1e12), "1,000,000,000,000");
        assert_eq!(f(-42.5), "-42.5");
    }

    #[test]
    fn caps_twelve_significant_digits() {
        // hides float noise: 0.1 + 0.2 is 0.30000000000000004
        assert_eq!(f(0.1 + 0.2), "0.3");
        assert_eq!(f(1.0 / 3.0), "0.333333333333");
        assert_eq!(f(2.0 / 3.0), "0.666666666667");
    }

    #[test]
    fn handles_small_and_huge() {
        assert_eq!(f(0.001), "0.001");
        assert_eq!(f(1e-7), "0.0000001");
        assert_eq!(f(1e13), "10,000,000,000,000");
    }

    #[test]
    fn non_finite_renders_plainly() {
        // the e-notation parse below would panic on these; the guard
        // returns the plain rendering (the engine fails overflowing
        // totals as OutOfRange before this ever runs - this is the
        // defense in depth)
        assert_eq!(f(f64::INFINITY), "inf");
        assert_eq!(f(f64::NEG_INFINITY), "-inf");
        assert_eq!(f(f64::NAN), "NaN");
    }

    #[test]
    fn trims_trailing_zeros() {
        assert_eq!(f(3.50), "3.5");
        assert_eq!(f(7.00), "7");
        assert_eq!(f(1.2300), "1.23");
    }

    #[test]
    fn decimal_places_round_pad_and_stay_grouped() {
        // Brandon's rule: set to 2, and 14.5 reads 14.50
        assert_eq!(fw(14.5, 2), "14.50");
        assert_eq!(fw(7.0, 2), "7.00");
        assert_eq!(fw(41.4519906323, 2), "41.45");
        assert_eq!(fw(8540.0 / 40.0, 2), "213.50");
        assert_eq!(fw(1234567.891, 2), "1,234,567.89");
        assert_eq!(fw(-14.5, 2), "-14.50");
        // zero places: integers only
        assert_eq!(fw(14.5, 0), "15");
        // the lossy guard: a setting that would zero the value out
        // keeps the full rendering
        assert_eq!(fw(1.0 / 3.0, 0), "0.333333333333");
    }

    #[test]
    fn large_finite_values_never_read_inf() {
        // the rounding multiply used to overflow here: 1e307 * 100 is
        // inf, and the answer cell read "inf" for a finite value. The
        // value past 2^53 is an exact integer: the rendering is the
        // f64's own digits (1e307 stores 999..848, not a clean 10^307)
        // plus the padded decimals
        let raw = format!("{:.2}", 1e307_f64);
        let (int_part, frac) = raw.split_once('.').expect("two-decimal body");
        assert_eq!(fw(1e307, 2), format!("{}.{frac}", group(int_part)));
        assert_eq!(fw(-1e307, 2), format!("-{}.{frac}", group(int_part)));
        // a cleanly representable exact integer renders as itself
        assert_eq!(fw(18014398509481984.0, 2), "18,014,398,509,481,984.00");
    }

    #[test]
    fn decimal_clamp_is_consistent() {
        // the scale clamped to 12 places but the padding followed the
        // raw setting; both follow one clamp now
        assert_eq!(fw(1.5, 100), "1.500000000000");
    }
}
