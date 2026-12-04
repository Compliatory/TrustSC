use super::*;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../trustsc-conformance-support/test-support/recipe_check.rs"
));

#[test]
fn schema_describes_the_recipe_types() {
    assert_properties(
        "shader",
        &[
            ("", fields::<Manifest>("")),
            ("/properties/shaders/items", fields::<ShaderEntry>("")),
        ],
    );
    let schema = schema("shader");
    let here = Path::new("shader");
    let kinds: BTreeSet<String> = ["properties", "shaders", "items", "properties", "kind", "enum"]
        .iter()
        .fold(&schema, |at, key| at.get(here, key))
        .array(here)
        .iter()
        .map(|kind| kind.string(here).to_string())
        .collect();
    assert_eq!(kinds, names_expected::<ShaderEntry>(&format!("kind = \"{PROBE}\"\n")));
}

#[test]
fn every_recipe_validates_and_refuses_unknown_keys() {
    assert_recipes("shader", &recipes_in("tools/trustsc-shader-baker/fixtures"), |text| {
        toml::from_str::<Manifest>(text).map(drop).map_err(|error| error.to_string())
    });
}

#[test]
fn the_baker_refuses_a_misspelled_key() {
    let path = std::env::temp_dir().join(format!("trustsc-shader-typo-{}.toml", std::process::id()));
    std::fs::write(&path, "shader_dir = \".\"\nshader = []\n").expect("write");
    let error = load_manifest(&path).expect_err("a misspelled key").to_string();
    std::fs::remove_file(&path).expect("cleanup");
    assert!(error.contains("unknown field `shader`"), "{error}");
}
