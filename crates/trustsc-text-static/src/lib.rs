//! The text path for targets with no allocator at all (ADR-024): a package borrowed from static
//! data, its validation, and glyph layout into fixed storage.
//!
//! Nothing here links `alloc`. The layout rules in [`layout`] are the ones the heap-backed
//! `trustsc-text-runtime` uses too, so the two paths cannot drift apart.

#![no_std]
#![forbid(unsafe_code)]

mod approval;
pub mod layout;
mod locale;
mod package;
mod validate;

use core::fmt;

pub use approval::{PackageApproval, TextPackageHasher, is_font_package_id, parse_sha256};
pub use arrayvec::ArrayVec;
pub use locale::{MAX_LOCALE_TAG_LENGTH, is_locale_tag};
pub use package::{
    StaticApprovedString, StaticAtlas, StaticFont, StaticGlyphSet, StaticRun, StaticTemplate,
    StaticTextPackage, ValidatedTextPackage,
};

/// Where a glyph sits in an atlas and how it is positioned.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AtlasGlyph {
    pub atlas_index: u16,
    pub glyph_id: u32,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub bearing_x: i16,
    pub bearing_y: i16,
    pub advance_x: i32,
}

/// One glyph of a run shaped offline, relative to the run's origin.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CompiledGlyph {
    pub atlas_index: u16,
    pub glyph_id: u32,
    pub x: i32,
    pub y: i32,
    pub advance_x: i32,
}

/// One character of a glyph set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NumericGlyphEntry {
    pub character: char,
    pub glyph_id: u32,
    pub atlas_index: u16,
    pub advance_x: i32,
}

/// One textured quad to draw.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlyphDrawCommand {
    pub atlas_index: u16,
    pub glyph_id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextRunBounds {
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
}

impl TextRunBounds {
    pub fn width(&self) -> u32 {
        self.max_x.saturating_sub(self.min_x) as u32
    }

    pub fn height(&self) -> u32 {
        self.max_y.saturating_sub(self.min_y) as u32
    }
}

/// Every way this crate can fail. Carries no heap data: a caller that needs more context already
/// holds the identifier it asked for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextError {
    /// A package rule is broken; the text names it.
    InvalidPackage(&'static str),
    /// A package carries a locale outside the grammar of [`is_locale_tag`].
    MalformedLocaleTag,
    /// The package is not one the compiled screen approves for this locale, or its content does
    /// not match its determinism evidence.
    PackageNotApproved,
    UnknownRun,
    UnknownTemplate,
    UnknownGlyphSet,
    UnknownPrefixRun,
    UnknownSuffixRun,
    UnknownGlyph,
    MissingCharacter(char),
    CapacityExceeded,
    NegativeValue,
    ValueTooWide,
    HourOutOfRange,
    MinuteOrSecondOutOfRange,
    YearOutOfRange,
    MonthOutOfRange,
    DayOutOfRange,
    CoordinateOverflow,
}

impl fmt::Display for TextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidPackage(rule) => rule,
            Self::MalformedLocaleTag => "malformed locale tag",
            Self::PackageNotApproved => "text package is not approved for this screen and locale",
            Self::UnknownRun => "unknown text run id",
            Self::UnknownTemplate => "unknown numeric template id",
            Self::UnknownGlyphSet => "unknown numeric glyph set",
            Self::UnknownPrefixRun => "unknown prefix run",
            Self::UnknownSuffixRun => "unknown suffix run",
            Self::UnknownGlyph => "text references an unknown atlas glyph",
            Self::MissingCharacter(character) => {
                return write!(
                    formatter,
                    "numeric glyph set does not contain character '{character}'"
                );
            }
            Self::CapacityExceeded => "glyph command buffer capacity exceeded",
            Self::NegativeValue => "numeric template does not allow negative values",
            Self::ValueTooWide => "numeric value exceeds template max_chars budget",
            Self::HourOutOfRange => "clock hours must be in 0..=23",
            Self::MinuteOrSecondOutOfRange => "clock minutes and seconds must be in 0..=59",
            Self::YearOutOfRange => "date year must be in 0..=9999",
            Self::MonthOutOfRange => "date month must be in 1..=12",
            Self::DayOutOfRange => "date day must be in 1..=31",
            Self::CoordinateOverflow => "text coordinates exceed i32 range",
        };
        formatter.write_str(message)
    }
}

impl core::error::Error for TextError {}
