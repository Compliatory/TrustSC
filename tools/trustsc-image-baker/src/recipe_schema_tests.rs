use super::*;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../trustsc-conformance-support/test-support/recipe_check.rs"
));

#[test]
fn schema_describes_the_recipe_type() {
    assert_properties("image", &[("", fields::<BakeRecipe>(""))]);
}

#[test]
fn every_recipe_validates_and_refuses_unknown_keys() {
    assert_recipes("image", &recipes_in("tools/trustsc-image-baker/fixtures"), |text| {
        toml::from_str::<BakeRecipe>(text).map(drop).map_err(|error| error.to_string())
    });
}

#[test]
fn the_baker_refuses_a_misspelled_key() {
    let path = std::env::temp_dir().join(format!("trustsc-image-typo-{}.toml", std::process::id()));
    std::fs::write(&path, "toolchain_id = \"t\"\nimage_id = \"i\"\nmanifets = \"m\"\n")
        .expect("write");
    let error = compile_recipe(&path).expect_err("a misspelled key").to_string();
    std::fs::remove_file(&path).expect("cleanup");
    assert!(error.contains("unknown field `manifets`"), "{error}");
}
