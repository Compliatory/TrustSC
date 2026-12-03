//! The compiled monitor screen binds to the packages it was compiled against and to nothing else
//! (ADR-010, amendment on package approvals), on the heap text path and on the static one.

trustsc::include_medui_screen!();

use trustsc::realtime::ScreenBindings;
use trustsc::screen_text::{BoundedScreenTextLayout, ScreenTextLayout};
use trustsc::{
    ImagePackage, PACKAGE_NOT_APPROVED, TextDirection, TextPackage, TrustScResult,
    default_display_text_packages, default_image_packages, default_standard_text_package,
};
use trustsc_text_static::{
    StaticApprovedString, StaticAtlas, StaticFont, StaticGlyphSet, StaticRun, StaticTemplate,
    StaticTextPackage, TextError,
};

fn leak(value: &str) -> &'static str {
    value.to_string().leak()
}

/// The static form of a heap package, field for field.
fn as_static(package: &TextPackage) -> &'static StaticTextPackage<'static> {
    Box::leak(Box::new(StaticTextPackage {
        fonts: package
            .fonts
            .iter()
            .map(|font| StaticFont {
                family: leak(&font.family),
                source_path: leak(&font.source_path),
                sha256: leak(&font.sha256),
                face_index: font.face_index,
                pixel_height: font.pixel_height,
                locales: font.locales.iter().map(|l| leak(l)).collect::<Vec<_>>().leak(),
            })
            .collect::<Vec<_>>()
            .leak(),
        approved_strings: package
            .approved_strings
            .iter()
            .map(|string| StaticApprovedString {
                id: leak(&string.id),
                locale: leak(&string.locale),
                value: leak(&string.value),
                right_to_left: string.direction == TextDirection::RightToLeft,
            })
            .collect::<Vec<_>>()
            .leak(),
        atlases: package
            .atlases
            .iter()
            .map(|atlas| StaticAtlas {
                width: atlas.width,
                height: atlas.height,
                pixels: atlas.pixels.clone().leak(),
            })
            .collect::<Vec<_>>()
            .leak(),
        atlas_glyphs: package.atlas_glyphs.clone().leak(),
        runs: package
            .runs
            .iter()
            .map(|run| StaticRun {
                id: leak(&run.id),
                source_string_id: leak(&run.source_string_id),
                locale: leak(&run.locale),
                bidi_level: run.bidi_level,
                glyphs: run.glyphs.clone().leak(),
            })
            .collect::<Vec<_>>()
            .leak(),
        numeric_glyph_sets: package
            .numeric_glyph_sets
            .iter()
            .map(|set| StaticGlyphSet {
                id: leak(&set.id),
                locale: leak(&set.locale),
                entries: set.entries.clone().leak(),
            })
            .collect::<Vec<_>>()
            .leak(),
        numeric_templates: package
            .numeric_templates
            .iter()
            .map(|template| StaticTemplate {
                id: leak(&template.id),
                locale: leak(&template.locale),
                prefix_run_id: template.prefix_run_id.as_deref().map(leak),
                suffix_run_id: template.suffix_run_id.as_deref().map(leak),
                glyph_set_id: leak(&template.glyph_set_id),
                max_chars: template.max_chars,
                allow_negative: template.allow_negative,
            })
            .collect::<Vec<_>>()
            .leak(),
        package_sha256: leak(&package.evidence.package_sha256),
        toolchain_id: leak(&package.evidence.toolchain_id),
        unicode_version: leak(&package.evidence.unicode_version),
        build_recipe_sha256: leak(&package.evidence.build_recipe_sha256),
    }))
}

fn standard() -> TextPackage {
    default_standard_text_package().expect("standard package")
}

