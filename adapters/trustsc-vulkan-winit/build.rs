//! Records, for the derived MEDUI evidence envelope, the commit this adapter was built from and
//! the pinned contract commit. A value that cannot be read is left empty, and the derivation then
//! refuses to emit an envelope.

use std::{env, fs, path::Path, process::Command};

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (output.status.success() && !text.is_empty()).then_some(text)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    // The reflog changes on every commit and checkout. Outside a repository nothing is watched.
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]) {
        if Path::new(&log).exists() {
            println!("cargo:rerun-if-changed={log}");
        }
    }
    if let Some(head) = git(&["rev-parse", "--git-path", "HEAD"]) {
        println!("cargo:rerun-if-changed={head}");
    }
    let source = git(&["rev-parse", "HEAD"]).unwrap_or_default();
    println!("cargo:rustc-env=TRUSTSC_BUILD_COMMIT={source}");

    let root = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let manifest = Path::new(&root).join("../../medui-conformance.toml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let contract = fs::read_to_string(&manifest)
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let value = line.strip_prefix("commit")?.trim_start().strip_prefix('=')?;
                Some(value.trim().trim_matches('"').to_string())
            })
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=TRUSTSC_CONTRACT_COMMIT={contract}");
}
