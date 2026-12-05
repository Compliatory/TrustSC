//! Runs the `MEDUI-PROFILE-EVIDENCE` vectors of the pinned `Compliatory/MedUI` checkout through
//! `trustsc_ui_verify::evidence::aggregate_evidence`, and its evidence contract documents through
//! the shared schema validator.
//!
//! Every expectation is read from the pinned files. A missing checkout is a hard failure under
//! `CI` and an explicit skip notice otherwise.
//!
//! The product function takes typed identities; this adapter reads them from JSON. A JSON identity
//! the types cannot hold (a missing, extra or mistyped member) is a malformed one (E01), and each
//! identity is also judged against the pinned `$defs/identity`, so the two cannot drift apart.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use trustsc_conformance_support::{
    Json, Manifest, assert_checkout_matches, conformance_root, registry_rules, repo_root, validate,
};
use trustsc_ui::{
    CompiledNode, CompiledNodeKind, CompiledScreenPackage, CvCheckKind, GoldenReferenceEntry,
    LabelSpec, LayoutKind, LayoutSpec, Rect, resolve_color_token,
};
use trustsc_ui_verify::evidence::{
    Aggregate, Asset, Identity, Producer, Row, RowOutcome, Versioned, aggregate_evidence,
};
use trustsc_ui_verify::{
    FrameExpectations, FramePixels, Observation, PlannedCapture, RunIdentity, derive_evidence,
    emit_evidence_json, verify_frame,
};

const PROFILE: &str = "MEDUI-PROFILE-EVIDENCE";

/// The counts at the pinned commit; a new pin must restate them.
const PINNED_VECTORS: usize = 31;
const PINNED_DOCUMENTS: usize = 29;