/// The standard package with exactly one byte of content changed and its evidence untouched.
fn one_byte_changed() -> [TextPackage; 2] {
    let mut atlas = standard();
    atlas.atlases[0].pixels[0] ^= 1;
    let mut string = standard();
    let value = &mut string.approved_strings[0].value;
    let last = value.pop().expect("approved strings are not empty");
    value.push(if last == 'x' { 'y' } else { 'x' });
    [atlas, string]
}

/// As re-baked: other content, evidence that matches it.
fn rebaked() -> TextPackage {
    let [_, mut package] = one_byte_changed();
    package.evidence.package_sha256 = package
        .content_sha256()
        .expect("digest")
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    package
}

fn refused<T: std::fmt::Debug>(result: TrustScResult<T>) {
    let error = result.expect_err("must be refused");
    assert_eq!(error.code(), Some(PACKAGE_NOT_APPROVED), "{error}");
}

fn heap(package: TextPackage, locale: &str) {
    let screen = medui_screen::screen();
    refused(BoundedScreenTextLayout::<32, 256>::from_validated_package(screen, &package, locale));
    refused(ScreenBindings::from_screen(
        screen,
        package.clone(),
        default_display_text_packages().expect("displays"),
        &default_image_packages().expect("images"),
        locale,
    ));
    refused(ScreenTextLayout::from_screen(screen, package, locale));
}

fn bind(displays: Vec<TextPackage>, images: &[ImagePackage]) -> TrustScResult<ScreenBindings> {
    ScreenBindings::from_screen(medui_screen::screen(), standard(), displays, images, "en-US")
}

#[test]
fn the_committed_packages_bind_in_every_approved_locale() {
    let screen = medui_screen::screen();
    for locale in ["en-US", "fr-FR"] {
        ScreenTextLayout::from_screen(screen, standard(), locale).expect("heap");
        ScreenBindings::from_screen(
            screen,
            standard(),
            default_display_text_packages().expect("displays"),
            &default_image_packages().expect("images"),
            locale,
        )
        .expect("bindings");
        as_static(&standard())
            .validate()
            .expect("valid")
            .require_approval(screen.approved_text_packages, locale)
            .expect("static");
    }
}

#[test]
fn a_changed_text_package_is_refused_on_the_heap_path() {
    let [atlas, string] = one_byte_changed();
    for package in [atlas, string, rebaked()] {
        heap(package, "en-US");
    }
}

#[test]
fn a_changed_text_package_is_refused_on_the_static_path() {
    let [atlas, string] = one_byte_changed();
    for package in [atlas, string, rebaked()] {
        let valid = as_static(&package).validate().expect("still a well-formed package");
        assert_eq!(
            valid.require_approval(medui_screen::screen().approved_text_packages, "en-US"),
            Err(TextError::PackageNotApproved)
        );
    }
}

#[test]
fn locale_id_and_digest_are_each_compared() {
    let screen = medui_screen::screen();
    let package = as_static(&standard()).validate().expect("valid");
    let approved = screen.approved_text_packages[0];
    for wrong in [
        trustsc::PackageApproval { locale: "en-us", ..approved },
        trustsc::PackageApproval { package_id: "Roboto-16", ..approved },
        trustsc::PackageApproval { package_id: "Roboto-16pxx", ..approved },
        trustsc::PackageApproval { sha256: [1; 32], ..approved },
    ] {
        assert_eq!(
            package.require_approval(&[wrong], "en-US"),
            Err(TextError::PackageNotApproved),
            "{wrong:?}"
        );
    }
    assert_eq!(package.require_approval(&[], "en-US"), Err(TextError::PackageNotApproved));
}

#[test]
fn a_changed_display_or_image_package_is_refused() {
    let images = default_image_packages().expect("images");
    let mut displays = default_display_text_packages().expect("displays");
    for display in &mut displays {
        display.atlases[0].pixels[0] ^= 1;
    }
    refused(bind(displays, &images));

    let mut changed = images.clone();
    changed[0].pixels[0] ^= 1;
    refused(bind(default_display_text_packages().expect("displays"), &changed));
}
