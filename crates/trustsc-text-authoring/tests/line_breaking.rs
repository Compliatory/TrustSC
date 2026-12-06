//! The break rule alone. Widths are inputs, so no font is involved.

use trustsc_text_authoring::{BreakError, break_lines};

fn broken(text: &str, max_width: i64) -> Result<Vec<String>, BreakError> {
    let scalars: Vec<char> = text.chars().collect();
    // One unit per scalar.
    let lines = break_lines(&scalars, max_width, |range| range.len() as i64)?;
    Ok(lines.into_iter().map(|line| scalars[line].iter().collect()).collect())
}

#[test]
fn breaks_after_a_run_of_spaces_and_drops_the_trailing_ones() {
    assert_eq!(broken("ab   cd ef  ", 5).unwrap(), ["ab", "cd ef"]);
}

#[test]
fn fills_greedily() {
    assert_eq!(broken("a b c d", 3).unwrap(), ["a b", "c d"]);
}

#[test]
fn breaks_after_a_hyphen_that_precedes_a_word() {
    assert_eq!(broken("well-known", 6).unwrap(), ["well-", "known"]);
    assert_eq!(broken("ab-\u{E9}t", 3).unwrap(), ["ab-", "\u{E9}t"]);
    assert_eq!(broken("ab-12", 3).unwrap(), ["ab-", "12"]);
}

#[test]
fn does_not_break_before_punctuation_or_after_a_leading_hyphen() {
    for text in ["ab-.cd", "ab-\u{D7}cd", "ab-\u{F7}cd", "-abcde", "ab cd.", "ab,cd"] {
        let widest_word = text.split(' ').map(|word| word.chars().count()).max().unwrap();
        let narrow = broken(text, widest_word as i64 - 1);
        assert!(matches!(narrow, Err(BreakError::WordTooWide { .. })), "{text}: {narrow:?}");
    }
}

#[test]
fn refuses_a_word_wider_than_a_line() {
    assert_eq!(
        broken("ab abcdef", 5),
        Err(BreakError::WordTooWide { start: 3, width: 6 })
    );
}

#[test]
fn keeps_leading_spaces_in_the_first_piece() {
    assert_eq!(broken("  ab cd", 4).unwrap(), ["  ab", "cd"]);
    assert_eq!(broken("  ab", 2), Err(BreakError::WordTooWide { start: 0, width: 4 }));
    assert_eq!(broken("   ", 1).unwrap(), [""]);
    assert_eq!(broken("", 1).unwrap(), [""]);
}

#[test]
fn a_hyphen_needs_a_word_scalar_on_both_sides() {
    assert_eq!(
        broken("a\t-bc", 3),
        Err(BreakError::WordTooWide { start: 0, width: 5 })
    );
    assert_eq!(broken("ab--cd", 4), Err(BreakError::WordTooWide { start: 0, width: 6 }));
}

/// MduX `text-bake-wrap-lines` and `text-bake-wrap-rejections` (`tests/text/TextBakeTests.cpp` at
/// 83eab2d9e6e5626419f651c582b08140284b519b): one pixel is 100 font units, A 700, B 650, space 250,
/// kern(A, B) -50, and a width is the pen rounded to the nearest pixel.
#[test]
fn gives_the_line_starts_of_the_mdux_baker() {
    let scalars: Vec<char> = "AB AB AB".chars().collect();
    let width_of = |range: std::ops::Range<usize>| {
        let line = &scalars[range];
        let advances: i64 = line
            .iter()
            .map(|&c| match c {
                'A' => 700,
                'B' => 650,
                _ => 250,
            })
            .sum();
        let kerning = line.windows(2).filter(|pair| *pair == ['A', 'B']).count() as i64 * -50;
        (advances + kerning + 50) / 100
    };
    // MSG wraps at 30px into "AB AB" and "AB".
    assert_eq!(break_lines(&scalars, 30, width_of), Ok(vec![0..5, 6..8]));
    // ONE has no [wrap] entry; a line wide enough for it gives the same single line.
    assert_eq!(break_lines(&scalars, 44, width_of), Ok(vec![0..8]));
    // At 10px the first word is refused (TXT030).
    assert_eq!(
        break_lines(&scalars, 10, width_of),
        Err(BreakError::WordTooWide { start: 0, width: 13 })
    );
}
