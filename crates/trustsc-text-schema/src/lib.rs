#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use trustsc_core::{TrustScResult, Validates, ValidationError, validate_non_empty};

// Defined in the allocation-free crate so both forms of a package share them (ADR-024).
pub use trustsc_text_static::{AtlasGlyph, CompiledGlyph, NumericGlyphEntry, TextRunBounds};
pub use trustsc_text_static::{MAX_LOCALE_TAG_LENGTH, is_locale_tag};
pub use trustsc_text_static::{PackageApproval, parse_sha256};
use trustsc_text_static::{TextPackageHasher, is_font_package_id};

/// [`ValidationError::code`] of a package a compiled screen does not approve.
pub const PACKAGE_NOT_APPROVED: &str = "PackageNotApproved";

/// [`ValidationError::code`] of a locale outside the grammar of [`is_locale_tag`].
pub const MALFORMED_LOCALE_TAG: &str = "MalformedLocaleTag";

/// Refuses a locale outside the grammar of [`is_locale_tag`] with an error tagged
/// [`MALFORMED_LOCALE_TAG`]. `field` names what carried it.
pub fn validate_locale_tag(field: &str, value: &str) -> TrustScResult<()> {
    if is_locale_tag(value) {
        return Ok(());
    }
    Err(ValidationError::with_code(
        MALFORMED_LOCALE_TAG,
        format!("{field} {value:?} is not a well-formed locale tag"),
    ))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextDirection {
    LeftToRight,
    RightToLeft,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FontAsset {
    pub family: String,
    pub source_path: String,
    pub sha256: String,
    pub face_index: u32,
    pub pixel_height: u16,
    pub locales: Vec<String>,
}

impl Validates for FontAsset {
    fn validate(&self) -> TrustScResult<()> {
        validate_non_empty("font family", &self.family)?;
        validate_non_empty("font source_path", &self.source_path)?;
        validate_non_empty("font sha256", &self.sha256)?;
        if !is_sha256(&self.sha256) {
            return Err(ValidationError::new(
                "font sha256 must be a 64-character lowercase hexadecimal digest",
            ));
        }
        if self.pixel_height == 0 {
            return Err(ValidationError::new("font pixel_height must be positive"));
        }
        if self.locales.is_empty() {
            return Err(ValidationError::new(
                "font asset must declare at least one approved locale",
            ));
        }
        for locale in &self.locales {
            validate_locale_tag("font locale", locale)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovedString {
    pub id: String,
    pub locale: String,
    pub value: String,
    pub direction: TextDirection,
}

impl Validates for ApprovedString {
    fn validate(&self) -> TrustScResult<()> {
        validate_non_empty("approved string id", &self.id)?;
        validate_locale_tag("approved string locale", &self.locale)?;
        validate_non_empty("approved string value", &self.value)?;
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextureAtlas {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u8>,
}

impl Validates for TextureAtlas {
    fn validate(&self) -> TrustScResult<()> {
        if self.width == 0 || self.height == 0 {
            return Err(ValidationError::new(
                "atlas dimensions must be strictly positive",
            ));
        }
        if self.pixels.len() != usize::from(self.width) * usize::from(self.height) {
            return Err(ValidationError::new(
                "atlas pixels must match width * height",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompiledTextRun {
    pub id: String,
    pub source_string_id: String,
    pub locale: String,
    pub bidi_level: u8,
    pub glyphs: Vec<CompiledGlyph>,
}

impl CompiledTextRun {
    pub fn advance_width(&self) -> i32 {
        self.glyphs.iter().map(|glyph| glyph.advance_x).sum()
    }
}

impl Validates for CompiledTextRun {
    fn validate(&self) -> TrustScResult<()> {
        validate_non_empty("compiled text run id", &self.id)?;
        validate_non_empty("compiled text run source_string_id", &self.source_string_id)?;
        validate_locale_tag("compiled text run locale", &self.locale)?;
        if self.glyphs.is_empty() {
            return Err(ValidationError::new(
                "compiled text run must contain at least one glyph",
            ));
        }
        Ok(())
    }
}

/// What a run occupies once drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextRunMeasure {
    /// Distinct baselines, at least 1.
    pub lines: u32,
    pub width: u32,
    /// From the first line's top: `(lines - 1)` line advances plus the tallest line's height.
    pub height: u32,
    /// The distance between two consecutive baselines (the largest, should they differ); 0 for a
    /// run of one line.
    pub line_advance: u32,
    /// The ink height of one line box: the tallest ascent plus the deepest descent over the run's
    /// lines. A run of uniform advance has `height == (lines - 1) * line_advance + line_height`,
    /// which is the budget arithmetic of MEDUI-DEC-012.
    pub line_height: u32,
}

/// How many pixels a run paints, from its baked coverage: what a verifier expects to find drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextRunInk {
    /// Pixels some glyph of the run covers by at least [`TextRunInk::VISIBLE_COVERAGE`] of 255.
    pub visible: u32,
    /// Pixels some glyph of the run covers at all: nothing else of the run can change a pixel.
    pub painted: u32,
}

impl TextRunInk {
    pub const VISIBLE_COVERAGE: u8 = 64;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NumericGlyphSet {
    pub id: String,
    pub locale: String,
    pub entries: Vec<NumericGlyphEntry>,
}

impl Validates for NumericGlyphSet {
    fn validate(&self) -> TrustScResult<()> {
        validate_non_empty("numeric glyph set id", &self.id)?;
        validate_locale_tag("numeric glyph set locale", &self.locale)?;
        if self.entries.is_empty() {
            return Err(ValidationError::new(
                "numeric glyph set must contain at least one entry",
            ));
        }

        let mut characters = BTreeSet::new();
        for entry in &self.entries {
            if !characters.insert(entry.character) {
                return Err(ValidationError::new(
                    "numeric glyph set contains duplicate characters",
                ));
            }
        }

        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NumericTemplate {
    pub id: String,
    pub locale: String,
    /// Optional approved run rendered before the digits. `None` means the digits start the
    /// rendering — required for pure numeric displays (scores, clocks), since approved strings
    /// cannot be empty or whitespace and therefore cannot stand in for an absent affix.
    pub prefix_run_id: Option<String>,
    /// Optional approved run rendered after the digits (same rationale as `prefix_run_id`).
    pub suffix_run_id: Option<String>,
    pub glyph_set_id: String,
    pub max_chars: u8,
    pub allow_negative: bool,
}

impl Validates for NumericTemplate {
    fn validate(&self) -> TrustScResult<()> {
        validate_non_empty("numeric template id", &self.id)?;
        validate_locale_tag("numeric template locale", &self.locale)?;
        if let Some(prefix_run_id) = &self.prefix_run_id {
            validate_non_empty("numeric template prefix_run_id", prefix_run_id)?;
        }
        if let Some(suffix_run_id) = &self.suffix_run_id {
            validate_non_empty("numeric template suffix_run_id", suffix_run_id)?;
        }
        validate_non_empty("numeric template glyph_set_id", &self.glyph_set_id)?;
        if self.max_chars == 0 {
            return Err(ValidationError::new(
                "numeric template max_chars must be positive",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeterminismEvidence {
    pub package_sha256: String,
    pub toolchain_id: String,
    pub unicode_version: String,
    pub build_recipe_sha256: String,
}

impl Validates for DeterminismEvidence {
    fn validate(&self) -> TrustScResult<()> {
        validate_non_empty("package sha256", &self.package_sha256)?;
        validate_non_empty("toolchain_id", &self.toolchain_id)?;
        validate_non_empty("unicode_version", &self.unicode_version)?;
        validate_non_empty("build_recipe_sha256", &self.build_recipe_sha256)?;

        if !is_sha256(&self.package_sha256) || !is_sha256(&self.build_recipe_sha256) {
            return Err(ValidationError::new(
                "determinism evidence digests must be 64-character lowercase hexadecimal values",
            ));
        }

        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextPackage {
    pub fonts: Vec<FontAsset>,
    pub approved_strings: Vec<ApprovedString>,
    pub atlases: Vec<TextureAtlas>,
    pub atlas_glyphs: Vec<AtlasGlyph>,
    pub runs: Vec<CompiledTextRun>,
    pub numeric_glyph_sets: Vec<NumericGlyphSet>,
    pub numeric_templates: Vec<NumericTemplate>,
    pub evidence: DeterminismEvidence,
}

impl TextPackage {
    /// `<family>-<pixel height>px` of the first font asset: how an approval names this package.
    pub fn package_id(&self) -> Option<String> {
        self.fonts
            .first()
            .map(|font| format!("{}-{}px", font.family, font.pixel_height))
    }

    /// The SHA-256 of the content as it is now, in the form `evidence.package_sha256` records.
    /// `None` when a field holds a delimiter of that form. Allocates nothing.
    pub fn content_sha256(&self) -> Option<[u8; 32]> {
        let mut hasher = TextPackageHasher::new();
        for font in &self.fonts {
            hasher.font(
                &font.family,
                &font.source_path,
                &font.sha256,
                font.face_index,
                font.pixel_height,
                font.locales.iter().map(String::as_str),
            );
        }
        for string in &self.approved_strings {
            hasher.approved_string(
                &string.id,
                &string.locale,
                string.direction == TextDirection::RightToLeft,
                &string.value,
            );
        }
        for atlas in &self.atlases {
            hasher.atlas(atlas.width, atlas.height, &atlas.pixels);
        }
        for glyph in &self.atlas_glyphs {
            hasher.atlas_glyph(glyph);
        }
        for run in &self.runs {
            hasher.run(
                &run.id,
                &run.source_string_id,
                &run.locale,
                run.bidi_level,
                &run.glyphs,
            );
        }
        for set in &self.numeric_glyph_sets {
            hasher.glyph_set(&set.id, &set.locale, &set.entries);
        }
        for template in &self.numeric_templates {
            hasher.template(
                &template.id,
                &template.locale,
                template.prefix_run_id.as_deref(),
                template.suffix_run_id.as_deref(),
                &template.glyph_set_id,
                template.max_chars,
                template.allow_negative,
            );
        }
        hasher.finish(
            &self.evidence.toolchain_id,
            &self.evidence.unicode_version,
            &self.evidence.build_recipe_sha256,
        )
    }

    /// The content digest, provided the determinism evidence records exactly it.
    pub fn verified_sha256(&self) -> Option<[u8; 32]> {
        self.content_sha256()
            .filter(|digest| parse_sha256(&self.evidence.package_sha256) == Some(*digest))
    }

    /// Succeeds only when the content still matches the evidence and `approvals` holds exactly
    /// this locale, package id and digest. Allocates only to describe a refusal.
    pub fn require_approval(
        &self,
        approvals: &[PackageApproval],
        locale: &str,
    ) -> TrustScResult<()> {
        let approved = self.verified_sha256().is_some_and(|digest| {
            self.fonts.first().is_some_and(|font| {
                approvals.iter().any(|approval| {
                    approval.locale == locale
                        && approval.sha256 == digest
                        && is_font_package_id(approval.package_id, &font.family, font.pixel_height)
                })
            })
        });
        if approved {
            return Ok(());
        }
        Err(ValidationError::with_code(
            PACKAGE_NOT_APPROVED,
            format!("text package is not approved for this screen in locale {locale:?}"),
        ))
    }

    pub fn find_approved_string(&self, string_id: &str, locale: &str) -> Option<&ApprovedString> {
        self.approved_strings
            .iter()
            .find(|entry| entry.id == string_id && entry.locale == locale)
    }

    pub fn find_run(&self, run_id: &str) -> Option<&CompiledTextRun> {
        self.runs.iter().find(|run| run.id == run_id)
    }

    pub fn find_run_for_string(&self, string_id: &str, locale: &str) -> Option<&CompiledTextRun> {
        self.runs
            .iter()
            .find(|run| run.source_string_id == string_id && run.locale == locale)
    }

    pub fn find_template(&self, template_id: &str) -> Option<&NumericTemplate> {
        self.numeric_templates
            .iter()
            .find(|template| template.id == template_id)
    }

    pub fn find_numeric_glyph_set(&self, glyph_set_id: &str) -> Option<&NumericGlyphSet> {
        self.numeric_glyph_sets
            .iter()
            .find(|glyph_set| glyph_set.id == glyph_set_id)
    }

    pub fn find_glyph(&self, atlas_index: u16, glyph_id: u32) -> Option<&AtlasGlyph> {
        self.atlas_glyphs
            .iter()
            .find(|glyph| glyph.atlas_index == atlas_index && glyph.glyph_id == glyph_id)
    }

    /// The sorted, deduplicated union of every font asset's declared locales — the list
    /// ADR-016's `--verify-ui --locales=all` iterates, so a locale added to any font is
    /// automatically picked up by verification without further wiring.
    pub fn locales(&self) -> Vec<String> {
        self.declared_locales()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    fn declared_locales(&self) -> BTreeSet<&str> {
        self.fonts
            .iter()
            .flat_map(|font| font.locales.iter().map(String::as_str))
            .collect()
    }

    pub fn measure_run_bounds(&self, run: &CompiledTextRun) -> TrustScResult<TextRunBounds> {
        trustsc_text_static::layout::run_bounds(&run.glyphs, |atlas_index, glyph_id| {
            self.find_glyph(atlas_index, glyph_id)
        })
        .map_err(|error| ValidationError::new(error.to_string()))
    }

    /// Counts the pixels a run paints when drawn texel for texel. A pixel several glyphs share is
    /// counted once, with the largest of their coverages.
    pub fn run_ink(&self, run: &CompiledTextRun) -> TrustScResult<TextRunInk> {
        let mut coverage = BTreeMap::new();
        for glyph in &run.glyphs {
            let atlas_glyph = self
                .find_glyph(glyph.atlas_index, glyph.glyph_id)
                .ok_or_else(|| ValidationError::new("text run names an unknown glyph"))?;
            let atlas = self
                .atlases
                .get(usize::from(atlas_glyph.atlas_index))
                .ok_or_else(|| ValidationError::new("atlas glyph names an unknown atlas"))?;
            for row in 0..atlas_glyph.height {
                for column in 0..atlas_glyph.width {
                    let x = u32::from(atlas_glyph.x) + u32::from(column);
                    let y = u32::from(atlas_glyph.y) + u32::from(row);
                    let texel = (x < u32::from(atlas.width))
                        .then(|| atlas.pixels.get((y * u32::from(atlas.width) + x) as usize))
                        .flatten()
                        .copied()
                        .ok_or_else(|| ValidationError::new("atlas glyph leaves its atlas"))?;
                    if texel == 0 {
                        continue;
                    }
                    let position = (
                        i64::from(glyph.x) + i64::from(column),
                        i64::from(glyph.y) + i64::from(row),
                    );
                    let covered: &mut u8 = coverage.entry(position).or_default();
                    *covered = (*covered).max(texel);
                }
            }
        }
        let count = |pixels: usize| {
            u32::try_from(pixels).map_err(|_| ValidationError::new("text run ink overflows"))
        };
        Ok(TextRunInk {
            visible: count(
                coverage
                    .values()
                    .filter(|covered| **covered >= TextRunInk::VISIBLE_COVERAGE)
                    .count(),
            )?,
            painted: count(coverage.len())?,
        })
    }

    /// Measures a run line by line. A line is the glyphs sharing a baseline, `y + bearing_y`; the
    /// bake writes one baseline per line (ADR-010). A run on one baseline measures exactly as
    /// [`measure_run_bounds`](Self::measure_run_bounds).
    pub fn measure_run(&self, run: &CompiledTextRun) -> TrustScResult<TextRunMeasure> {
        let bounds = self.measure_run_bounds(run)?;
        let overflow = || ValidationError::new("text run measure overflows");

        // (baseline, glyph, atlas glyph)
        let mut placed = Vec::with_capacity(run.glyphs.len());
        for glyph in &run.glyphs {
            let atlas = self
                .find_glyph(glyph.atlas_index, glyph.glyph_id)
                .ok_or_else(|| ValidationError::new("text run names an unknown glyph"))?;
            let baseline = glyph
                .y
                .checked_add(i32::from(atlas.bearing_y))
                .ok_or_else(overflow)?;
            placed.push((i64::from(baseline), glyph, atlas));
        }
        let lines: Vec<_> = placed.chunk_by(|left, right| left.0 == right.0).collect();
        if lines.len() <= 1 {
            return Ok(TextRunMeasure {
                lines: 1,
                width: bounds.width(),
                height: bounds.height(),
                line_advance: 0,
                line_height: bounds.height(),
            });
        }

        let (mut left, mut right, mut top, mut bottom) = (0i64, 0i64, 0i64, 0i64);
        for (index, line) in lines.iter().enumerate() {
            let mut pen = 0i64;
            for (position, (baseline, glyph, atlas)) in line.iter().enumerate() {
                left = left.min(i64::from(glyph.x));
                right = right.max(i64::from(glyph.x) + i64::from(atlas.width));
                top = top.min(i64::from(glyph.y) - baseline);
                bottom = bottom.max(i64::from(glyph.y) + i64::from(atlas.height) - baseline);
                // The last glyph of a broken line records the pen's return to zero instead of
                // its own advance.
                let returns = position + 1 == line.len() && index + 1 < lines.len();
                pen += i64::from(if returns { atlas.advance_x } else { glyph.advance_x });
            }
            right = right.max(pen);
        }
        let baselines = lines.iter().map(|line| line[0].0);
        let span = baselines.clone().max().unwrap_or(0) - baselines.clone().min().unwrap_or(0);
        let advance = baselines
            .clone()
            .zip(baselines.skip(1))
            .map(|(above, below)| (below - above).abs())
            .max()
            .unwrap_or(0);
        Ok(TextRunMeasure {
            lines: u32::try_from(lines.len()).map_err(|_| overflow())?,
            width: u32::try_from(right - left).map_err(|_| overflow())?,
            height: u32::try_from(span + bottom - top).map_err(|_| overflow())?,
            line_advance: u32::try_from(advance).map_err(|_| overflow())?,
            line_height: u32::try_from(bottom - top).map_err(|_| overflow())?,
        })
    }
}

impl Validates for TextPackage {
    fn validate(&self) -> TrustScResult<()> {
        if self.fonts.is_empty() {
            return Err(ValidationError::new(
                "text package must contain at least one font asset",
            ));
        }
        if self.approved_strings.is_empty() {
            return Err(ValidationError::new(
                "text package must contain at least one approved string",
            ));
        }
        if self.atlases.is_empty() {
            return Err(ValidationError::new(
                "text package must contain at least one atlas",
            ));
        }
        if self.runs.is_empty() {
            return Err(ValidationError::new(
                "text package must contain at least one compiled run",
            ));
        }

        for font in &self.fonts {
            font.validate()?;
        }
        for approved_string in &self.approved_strings {
            approved_string.validate()?;
        }
        for atlas in &self.atlases {
            atlas.validate()?;
        }
        for run in &self.runs {
            run.validate()?;
        }
        for glyph_set in &self.numeric_glyph_sets {
            glyph_set.validate()?;
        }
        for template in &self.numeric_templates {
            template.validate()?;
        }
        self.evidence.validate()?;

        let declared_locales = self.declared_locales();
        for approved_string in &self.approved_strings {
            if !declared_locales.contains(approved_string.locale.as_str()) {
                return Err(ValidationError::new(format!(
                    "approved string {} declares locale {} not present in any font asset",
                    approved_string.id, approved_string.locale
                )));
            }
        }
        for run in &self.runs {
            if !declared_locales.contains(run.locale.as_str()) {
                return Err(ValidationError::new(format!(
                    "compiled text run {} declares locale {} not present in any font asset",
                    run.id, run.locale
                )));
            }
        }

        ensure_unique_pairs(
            self.approved_strings
                .iter()
                .map(|entry| (entry.id.as_str(), entry.locale.as_str())),
            "approved string id/locale",
        )?;
        ensure_unique_ids(self.runs.iter().map(|entry| entry.id.as_str()), "compiled run")?;
        ensure_unique_pairs(
            self.runs
                .iter()
                .map(|entry| (entry.source_string_id.as_str(), entry.locale.as_str())),
            "compiled run source_string_id/locale",
        )?;
        ensure_unique_ids(
            self.numeric_glyph_sets
                .iter()
                .map(|entry| entry.id.as_str()),
            "numeric glyph set",
        )?;
        ensure_unique_ids(
            self.numeric_templates.iter().map(|entry| entry.id.as_str()),
            "numeric template",
        )?;

        for run in &self.runs {
            if self
                .find_approved_string(&run.source_string_id, &run.locale)
                .is_none()
            {
                return Err(ValidationError::new(
                    "compiled run references an unknown approved string for its locale",
                ));
            }

            for glyph in &run.glyphs {
                if self.find_glyph(glyph.atlas_index, glyph.glyph_id).is_none() {
                    return Err(ValidationError::new(
                        "compiled run references an unknown atlas glyph",
                    ));
                }
            }
        }

        for glyph_set in &self.numeric_glyph_sets {
            for entry in &glyph_set.entries {
                if self.find_glyph(entry.atlas_index, entry.glyph_id).is_none() {
                    return Err(ValidationError::new(
                        "numeric glyph set references an unknown atlas glyph",
                    ));
                }
            }
        }

        for template in &self.numeric_templates {
            let prefix_missing = template
                .prefix_run_id
                .as_deref()
                .is_some_and(|run_id| self.find_run(run_id).is_none());
            let suffix_missing = template
                .suffix_run_id
                .as_deref()
                .is_some_and(|run_id| self.find_run(run_id).is_none());
            if prefix_missing || suffix_missing {
                return Err(ValidationError::new(
                    "numeric template references an unknown run",
                ));
            }
            if self
                .find_numeric_glyph_set(&template.glyph_set_id)
                .is_none()
            {
                return Err(ValidationError::new(
                    "numeric template references an unknown numeric glyph set",
                ));
            }
        }

        Ok(())
    }
}

fn ensure_unique_ids<'a>(ids: impl IntoIterator<Item = &'a str>, label: &str) -> TrustScResult<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id.to_string()) {
            return Err(ValidationError::new(format!("{label} ids must be unique")));
        }
    }
    Ok(())
}

fn ensure_unique_pairs<'a>(
    pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
    label: &str,
) -> TrustScResult<()> {
    let mut seen = BTreeSet::new();
    for (left, right) in pairs {
        let composite = format!("{left}\u{0}{right}");
        if !seen.insert(composite) {
            return Err(ValidationError::new(format!("{label} pairs must be unique")));
        }
    }
    Ok(())
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_tag_grammar() {
        let longest = "en-aaaaaaaa-bbbbbbbb-cccccccc-ddddd";
        assert_eq!(longest.len(), MAX_LOCALE_TAG_LENGTH);
        for tag in ["en", "fra", "en-US", "en-us", "zh-Hans-CN", "es-419", "de-DE-1996", longest] {
            assert!(is_locale_tag(tag), "{tag:?} should be accepted");
        }

        let too_long = format!("{longest}d");
        assert_eq!(too_long.len(), 36);
        for tag in [
            "", "e", "en_US", "en-", "-US", "en-U", "english", "engl", &too_long, "en US",
            "EN-us ", " en", "en--US", "e1", "en-ABCDEFGHI", "en/US", "../etc", "en\nUS",
            "en\0US", "\u{e9}n",
        ] {
            assert!(!is_locale_tag(tag), "{tag:?} should be rejected");
            let error = validate_locale_tag("locale", tag).expect_err(tag);
            assert_eq!(error.code(), Some(MALFORMED_LOCALE_TAG));
        }
    }

    #[test]
    fn package_validation_refuses_a_malformed_locale_wherever_it_appears() {
        let breakages: [fn(&mut TextPackage); 3] = [
            |package| package.fonts[0].locales.push("en_US".to_string()),
            |package| package.approved_strings[0].locale = "en_US".to_string(),
            |package| package.runs[0].locale = "en_US".to_string(),
        ];
        for breakage in breakages {
            let mut package = minimal_package();
            breakage(&mut package);
            let error = package.validate().expect_err("malformed locale");
            assert_eq!(error.code(), Some(MALFORMED_LOCALE_TAG));
        }
    }

    #[test]
    fn run_ink_counts_each_covered_pixel_once_with_its_largest_coverage() {
        let mut package = minimal_package();
        package.atlases[0] = TextureAtlas { width: 2, height: 2, pixels: vec![0, 63, 64, 255] };
        package.atlas_glyphs[0].width = 2;
        package.atlas_glyphs[0].height = 2;
        let mut run = package.runs[0].clone();
        let ink = |visible, painted| TextRunInk { visible, painted };
        assert_eq!(package.run_ink(&run).unwrap(), ink(2, 3));

        // The same glyph one pixel to the right: its transparent texel lands on a painted pixel,
        // and the pixel covered by 255 and by 64 counts once.
        run.glyphs.push(CompiledGlyph { x: 1, ..run.glyphs[0] });
        assert_eq!(package.run_ink(&run).unwrap(), ink(3, 5));

        run.glyphs[0].glyph_id = 2;
        assert!(package.run_ink(&run).is_err());
    }

    #[test]
    fn rejects_invalid_sha256() {
        let font = FontAsset {
            family: "Approved Sans".to_string(),
            source_path: "fonts/approved.ttf".to_string(),
            sha256: "abc".to_string(),
            face_index: 0,
            pixel_height: 32,
            locales: vec!["en-US".to_string()],
        };

        assert!(font.validate().is_err());
    }

    #[test]
    fn validates_minimal_package() {
        let package = TextPackage {
            fonts: vec![FontAsset {
                family: "Approved Sans".to_string(),
                source_path: "fonts/approved.ttf".to_string(),
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                face_index: 0,
                pixel_height: 32,
                locales: vec!["en-US".to_string()],
            }],
            approved_strings: vec![ApprovedString {
                id: "STR-HELLO".to_string(),
                locale: "en-US".to_string(),
                value: "Hello".to_string(),
                direction: TextDirection::LeftToRight,
            }],
            atlases: vec![TextureAtlas {
                width: 2,
                height: 2,
                pixels: vec![1, 2, 3, 4],
            }],
            atlas_glyphs: vec![AtlasGlyph {
                atlas_index: 0,
                glyph_id: 1,
                x: 0,
                y: 0,
                width: 1,
                height: 1,
                bearing_x: 0,
                bearing_y: 0,
                advance_x: 8,
            }],
            runs: vec![CompiledTextRun {
                id: "RUN-HELLO".to_string(),
                source_string_id: "STR-HELLO".to_string(),
                locale: "en-US".to_string(),
                bidi_level: 0,
                glyphs: vec![CompiledGlyph {
                    atlas_index: 0,
                    glyph_id: 1,
                    x: 0,
                    y: 0,
                    advance_x: 8,
                }],
            }],
            numeric_glyph_sets: vec![],
            numeric_templates: vec![],
            evidence: DeterminismEvidence {
                package_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                toolchain_id: "rust-1.87.0".to_string(),
                unicode_version: "15.1.0".to_string(),
                build_recipe_sha256:
                    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210".to_string(),
            },
        };

        assert!(package.validate().is_ok());
    }

    #[test]
    fn validates_multiple_locales_for_the_same_translation_key() {
        let mut package = TextPackage {
            fonts: vec![FontAsset {
                family: "Approved Sans".to_string(),
                source_path: "fonts/approved.ttf".to_string(),
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                face_index: 0,
                pixel_height: 16,
                locales: vec!["en-US".to_string(), "fr-FR".to_string()],
            }],
            approved_strings: vec![
                ApprovedString {
                    id: "STR-HELLO".to_string(),
                    locale: "en-US".to_string(),
                    value: "Hello".to_string(),
                    direction: TextDirection::LeftToRight,
                },
                ApprovedString {
                    id: "STR-HELLO".to_string(),
                    locale: "fr-FR".to_string(),
                    value: "Bonjour".to_string(),
                    direction: TextDirection::LeftToRight,
                },
            ],
            atlases: vec![TextureAtlas {
                width: 2,
                height: 2,
                pixels: vec![1, 2, 3, 4],
            }],
            atlas_glyphs: vec![AtlasGlyph {
                atlas_index: 0,
                glyph_id: 1,
                x: 0,
                y: 0,
                width: 1,
                height: 1,
                bearing_x: 0,
                bearing_y: 0,
                advance_x: 8,
            }],
            runs: vec![
                CompiledTextRun {
                    id: "RUN-HELLO-EN".to_string(),
                    source_string_id: "STR-HELLO".to_string(),
                    locale: "en-US".to_string(),
                    bidi_level: 0,
                    glyphs: vec![CompiledGlyph {
                        atlas_index: 0,
                        glyph_id: 1,
                        x: 0,
                        y: 0,
                        advance_x: 8,
                    }],
                },
                CompiledTextRun {
                    id: "RUN-HELLO-FR".to_string(),
                    source_string_id: "STR-HELLO".to_string(),
                    locale: "fr-FR".to_string(),
                    bidi_level: 0,
                    glyphs: vec![CompiledGlyph {
                        atlas_index: 0,
                        glyph_id: 1,
                        x: 0,
                        y: 0,
                        advance_x: 8,
                    }],
                },
            ],
            numeric_glyph_sets: vec![],
            numeric_templates: vec![],
            evidence: DeterminismEvidence {
                package_sha256:
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                        .to_string(),
                toolchain_id: "rust-1.87.0".to_string(),
                unicode_version: "15.1.0".to_string(),
                build_recipe_sha256:
                    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
                        .to_string(),
            },
        };

        assert!(package.validate().is_ok());

        package.runs[1].id = "RUN-HELLO-EN".to_string();
        assert!(package.validate().is_err());
    }

    #[test]
    fn measures_text_run_bounds_from_logical_and_pixel_extents() {
        let package = TextPackage {
            fonts: vec![FontAsset {
                family: "Approved Sans".to_string(),
                source_path: "fonts/approved.ttf".to_string(),
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                face_index: 0,
                pixel_height: 16,
                locales: vec!["en-US".to_string()],
            }],
            approved_strings: vec![ApprovedString {
                id: "STR-HELLO".to_string(),
                locale: "en-US".to_string(),
                value: "Hello".to_string(),
                direction: TextDirection::LeftToRight,
            }],
            atlases: vec![TextureAtlas {
                width: 4,
                height: 4,
                pixels: vec![1; 16],
            }],
            atlas_glyphs: vec![
                AtlasGlyph {
                    atlas_index: 0,
                    glyph_id: 1,
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 10,
                    bearing_x: 0,
                    bearing_y: 0,
                    advance_x: 8,
                },
                AtlasGlyph {
                    atlas_index: 0,
                    glyph_id: 2,
                    x: 0,
                    y: 0,
                    width: 6,
                    height: 12,
                    bearing_x: 0,
                    bearing_y: 0,
                    advance_x: 6,
                },
            ],
            runs: vec![CompiledTextRun {
                id: "RUN-HELLO".to_string(),
                source_string_id: "STR-HELLO".to_string(),
                locale: "en-US".to_string(),
                bidi_level: 0,
                glyphs: vec![
                    CompiledGlyph {
                        atlas_index: 0,
                        glyph_id: 1,
                        x: -1,
                        y: 2,
                        advance_x: 8,
                    },
                    CompiledGlyph {
                        atlas_index: 0,
                        glyph_id: 2,
                        x: 8,
                        y: 0,
                        advance_x: 6,
                    },
                ],
            }],
            numeric_glyph_sets: vec![],
            numeric_templates: vec![],
            evidence: DeterminismEvidence {
                package_sha256:
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                        .to_string(),
                toolchain_id: "rust-1.87.0".to_string(),
                unicode_version: "15.1.0".to_string(),
                build_recipe_sha256:
                    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
                        .to_string(),
            },
        };

        let bounds = package
            .measure_run_bounds(package.find_run("RUN-HELLO").expect("run should exist"))
            .expect("run bounds should be measured");

        assert_eq!(bounds.min_x, -1);
        assert_eq!(bounds.min_y, 0);
        assert_eq!(bounds.max_x, 14);
        assert_eq!(bounds.max_y, 12);
        assert_eq!(bounds.width(), 15);
        assert_eq!(bounds.height(), 12);
    }

    #[test]
    fn locales_are_sorted_and_deduplicated_across_fonts() {
        let mut package = minimal_package();
        package.fonts.push(FontAsset {
            family: "Approved Serif".to_string(),
            source_path: "fonts/approved-serif.ttf".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                .to_string(),
            face_index: 0,
            pixel_height: 32,
            locales: vec!["fr-FR".to_string(), "en-US".to_string(), "de-DE".to_string()],
        });

        assert_eq!(
            package.locales(),
            vec!["de-DE".to_string(), "en-US".to_string(), "fr-FR".to_string()]
        );
    }

    #[test]
    fn rejects_approved_string_with_undeclared_locale() {
        let mut package = minimal_package();
        package.approved_strings[0].locale = "fr-FR".to_string();
        package.runs[0].locale = "fr-FR".to_string();

        let error = package
            .validate()
            .expect_err("approved string locale must be declared by a font");
        assert_eq!(
            error.to_string(),
            "approved string STR-HELLO declares locale fr-FR not present in any font asset"
        );
    }

    #[test]
    fn rejects_compiled_run_with_undeclared_locale() {
        let mut package = minimal_package();
        package.runs[0].locale = "fr-FR".to_string();

        let error = package
            .validate()
            .expect_err("compiled run locale must be declared by a font");
        assert_eq!(
            error.to_string(),
            "compiled text run RUN-HELLO declares locale fr-FR not present in any font asset"
        );
    }

    fn minimal_package() -> TextPackage {
        TextPackage {
            fonts: vec![FontAsset {
                family: "Approved Sans".to_string(),
                source_path: "fonts/approved.ttf".to_string(),
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                face_index: 0,
                pixel_height: 32,
                locales: vec!["en-US".to_string()],
            }],
            approved_strings: vec![ApprovedString {
                id: "STR-HELLO".to_string(),
                locale: "en-US".to_string(),
                value: "Hello".to_string(),
                direction: TextDirection::LeftToRight,
            }],
            atlases: vec![TextureAtlas {
                width: 2,
                height: 2,
                pixels: vec![1, 2, 3, 4],
            }],
            atlas_glyphs: vec![AtlasGlyph {
                atlas_index: 0,
                glyph_id: 1,
                x: 0,
                y: 0,
                width: 1,
                height: 1,
                bearing_x: 0,
                bearing_y: 0,
                advance_x: 8,
            }],
            runs: vec![CompiledTextRun {
                id: "RUN-HELLO".to_string(),
                source_string_id: "STR-HELLO".to_string(),
                locale: "en-US".to_string(),
                bidi_level: 0,
                glyphs: vec![CompiledGlyph {
                    atlas_index: 0,
                    glyph_id: 1,
                    x: 0,
                    y: 0,
                    advance_x: 8,
                }],
            }],
            numeric_glyph_sets: vec![],
            numeric_templates: vec![],
            evidence: DeterminismEvidence {
                package_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                toolchain_id: "rust-1.87.0".to_string(),
                unicode_version: "15.1.0".to_string(),
                build_recipe_sha256:
                    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210".to_string(),
            },
        }
    }
}
