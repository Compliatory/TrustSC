use super::*;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../trustsc-conformance-support/test-support/recipe_check.rs"
));

#[test]
fn schema_describes_the_recipe_types() {
    const SECTION: &str = "/properties/section/items";
    assert_properties(
        "manual",
        &[
            ("", fields::<Manual>("")),
            ("/properties/locales/additionalProperties", fields::<LocaleText>("")),
            (SECTION, fields::<Section>("")),
            (
                "/properties/section/items/properties/text/additionalProperties",
                fields::<SectionText>(""),
            ),
        ],
    );
}

#[test]
fn every_recipe_validates_and_refuses_unknown_keys() {
    let manuals: Vec<_> = std::fs::read_dir(repo_root().join("examples"))
        .expect("examples")
        .map(|entry| entry.expect("entry").path().join("manual.toml"))
        .filter(|path| path.is_file())
        .collect();
    assert!(!manuals.is_empty());
    assert_recipes("manual", &manuals, |text| {
        toml::from_str::<Manual>(text).map(drop).map_err(|error| error.to_string())
    });
}

#[test]
fn the_generator_refuses_a_misspelled_key() {
    let path = std::env::temp_dir().join(format!("trustsc-manual-typo-{}.toml", std::process::id()));
    std::fs::write(&path, "image_scale_divider = 2\n").expect("write");
    let error = generate(&path, Path::new("unused"), Path::new("unused")).expect_err("a typo");
    std::fs::remove_file(&path).expect("cleanup");
    assert!(error.contains("unknown field `image_scale_divider`"), "{error}");
}
