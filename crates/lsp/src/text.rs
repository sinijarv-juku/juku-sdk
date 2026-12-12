//! Source text: lines, the words in a line, and positions in the units the
//! client counts in.

/// The lines of `text`, ended by LF, CR LF or CR, as juku-asm and LSP split
/// them.
pub fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
        lines.push(&rest[..end]);
        rest = &rest[end..];
        rest = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix(['\n', '\r'])).unwrap_or(rest);
    }
    lines
}

/// Line `n` of `text`, from 0; empty past the last.
pub fn line(text: &str, n: usize) -> &str {
    split_lines(text).get(n).copied().unwrap_or("")
}

/// `line` up to its comment: a `;` outside quotes.
pub fn strip_comment(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        if c == '\'' {
            quoted = !quoted;
        } else if c == ';' && !quoted {
            return &line[..i];
        }
    }
    line
}

/// `line`'s code before the `\` that ends it, if one does: a `\` outside
/// quotes, after which there is only a comment. juku-asm joins the next line
/// to such a line, a space where the `\` is.
pub fn continued(line: &str) -> Option<&str> {
    let code = strip_comment(line).trim_end();
    code.strip_suffix('\\').filter(|before| before.matches('\'').count() % 2 == 0)
}

/// What a word is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// A name, a mnemonic, a directive or a register: a letter, `_`, `?`,
    /// `@` or `.`, then those or digits.
    Name,
    /// A digit, then letters or digits: `12`, `0ffh`.
    Number,
}

/// The words of `line`'s code, outside quotes, as byte ranges.
pub fn words(line: &str) -> Vec<(Word, usize, usize)> {
    let code = strip_comment(line);
    let mut out = Vec::new();
    let mut chars = code.char_indices().peekable();
    let mut quoted = false;
    while let Some((i, c)) = chars.next() {
        if c == '\'' {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        let kind = if c.is_ascii_alphabetic() || "_?@.".contains(c) {
            Word::Name
        } else if c.is_ascii_digit() {
            Word::Number
        } else {
            continue;
        };
        let mut end = i + c.len_utf8();
        while let Some(&(j, d)) = chars.peek() {
            let more = match kind {
                Word::Name => d.is_alphanumeric() || "_?@.".contains(d),
                Word::Number => d.is_ascii_alphanumeric(),
            };
            if !more {
                break;
            }
            end = j + d.len_utf8();
            chars.next();
        }
        out.push((kind, i, end));
    }
    out
}

/// The word of `line` at byte `at`, or just before it.
pub fn word_at(line: &str, at: usize) -> Option<(Word, usize, usize)> {
    words(line).into_iter().find(|&(_, start, end)| start <= at && at <= end)
}

/// The byte in `line` at `units` from its start, counted in UTF-8 bytes or
/// UTF-16 code units; the end if it is past it.
pub fn byte_at(line: &str, units: usize, utf8: bool) -> usize {
    if utf8 {
        let mut at = units.min(line.len());
        while !line.is_char_boundary(at) {
            at -= 1;
        }
        return at;
    }
    let mut count = 0;
    for (i, c) in line.char_indices() {
        if count >= units {
            return i;
        }
        count += c.len_utf16();
    }
    line.len()
}

/// How long `text` is, in UTF-8 bytes or UTF-16 code units.
pub fn units(text: &str, utf8: bool) -> usize {
    if utf8 { text.len() } else { text.encode_utf16().count() }
}

/// ASCII letters' case changed, as juku-asm changes it.
pub use juku_asm::case::Case;

/// Sorting, as juku-asm sorts: one copy of the code for every type.
pub use juku_asm::sort::{sort, sort_by, sort_by_key};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_words() {
        let line = "loop:   mvi a, 'x;y' + 0ffh ; count rb.tto";
        let got: Vec<(Word, &str)> = words(line).into_iter().map(|(k, s, e)| (k, &line[s..e])).collect();
        assert_eq!(got, [(Word::Name, "loop"), (Word::Name, "mvi"), (Word::Name, "a"), (Word::Number, "0ffh")]);
        let line = "        call rb.tto  ; print";
        assert_eq!(word_at(line, 14).map(|(_, s, e)| &line[s..e]), Some("rb.tto"));
        assert_eq!(word_at(line, 19).map(|(_, s, e)| &line[s..e]), Some("rb.tto"), "just after it");
        assert_eq!(word_at(line, 22), None, "in the comment");
    }

    #[test]
    fn positions() {
        let line = "db 'ä😀', x";
        assert_eq!(byte_at(line, 10, true), 10);
        assert_eq!(byte_at(line, 5, true), 4, "inside ä: its start");
        assert_eq!(byte_at(line, 7, false), 10, "😀 is two UTF-16 units");
        assert_eq!(units(&line[..10], false), 7);
        assert_eq!(byte_at(line, 99, false), line.len());
        assert_eq!(split_lines("a\r\nb\rc\n\nd"), ["a", "b", "c", "", "d"]);
    }
}
