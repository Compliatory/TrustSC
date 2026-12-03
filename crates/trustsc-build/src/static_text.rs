//! Turns an approved [`TextPackage`] into Rust source declaring a `StaticTextPackage`, for targets
//! that have no allocator to build one at run time (ADR-024).

use std::{fmt::Write, fs, path::Path, path::PathBuf};

use trustsc::{TextDirection, TextPackage};
use trustsc_core::Validates;

use crate::DynError;

/// Writes `<name>.rs` and one `<name>-atlas-<n>.bin` per atlas into `out_dir`, which must be the
/// build script's `OUT_DIR`. The source declares `pub static <NAME>: StaticTextPackage<'static>`;
/// include it with `include!(concat!(env!("OUT_DIR"), "/<name>.rs"));` in a crate that depends on
/// `trustsc-text-static`. The package is validated first.
pub fn emit_static_text_package(
    package: &TextPackage,
    name: &str,
    out_dir: &Path,
) -> Result<PathBuf, DynError> {
    if !name.starts_with(|c: char| c.is_ascii_lowercase())
        || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(format!("static text package name '{name}' must be a snake_case identifier").into());
    }
    package.validate()?;

    for (index, atlas) in package.atlases.iter().enumerate() {
        fs::write(out_dir.join(format!("{name}-atlas-{index}.bin")), &atlas.pixels)?;
    }
    let path = out_dir.join(format!("{name}.rs"));
    fs::write(&path, source(package, name)?)?;
    Ok(path)
}

fn source(package: &TextPackage, name: &str) -> Result<String, std::fmt::Error> {
    let mut out = String::new();
    writeln!(
        out,
        "pub static {}: ::trustsc_text_static::StaticTextPackage<'static> = ::trustsc_text_static::StaticTextPackage {{",
        name.to_ascii_uppercase()
    )?;

    writeln!(out, "    fonts: &[")?;
    for font in &package.fonts {
        let locales: Vec<&str> = font.locales.iter().map(String::as_str).collect();
        writeln!(
            out,
            "        ::trustsc_text_static::StaticFont {{ family: {:?}, source_path: {:?}, sha256: {:?}, face_index: {}, pixel_height: {}, locales: &{locales:?} }},",
            font.family, font.source_path, font.sha256, font.face_index, font.pixel_height
        )?;
    }
    writeln!(out, "    ],\n    approved_strings: &[")?;
    for string in &package.approved_strings {
        writeln!(
            out,
            "        ::trustsc_text_static::StaticApprovedString {{ id: {:?}, locale: {:?}, value: {:?}, right_to_left: {} }},",
            string.id,
            string.locale,
            string.value,
            string.direction == TextDirection::RightToLeft
        )?;
    }
    writeln!(out, "    ],\n    atlases: &[")?;
    for (index, atlas) in package.atlases.iter().enumerate() {
        writeln!(
            out,
            "        ::trustsc_text_static::StaticAtlas {{ width: {}, height: {}, pixels: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}-atlas-{index}.bin\")) }},",
            atlas.width, atlas.height
        )?;
    }
    writeln!(out, "    ],\n    atlas_glyphs: &[")?;
    for glyph in &package.atlas_glyphs {
        // The derived Debug form is a valid struct literal once the type is in scope.
        writeln!(out, "        ::trustsc_text_static::{glyph:?},")?;
    }
    writeln!(out, "    ],\n    runs: &[")?;
    for run in &package.runs {
        writeln!(
            out,
            "        ::trustsc_text_static::StaticRun {{ id: {:?}, source_string_id: {:?}, locale: {:?}, bidi_level: {}, glyphs: &[",
            run.id, run.source_string_id, run.locale, run.bidi_level
        )?;
        for glyph in &run.glyphs {
            writeln!(out, "            ::trustsc_text_static::{glyph:?},")?;
        }
        writeln!(out, "        ] }},")?;
    }
    writeln!(out, "    ],\n    numeric_glyph_sets: &[")?;
    for set in &package.numeric_glyph_sets {
        writeln!(
            out,
            "        ::trustsc_text_static::StaticGlyphSet {{ id: {:?}, locale: {:?}, entries: &[",
            set.id, set.locale
        )?;
        for entry in &set.entries {
            writeln!(out, "            ::trustsc_text_static::{entry:?},")?;
        }
        writeln!(out, "        ] }},")?;
    }
    writeln!(out, "    ],\n    numeric_templates: &[")?;
    for template in &package.numeric_templates {
        writeln!(
            out,
            "        ::trustsc_text_static::StaticTemplate {{ id: {:?}, locale: {:?}, prefix_run_id: {:?}, suffix_run_id: {:?}, glyph_set_id: {:?}, max_chars: {}, allow_negative: {} }},",
            template.id,
            template.locale,
            template.prefix_run_id.as_deref(),
            template.suffix_run_id.as_deref(),
            template.glyph_set_id,
            template.max_chars,
            template.allow_negative
        )?;
    }
    let evidence = &package.evidence;
    writeln!(
        out,
        "    ],\n    package_sha256: {:?},\n    toolchain_id: {:?},\n    unicode_version: {:?},\n    build_recipe_sha256: {:?},\n}};",
        evidence.package_sha256,
        evidence.toolchain_id,
        evidence.unicode_version,
        evidence.build_recipe_sha256
    )?;
    Ok(out)
}
