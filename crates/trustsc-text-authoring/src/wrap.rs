//! Build-time line breaking for static text (ADR-010, amendment on multi-line text). The rule is
//! the break rule of MEDUI-DEC-012, pinned by the vectors under `conformance/text/`: a small,
//! closed rule, not UAX #14. It is the whole algorithm: nothing here ever runs on a device.

use core::ops::Range;

const SPACE: char = '\u{20}';

/// Why a string cannot be broken into lines.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BreakError {
    /// The word starting at scalar `start` is wider than a line. It is never split or truncated.
    WordTooWide { start: usize, width: i64 },
}

/// Whether `next` is a word scalar: an ASCII letter or digit, or a scalar at or above U+00C0 other
/// than U+00D7 and U+00F7. A hyphen is a break opportunity only between two word scalars.
pub fn starts_word(next: char) -> bool {
    if next.is_ascii() {
        next.is_ascii_alphanumeric()
    } else {
        next >= '\u{C0}' && next != '\u{D7}' && next != '\u{F7}'
    }
}

/// Splits `text` into lines no wider than `max_width`, as half-open ranges of scalar indices.
///
/// A break is allowed after a run of U+0020 that follows another scalar (spaces that start the
/// text belong to the first piece), and after `-` when the scalars on both sides are word
/// scalars. Lines are filled greedily and their trailing spaces are not part of any range; leading
/// spaces are kept unless they also end the line, so a text of spaces only, like an empty text,
/// is one empty line. `width_of` measures a range as one line, with the pen starting at zero.
pub fn break_lines(
    text: &[char],
    max_width: i64,
    width_of: impl Fn(Range<usize>) -> i64,
) -> Result<Vec<Range<usize>>, BreakError> {
    if text.iter().all(|&scalar| scalar == SPACE) {
        return Ok(vec![0..0]);
    }

    // (first scalar, one past the last visible scalar) of each unbreakable chunk.
    let mut chunks = Vec::new();
    let mut index = 0;
    while index < text.len() {
        let begin = index;
        // Spaces that start the text are part of the first piece.
        while begin == 0 && index < text.len() && text[index] == SPACE {
            index += 1;
        }
        while index < text.len() && text[index] != SPACE {
            let hyphen_break = text[index] == '-'
                && index > 0
                && starts_word(text[index - 1])
                && text.get(index + 1).is_some_and(|&next| starts_word(next));
            index += 1;
            if hyphen_break {
                break;
            }
        }
        chunks.push((begin, index));
        while index < text.len() && text[index] == SPACE {
            index += 1;
        }
    }

    let mut lines = Vec::new();
    let mut first = 0;
    while first < chunks.len() {
        let (start, end) = chunks[first];
        let width = width_of(start..end);
        if width > max_width {
            return Err(BreakError::WordTooWide { start, width });
        }
        let mut last = first;
        while last + 1 < chunks.len() && width_of(start..chunks[last + 1].1) <= max_width {
            last += 1;
        }
        lines.push(start..chunks[last].1);
        first = last + 1;
    }
    Ok(lines)
}
