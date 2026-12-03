//! Layout rules shared by every text path. Each takes its glyph lookup as a closure, so the same
//! code serves heap-backed and static packages. None allocates.

use arrayvec::ArrayVec;

use crate::{
    AtlasGlyph, CompiledGlyph, GlyphDrawCommand, NumericGlyphEntry, TextError, TextRunBounds,
};

/// Appends a compiled run at the given origin and returns the cursor after it. Glyphs with no
/// area are not drawn.
pub fn append_run<'a, const MAX_COMMANDS: usize>(
    commands: &mut ArrayVec<GlyphDrawCommand, MAX_COMMANDS>,
    glyphs: &[CompiledGlyph],
    glyph: impl Fn(u16, u32) -> Option<&'a AtlasGlyph>,
    origin_x: i32,
    origin_y: i32,
) -> Result<i32, TextError> {
    for compiled in glyphs {
        let atlas_glyph =
            glyph(compiled.atlas_index, compiled.glyph_id).ok_or(TextError::UnknownGlyph)?;
        if atlas_glyph.width > 0 && atlas_glyph.height > 0 {
            commands
                .try_push(GlyphDrawCommand {
                    atlas_index: compiled.atlas_index,
                    glyph_id: compiled.glyph_id,
                    x: add(origin_x, compiled.x)?,
                    y: add(origin_y, compiled.y)?,
                    width: atlas_glyph.width,
                    height: atlas_glyph.height,
                })
                .map_err(|_| TextError::CapacityExceeded)?;
        }
    }
    add(origin_x, advance_width(glyphs)?)
}

fn add(left: i32, right: i32) -> Result<i32, TextError> {
    left.checked_add(right).ok_or(TextError::CoordinateOverflow)
}

fn advance_width(glyphs: &[CompiledGlyph]) -> Result<i32, TextError> {
    glyphs
        .iter()
        .try_fold(0, |width, compiled| add(width, compiled.advance_x))
}

/// Appends characters from a glyph set and returns the cursor after them.
///
/// Baseline alignment: `origin_y` is the top of the set's tallest ascender, and every glyph drops
/// by the difference between that ascent and its own bearing, so baselines line up.
pub fn append_characters<'a, const MAX_COMMANDS: usize>(
    commands: &mut ArrayVec<GlyphDrawCommand, MAX_COMMANDS>,
    entries: &[NumericGlyphEntry],
    characters: impl IntoIterator<Item = char>,
    glyph: impl Fn(u16, u32) -> Option<&'a AtlasGlyph>,
    origin_x: i32,
    origin_y: i32,
) -> Result<i32, TextError> {
    let set_ascent = entries
        .iter()
        .filter_map(|entry| {
            glyph(entry.atlas_index, entry.glyph_id)
                .map(|atlas_glyph| i32::from(atlas_glyph.bearing_y))
        })
        .max()
        .unwrap_or(0);

    let mut cursor_x = origin_x;
    for character in characters {
        let entry = entries
            .iter()
            .find(|entry| entry.character == character)
            .ok_or(TextError::MissingCharacter(character))?;
        let atlas_glyph =
            glyph(entry.atlas_index, entry.glyph_id).ok_or(TextError::UnknownGlyph)?;
        if atlas_glyph.width > 0 && atlas_glyph.height > 0 {
            commands
                .try_push(GlyphDrawCommand {
                    atlas_index: entry.atlas_index,
                    glyph_id: entry.glyph_id,
                    x: cursor_x,
                    y: add(origin_y, set_ascent - i32::from(atlas_glyph.bearing_y))?,
                    width: atlas_glyph.width,
                    height: atlas_glyph.height,
                })
                .map_err(|_| TextError::CapacityExceeded)?;
        }
        cursor_x = add(cursor_x, entry.advance_x)?;
    }
    Ok(cursor_x)
}

