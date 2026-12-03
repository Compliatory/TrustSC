use arrayvec::ArrayVec;

use crate::{
    AtlasGlyph, CompiledGlyph, GlyphDrawCommand, NumericGlyphEntry, TextError, TextRunBounds,
    layout, validate,
};

#[derive(Clone, Copy, Debug)]
pub struct StaticFont<'a> {
    pub family: &'a str,
    pub source_path: &'a str,
    pub sha256: &'a str,
    pub face_index: u32,
    pub pixel_height: u16,
    pub locales: &'a [&'a str],
}

#[derive(Clone, Copy, Debug)]
pub struct StaticApprovedString<'a> {
    pub id: &'a str,
    pub locale: &'a str,
    pub value: &'a str,
    pub right_to_left: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct StaticAtlas<'a> {
    pub width: u16,
    pub height: u16,
    pub pixels: &'a [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct StaticRun<'a> {
    pub id: &'a str,
    pub source_string_id: &'a str,
    pub locale: &'a str,
    pub bidi_level: u8,
    pub glyphs: &'a [CompiledGlyph],
}

#[derive(Clone, Copy, Debug)]
pub struct StaticGlyphSet<'a> {
    pub id: &'a str,
    pub locale: &'a str,
    pub entries: &'a [NumericGlyphEntry],
}

#[derive(Clone, Copy, Debug)]
pub struct StaticTemplate<'a> {
    pub id: &'a str,
    pub locale: &'a str,
    pub prefix_run_id: Option<&'a str>,
    pub suffix_run_id: Option<&'a str>,
    pub glyph_set_id: &'a str,
    pub max_chars: u8,
    pub allow_negative: bool,
}

/// The borrowed form of a text package. Generated code declares one as a `const` or `static`, so
/// it lives in read-only memory.
#[derive(Clone, Copy, Debug)]
pub struct StaticTextPackage<'a> {
    pub fonts: &'a [StaticFont<'a>],
    pub approved_strings: &'a [StaticApprovedString<'a>],
    pub atlases: &'a [StaticAtlas<'a>],
    pub atlas_glyphs: &'a [AtlasGlyph],
    pub runs: &'a [StaticRun<'a>],
    pub numeric_glyph_sets: &'a [StaticGlyphSet<'a>],
    pub numeric_templates: &'a [StaticTemplate<'a>],
    pub package_sha256: &'a str,
    pub toolchain_id: &'a str,
    pub unicode_version: &'a str,
    pub build_recipe_sha256: &'a str,
}

impl<'a> StaticTextPackage<'a> {
    /// Checks every package rule the heap-backed package enforces, without allocating. The cost is
    /// quadratic in collection sizes: do it once, at startup.
    pub fn validate(&'a self) -> Result<ValidatedTextPackage<'a>, TextError> {
        validate::package(self)?;
        Ok(ValidatedTextPackage { package: self })
    }

    pub fn find_run(&self, run_id: &str) -> Option<&StaticRun<'a>> {
        self.runs.iter().find(|run| run.id == run_id)
    }

    pub fn find_run_for_string(&self, string_id: &str, locale: &str) -> Option<&StaticRun<'a>> {
        self.runs
            .iter()
            .find(|run| run.source_string_id == string_id && run.locale == locale)
    }

    pub fn find_glyph(&self, atlas_index: u16, glyph_id: u32) -> Option<&'a AtlasGlyph> {
        self.atlas_glyphs
            .iter()
            .find(|glyph| glyph.atlas_index == atlas_index && glyph.glyph_id == glyph_id)
    }
}

/// A package that passed [`StaticTextPackage::validate`]: the only way to render from one.
#[derive(Clone, Copy, Debug)]
pub struct ValidatedTextPackage<'a> {
    package: &'a StaticTextPackage<'a>,
}

impl<'a> ValidatedTextPackage<'a> {
    pub fn package(&self) -> &'a StaticTextPackage<'a> {
        self.package
    }

    pub fn measure_run_bounds(&self, run_id: &str) -> Result<TextRunBounds, TextError> {
        let run = self.package.find_run(run_id).ok_or(TextError::UnknownRun)?;
        layout::run_bounds(run.glyphs, |atlas, id| self.package.find_glyph(atlas, id))
    }

