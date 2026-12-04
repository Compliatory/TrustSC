use trustsc_ui::{
    ButtonSpec, CompiledNode, GoldenReferenceEntry, LabelSpec, LayoutKind, LayoutSpec,
    PackageApproval, PanelSpec, Rect, SignalTraceSpec, TextInputSpec,
};

use super::*;
use crate::{FrameExpectations, FramePixels, verify_frame};

const fn rect(x: i32) -> Rect {
    Rect { x, y: 0, width: 20, height: 20 }
}

const fn node(id: &'static str, x: i32, kind: CompiledNodeKind) -> CompiledNode {
    CompiledNode { id, bounds: rect(x), kind }
}

static NODES: &[CompiledNode] = &[
    node("panel", 0, CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.Title" })),
    node(
        "caption",
        20,
        CompiledNodeKind::Label(LabelSpec {
            text_key: "STR",
            color_token: "Theme.Colors.Title",
        }),
    ),
    node(
        "button",
        40,
        CompiledNodeKind::Button(ButtonSpec {
            text_key: "STR",
            color_token: "Theme.Colors.PrimaryAction",
            source: "SRC",
            requirement_id: None,
        }),
    ),
    node(
        "field",
        60,
        CompiledNodeKind::TextInput(TextInputSpec {
            source: "SRC",
            max_length: 4,
            glyph_set_id: "SET",
            color_token: "Theme.Colors.Title",
            requirement_id: None,
        }),
    ),
    node(
        "trace",
        80,
        CompiledNodeKind::SignalTrace(SignalTraceSpec {
            stream_source: "SRC",
            color_token: "Theme.Colors.Nominal",
        }),
    ),
];

const fn golden(node_id: &'static str, x: i32) -> GoldenReferenceEntry {
    GoldenReferenceEntry {
        node_id,
        bounds: rect(x),
        text_key: None,
        color_token: Some("Theme.Colors.Title"),
        cv_checks: &[CvCheckKind::Bounds, CvCheckKind::ColorHash],
    }
}

const fn approval(locale: &'static str) -> PackageApproval {
    PackageApproval { locale, package_id: "font", sha256: [1; 32] }
}

static SCREEN: CompiledScreenPackage = CompiledScreenPackage {
    screen_id: "Screen",
    layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
    nodes: NODES,
    golden_references: &[golden("caption", 20), golden("button", 40)],
    approved_text_packages: &[approval("en-US"), approval("fr-FR")],
    approved_font_packages: &[],
    approved_image_packages: &[],
};

fn scenarios() -> Vec<RequestedScenario<'static>> {
    vec![RequestedScenario {
        id: "flow",
        captures: vec!["typed", "done"],
        expectations: vec![Expectation {
            step: 2,
            kind: ExpectKind::Text,
            source: "SRC",
            value: "A".to_string(),
        }],
    }]
}

