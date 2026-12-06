//! The consumer-manifest contract: the pinned `conformance/contracts` manifest cases, and this
//! repository's `medui-conformance.toml`, through the one validator, against the schema of the
//! pinned checkout.

use std::{fs, path::PathBuf};

use trustsc_conformance_support::{
    Json, Manifest, assert_checkout_matches, check_schema, conformance_root, parse_toml, repo_root,
    validate_consumer_manifest,
};

const MANIFEST_CASES: usize = 35;

fn manifest_path() -> PathBuf {
    repo_root().join("medui-conformance.toml")
}

fn pinned_root() -> Option<PathBuf> {
    let root = conformance_root()?;
    assert_checkout_matches(&root, &Manifest::read(&manifest_path()).commit);
    Some(root)
}

fn json_files(directory: PathBuf) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{} should list: {error}", directory.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    paths
}

#[test]
fn every_pinned_schema_is_enforceable() {
    let Some(root) = pinned_root() else { return };
    let paths = json_files(root.join("schemas"));
    assert!(!paths.is_empty(), "the checkout has no schema");
    for path in paths {
        assert_eq!(
            check_schema(&Json::read(&path)),
            [""; 0],
            "{}",
            path.display()
        );
    }
}

#[test]
fn manifest_contract_cases_agree() {
    let Some(root) = pinned_root() else { return };
    let mut cases = 0;
    for path in json_files(root.join("conformance").join("contracts")) {
        let case = Json::read(&path);
        if case.get(&path, "schema").string(&path) != "consumer-manifest" {
            continue;
        }
        cases += 1;
        let valid = case.get(&path, "valid").boolean(&path);
        let problems = validate_consumer_manifest(&root, case.get(&path, "document"));
        assert_eq!(
            problems.is_empty(),
            valid,
            "{}: contract says valid={valid}, validator found {problems:?}",
            path.display()
        );
    }
    assert_eq!(cases, MANIFEST_CASES, "consumer-manifest contract cases");
    println!("MedUI conformance: {cases} of {cases} consumer-manifest contract cases agree");
}

#[test]
fn own_manifest_validates_and_broken_ones_do_not() {
    let Some(root) = pinned_root() else { return };
    let path = manifest_path();
    let text = fs::read_to_string(&path).expect("the manifest should read");
    let problems = |text: &str| validate_consumer_manifest(&root, &parse_toml(text, &path));
    assert_eq!(problems(&text), [""; 0]);

    // The manifest with the line declaring `key` replaced.
    let with = |key: &str, line: &str| {
        let prefix = format!("{key} = ");
        assert!(text.lines().any(|l| l.starts_with(&prefix)), "no {key}");
        text.lines()
            .map(|l| if l.starts_with(&prefix) { line } else { l })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let with_extensions = |items: &str| {
        let line = format!("local_extensions = [{items}]");
        // Appended, or replacing the manifest's own declaration.
        if text.lines().any(|l| l.starts_with("local_extensions = ")) {
            with("local_extensions", &line)
        } else {
            format!("{text}\n{line}\n")
        }
    };
    const FIRST: &str = r#"{ entry = "Gauge", proposal = "MEDUI-DEC-010" }"#;
    // A declaration of a name no pin defines, citing a decision the pin has, is accepted.
    assert_eq!(problems(&with_extensions(FIRST)), [""; 0]);
    let rendered = r#"{ id = "MEDUI-PROFILE-RENDERED", version = 1 }"#;
    let commit = Manifest::read(&path).commit;
    for (label, broken) in [
        ("an unknown key", format!("{text}\nprofile = []\n")),
        (
            "a misspelt key",
            with("capabilities", r#"capabilties = ["syntax"]"#),
        ),
        ("no profile", with("profiles", "profiles = []")),
        (
            "an unknown profile id",
            with(
                "profiles",
                r#"profiles = [{ id = "MEDUI-PROFILE-BOGUS", version = 1 }]"#,
            ),
        ),
        (
            "a duplicated profile",
            with("profiles", &format!("profiles = [{rendered}, {rendered}]")),
        ),
        (
            "a 39-character commit",
            with("commit", &format!("commit = \"{}\"", &commit[..39])),
        ),
    ] {
        assert!(!problems(&broken).is_empty(), "{label} should be rejected");
    }
}