#[test]
fn pinned_evidence_profile_vectors() {
    let manifest = read_manifest();
    assert!(
        manifest.profiles.iter().any(|claim| claim == PROFILE),
        "medui-conformance.toml no longer claims {PROFILE}; drop the claim and this gate together"
    );
    let Some(root) = pinned_root(&manifest) else {
        return;
    };
    let schema = identity_schema(&root);

    let mut executed = 0;
    let mut exercised = BTreeSet::new();
    for path in json_files(&root.join("conformance").join("profiles")) {
        let text = read(&path);
        // Other profiles' vectors use JSON the strict reader refuses. The exact count below
        // catches a vector this filter would miss.
        if !text.contains("aggregate-evidence") {
            continue;
        }
        let vector = Json::parse(&text, &path);
        if vector.get(&path, "inputs").get(&path, "operation").string(&path) != "aggregate-evidence"
        {
            continue;
        }
        let profile = vector.get(&path, "profile");
        assert_eq!(profile.get(&path, "id").string(&path), PROFILE, "{}", path.display());
        assert_eq!(profile.get(&path, "version").integer(&path), 1, "{}", path.display());
        assert_vector(&vector, &schema, &path);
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
fn pinned_evidence_contract_documents() {
    let manifest = read_manifest();
    let Some(root) = pinned_root(&manifest) else {
        return;
    };
    let schema = Json::read(&root.join("schemas").join("evidence.schema.json"));

    let mut executed = 0;
    for path in json_files(&root.join("conformance").join("contracts")) {
        let case = Json::read(&path);
        if case.get(&path, "schema").string(&path) != "evidence" {
            continue;
        }
        assert!(
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("report-")),
            "{}: an evidence document outside report-*.json",
            path.display()
        );
        let problems = validate(case.get(&path, "document"), &schema);
        assert_eq!(
            problems.is_empty(),
            case.get(&path, "valid").boolean(&path),
            "{}: {problems:?}",
            path.display()
        );
        executed += 1;
    }
    assert_eq!(executed, PINNED_DOCUMENTS, "evidence contract documents validated");
    eprintln!("MedUI evidence schema: {executed} document(s) at {}", manifest.commit);
}

/// No `.medui` source compiles to a mappable obligation since #188, so no rendered run writes an
/// envelope. This keeps the emitter checked against the pinned schema: the screen is built by hand
/// (a `Label` with a `ColorHash` golden reference, which the compiler refuses), the frame is
/// synthetic and the identity values are placeholders. It is no rendered evidence.
#[test]
fn an_envelope_of_a_hand_built_screen_satisfies_the_pinned_schema() {
    let manifest = read_manifest();
    let Some(root) = pinned_root(&manifest) else {
        return;
    };
    let schema = Json::read(&root.join("schemas").join("evidence.schema.json"));
    let ground = [0, 0, 0, 255];
    let tint = resolve_color_token("Theme.Colors.Title")
        .expect("theme token")
        .map(|channel| (channel * 255.0).round() as u8);

    for (painted, outcome) in [(tint, Aggregate::Pass), (ground, Aggregate::Fail)] {
        let mut rgba = ground.repeat(16);
        rgba[..4].copy_from_slice(&painted);
        let frame = FramePixels { width: 4, height: 4, rgba: &rgba };
        let expectations = FrameExpectations::new(ground).with_ground("caption", ground);
        let capture = PlannedCapture {
            locale: "en-US".to_string(),
            scenario: None,
            capture: "base".to_string(),
        };
        let observations: Vec<Observation> = verify_frame(&HAND_BUILT, frame, &expectations)
            .into_iter()
            .map(|check| Observation {
                capture: capture.clone(),
                node: check.node_id,
                check: check.kind.as_str().to_string(),
                outcome: check.outcome,
            })
            .collect();
        let run = RunIdentity {
            contract: manifest.commit.clone(),
            producer: Producer {
                name: "trustsc-ui-verify".to_string(),
                version: "0".to_string(),
                source: "0".repeat(40),
            },
            artifact: "0".repeat(64),
            assets: Vec::new(),
            backend: "synthetic".to_string(),
            configuration: "0".repeat(64),
        };
        let derived = derive_evidence(&HAND_BUILT, &run, &[capture], &observations)
            .expect("derived envelope");
        assert_eq!(derived.obligations.len(), 1);
        assert_eq!(aggregate_evidence(&derived.obligations, &derived.rows), outcome);
        let path = Path::new("hand-built envelope");
        let document = Json::parse(&emit_evidence_json(&derived), path);
        let problems = validate(&document, &schema);
        assert!(problems.is_empty(), "{problems:?}");
    }
}

const CAPTION: Rect = Rect { x: 0, y: 0, width: 4, height: 4 };

static HAND_BUILT: CompiledScreenPackage = CompiledScreenPackage {
    screen_id: "HandBuilt",
    layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
    nodes: &[CompiledNode {
        id: "caption",
        bounds: CAPTION,
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR",
            color_token: "Theme.Colors.Title",
        }),
    }],
    golden_references: &[GoldenReferenceEntry {
        node_id: "caption",
        bounds: CAPTION,
        text_key: Some("STR"),
        color_token: Some("Theme.Colors.Title"),
        cv_checks: &[CvCheckKind::ColorHash],
    }],
    approved_text_packages: &[],
    approved_font_packages: &[],
    approved_image_packages: &[],
};

