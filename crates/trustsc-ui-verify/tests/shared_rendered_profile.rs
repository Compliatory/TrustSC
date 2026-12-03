//! Runs the `MEDUI-PROFILE-RENDERED` vectors of the pinned `Compliatory/MedUI` checkout through
//! `trustsc_ui_verify::arithmetic`.
//!
//! Every expectation is read from the pinned vector, never from a copy here. As with the compiler
//! cases, a missing checkout is a hard failure under `CI` and an explicit skip notice otherwise,
//! and a profile claimed in `medui-conformance.toml` without an adapter fails the suite.
//!
//! The rules are those of the pinned `spec/profiles.md`, R01 to R04. This says nothing about the
//! `--verify-ui` checks, which implement none of them (ADR-026).

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use trustsc_conformance_support::{
    Json, Manifest, assert_checkout_matches, conformance_root, registry_rules, repo_root,
};
use trustsc_ui_verify::{
    FramePixels,
    arithmetic::{RectI, RoiError, could_be_blend, inflate, rect_contained_by, roi_digest},
};

const PROFILE: &str = "MEDUI-PROFILE-RENDERED";

/// The profiles with an adapter. Anything else claimed in the manifest is unsupported.
// EVIDENCE has its adapter in `shared_evidence_profile.rs`.
const RUNNABLE_PROFILES: &[&str] = &[PROFILE, "MEDUI-PROFILE-EVIDENCE"];

/// The number of `rendered-check` vectors at the pinned commit; a new pin must restate it.
const PINNED_VECTORS: usize = 33;

#[test]
fn pinned_rendered_profile_vectors() {
    let manifest = read_manifest();
    assert_supported_profiles(&manifest);
    assert!(
        manifest.profiles.iter().any(|claim| claim == PROFILE),
        "medui-conformance.toml no longer claims {PROFILE}; drop the claim and this gate together"
    );
    let Some(root) = conformance_root() else {
        return;
    };
    assert_checkout_matches(&root, &manifest.commit);

    let mut executed = 0;
    let mut exercised = BTreeSet::new();
    for path in json_files(&root.join("conformance").join("profiles")) {
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{} should read: {error}", path.display()));
        // Other profiles' vectors use JSON the strict reader refuses. A vector of this profile
        // has to name it, and the exact count below catches one this filter would miss.
        if !text.contains(PROFILE) {
            continue;
        }
        let vector = Json::parse(&text, &path);
        let profile = vector.get(&path, "profile");
        if profile.get(&path, "id").string(&path) != PROFILE {
            continue;
        }
        assert_eq!(
            profile.get(&path, "version").integer(&path),
            1,
            "{}: no adapter for this profile version",
            path.display()
        );
        assert_vector(&vector, &path);
        executed += 1;
        for rule in vector.get(&path, "rules").array(&path) {
            exercised.insert(rule.string(&path).to_string());
        }
    }

    assert_eq!(executed, PINNED_VECTORS, "{PROFILE} vectors executed");
    let rules = registry_rules(&root, PROFILE);
    assert!(!rules.is_empty(), "the registry lists no rule for {PROFILE}");
    for rule in &rules {
        assert!(
            exercised.contains(rule),
            "no executed vector exercised {PROFILE} rule {rule}"
        );
    }
    eprintln!(
        "MedUI {PROFILE}: {executed} vector(s) at {}, rules {exercised:?}",
        manifest.commit
    );
}

#[test]
fn the_adapter_reports_every_wrong_outcome_fixture() {
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rendered-wrong-outcome");
    let fixtures = [
        ("containment-should-be-fail.json", "pass", "fail"),
        ("extent-should-be-pass.json", "fail", "pass"),
        ("hash-should-be-missing-baseline.json", "pass", "missing-baseline"),
        ("tint-should-be-fail.json", "pass", "fail"),
    ];
    assert_eq!(
        json_files(&directory),
        fixtures.map(|(name, ..)| directory.join(name)),
        "every committed fixture is listed here"
    );
    for (name, stated, observed) in fixtures {
        let path = directory.join(name);
        let vector = Json::read(&path);
        let panic = std::panic::catch_unwind(|| assert_vector(&vector, &path))
            .expect_err("a wrong stated outcome must fail the gate");
        let message = panic
            .downcast_ref::<String>()
            .expect("the disagreement assertion provides its message");
        let expected = format!("expected {stated:?}, the adapter observed {observed:?}");
        assert!(message.contains(&expected), "{name}: {message}");
    }
}

#[test]
#[should_panic(expected = "no adapter for MEDUI-PROFILE-INTERACTION")]
fn a_profile_without_an_adapter_cannot_be_claimed() {
    let mut manifest = read_manifest();
    manifest.profiles.push("MEDUI-PROFILE-INTERACTION".to_string());
    assert_supported_profiles(&manifest);
}

fn read_manifest() -> Manifest {
    Manifest::read(&repo_root().join("medui-conformance.toml"))
}

fn assert_supported_profiles(manifest: &Manifest) {
    for claim in &manifest.profiles {
        assert!(
            RUNNABLE_PROFILES.contains(&claim.as_str()),
            "medui-conformance.toml claims a profile with no adapter for {claim}; this suite can \
             only observe {RUNNABLE_PROFILES:?}"
        );
    }
}

