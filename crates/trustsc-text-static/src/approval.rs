//! The packages a compiled screen was checked against, and the content digest that recognizes
//! them (ADR-010, amendment on package approvals).

use core::fmt::{self, Write};

use sha2::{Digest, Sha256};

use crate::{AtlasGlyph, CompiledGlyph, NumericGlyphEntry};

/// One package a compiled screen was checked against.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackageApproval {
    /// The locale the approval covers, or `""` for a package that is not tied to one.
    pub locale: &'static str,
    pub package_id: &'static str,
    /// The `package_sha256` of the package's determinism evidence.
    pub sha256: [u8; 32],
}

/// Reads a 64-digit lowercase hexadecimal SHA-256; anything else is `None`.
pub fn parse_sha256(text: &str) -> Option<[u8; 32]> {
    fn nibble(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut digest = [0; 32];
    for (index, out) in digest.iter_mut().enumerate() {
        *out = nibble(bytes[2 * index])? << 4 | nibble(bytes[2 * index + 1])?;
    }
    Some(digest)
}

/// Whether `package_id` is exactly the id of the font package whose first font has this family
/// and pixel height: `<family>-<pixel height>px`.
pub fn is_font_package_id(package_id: &str, family: &str, pixel_height: u16) -> bool {
    struct Expect<'a>(&'a str);
    impl Write for Expect<'_> {
        fn write_str(&mut self, part: &str) -> fmt::Result {
            self.0 = self.0.strip_prefix(part).ok_or(fmt::Error)?;
            Ok(())
        }
    }
    let mut rest = Expect(package_id);
    write!(rest, "{family}-{pixel_height}px").is_ok() && rest.0.is_empty()
}

/// Streams the canonical form of a text package into SHA-256 without allocating. It is the one
/// definition of `DeterminismEvidence::package_sha256`: the compiler, the heap package and the
/// static package all use it.
///
/// Records are fed in this order: fonts, approved strings, atlases, atlas glyphs, runs (each
/// followed by its glyphs), numeric glyph sets (each followed by its entries), numeric templates,
/// then [`finish`](Self::finish).
///
/// The form is line and `|` delimited, so a field holding a delimiter could make two different
/// packages encode alike. Such a package has no digest: `finish` returns `None`.
#[derive(Default)]
pub struct TextPackageHasher {
    sha: Sha256,
    ambiguous: bool,
}

struct Sink<'a>(&'a mut Sha256);

impl Write for Sink<'_> {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        self.0.update(part.as_bytes());
        Ok(())
    }
}

impl TextPackageHasher {
    pub fn new() -> Self {
        Self::default()
    }

    fn put(&mut self, record: fmt::Arguments<'_>) {
        // `Sink` never fails.
        let _ = Sink(&mut self.sha).write_fmt(record);
    }

    /// Fields followed by another one.
    fn inner(&mut self, fields: &[&str]) {
        self.ambiguous |= fields.iter().any(|field| field.contains(['|', '\n']));
    }

    /// Fields that end their record.
    fn last(&mut self, field: &str) {
        self.ambiguous |= field.contains('\n');
    }