/// Judges an envelope `--verify-ui --medui-evidence-out` wrote, named by
/// `TRUSTSC_MEDUI_EVIDENCE` (relative to the repository root). It needs a rendered run of a screen
/// with a mappable obligation. No committed screen has one since #188, so CI does not call it:
/// call it again there as soon as one does.
#[test]
#[ignore = "needs an envelope from a --verify-ui run"]
fn derived_envelope() {
    let manifest = read_manifest();
    let named = std::env::var_os("TRUSTSC_MEDUI_EVIDENCE").expect("TRUSTSC_MEDUI_EVIDENCE");
    let path = repo_root().join(named);
    let root = pinned_root(&manifest).expect("the pinned MedUI checkout is required");
    let document = Json::read(&path);
    let schema = Json::read(&root.join("schemas").join("evidence.schema.json"));
    let problems = validate(&document, &schema);
    assert!(problems.is_empty(), "{}: {problems:?}", path.display());

    let typed = |value: &Json| {
        let identity = identity(value).expect("identity");
        assert_eq!(identity.contract, manifest.commit);
        // The artifact is the committed package of the screen the identity names.
        let package = repo_root()
            .join("generated/screens")
            .join(&identity.screen)
            .join("package.json");
        let bytes = fs::read(&package).unwrap_or_else(|e| panic!("{}: {e}", package.display()));
        assert_eq!(identity.artifact, trustsc_ui_verify::sha256_hex(&bytes));
        identity
    };
    let obligations: Vec<Identity> =
        document.get(&path, "obligations").array(&path).iter().map(typed).collect();
    let rows: Vec<Row> = document
        .get(&path, "rows")
        .array(&path)
        .iter()
        .map(|row| Row {
            identity: typed(row.get(&path, "identity")),
            outcome: match row.get(&path, "outcome").string(&path) {
                "pass" => RowOutcome::Pass,
                "fail" => RowOutcome::Fail,
                "unsupported" => RowOutcome::Unsupported,
                "not-run" => RowOutcome::NotRun,
                "missing-baseline" => RowOutcome::MissingBaseline,
                other => panic!("outcome {other}"),
            },
        })
        .collect();
    assert_eq!(aggregate_evidence(&obligations, &rows), Aggregate::Pass);
    eprintln!("{}: {} obligation(s), aggregate pass", path.display(), obligations.len());
}

#[test]
fn every_invalid_document_fixture_is_rejected() {
    let paths = fixtures(
        "evidence-invalid",
        &[
            "bad-asset-id.json",
            "bad-contract-pattern.json",
            "missing-node.json",
            "unknown-check-id.json",
        ],
    );
    let Some(root) = pinned_root(&read_manifest()) else {
        return;
    };
    let schema = Json::read(&root.join("schemas").join("evidence.schema.json"));
    for path in paths {
        let document = Json::read(&path);
        let problems = validate(&document, &schema);
        assert!(!problems.is_empty(), "{}: accepted", path.display());
        for obligation in document.get(&path, "obligations").array(&path) {
            assert!(
                !identity(obligation).is_some_and(|identity| identity.is_well_formed()),
                "{}: the product function accepts this identity",
                path.display()
            );
        }
    }
}

#[test]
fn the_adapter_reports_every_wrong_outcome_fixture() {
    let stated = [
        ("malformed-identity-should-be-fail.json", "pass", "fail"),
        ("empty-should-be-not-run.json", "pass", "not-run"),
        ("complete-should-be-pass.json", "fail", "pass"),
    ];
    let paths = fixtures("evidence-wrong-outcome", &stated.map(|(name, ..)| name));
    let Some(root) = pinned_root(&read_manifest()) else {
        return;
    };
    let schema = identity_schema(&root);
    for (name, expected, observed) in stated {
        let path = paths
            .iter()
            .find(|path| path.ends_with(name))
            .expect("listed above");
        let vector = Json::read(path);
        let panic = std::panic::catch_unwind(|| assert_vector(&vector, &schema, path))
            .expect_err("a wrong stated outcome must fail the gate");
        let message = panic
            .downcast_ref::<String>()
            .expect("the disagreement assertion provides its message");
        let wanted = format!("expected {expected:?}, the adapter observed {observed:?}");
        assert!(message.contains(&wanted), "{name}: {message}");
    }
}

