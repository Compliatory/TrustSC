use super::*;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../trustsc-conformance-support/test-support/recipe_check.rs"
));

/// The parse the baker does: the recipe, then `[wrap]`, which it keeps untyped until later.
fn parse(text: &str) -> Result<(), String> {
    let recipe: BakeRecipe = toml::from_str(text).map_err(|error| error.to_string())?;
    if let Some(wrap) = recipe.wrap {
        WrapRecipe::deserialize(wrap).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[test]
fn schema_describes_the_recipe_types() {
    assert_properties(
        "font",
        &[
            ("", fields::<BakeRecipe>("")),
            ("/properties/approved_strings/items", fields::<ApprovedStringRecipe>("")),
            ("/properties/charset/items", fields::<CharsetRangeRecipe>("")),
            ("/properties/font", fields::<FontRecipe>("")),
            ("/properties/numeric_glyph_sets/items", fields::<NumericGlyphSetRecipe>("")),
            ("/properties/numeric_templates/items", fields::<NumericTemplateRecipe>("")),
            ("/properties/wrap", fields::<WrapRecipe>("")),
        ],
    );
}

#[test]
fn every_recipe_validates_and_refuses_unknown_keys() {
    assert_recipes("font", &recipes_in("tools/trustsc-font-baker/fixtures"), parse);
}

#[test]
fn the_baker_refuses_a_misspelled_key() {
    let fixture = repo_root().join("tools/trustsc-font-baker/fixtures/roboto-demo.toml");
    let text = std::fs::read_to_string(fixture).expect("fixture");
    let path = std::env::temp_dir().join(format!("trustsc-font-typo-{}.toml", std::process::id()));
    std::fs::write(&path, text.replacen("atlas_padding", "atlas_pading", 1)).expect("write");
    let error = compile_recipe(&path).expect_err("a misspelled key").to_string();
    std::fs::remove_file(&path).expect("cleanup");
    assert!(error.contains("unknown field `atlas_pading`"), "{error}");
}

#[test]
fn every_raised_code_is_published() {
    let source = include_str!("lib.rs");
    for after in source.split("with_code(").skip(1) {
        let name = after.trim_start().split(',').next().expect("a code argument");
        // `code` is the parameter of a local helper whose callers pass the constants below.
        if name != "code" {
            assert!(
                DIAGNOSTIC_CODE_NAMES.contains(&name),
                "{name} is raised but not in DIAGNOSTIC_CODES"
            );
        }
    }
    for line in source.lines() {
        if let Some(rest) = line.strip_prefix("pub const ")
            && let Some((name, _)) = rest.split_once(": &str")
        {
            assert!(DIAGNOSTIC_CODE_NAMES.contains(&name), "{name} is not published");
        }
    }
    assert_eq!(DIAGNOSTIC_CODES.len(), DIAGNOSTIC_CODE_NAMES.len());
}

const DIAGNOSTIC_CODE_NAMES: &[&str] = &[
    "CHARSET_MALFORMED",
    "COMBINING_MARK",
    "NOT_NFC",
    "OUTSIDE_CHARSET",
    "NOT_IN_FONT",
    "WRAP_MALFORMED",
    "WRAP_WORD_TOO_WIDE",
    "WRAP_RUN_TOO_TALL",
    "MALFORMED_LOCALE_TAG",
];
