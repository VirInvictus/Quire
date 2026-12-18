//! Pure cursor-text helpers: the offset and prefix decisions behind
//! the editor's Ctrl+B, Tab, and Ctrl+click handlers, GTK-free so
//! they test headlessly (the architectural pattern of `refs.rs` and
//! `lists.rs`). The handlers map the results onto `TextIter`s; all
//! identifier rules here match `quire-eval`'s own
//! (`[A-Za-z_][A-Za-z0-9_]*`), and identifier characters are ASCII,
//! so byte scans are exactly char scans.

/// The identifier under (or ending at) the cursor, as a slice of the
/// line. A word char at the column starts the scan; a word char just
/// before it (the cursor sitting at a word's end) does too. Boundary
/// conditions are plain slice scans - no iterator loops to hang on.
pub fn word_at_char_offset(line: &str, char_col: usize) -> Option<&str> {
    let is_word_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    // the byte offset of the char column (past the line's end for a
    // column beyond it)
    let mut byte_col = line.len();
    for (seen, (i, c)) in line.char_indices().enumerate() {
        if seen == char_col {
            byte_col = i;
            break;
        }
        byte_col = i + c.len_utf8();
    }
    let bytes = line.as_bytes();
    let at = byte_col < bytes.len() && is_word_byte(bytes[byte_col]);
    let before = byte_col > 0 && is_word_byte(bytes[byte_col - 1]);
    if !at && !before {
        return None;
    }
    let mut start = byte_col;
    while start > 0 && is_word_byte(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = byte_col;
    while end < bytes.len() && is_word_byte(bytes[end]) {
        end += 1;
    }
    let word = &line[start..end];
    (!word.is_empty()).then_some(word)
}

/// The identifier immediately before the cursor (the text up to it),
/// as a slice: the contiguous trailing run of identifier characters,
/// provided it starts with a letter or underscore. A bare number
/// (`5`, the `2pi` run) never completes, and whitespace immediately
/// before the cursor means no prefix - trailing spaces are the
/// cursor's position, not part of the word.
pub fn completion_prefix_before(before_cursor: &str) -> Option<&str> {
    let run_len = before_cursor
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .count();
    if run_len == 0 {
        return None;
    }
    let skip = before_cursor.chars().count() - run_len;
    // run_len >= 1 pins skip inside the char count, so the byte index
    // always resolves
    let byte_start = before_cursor
        .char_indices()
        .nth(skip)
        .map(|(i, _)| i)
        .expect("run_len pins skip inside the char count");
    let run = &before_cursor[byte_start..];
    match run.chars().next() {
        Some(c) if c.is_ascii_digit() => None,
        Some(_) => Some(run),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{completion_prefix_before as prefix, word_at_char_offset as word_at};

    #[test]
    fn word_extraction_covers_cursor_positions() {
        // the sheet's first word at col 0 (the old infinite-loop
        // case): terminates, and the word is found
        assert_eq!(word_at("milk = 3.50", 0), Some("milk"));
        assert_eq!(word_at("milk = 3.50", 2), Some("milk"));
        // start, middle, and end of a word
        assert_eq!(word_at("milk * 2", 0), Some("milk"));
        assert_eq!(word_at("milk * 2", 1), Some("milk"));
        assert_eq!(word_at("milk * 2", 3), Some("milk"));
        // immediately after (`milk|`) still finds the word; a word
        // boundary does not
        assert_eq!(word_at("milk * 2", 4), Some("milk"));
        assert_eq!(word_at("milk * 2", 5), None);
        // operator-bounded
        assert_eq!(word_at("2*milk+1", 3), Some("milk"));
        // non-word positions answer nothing; the column right after
        // the digit `2` is that word's end case
        assert_eq!(word_at("2 * milk", 1), Some("2"));
        assert_eq!(word_at("2 * milk", 2), None);
        assert_eq!(word_at("", 0), None);
        // a column at or past the line's end is the word-end case
        assert_eq!(word_at("x = milk", 8), Some("milk"));
        assert_eq!(word_at("x = milk", 9), Some("milk"));
        // multi-byte characters before the word do not shift it
        assert_eq!(word_at("µ = milk", 4), Some("milk"));
    }

    #[test]
    fn completion_prefix_follows_the_cursor_word() {
        // mid-line shapes that the old line-scan rule rejected
        assert_eq!(prefix("5 kil"), Some("kil"));
        assert_eq!(prefix("x = groc"), Some("groc"));
        assert_eq!(prefix("(groc"), Some("groc"));
        assert_eq!(prefix("  groc"), Some("groc"));
        assert_eq!(prefix("2*groc"), Some("groc"));
        // column 0 unchanged
        assert_eq!(prefix("groc"), Some("groc"));
        assert_eq!(prefix("_private"), Some("_private"));
        // trailing spaces precede the cursor: no completion, and no
        // corruption from trimming
        assert_eq!(prefix("groc  "), None);
        // a bare number never completes
        assert_eq!(prefix("5"), None);
        // a digit-led alphanumeric run is implicit multiplication, not
        // a word to complete
        assert_eq!(prefix("5kil"), None);
        assert_eq!(prefix("2pi"), None);
        // nothing before the cursor
        assert_eq!(prefix(""), None);
    }
}