    pub fn render_run<const MAX_COMMANDS: usize>(
        &self,
        run_id: &str,
        origin_x: i32,
        origin_y: i32,
    ) -> Result<ArrayVec<GlyphDrawCommand, MAX_COMMANDS>, TextError> {
        let run = self.package.find_run(run_id).ok_or(TextError::UnknownRun)?;
        let mut commands = ArrayVec::new();
        layout::append_run(
            &mut commands,
            run.glyphs,
            |atlas, id| self.package.find_glyph(atlas, id),
            origin_x,
            origin_y,
        )?;
        Ok(commands)
    }

    pub fn render_numeric_template<const MAX_COMMANDS: usize>(
        &self,
        template_id: &str,
        value: i64,
        origin_x: i32,
        origin_y: i32,
    ) -> Result<ArrayVec<GlyphDrawCommand, MAX_COMMANDS>, TextError> {
        let package = self.package;
        let glyph = |atlas, id| package.find_glyph(atlas, id);
        let template = package
            .numeric_templates
            .iter()
            .find(|template| template.id == template_id)
            .ok_or(TextError::UnknownTemplate)?;
        let set = self.glyph_set(template.glyph_set_id)?;
        let prefix = template
            .prefix_run_id
            .map(|id| package.find_run(id).ok_or(TextError::UnknownPrefixRun))
            .transpose()?;
        let suffix = template
            .suffix_run_id
            .map(|id| package.find_run(id).ok_or(TextError::UnknownSuffixRun))
            .transpose()?;

        let mut commands = ArrayVec::new();
        let mut cursor_x = origin_x;
        if let Some(prefix) = prefix {
            cursor_x =
                layout::append_run(&mut commands, prefix.glyphs, glyph, cursor_x, origin_y)?;
        }
        let characters =
            layout::format_integer(value, template.allow_negative, template.max_chars)?;
        cursor_x = layout::append_characters(
            &mut commands,
            set.entries,
            characters,
            glyph,
            cursor_x,
            origin_y,
        )?;
        if let Some(suffix) = suffix {
            layout::append_run(&mut commands, suffix.glyphs, glyph, cursor_x, origin_y)?;
        }
        Ok(commands)
    }

    pub fn render_clock<const MAX_COMMANDS: usize>(
        &self,
        glyph_set_id: &str,
        hours: u8,
        minutes: u8,
        seconds: u8,
        origin_x: i32,
        origin_y: i32,
    ) -> Result<ArrayVec<GlyphDrawCommand, MAX_COMMANDS>, TextError> {
        let characters = layout::clock_characters(hours, minutes, seconds)?;
        self.render_characters(glyph_set_id, characters, origin_x, origin_y)
    }

    pub fn render_date<const MAX_COMMANDS: usize>(
        &self,
        glyph_set_id: &str,
        year: u16,
        month: u8,
        day: u8,
        origin_x: i32,
        origin_y: i32,
    ) -> Result<ArrayVec<GlyphDrawCommand, MAX_COMMANDS>, TextError> {
        let characters = layout::date_characters(year, month, day)?;
        self.render_characters(glyph_set_id, characters, origin_x, origin_y)
    }

    /// The ADR-015 text-input echo path.
    pub fn render_glyph_set_text<const MAX_COMMANDS: usize>(
        &self,
        glyph_set_id: &str,
        text: &str,
        origin_x: i32,
        origin_y: i32,
    ) -> Result<ArrayVec<GlyphDrawCommand, MAX_COMMANDS>, TextError> {
        self.render_characters(glyph_set_id, text.chars(), origin_x, origin_y)
    }

    fn glyph_set(&self, id: &str) -> Result<&'a crate::StaticGlyphSet<'a>, TextError> {
        self.package
            .numeric_glyph_sets
            .iter()
            .find(|set| set.id == id)
            .ok_or(TextError::UnknownGlyphSet)
    }

    fn render_characters<const MAX_COMMANDS: usize>(
        &self,
        glyph_set_id: &str,
        characters: impl IntoIterator<Item = char>,
        origin_x: i32,
        origin_y: i32,
    ) -> Result<ArrayVec<GlyphDrawCommand, MAX_COMMANDS>, TextError> {
        let set = self.glyph_set(glyph_set_id)?;
        let mut commands = ArrayVec::new();
        layout::append_characters(
            &mut commands,
            set.entries,
            characters,
            |atlas, id| self.package.find_glyph(atlas, id),
            origin_x,
            origin_y,
        )?;
        Ok(commands)
    }
}
