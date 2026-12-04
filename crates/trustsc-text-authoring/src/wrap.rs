//! Build-time line breaking for static text (ADR-010, amendment on multi-line text). The rule is
//! MduX's `breakLines` (`tools/text/TextBake.cpp`), a small subset of UAX #14, and is the whole
//! algorithm: nothing here ever runs on a device.

use core::ops::Range;

const SPACE: char = '\u{20}';

/// Why a string cannot be broken into lines.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BreakError {
    /// The string begins with U+0020: it could be neither kept nor dropped faithfully.
    LeadingSpace,
    /// The word starting at scalar `start` is wider than a line. It is never split or truncated.
    WordTooWide { start: usize, width: i64 },
}

/// Whether a break is allowed between a hyphen and `next`.
pub fn starts_word(next: char) -> bool {
    if next.is_ascii() {
        next.is_ascii_alphanumeric()
    } else {
        next >= '\u{C0}' && next != '\u{D7}' && next != '\u{F7}'
    }
}

/// Splits `text` into lines no wider than `max_width`, as half-open ranges of scalar indices.
///
/// A break is allowed after a run of U+0020, and after `-` when it does not start its word and
/// the next scalar starts one. Lines are filled greedily and their trailing spaces are not part
/// of any range. `width_of` measures a range as one line, with the pen starting at zero.
pub fn break_lines(
    text: &[char],
    max_width: i64,
    width_of: impl Fn(Range<usize>) -> i64,
) -> Result<Vec<Range<usize>>, BreakError> {
    if text.first() == Some(&SPACE) {
        return Err(BreakError::LeadingSpace);
    }

    // (first scalar, one past the last visible scalar) of each unbreakable chunk.
    let mut chunks = Vec::new();
    let mut index = 0;
    while index < text.len() {
        let begin = index;
        while index < text.len() && text[index] != SPACE {
            let hyphen_break = text[index] == '-'
                && index > begin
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
