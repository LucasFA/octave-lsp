//! Conversion between offsets in a text and the positions used by the protocol, whose columns are
//! counted in UTF-16 code units.

use lsp_types::{Position, Range};
use text_size::{TextRange, TextSize};

/// Returns the position of an offset, which must be between two characters.
pub fn to_position(text: &str, offset: TextSize) -> Position {
    let before = &text[..usize::from(offset)];
    let line_start = before.rfind('\n').map_or(0, |idx| idx + 1);
    let line = before.bytes().filter(|b| *b == b'\n').count();
    let character = before[line_start..].encode_utf16().count();
    Position {
        line: u32::try_from(line).unwrap_or(u32::MAX),
        character: u32::try_from(character).unwrap_or(u32::MAX),
    }
}

pub fn to_range(text: &str, range: TextRange) -> Range {
    Range {
        start: to_position(text, range.start()),
        end: to_position(text, range.end()),
    }
}

/// Returns the offset of a position. Positions past the end of a line refer to its end.
pub fn to_offset(text: &str, position: Position) -> TextSize {
    let mut offset = 0;
    for _ in 0..position.line {
        match text[offset..].find('\n') {
            Some(idx) => offset += idx + 1,
            None => return TextSize::of(text),
        }
    }

    let mut character = 0;
    for c in text[offset..].chars() {
        if character >= position.character || c == '\n' {
            break;
        }
        character += u32::try_from(c.len_utf16()).unwrap_or(0);
        offset += c.len_utf8();
    }
    TextSize::try_from(offset).unwrap_or(TextSize::of(text))
}

#[cfg(test)]
mod tests {
    use super::{to_offset, to_position};
    use lsp_types::Position;

    fn check(text: &str, offset: u32, line: u32, character: u32) {
        let position = Position { line, character };
        assert_eq!(to_position(text, offset.into()), position);
        assert_eq!(to_offset(text, position), offset.into());
    }

    #[test]
    fn round_trips() {
        check("abc", 0, 0, 0);
        check("abc", 3, 0, 3);
        check("a\nbc", 3, 1, 1);
        check("a\n", 2, 1, 0);
        check("é\u{1F600}x", 6, 0, 3);
    }

    #[test]
    fn positions_out_of_the_text() {
        let offset = |line, character| to_offset("ab\ncd", Position { line, character });
        assert_eq!(offset(0, 10), 2.into());
        assert_eq!(offset(5, 0), 5.into());
    }
}
