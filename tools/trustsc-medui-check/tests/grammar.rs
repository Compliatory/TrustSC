//! The committed grammar and what must agree with it.

use std::{path::PathBuf, process::Command};

use serde_json::Value;

const REGENERATE: &str = "cargo run -q -p trustsc-medui-check -- --grammar > docs/dsl/grammar.json";

fn repo_file(path: &str) -> String {
    let full = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|error| panic!("{}: {error}", full.display()))
}

fn generated() -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_trustsc-medui-check"))
        .arg("--grammar")
        .output()
        .expect("the checker runs");
    assert!(output.status.success());
    String::from_utf8(output.stdout).expect("UTF-8")
}

fn grammar() -> Value {
    serde_json::from_str(&generated()).expect("JSON")
}

fn strings<'a>(values: &'a Value, key: &str) -> Vec<&'a str> {
    values
        .as_array()
        .expect("array")
        .iter()
        .map(|value| value[key].as_str().expect("string"))
        .collect()
}

#[test]
fn the_committed_grammar_is_the_generated_one() {
    assert!(
        generated() == repo_file("docs/dsl/grammar.json"),
        "docs/dsl/grammar.json is stale; run the generator:\n  {REGENERATE}"
    );
}

#[test]
fn grammar_takes_no_other_argument() {
    let output = Command::new(env!("CARGO_BIN_EXE_trustsc-medui-check"))
        .args(["--grammar", "--format=json"])
        .output()
        .expect("the checker runs");
    assert_eq!(output.status.code(), Some(2));
}

/// `contract` agrees with the labels of ADR-025.
#[test]
fn local_extension_components_are_the_labelled_ones() {
    let manifest = repo_file("medui-conformance.toml");
    let labelled: Vec<String> = manifest
        .lines()
        .filter_map(|line| line.strip_prefix("local_extensions = "))
        .flat_map(|list| list.split("entry = \"").skip(1))
        .filter_map(|item| item.split('"').next())
        .map(str::to_string)
        // Entries no MedUI record proposes are listed with the proposal `none` and kept out of
        // the manifest.
        .chain(
            repo_file("docs/dsl/conformance.md")
                .lines()
                .filter_map(|line| line.strip_prefix("| `"))
                .filter_map(|row| row.split_once("` | none |"))
                .map(|(entry, _)| entry.to_string())
                .collect::<Vec<_>>(),
        )
        .collect();
    for component in grammar()["components"].as_array().expect("array") {
        let name = component["name"].as_str().expect("name");
        let local = labelled.iter().any(|entry| entry == name);
        assert_eq!(component["contract"] == "local-extension", local, "{name}");
    }
}

/// The words of every TextMate pattern with the scope `scope`.
fn highlighted(scope: &str) -> Vec<String> {
    let grammar: Value = serde_json::from_str(&repo_file(
        "tools/medui-vscode/syntaxes/medui.tmLanguage.json",
    ))
    .expect("JSON");
    grammar["patterns"]
        .as_array()
        .expect("patterns")
        .iter()
        .filter(|pattern| pattern["name"] == scope)
        .flat_map(|pattern| {
            pattern["match"]
                .as_str()
                .expect("match")
                .replace("\\b", " ")
                .replace("\\s", " ")
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn the_textmate_grammar_highlights_every_name() {
    let grammar = grammar();
    let check = |scope: &str, wanted: Vec<&str>| {
        let words = highlighted(scope);
        for name in wanted {
            assert!(
                words.iter().any(|word| word == name),
                "`{name}` is missing from the {scope} pattern of medui.tmLanguage.json"
            );
        }
    };
    check(
        "entity.name.tag.medui",
        strings(&grammar["components"], "name"),
    );
    let named = grammar["namedValues"].as_object().expect("object");
    check(
        "entity.name.tag.medui",
        named["layout"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect(),
    );
    let fields = grammar["components"]
        .as_array()
        .expect("array")
        .iter()
        .flat_map(|component| strings(&component["fields"], "name"))
        .collect();
    check("entity.other.attribute-name.medui", fields);
    let values = named
        .iter()
        .filter(|(key, _)| *key != "layout")
        .flat_map(|(_, members)| members.as_array().expect("array"))
        .filter_map(Value::as_str)
        .collect();
    check("constant.language.medui", values);
}

/// One fenced `medui` block of a Markdown file.
struct Block {
    file: String,
    line: usize,
    /// The code of a `<!-- medui-expect: CODE -->` comment on the line before the fence.
    expect: Option<String>,
    source: String,
}

fn blocks(file: &str, markdown: &str) -> Vec<Block> {
    let mut found = Vec::new();
    let mut lines = markdown.lines().enumerate();
    let mut previous = "";
    while let Some((index, line)) = lines.next() {
        if line.trim() == "```medui" {
            let indent = line.len() - line.trim_start().len();
            let source = lines
                .by_ref()
                .map(|(_, line)| line)
                .take_while(|line| line.trim() != "```")
                .map(|line| format!("{}\n", line.get(indent..).unwrap_or("")))
                .collect();
            let expect = previous
                .trim()
                .strip_prefix("<!-- medui-expect: ")
                .and_then(|rest| rest.strip_suffix(" -->"))
                .map(str::to_string);
            found.push(Block {
                file: file.to_string(),
                line: index + 1,
                expect,
                source,
            });
        }
        if !line.trim().is_empty() {
            previous = line;
        }
    }
    found
}

/// A block that is not a whole screen is a run of nodes: it is put in a 1920x1080 screen.
fn as_screen(source: &str) -> String {
    let first = source
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("//"));
    if first.is_some_and(|line| line.starts_with("Screen ")) {
        source.to_string()
    } else {
        format!(
            "Screen Example {{\nlayout: Vertical {{ spacing: 0px; padding: 0px; }}\n{source}}}\n"
        )
    }
}

#[test]
fn every_documented_medui_example_compiles_or_fails_as_declared() {
    use trustsc_ui_dsl_authoring::{
        CompileOptions, ImagePackages, TextPackages, compile_screen_definition, parse_medui_source,
    };
    let standard = trustsc::default_standard_text_package().expect("standard package");
    let displays = trustsc::default_display_text_packages().expect("display packages");
    let displays: Vec<_> = displays.iter().collect();
    let images = trustsc::default_image_packages().expect("image packages");

    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/dsl");
    let mut checked = 0;
    for entry in std::fs::read_dir(directory).expect("docs/dsl") {
        let name = entry
            .expect("entry")
            .file_name()
            .into_string()
            .expect("name");
        if !name.ends_with(".md") {
            continue;
        }
        for block in blocks(&name, &repo_file(&format!("docs/dsl/{name}"))) {
            let at = format!("docs/dsl/{}:{}", block.file, block.line);
            let outcome = parse_medui_source(&as_screen(&block.source)).and_then(|screen| {
                let (width, height) = screen.declared_surface.unwrap_or((1920, 1080));
                compile_screen_definition(
                    screen,
                    &CompileOptions::new(width, height),
                    TextPackages::with_displays(&standard, &displays),
                    ImagePackages::new(&images),
                )
            });
            match (block.expect, outcome) {
                (None, Ok(_)) => {}
                (None, Err(errors)) => panic!("{at} does not compile: {errors:?}"),
                (Some(code), Err(errors)) => assert_eq!(errors[0].code, code, "{at}: {errors:?}"),
                (Some(code), Ok(_)) => panic!("{at} compiles but declares {code}"),
            }
            checked += 1;
        }
    }
    assert!(checked >= 8, "only {checked} medui blocks were found");
}
