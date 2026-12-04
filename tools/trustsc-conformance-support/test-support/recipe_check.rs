// The drift gate between a recipe schema under `docs/recipes/` and the type its tool parses.
// `include!`d by each tool's own tests, so that the types stay private and this crate gains no
// dependency; the includer depends on `serde`, `serde_json`, `toml` and this crate.
//
// Nothing here lists a key: the accepted names are read back from the refusal serde derives from
// the type itself, so a field added to a type fails these tests until the schema has it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use trustsc_conformance_support::{Json, check_schema, repo_root, validate};

const PROBE: &str = "zz_probe";

fn schema(name: &str) -> Json {
    let schema = Json::read(&repo_root().join(format!("docs/recipes/{name}.schema.json")));
    let problems = check_schema(&schema);
    assert!(problems.is_empty(), "{name}: {problems:?}");
    schema
}

/// The backticked names serde lists after refusing [`PROBE`].
fn names_expected<T: serde::de::DeserializeOwned>(document: &str) -> BTreeSet<String> {
    let message = match toml::from_str::<T>(document) {
        Ok(_) => panic!("{document:?} should be refused: is `deny_unknown_fields` missing?"),
        Err(error) => error.message().to_string(),
    };
    let rest = message
        .split_once(&format!("`{PROBE}`, "))
        .unwrap_or_else(|| panic!("{document:?} was refused for another reason: {message}"))
        .1;
    rest.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

/// The keys `T` accepts. `prefix` is what must come first, such as the tag of an enum variant.
fn fields<T: serde::de::DeserializeOwned>(prefix: &str) -> BTreeSet<String> {
    names_expected::<T>(&format!("{prefix}{PROBE} = 0\n"))
}

/// Every object schema that declares `properties`, by JSON pointer. Also refuses an object left
/// open and a property without a description.
fn objects<'a>(schema: &'a Json, at: String, found: &mut BTreeMap<String, &'a Json>) {
    let here = Path::new("schema");
    let described = |child: &Json| child.optional("description").is_some();
    if let Some(properties) = schema.optional("properties") {
        assert_eq!(
            schema.optional("additionalProperties"),
            Some(&Json::Bool(false)),
            "{at}: an object with properties must be closed"
        );
        for (name, child) in properties.members(here) {
            assert!(described(child), "{at}/properties/{name}: no description");
            objects(child, format!("{at}/properties/{name}"), found);
        }
        found.insert(at.clone(), schema);
    } else if schema.optional("type") == Some(&Json::Str("object".to_string())) {
        assert!(
            matches!(schema.optional("additionalProperties"), Some(Json::Obj(_))),
            "{at}: an object is either closed or a map of one schema"
        );
    }
    for keyword in ["items", "additionalProperties"] {
        if let Some(child @ Json::Obj(_)) = schema.optional(keyword) {
            objects(child, format!("{at}/{keyword}"), found);
        }
    }
    if let Some(Json::Arr(children)) = schema.optional("anyOf") {
        for (index, child) in children.iter().enumerate() {
            objects(child, format!("{at}/anyOf/{index}"), found);
        }
    }
}

/// `types` maps the pointer of every object of the schema to the keys its Rust type accepts.
fn assert_properties(name: &str, types: &[(&str, BTreeSet<String>)]) {
    let schema = schema(name);
    let mut found = BTreeMap::new();
    objects(&schema, String::new(), &mut found);
    let expected: BTreeMap<&str, &BTreeSet<String>> =
        types.iter().map(|(at, keys)| (*at, keys)).collect();
    assert_eq!(
        found.keys().map(String::as_str).collect::<Vec<_>>(),
        expected.keys().copied().collect::<Vec<_>>(),
        "{name}: every object of the schema must be compared with a type"
    );
    for (at, object) in found {
        let properties: BTreeSet<String> = object
            .get(Path::new(name), "properties")
            .members(Path::new(name))
            .iter()
            .map(|(key, _)| key.clone())
            .collect();
        assert_eq!(&properties, expected[at.as_str()], "{name} {at}");
    }
}

