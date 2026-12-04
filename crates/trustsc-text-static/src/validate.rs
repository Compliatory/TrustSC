//! The rules of `TextPackage::validate`, restated without allocation: uniqueness is checked by
//! comparing every pair instead of collecting into ordered sets.

use crate::{StaticTextPackage, TextError, is_locale_tag};

fn require(condition: bool, rule: &'static str) -> Result<(), TextError> {
    if condition {
        Ok(())
    } else {
        Err(TextError::InvalidPackage(rule))
    }
}

fn filled(value: &str) -> bool {
    !value.trim().is_empty()
}

fn locale_tag(value: &str) -> Result<(), TextError> {
    if is_locale_tag(value) {
        Ok(())
    } else {
        Err(TextError::MalformedLocaleTag)
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn unique<T>(items: &[T], same: impl Fn(&T, &T) -> bool, rule: &'static str) -> Result<(), TextError> {
    for (index, item) in items.iter().enumerate() {
        require(!items[..index].iter().any(|earlier| same(earlier, item)), rule)?;
    }
    Ok(())
}

pub(crate) fn package(package: &StaticTextPackage<'_>) -> Result<(), TextError> {
    require(!package.fonts.is_empty(), "text package needs a font asset")?;
    require(
        !package.approved_strings.is_empty(),
        "text package needs an approved string",
    )?;
    require(!package.atlases.is_empty(), "text package needs an atlas")?;
    require(!package.runs.is_empty(), "text package needs a compiled run")?;

    for font in package.fonts {
        require(
            filled(font.family) && filled(font.source_path),
            "font family and source_path must not be empty",
        )?;
        require(is_sha256(font.sha256), "font sha256 must be a lowercase digest")?;
        require(font.pixel_height > 0, "font pixel_height must be positive")?;
        require(!font.locales.is_empty(), "font asset must declare approved locales")?;
        for locale in font.locales {
            locale_tag(locale)?;
        }
    }
    let declared = |locale: &str| package.fonts.iter().any(|font| font.locales.contains(&locale));

    for string in package.approved_strings {
        require(
            filled(string.id) && filled(string.value),
            "approved string fields must not be empty",
        )?;
        locale_tag(string.locale)?;
        require(
            declared(string.locale),
            "approved string locale is not declared by any font",
        )?;
    }
    for atlas in package.atlases {
        require(
            atlas.width > 0 && atlas.height > 0,
            "atlas dimensions must be positive",
        )?;
        require(
            atlas.pixels.len() == usize::from(atlas.width) * usize::from(atlas.height),
            "atlas pixels must match width * height",
        )?;
    }
    for run in package.runs {
        require(
            filled(run.id) && filled(run.source_string_id),
            "compiled run fields must not be empty",
        )?;
        locale_tag(run.locale)?;
        require(!run.glyphs.is_empty(), "compiled run needs a glyph")?;
        require(
            declared(run.locale),
            "compiled run locale is not declared by any font",
        )?;
        require(
            package
                .approved_strings
                .iter()
                .any(|string| string.id == run.source_string_id && string.locale == run.locale),
            "compiled run references an unknown approved string",
        )?;
        for glyph in run.glyphs {
            require(
                package.find_glyph(glyph.atlas_index, glyph.glyph_id).is_some(),
                "compiled run references an unknown atlas glyph",
            )?;
        }
    }
    for set in package.numeric_glyph_sets {
        require(
            filled(set.id),
            "numeric glyph set fields must not be empty",
        )?;
        locale_tag(set.locale)?;
        require(!set.entries.is_empty(), "numeric glyph set needs an entry")?;
        unique(
            set.entries,
            |a, b| a.character == b.character,
            "numeric glyph set contains duplicate characters",
        )?;
        for entry in set.entries {
            require(
                package.find_glyph(entry.atlas_index, entry.glyph_id).is_some(),
                "numeric glyph set references an unknown atlas glyph",
            )?;
        }
    }
    for template in package.numeric_templates {
        require(
            filled(template.id)
                && filled(template.glyph_set_id)
                && template.prefix_run_id.is_none_or(filled)
                && template.suffix_run_id.is_none_or(filled),
            "numeric template fields must not be empty",
        )?;
        locale_tag(template.locale)?;
        require(template.max_chars > 0, "numeric template max_chars must be positive")?;
        require(
            [template.prefix_run_id, template.suffix_run_id]
                .into_iter()
                .flatten()
                .all(|run_id| package.find_run(run_id).is_some()),
            "numeric template references an unknown run",
        )?;
        require(
            package
                .numeric_glyph_sets
                .iter()
                .any(|set| set.id == template.glyph_set_id),
            "numeric template references an unknown numeric glyph set",
        )?;
    }
    require(
        is_sha256(package.package_sha256) && is_sha256(package.build_recipe_sha256),
        "determinism evidence digests must be lowercase sha256",
    )?;
    require(
        filled(package.toolchain_id) && filled(package.unicode_version),
        "determinism evidence fields must not be empty",
    )?;

    unique(
        package.approved_strings,
        |a, b| a.id == b.id && a.locale == b.locale,
        "approved string id/locale pairs must be unique",
    )?;
    unique(package.runs, |a, b| a.id == b.id, "compiled run ids must be unique")?;
    unique(
        package.runs,
        |a, b| a.source_string_id == b.source_string_id && a.locale == b.locale,
        "compiled run source_string_id/locale pairs must be unique",
    )?;
    unique(
        package.numeric_glyph_sets,
        |a, b| a.id == b.id,
        "numeric glyph set ids must be unique",
    )?;
    unique(
        package.numeric_templates,
        |a, b| a.id == b.id,
        "numeric template ids must be unique",
    )?;
    Ok(())
}
