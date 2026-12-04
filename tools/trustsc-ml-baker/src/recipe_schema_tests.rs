use super::*;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../trustsc-conformance-support/test-support/recipe_check.rs"
));

fn parse(text: &str) -> Result<(), String> {
    toml::from_str::<BakeRecipe>(text).map(drop).map_err(|error| error.to_string())
}

#[test]
fn schema_describes_the_recipe_types() {
    const LAYERS: &str = "/properties/layers/items/anyOf";
    let layer = |kind: &str| {
        let mut keys = fields::<LayerRecipe>(&format!("kind = \"{kind}\"\n"));
        keys.insert("kind".to_string());
        keys
    };
    let weights = |source: &str| {
        let mut keys = fields::<WeightsRecipe>(&format!("source = \"{source}\"\n"));
        keys.insert("source".to_string());
        keys
    };

    // The schema has one alternative per variant, in the order of the enum.
    let layers = names_expected::<LayerRecipe>(&format!("kind = \"{PROBE}\"\n"));
    let schema = schema("model");
    let here = Path::new("model");
    let alternatives = ["properties", "layers", "items", "anyOf"]
        .iter()
        .fold(&schema, |at, key| at.get(here, key))
        .array(here);
    let kinds: Vec<&str> = alternatives
        .iter()
        .map(|alternative| {
            alternative
                .get(here, "properties")
                .get(here, "kind")
                .get(here, "const")
                .string(here)
        })
        .collect();
    assert_eq!(kinds.iter().map(|k| k.to_string()).collect::<BTreeSet<_>>(), layers);
    assert_eq!(
        names_expected::<WeightsRecipe>(&format!("source = \"{PROBE}\"\n")),
        ["inline", "safetensors"].map(str::to_string).into()
    );

    let pointers: Vec<String> = (0..kinds.len()).map(|index| format!("{LAYERS}/{index}")).collect();
    let mut types = vec![
        ("", fields::<BakeRecipe>("")),
        ("/properties/input", fields::<InputRecipe>("")),
        ("/properties/output", fields::<OutputRecipe>("")),
        ("/properties/weights/anyOf/0", weights("inline")),
        (
            "/properties/weights/anyOf/0/properties/tensors/items",
            fields::<InlineTensorRecipe>(""),
        ),
        ("/properties/weights/anyOf/1", weights("safetensors")),
        (
            "/properties/weights/anyOf/1/properties/tensor_map/items",
            fields::<TensorMapEntry>(""),
        ),
    ];
    types.extend(pointers.iter().zip(&kinds).map(|(at, kind)| (at.as_str(), layer(kind))));
    assert_properties("model", &types);
}

#[test]
fn every_recipe_validates_and_refuses_unknown_keys() {
    assert_recipes("model", &recipes_in("tools/trustsc-ml-baker/fixtures"), parse);
}

/// Serde ignores `deny_unknown_fields` for a unit variant of a tagged enum, so each such layer is
/// written as an empty struct variant. No fixture uses all of them.
#[test]
fn a_layer_without_parameters_refuses_unknown_keys() {
    for kind in ["flatten", "relu", "sigmoid", "softmax"] {
        let error = toml::from_str::<LayerRecipe>(&format!("kind = \"{kind}\"\nwindow = 2\n"))
            .expect_err(kind);
        assert!(error.message().contains("unknown field `window`"), "{error}");
    }
}

#[test]
fn the_baker_refuses_a_misspelled_key() {
    let fixture = repo_root().join("tools/trustsc-ml-baker/fixtures/eeg-demo.toml");
    let text = std::fs::read_to_string(fixture).expect("fixture");
    let path = std::env::temp_dir().join(format!("trustsc-ml-typo-{}.toml", std::process::id()));
    std::fs::write(&path, text.replacen("golden_seed", "golden_sead", 1)).expect("write");
    let error = compile_recipe(&path).expect_err("a misspelled key").to_string();
    std::fs::remove_file(&path).expect("cleanup");
    assert!(error.contains("unknown field `golden_sead`"), "{error}");
}