fn owed(locales: &[&'static str]) -> Vec<ObligationKey<'static>> {
    enumerate_obligations(&SCREEN, locales, &scenarios()).collect()
}

fn passing(keys: &[ObligationKey<'static>]) -> Vec<(ObligationKey<'static>, CheckOutcome)> {
    keys.iter().map(|key| (*key, CheckOutcome::Pass)).collect()
}

fn index_of(keys: &[ObligationKey], node: &str, check: CheckKind, locale: &str) -> usize {
    keys.iter()
        .position(|key| {
            key.node == node
                && key.check == check
                && key.scope == Scope::Locale(locale)
                && key.capture.is_none()
        })
        .unwrap()
}

#[test]
fn the_enumeration_names_what_verify_frame_runs() {
    let rgba = vec![0; 100 * 20 * 4];
    let frame = FramePixels { width: 100, height: 20, rgba: &rgba };
    for in_scenario in [false, true] {
        let mut expectations = FrameExpectations::new([0, 0, 0, 255])
            .with_glyph_count("caption", 1)
            .with_glyph_count("button", 1);
        for node in NODES {
            expectations = expectations.with_ground(node.id, [0, 0, 0, 255]);
            if in_scenario {
                expectations = expectations.with_driven_node(node.id);
            }
        }
        let mut run: Vec<(String, &str)> = verify_frame(&SCREEN, frame, &expectations)
            .into_iter()
            .map(|check| (check.node_id, check.kind.as_str()))
            .collect();
        // The frame leaves the field empty, so its contrast check has nothing to measure.
        run.push(("field".to_string(), "text_contrast"));
        // `run` holds checks of a frame; bindings and markers are not among them.
        let mut owed: Vec<(String, &str)> = capture_checks(&SCREEN, in_scenario)
            .into_iter()
            .map(|(node, check)| (node.to_string(), check.as_str()))
            .collect();
        run.sort();
        owed.sort();
        assert_eq!(owed, run);
    }
}

#[test]
fn a_scenario_owes_a_binding_per_expectation_and_an_outcome_per_marker() {
    let keys = owed(&["en-US", "fr-FR"]);
    let named = |check| -> Vec<String> {
        keys.iter().filter(|key| key.check == check).map(ToString::to_string).collect()
    };
    assert_eq!(
        named(CheckKind::ScenarioBinding),
        [
            "screen=Screen node=SRC check=scenario_binding scope=en-US scenario=flow step=2",
            "screen=Screen node=SRC check=scenario_binding scope=fr-FR scenario=flow step=2",
        ]
    );
    assert_eq!(named(CheckKind::ScenarioCapture).len(), 4);
}

#[test]
fn a_capture_never_reached_is_missing() {
    let keys = owed(&["en-US"]);
    let mut rows = passing(&keys);
    rows.retain(|(key, _)| {
        !(key.check == CheckKind::ScenarioCapture && key.capture == Some("done"))
    });
    assert_eq!(
        reconcile(&SCREEN, keys, &rows).problems(),
        ["missing outcome: screen=Screen check=scenario_capture scope=en-US scenario=flow capture=done"]
    );
}

#[test]
fn a_driven_node_trades_its_digest_for_region_painted() {
    const DRIVEN: CompiledScreenPackage = CompiledScreenPackage {
        screen_id: "Driven",
        layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
        nodes: NODES,
        golden_references: &[golden("caption", 20), golden("field", 60)],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    };
    let of = |node, in_scenario| -> Vec<CheckKind> {
        capture_checks(&DRIVEN, in_scenario)
            .into_iter()
            .filter(|(id, _)| *id == node)
            .map(|(_, check)| check)
            .collect()
    };
    assert!(of("field", false).contains(&CheckKind::ColorHash));
    assert!(!of("field", true).contains(&CheckKind::ColorHash));
    assert!(of("field", true).contains(&CheckKind::RegionPainted));
    // A static label keeps its exact checks.
    assert_eq!(of("caption", true), of("caption", false));
    // And the engine runs the same.
    let rgba = vec![0; 100 * 20 * 4];
    let mut expectations = FrameExpectations::new([0, 0, 0, 255]);
    for node in NODES {
        expectations = expectations.with_driven_node(node.id);
    }
    let frame = FramePixels { width: 100, height: 20, rgba: &rgba };
    let hashed: Vec<String> = verify_frame(&DRIVEN, frame, &expectations)
        .into_iter()
        .filter(|check| check.kind == CheckKind::ColorHash)
        .map(|check| check.node_id)
        .collect();
    assert_eq!(hashed, ["caption"]);
}

#[test]
fn locales_and_captures_never_share_a_key() {
    let keys = owed(&["en-US", "fr-FR"]);
    let distinct: HashSet<_> = keys.iter().collect();
    assert_eq!(distinct.len(), keys.len());
    let report = reconcile(&SCREEN, keys.iter().copied(), &passing(&keys));
    assert_eq!(report.obligations, keys.len());
    assert_eq!(report.problems(), Vec::<String>::new());
}

#[test]
fn a_removed_row_is_missing() {
    let keys = owed(&["en-US"]);
    let mut rows = passing(&keys);
    let (removed, _) = rows.remove(index_of(&keys, "caption", CheckKind::TextPresence, "en-US"));
    let report = reconcile(&SCREEN, keys, &rows);
    assert_eq!(report.problems(), [format!("missing outcome: {removed}")]);
    assert_eq!(
        removed.to_string(),
        "screen=Screen node=caption check=text_presence scope=en-US capture=base"
    );
}

#[test]
fn a_repeated_row_is_a_duplicate() {
    let keys = owed(&["en-US"]);
    let mut rows = passing(&keys);
    rows.push(rows[0]);
    let report = reconcile(&SCREEN, keys.iter().copied(), &rows);
    assert_eq!(report.problems(), [format!("duplicate outcome: {}", keys[0])]);
}

#[test]
fn a_row_for_an_unknown_node_is_surplus() {
    let keys = owed(&["en-US"]);
    let mut rows = passing(&keys);
    let unknown = ObligationKey { node: "ghost", ..keys[0] };
    rows.push((unknown, CheckOutcome::Pass));
    let report = reconcile(&SCREEN, keys, &rows);
    assert_eq!(report.problems(), [format!("surplus outcome: {unknown}")]);
}

#[test]
fn rows_with_swapped_locales_fail_both_ways() {
    let keys = owed(&["en-US", "fr-FR"]);
    let mut rows = passing(&keys);
    let first = index_of(&keys, "caption", CheckKind::TextPresence, "en-US");
    let second = index_of(&keys, "button", CheckKind::TextPresence, "fr-FR");
    rows[first].0.scope = Scope::Locale("fr-FR");
    rows[second].0.scope = Scope::Locale("en-US");
    let problems = reconcile(&SCREEN, keys.iter().copied(), &rows).problems();
    for expected in [
        format!("missing outcome: {}", keys[first]),
        format!("missing outcome: {}", keys[second]),
        format!("duplicate outcome: {}", rows[first].0),
        format!("duplicate outcome: {}", rows[second].0),
    ] {
        assert!(problems.contains(&expected), "{expected} not in {problems:?}");
    }
    assert_eq!(problems.len(), 4);
}

#[test]
fn only_color_hash_may_lack_a_baseline() {
    let keys = owed(&["en-US"]);
    let mut rows = passing(&keys);
    let hash = index_of(&keys, "caption", CheckKind::ColorHash, "en-US");
    let bounds = index_of(&keys, "caption", CheckKind::GoldenBounds, "en-US");
    rows[hash].1 = CheckOutcome::NoBaseline;
    rows[bounds].1 = CheckOutcome::NoBaseline;
    let report = reconcile(&SCREEN, keys.iter().copied(), &rows);
    assert_eq!(report.informational_no_baseline, [keys[hash]]);
    assert_eq!(
        report.problems(),
        [format!("no baseline for a required check: {}", keys[bounds])]
    );
}

#[test]
fn an_empty_field_is_listed_as_unmeasured() {
    let keys = owed(&["en-US"]);
    let mut rows = passing(&keys);
    let (removed, _) = rows.remove(index_of(&keys, "field", CheckKind::TextContrast, "en-US"));
    let report = reconcile(&SCREEN, keys, &rows);
    assert_eq!(report.unmeasured, [removed]);
    assert!(report.problems().is_empty());
}

#[test]
fn obligations_follow_the_requested_locales() {
    let keys = owed(&["en-US"]);
    assert!(keys.iter().all(|key| key.scope == Scope::Locale("en-US")));
    assert!(reconcile(&SCREEN, keys.iter().copied(), &passing(&keys)).problems().is_empty());
    assert_eq!(unrequested_locales(&SCREEN, &["en-US"]), ["fr-FR"]);
}

#[test]
fn a_screen_without_text_owes_one_locale_free_set() {
    static TRACE_ONLY: CompiledScreenPackage = CompiledScreenPackage {
        screen_id: "Trace",
        layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
        nodes: &[node(
            "trace",
            0,
            CompiledNodeKind::SignalTrace(SignalTraceSpec {
                stream_source: "SRC",
                color_token: "Theme.Colors.Nominal",
            }),
        )],
        golden_references: &[],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    };
    let keys: Vec<_> = enumerate_obligations(&TRACE_ONLY, &["en-US", "fr-FR"], &[]).collect();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].scope, Scope::LocaleFree);
}

#[test]
fn a_run_that_owes_nothing_fails() {
    let report = reconcile(&SCREEN, Vec::new(), &[]);
    assert_eq!(report.problems(), ["the run has no obligation"]);
}
