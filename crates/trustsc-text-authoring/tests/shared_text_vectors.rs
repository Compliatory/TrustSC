//! The line-break vectors of the pinned MedUI checkout (`conformance/text/`, MEDUI-DEC-012) run
//! against `break_lines`. Each vector is checked against the checkout's text-case schema first.

use std::{fs, path::Path};

use trustsc_conformance_support::{
    Json, Manifest, assert_checkout_matches, conformance_root, repo_root, validate,
};
use trustsc_text_authoring::{BreakError, break_lines};

const VECTORS: usize = 26;

fn run(path: &Path, case: &Json) {
    let inputs = case.get(path, "inputs");
    let text: Vec<char> = inputs.get(path, "text").string(path).chars().collect();
    let width = inputs.get(path, "width").integer(path);
    let mut advances: Vec<(char, i64)> = Vec::new();
    if let Some(list) = inputs.optional("advances") {
        for entry in list.array(path) {
            let scalar = entry.get(path, "scalar").string(path);
            let mut chars = scalar.chars();
            let (Some(scalar), None) = (chars.next(), chars.next()) else {
                panic!("{}: scalar {scalar:?} is not one scalar", path.display());
            };
            advances.push((scalar, entry.get(path, "advance").integer(path)));
        }
    }
    let advance_of = |scalar: char| {
        advances.iter().find(|(listed, _)| *listed == scalar).map_or(1, |&(_, advance)| advance)
    };
    let result = break_lines(&text, width, |range| text[range].iter().map(|&c| advance_of(c)).sum());

    let expected = case.get(path, "expected");
    match (expected.optional("lines"), expected.optional("error")) {
        (Some(lines), None) => {
            let lines: Vec<String> =
                lines.array(path).iter().map(|line| line.string(path).to_string()).collect();
            let got: Vec<String> = result
                .unwrap_or_else(|error| panic!("{}: refused with {error:?}", path.display()))
                .into_iter()
                .map(|range| text[range].iter().collect())
                .collect();
            assert_eq!(got, lines, "{}", path.display());
        }
        (None, Some(error)) => {
            assert_eq!(error.string(path), "word-too-wide", "{}", path.display());
            assert!(
                matches!(result, Err(BreakError::WordTooWide { .. })),
                "{}: expected word-too-wide, got {result:?}",
                path.display()
            );
        }
        _ => panic!("{}: expected has neither or both of lines and error", path.display()),
    }
}

#[test]
fn every_pinned_text_vector_passes() {
    let Some(root) = conformance_root() else { return };
    assert_checkout_matches(&root, &Manifest::read(&repo_root().join("medui-conformance.toml")).commit);
    let schema_path = root.join("schemas").join("text-case.schema.json");
    let schema = Json::read(&schema_path);
    let directory = root.join("conformance").join("text");
    let mut paths: Vec<_> = fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{} should list: {error}", directory.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    for path in &paths {
        let case = Json::read(path);
        assert_eq!(validate(&case, &schema), [""; 0], "{}", path.display());
        run(path, &case);
    }
    assert_eq!(paths.len(), VECTORS, "text vectors in the pinned checkout");
    println!("MedUI conformance: {VECTORS} of {VECTORS} text vectors agree");
}
