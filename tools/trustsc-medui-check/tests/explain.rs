//! `--explain`, and the example pairs it prints: each one is compiled under its setup.

use std::{path::PathBuf, process::Command};

use serde_json::Value;
use trustsc_ui_dsl_authoring::{
    CompileOptions, DiagnosticExample, ExampleSetup, ImagePackages, TextPackages,
    compile_medui_file_to_rust_module, compile_medui_source, diagnostic_example, diagnostics,
    parse_medui_bytes,
};

/// Compiles one side of a pair and returns the codes reported; `faulty` applies the setup's fault.
fn codes(example: &DiagnosticExample, source: &str, faulty: bool) -> Vec<&'static str> {
    let setup = example.setup;
    let fault = |wanted: ExampleSetup| faulty && setup == wanted;
    let mut standard = trustsc::default_standard_text_package().expect("standard package");
    if fault(ExampleSetup::MissingLocale) {
        standard.fonts[0].locales.push("zz-ZZ".to_string());
    }
    if fault(ExampleSetup::MissingGlyphSet) {
        standard.numeric_glyph_sets.clear();
    }
    let displays = trustsc::default_display_text_packages().expect("display packages");
    let mut display_refs = displays.iter().collect::<Vec<_>>();
    if fault(ExampleSetup::DuplicateDisplayPackage) {
        display_refs.extend(displays.iter());
    }
    let images = trustsc::default_image_packages().expect("image packages");
    let texts = TextPackages::with_displays(&standard, &display_refs);
    let images = ImagePackages::new(&images);
    let options = CompileOptions::new(800, 480);

    if matches!(
        setup,
        ExampleSetup::UnreadableSource | ExampleSetup::UnwritableOutput
    ) {
        let directory = std::env::temp_dir().join(format!(
            "trustsc-explain-{}-{}-{faulty}",
            std::process::id(),
            example.code
        ));
        std::fs::create_dir_all(&directory).expect("directory");
        let input = directory.join("screen.medui");
        std::fs::write(&input, source).expect("source");
        let (input, output) = (
            if fault(ExampleSetup::UnreadableSource) {
                directory.join("absent.medui")
            } else {
                input
            },
            if fault(ExampleSetup::UnwritableOutput) {
                directory.join("screen.medui").join("screen.rs")
            } else {
                directory.join("screen.rs")
            },
        );
        let result = compile_medui_file_to_rust_module(input, output, options, texts, images);
        std::fs::remove_dir_all(&directory).expect("cleanup");
        return result
            .err()
            .map(|error| error.code().expect("coded"))
            .into_iter()
            .collect();
    }

    let mut bytes = source.as_bytes().to_vec();
    if fault(ExampleSetup::InvalidByte) {
        let mark = source.find('?').expect("the placeholder");
        bytes[mark] = 0xE9;
    }
    let result = match std::str::from_utf8(&bytes) {
        Ok(source) => compile_medui_source(source, &options, texts, images).map(drop),
        Err(_) => parse_medui_bytes(&bytes).map(drop),
    };
    result
        .err()
        .into_iter()
        .flatten()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn every_registered_code_has_a_pair_that_behaves_as_stated() {
    for info in diagnostics() {
        let example =
            diagnostic_example(info.code).unwrap_or_else(|| panic!("{} has no example", info.code));
        let failing = codes(example, example.failing, true);
        assert!(
            !failing.is_empty() && failing.iter().all(|code| *code == info.code),
            "{}: the failing example reports {failing:?}",
            info.code
        );
        let corrected = codes(example, example.corrected, false);
        assert!(
            corrected.is_empty(),
            "{}: the corrected example reports {corrected:?}",
            info.code
        );
        // A pair that differs in nothing must say what does differ.
        assert!(
            example.failing != example.corrected || example.setup.condition().is_some(),
            "{}",
            info.code
        );
    }
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_trustsc-medui-check"))
        .args(args)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")))
        .output()
        .expect("the checker runs");
    (
        output.status.code(),
        String::from_utf8(output.stdout).expect("UTF-8"),
        String::from_utf8(output.stderr).expect("UTF-8"),
    )
}

#[test]
fn explain_prints_the_entry_as_text_in_both_spellings() {
    let (status, text, _) = run(&["--explain", "MEDUI-E050"]);
    assert_eq!(status, Some(0));
    let info = diagnostics()
        .find(|info| info.code == "MEDUI-E050")
        .unwrap();
    let example = diagnostic_example("MEDUI-E050").unwrap();
    for part in [
        "MEDUI-E050 (error)",
        info.summary,
        info.fix_hint,
        example.failing,
        example.corrected.trim_end(),
    ] {
        assert!(text.contains(part), "missing {part:?} in:\n{text}");
    }
    assert_eq!(run(&["--explain=MEDUI-E050"]).1, text);
}

#[test]
fn explain_prints_the_same_content_as_an_object() {
    let (status, json, _) = run(&["--explain", "MEDUI-E050", "--format=json"]);
    assert_eq!(status, Some(0));
    let value: Value = serde_json::from_str(&json).expect("JSON");
    let example = diagnostic_example("MEDUI-E050").unwrap();
    assert_eq!(value["code"], "MEDUI-E050");
    assert_eq!(value["severity"], "error");
    assert!(value["summary"].is_string() && value["fixHint"].is_string());
    assert!(value["example"]["condition"].is_null());
    assert_eq!(value["example"]["failing"], example.failing);
    assert_eq!(value["example"]["corrected"], example.corrected);
}

#[test]
fn an_unknown_code_is_a_usage_error_that_lists_the_known_ones() {
    let (status, stdout, stderr) = run(&["--explain", "MEDUI-E999"]);
    assert_eq!(status, Some(2));
    assert!(stdout.is_empty());
    for info in diagnostics() {
        assert!(
            stderr.contains(info.code),
            "{} is not listed in: {stderr}",
            info.code
        );
    }
    let (status, stdout, _) = run(&["--format=json", "--explain=MEDUI-E999"]);
    assert_eq!(status, Some(2));
    let value: Value = serde_json::from_str(&stdout).expect("JSON");
    assert!(
        value["findings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("MEDUI-E050")
    );
}

#[test]
fn explain_refuses_a_missing_code_and_extra_arguments() {
    for args in [
        &["--explain"][..],
        &["--explain="],
        &["--explain", "--format=json"],
        &["--explain", "MEDUI-E050", "screen.medui"],
        &["--explain", "MEDUI-E050", "--dump-ir"],
        &["--explain", "MEDUI-E050", "--explain=MEDUI-E051"],
        &["--dump-ir"],
    ] {
        assert_eq!(run(args).0, Some(2), "{args:?}");
    }
    assert!(run(&["--dump-ir"]).2.contains("--dump-ir needs the path"));
}

#[test]
fn help_documents_the_exit_codes() {
    let (status, text, _) = run(&["--help"]);
    assert_eq!(status, Some(0));
    for part in [
        "--explain",
        "--dump-ir",
        "exit codes: 0 ok, 1 findings, 2 usage",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
}