    pub fn font<'a>(
        &mut self,
        family: &str,
        source_path: &str,
        sha256: &str,
        face_index: u32,
        pixel_height: u16,
        locales: impl IntoIterator<Item = &'a str>,
    ) {
        self.inner(&[family, source_path, sha256]);
        self.put(format_args!(
            "font|{family}|{source_path}|{sha256}|{face_index}|{pixel_height}|"
        ));
        for (index, locale) in locales.into_iter().enumerate() {
            self.last(locale);
            self.ambiguous |= locale.is_empty() || locale.contains(',');
            if index > 0 {
                self.put(format_args!(","));
            }
            self.put(format_args!("{locale}"));
        }
        self.put(format_args!("\n"));
    }

    pub fn approved_string(&mut self, id: &str, locale: &str, right_to_left: bool, value: &str) {
        self.inner(&[id, locale]);
        self.last(value);
        let direction = if right_to_left { "RightToLeft" } else { "LeftToRight" };
        self.put(format_args!("string|{id}|{locale}|{direction}|{value}\n"));
    }

    pub fn atlas(&mut self, width: u16, height: u16, pixels: &[u8]) {
        self.put(format_args!("atlas|{width}|{height}|"));
        for byte in Sha256::digest(pixels) {
            self.put(format_args!("{byte:02x}"));
        }
        self.put(format_args!("\n"));
    }

    pub fn atlas_glyph(&mut self, glyph: &AtlasGlyph) {
        let AtlasGlyph {
            atlas_index,
            glyph_id,
            x,
            y,
            width,
            height,
            bearing_x,
            bearing_y,
            advance_x,
        } = glyph;
        self.put(format_args!(
            "glyph|{atlas_index}|{glyph_id}|{x}|{y}|{width}|{height}|{bearing_x}|{bearing_y}|{advance_x}\n"
        ));
    }

    pub fn run(
        &mut self,
        id: &str,
        source_string_id: &str,
        locale: &str,
        bidi_level: u8,
        glyphs: &[CompiledGlyph],
    ) {
        self.inner(&[id, source_string_id, locale]);
        self.put(format_args!("run|{id}|{source_string_id}|{locale}|{bidi_level}\n"));
        for CompiledGlyph {
            atlas_index,
            glyph_id,
            x,
            y,
            advance_x,
        } in glyphs
        {
            self.put(format_args!(
                "run-glyph|{atlas_index}|{glyph_id}|{x}|{y}|{advance_x}\n"
            ));
        }
    }

    pub fn glyph_set(&mut self, id: &str, locale: &str, entries: &[NumericGlyphEntry]) {
        self.inner(&[id]);
        self.last(locale);
        self.put(format_args!("glyph-set|{id}|{locale}\n"));
        for NumericGlyphEntry {
            character,
            glyph_id,
            atlas_index,
            advance_x,
        } in entries
        {
            // One character in a fixed position: `|` is unambiguous here.
            self.ambiguous |= *character == '\n';
            self.put(format_args!(
                "glyph-entry|{character}|{glyph_id}|{atlas_index}|{advance_x}\n"
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn template(
        &mut self,
        id: &str,
        locale: &str,
        prefix_run_id: Option<&str>,
        suffix_run_id: Option<&str>,
        glyph_set_id: &str,
        max_chars: u8,
        allow_negative: bool,
    ) {
        // An absent affix hashes as the empty string, so a present one must not be empty.
        self.ambiguous |= prefix_run_id == Some("") || suffix_run_id == Some("");
        let prefix = prefix_run_id.unwrap_or("");
        let suffix = suffix_run_id.unwrap_or("");
        self.inner(&[id, locale, prefix, suffix, glyph_set_id]);
        self.put(format_args!(
            "template|{id}|{locale}|{prefix}|{suffix}|{glyph_set_id}|{max_chars}|{allow_negative}\n"
        ));
    }

    pub fn finish(
        mut self,
        toolchain_id: &str,
        unicode_version: &str,
        build_recipe_sha256: &str,
    ) -> Option<[u8; 32]> {
        self.inner(&[toolchain_id, unicode_version]);
        self.last(build_recipe_sha256);
        self.put(format_args!(
            "evidence|{toolchain_id}|{unicode_version}|{build_recipe_sha256}\n"
        ));
        (!self.ambiguous).then(|| self.sha.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::ToString;

    use super::*;

    #[test]
    fn only_the_exact_spellings_are_read() {
        let digest = "0a".to_string().repeat(32);
        assert_eq!(parse_sha256(&digest), Some([10; 32]));
        assert_eq!(parse_sha256(&digest.to_uppercase()), None);
        assert_eq!(parse_sha256(&digest[2..]), None);
        assert!(is_font_package_id("Roboto-16px", "Roboto", 16));
        for other in ["Roboto-016px", "Roboto-16", "Roboto-16px ", "roboto-16px", ""] {
            assert!(!is_font_package_id(other, "Roboto", 16), "{other}");
        }
    }

    #[test]
    fn a_delimiter_inside_a_field_leaves_no_digest() {
        let digest = |value: &str, id: &str| {
            let mut hasher = TextPackageHasher::new();
            hasher.approved_string(id, "en-US", false, value);
            hasher.finish("tool", "15", "recipe")
        };
        assert!(digest("a|b", "STR").is_some());
        assert_eq!(digest("a\nstring|X|en-US|LeftToRight|b", "STR"), None);
        assert_eq!(digest("a", "STR|en-US"), None);
    }
}
