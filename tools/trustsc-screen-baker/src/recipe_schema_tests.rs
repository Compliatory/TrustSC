use super::*;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../trustsc-conformance-support/test-support/recipe_check.rs"
));

#[test]
fn schema_describes_the_recipe_type() {
    assert_properties("screen", &[("", fields::<Recipe>(""))]);
}

#[test]
fn every_recipe_validates_and_refuses_unknown_keys() {
    assert_recipes("screen", &recipes_in("tools/trustsc-screen-baker/fixtures"), |text| {
        toml::from_str::<Recipe>(text).map(drop).map_err(|error| error.to_string())
    });
}

#[test]
fn the_baker_refuses_a_misspelled_key() {
    let path = std::env::temp_dir().join(format!("trustsc-screen-typo-{}.toml", std::process::id()));
    std::fs::write(&path, "toolchain_id = \"t\"\nscreen_idd = \"S\"\n").expect("write");
    let error = compile(&path).err().expect("a misspelled key");
    std::fs::remove_file(&path).expect("cleanup");
    assert!(error.contains("unknown field `screen_idd`"), "{error}");
}