/// The extent of a compiled run around its origin.
pub fn run_bounds<'a>(
    glyphs: &[CompiledGlyph],
    glyph: impl Fn(u16, u32) -> Option<&'a AtlasGlyph>,
) -> Result<TextRunBounds, TextError> {
    let mut bounds = TextRunBounds {
        min_x: 0,
        min_y: 0,
        max_x: advance_width(glyphs)?,
        max_y: 0,
    };
    for compiled in glyphs {
        let atlas_glyph =
            glyph(compiled.atlas_index, compiled.glyph_id).ok_or(TextError::UnknownGlyph)?;
        let right = compiled
            .x
            .checked_add(i32::from(atlas_glyph.width))
            .ok_or(TextError::CoordinateOverflow)?;
        let bottom = compiled
            .y
            .checked_add(i32::from(atlas_glyph.height))
            .ok_or(TextError::CoordinateOverflow)?;
        bounds.min_x = bounds.min_x.min(compiled.x);
        bounds.min_y = bounds.min_y.min(compiled.y);
        bounds.max_x = bounds.max_x.max(right);
        bounds.max_y = bounds.max_y.max(bottom);
    }
    Ok(bounds)
}

/// The run origin that puts static text inside a node's rectangle `(x, y, width, height)`:
/// top-left anchored, or centered for a button caption (ADR-015).
pub fn place_in(
    (x, y, width, height): (i32, i32, u32, u32),
    bounds: TextRunBounds,
    centered: bool,
) -> Result<(i32, i32), TextError> {
    let mut origin_x = x
        .checked_sub(bounds.min_x)
        .ok_or(TextError::CoordinateOverflow)?;
    let mut origin_y = y
        .checked_sub(bounds.min_y)
        .ok_or(TextError::CoordinateOverflow)?;
    if centered {
        // Half a u32 always fits in an i32.
        origin_x = add(origin_x, (width.saturating_sub(bounds.width()) / 2) as i32)?;
        origin_y = add(origin_y, (height.saturating_sub(bounds.height()) / 2) as i32)?;
    }
    Ok((origin_x, origin_y))
}

/// The characters of an integer, within a template's sign and width budget.
pub fn format_integer(
    value: i64,
    allow_negative: bool,
    max_chars: u8,
) -> Result<ArrayVec<char, 32>, TextError> {
    if value < 0 && !allow_negative {
        return Err(TextError::NegativeValue);
    }
    // Least significant first, then reversed. An i64 needs at most 20 characters.
    let mut formatted = ArrayVec::<char, 32>::new();
    let mut remaining = value.unsigned_abs();
    loop {
        formatted.push(digit((remaining % 10) as u8));
        remaining /= 10;
        if remaining == 0 {
            break;
        }
    }
    if value < 0 {
        formatted.push('-');
    }
    if formatted.len() > usize::from(max_chars) {
        return Err(TextError::ValueTooWide);
    }
    formatted.reverse();
    Ok(formatted)
}

/// `HH:MM:SS`.
pub fn clock_characters(hours: u8, minutes: u8, seconds: u8) -> Result<[char; 8], TextError> {
    if hours > 23 {
        return Err(TextError::HourOutOfRange);
    }
    if minutes > 59 || seconds > 59 {
        return Err(TextError::MinuteOrSecondOutOfRange);
    }
    Ok([
        digit(hours / 10),
        digit(hours),
        ':',
        digit(minutes / 10),
        digit(minutes),
        ':',
        digit(seconds / 10),
        digit(seconds),
    ])
}

/// `YYYY-MM-DD`.
pub fn date_characters(year: u16, month: u8, day: u8) -> Result<[char; 10], TextError> {
    if year > 9999 {
        return Err(TextError::YearOutOfRange);
    }
    if !(1..=12).contains(&month) {
        return Err(TextError::MonthOutOfRange);
    }
    if !(1..=31).contains(&day) {
        return Err(TextError::DayOutOfRange);
    }
    Ok([
        digit((year / 1000) as u8),
        digit((year / 100 % 10) as u8),
        digit((year / 10 % 10) as u8),
        digit((year % 10) as u8),
        '-',
        digit(month / 10),
        digit(month),
        '-',
        digit(day / 10),
        digit(day),
    ])
}

fn digit(value: u8) -> char {
    char::from(b'0' + (value % 10))
}
