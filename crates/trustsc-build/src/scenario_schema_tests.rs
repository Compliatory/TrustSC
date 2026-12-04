use super::*;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/trustsc-conformance-support/test-support/recipe_check.rs"
));

/// What the build does with a scenario file, without writing the generated module.
fn parse(text: &str) -> Result<(), String> {
    let file: ScenarioFile = toml::from_str(text).map_err(|error| error.to_string())?;
    compile_scenario(Path::new("scenario.toml"), file)
        .map(drop)
        .map_err(|error| error.to_string())
}

#[test]
fn schema_describes_the_scenario_types() {
    const STEP: &str = "/properties/step/items/properties";
    let at = |name: &str| format!("{STEP}/{name}");
    let (event, number) = (at("event"), at("expect_number"));
    let (status, text) = (at("expect_status"), at("expect_text"));
    assert_properties(
        "scenario",
        &[
            ("", fields::<ScenarioFile>("")),
            ("/properties/step/items", fields::<StepTable>("")),
            (&event, fields::<EventTable>("")),
            (&number, fields::<ExpectNumberTable>("")),
            (&status, fields::<ExpectStatusTable>("")),
            (&text, fields::<ExpectTextTable>("")),
        ],
    );
}

/// The event kinds are matched by name, not deserialised, so they are compared by compiling.
#[test]
fn every_event_kind_of_the_schema_compiles_and_no_other_is_listed() {
    let schema = schema("scenario");
    let here = Path::new("scenario");
    let kinds = [
        "properties", "step", "items", "properties", "event", "properties", "kind", "enum",
    ]
    .iter()
    .fold(&schema, |at, key| at.get(here, key))
    .array(here);
    let arms = include_str!("scenario.rs")
        .split("match table.kind.as_str() {")
        .nth(1)
        .expect("the event match")
        .lines()
        .filter_map(|line| line.trim().strip_prefix('"')?.split_once("\" =>"))
        .map(|(kind, _)| kind.to_string())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        kinds.iter().map(|kind| kind.string(here).to_string()).collect::<BTreeSet<_>>(),
        arms
    );
}

#[test]
fn every_scenario_validates_and_refuses_unknown_keys() {
    let scenarios: Vec<_> = std::fs::read_dir(repo_root().join("examples"))
        .expect("examples")
        .map(|entry| entry.expect("entry").path().join("verify/scenarios"))
        .filter(|path| path.is_dir())
        .flat_map(|path| std::fs::read_dir(path).expect("scenarios"))
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "toml"))
        .collect();
    assert!(!scenarios.is_empty());
    assert_recipes("scenario", &scenarios, parse);
}
