//! `--dump-ir`: the committed screen package plus the text budget table.

use std::{
    path::PathBuf,
    process::{Command, Output},
};

use serde_json::Value;

const REGENERATE: &str = "cargo run -q -p trustsc-medui-check -- --dump-ir examples/class_c_monitor/neurosense.medui > tools/trustsc-medui-check/tests/fixtures/neurosense.ir.json";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    let full = repo_root().join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|error| panic!("{}: {error}", full.display()))
}

fn dump(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_trustsc-medui-check"))
        .arg("--dump-ir")
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("the checker runs")
}

fn neurosense() -> String {
    let output = dump(&["examples/class_c_monitor/neurosense.medui"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8")
}

#[test]
fn the_neurosense_ir_is_the_committed_golden() {
    assert!(
        neurosense() == read("tools/trustsc-medui-check/tests/fixtures/neurosense.ir.json"),
        "the golden IR is stale; run:\n  {REGENERATE}"
    );
}

#[test]
fn the_ir_is_the_committed_package_plus_the_budget_table() {
    let mut ir: Value = serde_json::from_str(&neurosense()).expect("JSON");
    let package: Value =
        serde_json::from_str(&read("generated/screens/NeuroSense500/package.json")).expect("JSON");
    assert_eq!(ir["nodes"], package["nodes"]);
    let object = ir.as_object_mut().expect("object");
    let budgets = object.remove("textBudgets").expect("textBudgets");
    let declared = object["surface"]
        .as_object_mut()
        .expect("surface")
        .remove("declaredInSource");
    assert_eq!(declared, Some(Value::Bool(true)));
    assert_eq!(ir, package);

    let budgets = budgets.as_array().expect("array");
    let of = |node: &str| {
        budgets
            .iter()
            .filter(|budget| budget["nodeId"] == node)
            .collect::<Vec<_>>()
    };
    // One entry per state, each measured in every approved locale.
    assert_eq!(of("system-status").len(), 3);
    let title = of("device-title")[0];
    assert_eq!(title["textKey"], "STR-NS-TITLE");
    assert_eq!(title["boxWidth"], 340);
    let locales = title["locales"].as_array().expect("locales");
    assert_eq!(locales.len(), 4);
    let widest = locales
        .iter()
        .max_by_key(|measure| measure["width"].as_u64())
        .expect("a locale");
    let named = locales
        .iter()
        .find(|measure| measure["locale"] == title["widestLocale"])
        .expect("the widest locale is measured");
    assert_eq!(named["width"], widest["width"]);
    assert_eq!(named["lines"], 1);
    for node in ["wall-clock", "sedation-index", "patient-id-input"] {
        assert!(of(node)[0]["textKey"].is_null(), "{node}");
    }
    for budget in budgets {
        for measure in budget["locales"].as_array().expect("locales") {
            assert!(
                measure["width"].as_u64() <= budget["boxWidth"].as_u64(),
                "{budget}"
            );
        }
    }
}

#[test]
fn a_surface_that_is_not_declared_is_reported_so() {
    let output = dump(&["examples/hello_world/hello_world.medui"]);
    assert!(output.status.success());
    let ir: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(ir["surface"]["declaredInSource"], false);
    assert_eq!(ir["surface"]["width"], 800);
    let notice = ir["textBudgets"]
        .as_array()
        .expect("array")
        .iter()
        .find(|budget| budget["nodeId"] == "notice")
        .expect("the wrapped label");
    assert!(
        notice["locales"]
            .as_array()
            .expect("locales")
            .iter()
            .any(|measure| measure["lines"].as_u64() > Some(1))
    );
}

#[test]
fn a_compile_error_prints_diagnostics_and_no_ir() {
    let path = std::env::temp_dir().join(format!("trustsc-dump-ir-{}.medui", std::process::id()));
    let broken = read("examples/hello_world/hello_world.medui")
        .replace("Theme.Colors.Title", "Theme.Colors.Missing");
    std::fs::write(&path, broken).expect("source");
    let text = dump(&[path.to_str().expect("UTF-8")]);
    let json = dump(&[path.to_str().expect("UTF-8"), "--format=json"]);
    std::fs::remove_file(&path).expect("cleanup");

    assert_eq!(text.status.code(), Some(1));
    assert!(text.stdout.is_empty());
    assert!(String::from_utf8_lossy(&text.stderr).contains("MEDUI-E030"));
    assert_eq!(json.status.code(), Some(1));
    let envelope: Value = serde_json::from_slice(&json.stdout).expect("JSON");
    assert_eq!(envelope["findings"][0]["code"], "MEDUI-E030");
    assert!(envelope.get("nodes").is_none());
}
