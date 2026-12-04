//! Bakes and verifies the committed compiled-screen packages under `generated/screens/`
//! (ADR-009, ADR-023 §1). Host tooling only (ADR-005).
//!
//! Run from the repository root: the recipe's `source` is a path relative to the working
//! directory, recorded in the report as written.

use std::{env, fs, path::Path, process::ExitCode};

use serde::{Deserialize, Serialize};
use trustsc_ui_dsl_authoring::{
    CompileOptions, ImagePackages, TextPackages, compile_medui_source, emit_screen_package_json,
};
use trustsc_ui_verify::sha256_hex;

const TOOLCHAIN_ID: &str = concat!("trustsc-screen-baker-", env!("CARGO_PKG_VERSION"));
const USAGE: &str =
    "usage: trustsc-screen-baker <bake|verify> <recipe.toml> <package.json> <report.json>";

const HELP: &str = r#"Usage: trustsc-screen-baker <bake|verify> <recipe.toml> <package.json> <report.json>

Commands:
  bake      write the artifacts
  verify    re-bake and compare byte for byte with the committed ones

Options:
  --help    print this text

Recipe schema: docs/recipes/screen.schema.json
"#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    toolchain_id: String,
    screen_id: String,
    source: String,
    surface_width: u32,
    surface_height: u32,
}

#[derive(Serialize)]
struct Report {
    report_kind: &'static str,
    toolchain_id: &'static str,
    screen_id: String,
    source_path: String,
    source_sha256: String,
    recipe_sha256: String,
    input_packages: Vec<InputPackage>,
    package_sha256: String,
}

#[derive(Serialize)]
struct InputPackage {
    id: &'static str,
    sha256: String,
}

struct Baked {
    package: String,
    report: String,
    digest: String,
}

fn compile(recipe_path: &Path) -> Result<Baked, String> {
    let recipe_bytes = read(recipe_path)?;
    let recipe: Recipe = std::str::from_utf8(&recipe_bytes)
        .map_err(|error| error.to_string())
        .and_then(|text| toml::from_str(text).map_err(|error| error.to_string()))
        .map_err(|error| format!("{}: {error}", recipe_path.display()))?;
    if recipe.toolchain_id != TOOLCHAIN_ID {
        return Err(format!(
            "recipe toolchain_id {} is not {TOOLCHAIN_ID}",
            recipe.toolchain_id
        ));
    }
    let source_bytes = read(Path::new(&recipe.source))?;
    let source = std::str::from_utf8(&source_bytes)
        .map_err(|error| format!("{}: {error}", recipe.source))?;

    // The same approved packages `trustsc_build::MeduiScreen` compiles against.
    let standard = trustsc::default_standard_text_package().map_err(|e| e.to_string())?;
    let displays = trustsc::default_display_text_packages().map_err(|e| e.to_string())?;
    let display_refs = displays.iter().collect::<Vec<_>>();
    let images = trustsc::default_image_packages().map_err(|e| e.to_string())?;
    let compiled = compile_medui_source(
        source,
        &CompileOptions::new(recipe.surface_width, recipe.surface_height),
        TextPackages::with_displays(&standard, &display_refs),
        ImagePackages::new(&images),
    )
    .map_err(|diagnostics| {
        diagnostics
            .iter()
            .map(|diagnostic| format!("{}: {}", recipe.source, diagnostic.message))
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    if compiled.id != recipe.screen_id {
        return Err(format!(
            "{} declares screen {}, the recipe names {}",
            recipe.source, compiled.id, recipe.screen_id
        ));
    }

    let package = emit_screen_package_json(&compiled);
    let digest = sha256_hex(package.as_bytes());
    let report = Report {
        report_kind: "trustsc-screen-baker-report",
        toolchain_id: TOOLCHAIN_ID,
        screen_id: compiled.id,
        source_path: recipe.source,
        source_sha256: sha256_hex(&source_bytes),
        recipe_sha256: sha256_hex(&recipe_bytes),
        input_packages: trustsc::PACKAGE_DOCUMENTS
            .iter()
            .map(|(id, bytes)| InputPackage {
                id,
                sha256: sha256_hex(bytes),
            })
            .collect(),
        package_sha256: digest.clone(),
    };
    let mut report = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
    report.push('\n');
    Ok(Baked {
        package,
        report,
        digest,
    })
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("failed to read {}: {error}", path.display()))
}

fn write(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    }
    fs::write(path, contents)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

fn bake(recipe: &Path, package: &Path, report: &Path) -> Result<String, String> {
    let baked = compile(recipe)?;
    write(package, &baked.package)?;
    write(report, &baked.report)?;
    Ok(baked.digest)
}

fn verify(recipe: &Path, package: &Path, report: &Path) -> Result<String, String> {
    let baked = compile(recipe)?;
    for (path, expected) in [(package, &baked.package), (report, &baked.report)] {
        if read(path)? != expected.as_bytes() {
            return Err(format!(
                "{} differs from a fresh bake: run the baker and commit the result",
                path.display()
            ));
        }
    }
    Ok(baked.digest)
}

fn run(arguments: &[String]) -> Result<String, String> {
    let [command, recipe, package, report] = arguments else {
        return Err(USAGE.to_string());
    };
    let (recipe, package, report) = (Path::new(recipe), Path::new(package), Path::new(report));
    match command.as_str() {
        "bake" => Ok(format!("baked package_sha256={}", bake(recipe, package, report)?)),
        "verify" => Ok(format!(
            "verified package_sha256={}",
            verify(recipe, package, report)?
        )),
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    if arguments == ["--help"] {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match run(&arguments) {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bakes_are_identical_and_verify_catches_a_changed_source() {
        let root = env::temp_dir().join(format!("trustsc-screen-baker-{}", std::process::id()));
        fs::create_dir_all(&root).expect("dir");
        let source = root.join("probe.medui");
        let screen = "Screen Probe {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    VulkanViewport {\n        id: view;\n        width: Fill;\n        height: 100px;\n        stream_source: \"SIM\";\n    }\n}\n";
        fs::write(&source, screen).expect("source");
        let recipe = root.join("recipe.toml");
        fs::write(
            &recipe,
            format!(
                "toolchain_id = {TOOLCHAIN_ID:?}\nscreen_id = \"Probe\"\nsource = {:?}\nsurface_width = 800\nsurface_height = 480\n",
                source.display().to_string()
            ),
        )
        .expect("recipe");
        let (package, report) = (root.join("package.json"), root.join("report.json"));

        let first = bake(&recipe, &package, &report).expect("bake");
        let bytes = (read(&package).expect("package"), read(&report).expect("report"));
        assert_eq!(bake(&recipe, &package, &report).expect("bake"), first);
        assert_eq!(
            (read(&package).expect("package"), read(&report).expect("report")),
            bytes
        );
        verify(&recipe, &package, &report).expect("verify");

        // A comment leaves the package alone, but the report records the source bytes.
        fs::write(&source, format!("// note\n{screen}")).expect("source");
        assert_eq!(compile(&recipe).expect("compile").digest, first);
        assert!(verify(&recipe, &package, &report).is_err());

        fs::write(&source, screen.replace("100px", "101px")).expect("source");
        let error = verify(&recipe, &package, &report).expect_err("stale");
        assert!(error.contains("package.json differs"), "{error}");
        fs::remove_dir_all(&root).expect("cleanup");
    }
}

#[cfg(test)]
mod recipe_schema_tests;