/// Files with the `toml` extension directly in `directory` (relative to the repository root).
// Not every tool keeps its recipes in one directory.
#[allow(dead_code)]
fn recipes_in(directory: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(repo_root().join(directory))
        .unwrap_or_else(|error| panic!("{directory}: {error}"))
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "toml"))
        .collect();
    found.sort();
    assert!(!found.is_empty(), "{directory} holds no recipe");
    found
}

fn as_json(value: &toml::Value) -> Json {
    let text = serde_json::to_string(value).expect("a recipe is representable as JSON");
    Json::parse(&text, Path::new("recipe"))
}

/// Every table of `value`, as a path of keys and array indices.
fn tables(value: &toml::Value, at: Vec<String>, found: &mut Vec<Vec<String>>) {
    let children: Vec<(String, &toml::Value)> = match value {
        toml::Value::Table(table) => {
            found.push(at.clone());
            table.iter().map(|(key, child)| (key.clone(), child)).collect()
        }
        toml::Value::Array(array) => array
            .iter()
            .enumerate()
            .map(|(index, child)| (index.to_string(), child))
            .collect(),
        _ => Vec::new(),
    };
    for (key, child) in children {
        let mut at = at.clone();
        at.push(key);
        tables(child, at, found);
    }
}

fn table_at<'a>(mut value: &'a mut toml::Value, at: &[String]) -> &'a mut toml::Table {
    for step in at {
        value = match value {
            toml::Value::Table(table) => &mut table[step.as_str()],
            toml::Value::Array(array) => &mut array[step.parse::<usize>().expect("an index")],
            _ => panic!("no table at {at:?}"),
        };
    }
    value.as_table_mut().expect("a table")
}

/// Each recipe validates and parses; an unknown key in any of its tables is refused by both; and
/// removing any key is accepted by the schema exactly when the tool's parser accepts it.
fn assert_recipes(name: &str, paths: &[PathBuf], parse: impl Fn(&str) -> Result<(), String>) {
    let schema = schema(name);
    for path in paths {
        let text = std::fs::read_to_string(path).expect("recipe");
        let document = toml::Value::Table(toml::from_str(&text).expect("TOML"));
        let at = path.display();
        let problems = validate(&as_json(&document), &schema);
        assert!(problems.is_empty(), "{at}: {problems:?}");
        parse(&text).unwrap_or_else(|error| panic!("{at}: {error}"));

        let mut paths_to_tables = Vec::new();
        tables(&document, Vec::new(), &mut paths_to_tables);
        for table in paths_to_tables {
            let mut misspelled = document.clone();
            table_at(&mut misspelled, &table).insert(PROBE.to_string(), 0.into());
            let source = toml::to_string(&misspelled).expect("TOML");
            assert!(parse(&source).is_err(), "{at} {table:?}: the tool accepts an unknown key");
            assert!(
                !validate(&as_json(&misspelled), &schema).is_empty(),
                "{at} {table:?}: the schema accepts an unknown key"
            );

            let keys: Vec<String> = table_at(&mut document.clone(), &table)
                .keys()
                .cloned()
                .collect();
            for key in keys {
                let mut without = document.clone();
                table_at(&mut without, &table).remove(&key);
                let source = toml::to_string(&without).expect("TOML");
                let parsed = parse(&source);
                let problems = validate(&as_json(&without), &schema);
                // A tool may refuse an emptied list or map for a reason of its own, and a schema
                // may refuse one the parser takes; what must agree is which keys are required.
                // A union reports only that no alternative matches.
                let required_by_schema = problems.iter().any(|problem| {
                    problem.contains(": missing ") || problem.contains("no anyOf alternative")
                });
                match parsed {
                    Ok(()) => assert!(
                        !required_by_schema,
                        "{at} {table:?}.{key}: required by the schema only: {problems:?}"
                    ),
                    Err(error) if error.contains("missing field") => assert!(
                        !problems.is_empty(),
                        "{at} {table:?}.{key}: required by the tool only: {error}"
                    ),
                    Err(_) => {}
                }
            }
        }
    }
}