fn json_files(directory: &Path) -> Vec<PathBuf> {
    let mut paths = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("{} should list: {error}", directory.display()))
        .map(|entry| entry.expect("directory entry should read").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

fn assert_vector(vector: &Json, path: &Path) {
    let expected = vector.get(path, "expected");
    assert_eq!(
        expected.members(path).len(),
        1,
        "{}: this adapter observes `outcome` only",
        path.display()
    );
    let expected = expected.get(path, "outcome").string(path);
    let observed = observe(vector.get(path, "inputs"), path);
    assert!(
        observed == expected,
        "{}: expected {expected:?}, the adapter observed {observed:?}",
        path.display()
    );
}

/// The outcome of one vector: `pass`, `fail` or `missing-baseline`. A vector this cannot represent
/// is a panic, never an outcome.
fn observe(inputs: &Json, path: &Path) -> &'static str {
    assert_eq!(
        inputs.get(path, "operation").string(path),
        "rendered-check",
        "{}: operation",
        path.display()
    );
    let verdict = |passed| if passed { "pass" } else { "fail" };
    match inputs.get(path, "check").string(path) {
        // R01 extent-equality/1.
        "extent-equality" => {
            assert_inputs(inputs, path, &["golden", "ink"]);
            let golden = rect(inputs.get(path, "golden"), path);
            match inputs.get(path, "ink") {
                Json::Null => "fail",
                ink => verdict(rect(ink, path) == golden),
            }
        }
        // R02 ink-containment/1.
        "ink-containment" => {
            assert_inputs(inputs, path, &["golden", "margin", "ink"]);
            let golden = rect(inputs.get(path, "golden"), path);
            let margin = i32::try_from(inputs.get(path, "margin").integer(path))
                .ok()
                .filter(|margin| *margin >= 0)
                .unwrap_or_else(|| panic!("{}: margin is 0..=i32::MAX", path.display()));
            match inputs.get(path, "ink") {
                Json::Null => "pass",
                ink => verdict(rect_contained_by(rect(ink, path), inflate(golden, margin))),
            }
        }
        // R03 tint-composition/1.
        "tint-composition" => {
            assert_inputs(inputs, path, &["tint", "composites", "samples"]);
            let composites = match inputs.get(path, "composites").integer(path) {
                1 => 1,
                2 => 2,
                other => panic!("{}: one or two composites, got {other}", path.display()),
            };
            let samples = inputs
                .get(path, "samples")
                .array(path)
                .iter()
                .map(|sample| {
                    (
                        opaque(sample.get(path, "rgb"), path),
                        opaque(sample.get(path, "background"), path),
                    )
                })
                .collect::<Vec<_>>();
            let tint = match inputs.get(path, "tint") {
                Json::Null => return "fail",
                tint => opaque(tint, path),
            };
            // No sample also means no sample equal to the tint, so an empty list fails.
            verdict(
                samples.iter().all(|&(rgb, background)| {
                    could_be_blend(rgb, background, tint, composites)
                }) && samples.iter().any(|&(rgb, _)| rgb == tint),
            )
        }
        // R04 rgba8-sha256/1.
        "rgba8-sha256" => {
            assert_inputs(
                inputs,
                path,
                &[
                    "surface",
                    "rgba8",
                    "golden",
                    "baseline",
                    "captureIdentity",
                    "baselineIdentity",
                ],
            );
            let [width, height] = integers(inputs.get(path, "surface"), path)
                .map(|extent| u32::try_from(extent).expect("a surface extent is a u32"));
            let rgba = inputs
                .get(path, "rgba8")
                .array(path)
                .iter()
                .map(|value| channel(value, path))
                .collect::<Vec<_>>();
            assert_eq!(
                rgba.len() as u64,
                u64::from(width) * u64::from(height) * 4,
                "{}: rgba8 holds the whole surface",
                path.display()
            );
            let frame = FramePixels {
                width,
                height,
                rgba: &rgba,
            };
            let digest = match roi_digest(&frame, rect(inputs.get(path, "golden"), path)) {
                Ok(digest) => digest,
                Err(RoiError::OutsideFrame) => return "fail",
                Err(RoiError::TruncatedFrame) => {
                    unreachable!("the buffer length was checked above")
                }
            };
            let capture = inputs.get(path, "captureIdentity");
            let baseline_identity = inputs.get(path, "baselineIdentity");
            let baseline = match inputs.get(path, "baseline") {
                Json::Null => return "missing-baseline",
                baseline => baseline.string(path),
            };
            let hex = digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            verdict(capture == baseline_identity && hex == baseline)
        }
        other => panic!("{}: unknown rendered check {other:?}", path.display()),
    }
}

/// An input this adapter does not read could change the meaning of the vector.
fn assert_inputs(inputs: &Json, path: &Path, names: &[&str]) {
    for (name, _) in inputs.members(path) {
        assert!(
            name == "operation" || name == "check" || names.contains(&name.as_str()),
            "{}: unknown input {name:?}",
            path.display()
        );
    }
}

fn integers<const N: usize>(value: &Json, path: &Path) -> [i64; N] {
    let values = value.array(path);
    assert_eq!(values.len(), N, "{}: expected {N} integers", path.display());
    std::array::from_fn(|index| values[index].integer(path))
}

/// `[x, y, width, height]`.
fn rect(value: &Json, path: &Path) -> RectI {
    let [x, y, w, h] = integers(value, path)
        .map(|v| i32::try_from(v).expect("a rectangle member is an i32"));
    RectI { x, y, w, h }
}

fn channel(value: &Json, path: &Path) -> u8 {
    let value = value.integer(path);
    u8::try_from(value)
        .unwrap_or_else(|_| panic!("{}: channel {value} is outside 0..=255", path.display()))
}

/// An RGB8 observation, read with alpha 255.
fn opaque(value: &Json, path: &Path) -> [u8; 4] {
    let values = value.array(path);
    assert_eq!(values.len(), 3, "{}: expected [r, g, b]", path.display());
    [
        channel(&values[0], path),
        channel(&values[1], path),
        channel(&values[2], path),
        255,
    ]
}
