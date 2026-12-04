//! `trustsc-docs-lint tool-manifest` — generates `docs/tools/manifest.json`, the list of the host
//! tools, so that nobody has to be told what the toolchain is. Nothing in it is written by hand
//! here: the tools are the crates under `tools/`; the commands, options, diagnostic codes and
//! recipe schema of each are read from what its own `--help` prints; and what it bakes is read
//! from the CI lines that verify it.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde::Serialize;

const MANIFEST: &str = "docs/tools/manifest.json";
const WORKFLOW: &str = ".github/workflows/ci.yml";
const SCHEMA_DIRECTORY: &str = "docs/recipes";
const OWN_NAME: &str = env!("CARGO_PKG_NAME");

/// Recipe schemas of files that no crate under `tools/` reads, with the crate that does.
const OTHER_SCHEMAS: &[(&str, &str)] = &[("docs/recipes/scenario.schema.json", "trustsc-build")];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    schema_version: u32,
    tools: Vec<Tool>,
    other_recipe_schemas: Vec<OtherSchema>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OtherSchema {
    recipe_schema: &'static str,
    read_by: &'static str,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Tool {
    name: String,
    source_directory: String,
    subcommands: Vec<String>,
    options: Vec<String>,
    recipe_schema: Option<String>,
    diagnostic_codes: Vec<String>,
    bakes: Vec<Bake>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct Bake {
    recipe: String,
    directory: String,
}

/// Writes the manifest, or with `check` fails when the committed one differs.
pub fn run(root: &Path, check: bool, own_help: &str) -> Result<(), String> {
    let generated = generate(root, own_help)?;
    let path = root.join(MANIFEST);
    if check {
        let committed = fs::read_to_string(&path).map_err(|error| format!("{MANIFEST}: {error}"))?;
        if committed != generated {
            return Err(format!(
                "{MANIFEST} is stale: run `cargo run -p {OWN_NAME} -- tool-manifest` and commit it"
            ));
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{MANIFEST}: {error}"))?;
    }
    fs::write(&path, generated).map_err(|error| format!("{MANIFEST}: {error}"))
}

fn read(root: &Path, relative: &str) -> Result<String, String> {
    fs::read_to_string(root.join(relative)).map_err(|error| format!("{relative}: {error}"))
}

fn generate(root: &Path, own_help: &str) -> Result<String, String> {
    let workflow = read(root, WORKFLOW)?;
    let mut directories = Vec::new();
    let entries = fs::read_dir(root.join("tools")).map_err(|error| format!("tools: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("tools: {error}"))?;
        if entry.path().join("Cargo.toml").is_file() {
            directories.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    directories.sort();

    let mut tools = Vec::new();
    for directory in directories {
        let source_directory = format!("tools/{directory}");
        let name = package_name(&read(root, &format!("{source_directory}/Cargo.toml"))?)
            .ok_or_else(|| format!("{source_directory}/Cargo.toml names no package"))?;
        // A crate without a binary is a library of tests or test support: it has no command line.
        let help = if !root.join(&source_directory).join("src/main.rs").is_file() {
            String::new()
        } else if name == OWN_NAME {
            own_help.to_string()
        } else {
            help_of(root, &name)?
        };
        let mut tool = parse_help(&help);
        if let Some(schema) = &tool.recipe_schema
            && !root.join(schema).is_file()
        {
            return Err(format!("{name} names {schema}, which does not exist"));
        }
        tool.bakes = bakes(&workflow, &name);
        tool.name = name;
        tool.source_directory = source_directory;
        tools.push(tool);
    }

    let named: BTreeSet<&str> = tools
        .iter()
        .filter_map(|tool| tool.recipe_schema.as_deref())
        .chain(OTHER_SCHEMAS.iter().map(|(schema, _)| *schema))
        .collect();
    let entries = fs::read_dir(root.join(SCHEMA_DIRECTORY))
        .map_err(|error| format!("{SCHEMA_DIRECTORY}: {error}"))?;
    let mut present = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("{SCHEMA_DIRECTORY}: {error}"))?;
        present.insert(format!(
            "{SCHEMA_DIRECTORY}/{}",
            entry.file_name().to_string_lossy()
        ));
    }
    if present.iter().map(String::as_str).collect::<BTreeSet<_>>() != named {
        return Err(format!(
            "{SCHEMA_DIRECTORY} holds {present:?} but the tools name {named:?}"
        ));
    }

    let manifest = Manifest {
        schema_version: 1,
        tools,
        other_recipe_schemas: OTHER_SCHEMAS
            .iter()
            .map(|&(recipe_schema, read_by)| OtherSchema {
                recipe_schema,
                read_by,
            })
            .collect(),
    };
    let mut text = serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
    text.push('\n');
    Ok(text)
}

fn package_name(cargo_toml: &str) -> Option<String> {
    let package = cargo_toml.split("[package]").nth(1)?;
    package.lines().find_map(|line| {
        let value = line.strip_prefix("name")?.trim_start().strip_prefix('=')?;
        Some(value.trim().trim_matches('"').to_string())
    })
}

fn help_of(root: &Path, name: &str) -> Result<String, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["run", "--locked", "--quiet", "-p", name, "--", "--help"])
        .current_dir(root)
        .output()
        .map_err(|error| format!("{name} --help: {error}"))?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() || !text.contains("Usage:") {
        return Err(format!(
            "{name} --help must print its usage and succeed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(text)
}

/// Reads the sections `Commands:`, `Options:` and `Diagnostic codes:`, each ended by the next line
/// that is not indented, and the line `Recipe schema: <path>`.
fn parse_help(help: &str) -> Tool {
    let mut tool = Tool::default();
    let mut section = "";
    for line in help.lines() {
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            section = line.trim_end();
            if let Some(schema) = line.strip_prefix("Recipe schema:") {
                tool.recipe_schema = Some(schema.trim().to_string());
            }
            continue;
        }
        let entry = line.trim_start();
        let indent = line.len() - entry.len();
        let first = entry.split_whitespace().next().unwrap_or_default();
        match section {
            "Commands:" if indent == 2 => tool.subcommands.push(first.to_string()),
            // Descriptions are indented further than any option, `-h, --help` included.
            "Options:" if indent <= 6 && entry.starts_with('-') => {
                let long = entry
                    .split_whitespace()
                    .take_while(|word| word.starts_with('-'))
                    .find(|word| word.starts_with("--"));
                if let Some(long) = long {
                    let name = long.split(['=', ',']).next().unwrap_or(long);
                    tool.options.push(name.to_string());
                }
            }
            "Diagnostic codes:" => tool.diagnostic_codes.push(first.to_string()),
            _ => {}
        }
    }
    tool.subcommands.sort();
    tool.options.sort();
    tool.diagnostic_codes.sort();
    tool
}

/// What `tool` owns under version control: for a `verify` line, the directory of the report it
/// compares; for a `generate` line, the committed tree that `diff -r` compares its output with.
fn bakes(workflow: &str, tool: &str) -> Vec<Bake> {
    let lines: Vec<Vec<&str>> = workflow
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    let mut found = Vec::new();
    for words in &lines {
        let Some(package) = words.windows(2).position(|pair| pair == ["-p", tool]) else {
            continue;
        };
        let Some(separator) = words[package..].iter().position(|word| *word == "--") else {
            continue;
        };
        let bake = match &words[package + separator + 1..] {
            ["verify", recipe, .., report] => Path::new(report).parent().map(|directory| Bake {
                recipe: recipe.to_string(),
                directory: directory.to_string_lossy().into_owned(),
            }),
            ["generate", recipe, _, output] => lines.iter().find_map(|words| match words[..] {
                ["diff", "-r", committed, regenerated] if regenerated == *output => Some(Bake {
                    recipe: recipe.to_string(),
                    directory: committed.to_string(),
                }),
                _ => None,
            }),
            _ => None,
        };
        found.extend(bake);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_section_of_a_help_text() {
        let help = "Usage: x <bake|verify>\n\nCommands:\n  verify  check\n  bake    write\n\n\
                    Options:\n      --repo <REPO>\n          --not-an-option, prose\n  \
                    -h, --help  Print help\n  --format=text|json  how\n\n\
                    Diagnostic codes:\n  B\n  A\n\nRecipe schema: docs/recipes/x.schema.json\n";
        let tool = parse_help(help);
        assert_eq!(tool.subcommands, ["bake", "verify"]);
        assert_eq!(tool.options, ["--format", "--help", "--repo"]);
        assert_eq!(tool.diagnostic_codes, ["A", "B"]);
        assert_eq!(
            tool.recipe_schema.as_deref(),
            Some("docs/recipes/x.schema.json")
        );
    }

    #[test]
    fn reads_what_a_tool_bakes_from_the_workflow() {
        let workflow = "run: cargo run -q -p a -- verify r.toml out/x/package.json out/x/report.json\n\
                        cargo run -q -p b -- generate m.toml captures regenerated\n\
                        diff -r committed regenerated\n\
                        run: cargo run -q -p ab -- --headless-smoke\n";
        let bake = |recipe: &str, directory: &str| Bake {
            recipe: recipe.to_string(),
            directory: directory.to_string(),
        };
        assert_eq!(bakes(workflow, "a"), [bake("r.toml", "out/x")]);
        assert_eq!(bakes(workflow, "b"), [bake("m.toml", "committed")]);
        assert_eq!(bakes(workflow, "ab"), []);
    }
}