#[test]
fn identity_key_order_does_not_matter() {
    let first = r#"{"contract":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "producer":{"name":"p","version":"1","source":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},
        "profile":{"id":"MEDUI-PROFILE-RENDERED","version":1},
        "artifact":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
        "assets":[],"screen":"s","node":"n","locale":null,"scenario":"static",
        "capture":"c","frame":0,"check":{"id":"extent-equality","version":1},"backend":"b",
        "configuration":"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"}"#;
    let second = r#"{"configuration":"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
        "backend":"b","check":{"version":1,"id":"extent-equality"},"frame":0,"capture":"c",
        "scenario":"static","locale":null,"node":"n","screen":"s","assets":[],
        "artifact":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
        "profile":{"version":1,"id":"MEDUI-PROFILE-RENDERED"},
        "producer":{"source":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","version":"1","name":"p"},
        "contract":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#;
    let read = |text| identity(&Json::parse(text, Path::new("inline"))).expect("an identity");
    let row = Row {
        identity: read(second),
        outcome: RowOutcome::Pass,
    };
    assert_eq!(aggregate_evidence(&[read(first)], &[row]), Aggregate::Pass);
}

fn read_manifest() -> Manifest {
    Manifest::read(&repo_root().join("medui-conformance.toml"))
}

fn pinned_root(manifest: &Manifest) -> Option<PathBuf> {
    let root = conformance_root()?;
    assert_checkout_matches(&root, &manifest.commit);
    Some(root)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{} should read: {error}", path.display()))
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

/// The committed fixtures of one directory, which must be exactly `names`.
fn fixtures(directory: &str, names: &[&str]) -> Vec<PathBuf> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(directory);
    let mut listed = names
        .iter()
        .map(|name| directory.join(name))
        .collect::<Vec<_>>();
    listed.sort();
    assert_eq!(json_files(&directory), listed, "every committed fixture is listed here");
    listed
}

/// A schema for one identity: the evidence schema's own definitions behind a `$ref`.
fn identity_schema(root: &Path) -> Json {
    let path = root.join("schemas").join("evidence.schema.json");
    let definitions = Json::read(&path).get(&path, "$defs").clone();
    Json::Obj(vec![
        ("$ref".to_string(), Json::Str("#/$defs/identity".to_string())),
        ("$defs".to_string(), definitions),
    ])
}

fn assert_vector(vector: &Json, schema: &Json, path: &Path) {
    let expected = vector.get(path, "expected");
    for (name, _) in expected.members(path) {
        assert!(
            name == "outcome" || name == "rowOutcomes",
            "{}: this adapter does not observe {name:?}",
            path.display()
        );
    }
    let inputs = vector.get(path, "inputs");
    for (name, _) in inputs.members(path) {
        assert!(
            ["operation", "obligations", "rows"].contains(&name.as_str()),
            "{}: unknown input {name:?}",
            path.display()
        );
    }

    let mut malformed = false;
    let mut judged = |value: &Json| {
        let typed = identity(value);
        // The schema cannot state the asset order, so it only has to agree when that holds.
        let schema_valid = validate(value, schema).is_empty();
        let ascending = value.optional("assets").is_some_and(|assets| {
            matches!(assets, Json::Arr(assets) if assets.windows(2).all(|pair| {
                matches!(
                    (pair[0].optional("id"), pair[1].optional("id")),
                    (Some(Json::Str(a)), Some(Json::Str(b))) if a < b
                )
            }))
        });
        let well_formed = typed.as_ref().is_some_and(Identity::is_well_formed);
        assert_eq!(
            well_formed,
            schema_valid && ascending,
            "{}: the product and the pinned schema disagree on {value:?}",
            path.display()
        );
        malformed |= !well_formed;
        typed
    };

    let obligations = inputs
        .get(path, "obligations")
        .array(path)
        .iter()
        .map(&mut judged)
        .collect::<Vec<_>>();
    let mut stated_outcomes = Vec::new();
    let rows = inputs
        .get(path, "rows")
        .array(path)
        .iter()
        .map(|row| {
            assert_eq!(row.members(path).len(), 2, "{}: row members", path.display());
            let name = row.get(path, "outcome").string(path);
            stated_outcomes.push(name.to_string());
            let outcome = match name {
                "pass" => RowOutcome::Pass,
                "fail" => RowOutcome::Fail,
                "unsupported" => RowOutcome::Unsupported,
                "not-run" => RowOutcome::NotRun,
                "missing-baseline" => RowOutcome::MissingBaseline,
                other => panic!("{}: unknown row outcome {other:?}", path.display()),
            };
            judged(row.get(path, "identity")).map(|identity| Row { identity, outcome })
        })
        .collect::<Vec<_>>();

    // An identity the types cannot hold never reaches the product function: E01 fails it here.
    let observed = match (
        obligations.into_iter().collect::<Option<Vec<_>>>(),
        rows.into_iter().collect::<Option<Vec<_>>>(),
    ) {
        (Some(obligations), Some(rows)) => match aggregate_evidence(&obligations, &rows) {
            Aggregate::Pass => "pass",
            Aggregate::Fail => "fail",
            Aggregate::NotRun => "not-run",
        },
        _ => {
            assert!(malformed);
            "fail"
        }
    };
    let expected_outcome = expected.get(path, "outcome").string(path);
    assert!(
        observed == expected_outcome,
        "{}: expected {expected_outcome:?}, the adapter observed {observed:?}",
        path.display()
    );
    // E03: each row's own outcome stays visible; aggregation takes the rows by reference.
    if let Some(wanted) = expected.optional("rowOutcomes") {
        let wanted = wanted
            .array(path)
            .iter()
            .map(|outcome| outcome.string(path))
            .collect::<Vec<_>>();
        assert_eq!(stated_outcomes, wanted, "{}: row outcomes", path.display());
    }
}

