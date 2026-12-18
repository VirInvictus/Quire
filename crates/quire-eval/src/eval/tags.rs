//! Tag and dated-stamp splitting off Expression lines.

use crate::tokens::is_date_shape;

/// Split trailing tags off an Expression line: `lunch = 12.50 @food
/// @london` becomes the body `lunch = 12.50` plus the tag list. A
/// tag is whitespace-prefixed `@identifier` glued to the line's end;
/// anything else keeps the line whole (and `@` mid-line tokenizes to
/// its own error).
pub(crate) fn split_tags(raw: &str) -> (String, Vec<String>, Option<String>) {
    let mut body = raw.trim_end().to_string();
    let mut tags = Vec::new();
    let mut stamp = None;
    loop {
        let trimmed = body.trim_end();
        let Some(at) = trimmed.rfind('@') else { break };
        // the annotation must start the line or follow whitespace
        if !(at == 0 || trimmed[..at].ends_with(char::is_whitespace)) {
            break;
        }
        let after = &trimmed[at + 1..];
        if let Some(name) = tag_name(after) {
            // a trailing tag must run to the end of the line; stragglers
            // after the name leave the line whole for the tokenizer
            if after.len() == name.len() {
                tags.push(name.to_string());
                body = trimmed[..at].trim_end().to_string();
                continue;
            }
            break;
        }
        // a date stamp: optional single space, then YYYY-MM-DD-ish
        let date = after.strip_prefix(' ').unwrap_or(after);
        if stamp.is_none() && is_date_shape(date) {
            stamp = Some(date.to_string());
            body = trimmed[..at].trim_end().to_string();
            continue;
        }
        break;
    }
    tags.reverse();
    (body, tags, stamp)
}

/// A glued tag name: identifier-shaped, letter or underscore first
/// (digit-first `@2026` belongs to the date stamp form).
fn tag_name(after: &str) -> Option<&str> {
    let mut chars = after.chars();
    let first = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let end = after
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(after.len());
    Some(&after[..end])
}
