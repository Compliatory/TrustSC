use trustsc_ui::{
    CompiledNode, CompiledNodeKind, CvCheckKind, GoldenReferenceEntry, LabelSpec, LayoutKind,
    LayoutSpec, Rect,
};

use super::*;
use crate::evidence::{Aggregate, aggregate_evidence};

const BOUNDS: Rect = Rect { x: 0, y: 0, width: 10, height: 10 };

const fn screen(golden_references: &'static [GoldenReferenceEntry]) -> CompiledScreenPackage {
    CompiledScreenPackage {
        screen_id: "Screen",
        layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
        nodes: &[CompiledNode {
            id: "caption",
            bounds: BOUNDS,
            kind: CompiledNodeKind::Label(LabelSpec {
                text_key: "STR",
                color_token: "Theme.Colors.Title",
            }),
        }],
        golden_references,
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    }
}

static MAPPED: CompiledScreenPackage = screen(&[GoldenReferenceEntry {
    node_id: "caption",
    bounds: BOUNDS,
    text_key: Some("STR"),
    color_token: Some("Theme.Colors.Title"),
    cv_checks: &[CvCheckKind::Bounds, CvCheckKind::ColorHash],
}]);

static UNMAPPED: CompiledScreenPackage = screen(&[]);

fn run() -> RunIdentity {
    let asset = |id: &str| Asset { id: id.to_string(), digest: "d".repeat(64) };
    RunIdentity {
        contract: "a".repeat(40),
        producer: Producer {
            name: "producer".to_string(),
            version: "1".to_string(),
            source: "b".repeat(40),
        },
        artifact: "ab".repeat(32),
        assets: vec![asset("shader/b"), asset("font/a"), asset("shader/b")],
        backend: "lavapipe".to_string(),
        configuration: "e".repeat(64),
    }
}

fn captures() -> Vec<PlannedCapture> {
    vec![
        PlannedCapture { locale: "en-US".to_string(), scenario: None, capture: "base".to_string() },
        PlannedCapture {
            locale: "en-US".to_string(),
            scenario: Some("f".repeat(64)),
            capture: "flow/typed".to_string(),
        },
    ]
}

fn observation(capture: &PlannedCapture, check: &str) -> Observation {
    Observation {
        capture: capture.clone(),
        node: "caption".to_string(),
        check: check.to_string(),
        outcome: CheckOutcome::Pass,
    }
}

fn observations() -> Vec<Observation> {
    captures()
        .iter()
        .flat_map(|capture| {
            [observation(capture, "tint_composition"), observation(capture, "golden_bounds")]
        })
        .collect()
}

#[test]
fn one_obligation_per_capture_and_unmapped_checks_are_counted() {
    let derived = derive_evidence(&MAPPED, &run(), &captures(), &observations()).unwrap();
    assert_eq!(derived.obligations.len(), 2);
    assert_eq!(derived.excluded, 2);
    assert_eq!(aggregate_evidence(&derived.obligations, &derived.rows), Aggregate::Pass);
    let ids: Vec<&str> = derived.obligations[0].assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["font/a", "shader/b"]);
    assert_eq!(derived.obligations[0].scenario, "static");
    let json = emit_evidence_json(&derived);
    assert!(json.contains("\"outcome\": \"pass\""));
    assert!(json.contains("\"id\": \"tint-composition\""));
}

#[test]
fn outcomes_that_are_not_passes_stay_visible() {
    for (outcome, expected) in [
        (CheckOutcome::Fail, RowOutcome::Fail),
        (CheckOutcome::NoBaseline, RowOutcome::MissingBaseline),
    ] {
        let mut observed = observations();
        observed[0].outcome = outcome;
        let derived = derive_evidence(&MAPPED, &run(), &captures(), &observed).unwrap();
        assert_eq!(derived.rows[0].outcome, expected);
        assert_eq!(aggregate_evidence(&derived.obligations, &derived.rows), Aggregate::Fail);
    }
}

#[test]
fn a_run_that_rendered_nothing_is_refused() {
    for (planned, observed) in [(Vec::new(), observations()), (captures(), Vec::new())] {
        assert_eq!(
            derive_evidence(&MAPPED, &run(), &planned, &observed),
            Err(EvidenceError::NothingRendered)
        );
    }
}

#[test]
fn an_unknown_check_name_is_refused() {
    let mut observed = observations();
    observed.push(observation(&captures()[0], "new_check"));
    assert_eq!(
        derive_evidence(&MAPPED, &run(), &captures(), &observed),
        Err(EvidenceError::UnknownCheck("new_check".to_string()))
    );
}

#[test]
fn rows_that_do_not_pair_with_obligations_are_refused() {
    let unpaired = Err(EvidenceError::Unpaired { node: "caption".to_string() });
    // A capture that never rendered.
    let missing = vec![observation(&captures()[0], "tint_composition")];
    assert_eq!(derive_evidence(&MAPPED, &run(), &captures(), &missing), unpaired);
    // A duplicated row.
    let mut duplicated = observations();
    duplicated.push(observation(&captures()[0], "tint_composition"));
    assert_eq!(derive_evidence(&MAPPED, &run(), &captures(), &duplicated), unpaired);
    // A row nothing requires.
    assert_eq!(derive_evidence(&UNMAPPED, &run(), &captures(), &observations()), unpaired);
    // Two captures with one identity.
    let twice = vec![captures()[0].clone(), captures()[0].clone()];
    let observed = vec![observation(&twice[0], "tint_composition")];
    assert_eq!(derive_evidence(&MAPPED, &run(), &twice, &observed), unpaired);
}

#[test]
fn a_screen_with_nothing_mappable_is_refused() {
    let observed = vec![observation(&captures()[0], "golden_bounds")];
    assert_eq!(
        derive_evidence(&UNMAPPED, &run(), &captures(), &observed),
        Err(EvidenceError::NoMappableObligation)
    );
}

#[test]
fn a_malformed_identity_is_refused() {
    let changes: [fn(&mut RunIdentity); 3] = [
        |run| run.producer.source.clear(),
        |run| run.contract.clear(),
        |run| run.assets.push(Asset { id: "font/a".to_string(), digest: "c".repeat(64) }),
    ];
    for change in changes {
        let mut run = run();
        change(&mut run);
        assert_eq!(
            derive_evidence(&MAPPED, &run, &captures(), &observations()),
            Err(EvidenceError::MalformedIdentity { node: "caption".to_string() })
        );
    }
}