/// The typed identity, or `None` when the JSON does not have exactly its members and types.
fn identity(value: &Json) -> Option<Identity> {
    let [
        contract,
        producer,
        profile,
        artifact,
        assets,
        screen,
        node,
        locale,
        scenario,
        capture,
        frame,
        check,
        backend,
        configuration,
    ] = members(
        value,
        [
            "contract",
            "producer",
            "profile",
            "artifact",
            "assets",
            "screen",
            "node",
            "locale",
            "scenario",
            "capture",
            "frame",
            "check",
            "backend",
            "configuration",
        ],
    )?;
    let [name, version, source] = members(producer, ["name", "version", "source"])?;
    let Json::Arr(assets) = assets else {
        return None;
    };
    Some(Identity {
        contract: text(contract)?,
        producer: Producer {
            name: text(name)?,
            version: text(version)?,
            source: text(source)?,
        },
        profile: versioned(profile)?,
        artifact: text(artifact)?,
        assets: assets
            .iter()
            .map(|asset| {
                let [id, digest] = members(asset, ["id", "digest"])?;
                Some(Asset {
                    id: text(id)?,
                    digest: text(digest)?,
                })
            })
            .collect::<Option<_>>()?,
        screen: text(screen)?,
        node: text(node)?,
        locale: match locale {
            Json::Null => None,
            other => Some(text(other)?),
        },
        scenario: text(scenario)?,
        capture: text(capture)?,
        frame: natural(frame)?,
        check: versioned(check)?,
        backend: text(backend)?,
        configuration: text(configuration)?,
    })
}

fn members<'a, const N: usize>(value: &'a Json, names: [&str; N]) -> Option<[&'a Json; N]> {
    let Json::Obj(members) = value else {
        return None;
    };
    if members.len() != N {
        return None;
    }
    let found = names
        .iter()
        .map(|name| value.optional(name))
        .collect::<Option<Vec<_>>>()?;
    found.try_into().ok()
}

fn text(value: &Json) -> Option<String> {
    match value {
        Json::Str(value) => Some(value.clone()),
        _ => None,
    }
}

/// A non-negative integer; as in JSON Schema, `1.0` is one.
fn natural(value: &Json) -> Option<u64> {
    match *value {
        Json::Int(value) => u64::try_from(value).ok(),
        Json::Float(value) if value >= 0.0 && value.fract() == 0.0 && value < 2f64.powi(63) => {
            Some(value as u64)
        }
        _ => None,
    }
}

fn versioned(value: &Json) -> Option<Versioned> {
    let [id, version] = members(value, ["id", "version"])?;
    Some(Versioned {
        id: text(id)?,
        version: natural(version)?,
    })
}
