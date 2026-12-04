use trustsc_ui::{
    CompiledNode, CompiledNodeKind, GoldenReferenceEntry, LabelSpec, LayoutKind, LayoutSpec, Rect,
    TextInputSpec,
};

use super::*;
use crate::CvCheckKind;

const BOUNDS: Rect = Rect { x: 0, y: 0, width: 20, height: 20 };

const fn label(id: &'static str) -> CompiledNode {
    CompiledNode {
        id,
        bounds: BOUNDS,
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR",
            color_token: "Theme.Colors.Title",
        }),
    }
}

const FIELD: CompiledNode = CompiledNode {
    id: "field",
    bounds: BOUNDS,
    kind: CompiledNodeKind::TextInput(TextInputSpec {
        source: "SRC",
        max_length: 4,
        glyph_set_id: "SET",
        color_token: "Theme.Colors.Title",
        requirement_id: None,
    }),
};

const fn approval(locale: &'static str) -> PackageApproval {
    PackageApproval { locale, package_id: "font", sha256: [1; 32] }
}

const GOLDENS: &[GoldenReferenceEntry] = &[GoldenReferenceEntry {
    node_id: "caption",
    bounds: BOUNDS,
    text_key: None,
    color_token: Some("Theme.Colors.Title"),
    cv_checks: &[CvCheckKind::ColorHash],
}];
const APPROVED: &[PackageApproval] = &[approval("fr-FR"), approval("en-US")];

const fn screen(nodes: &'static [CompiledNode]) -> CompiledScreenPackage {
    CompiledScreenPackage {
        screen_id: "Screen",
        layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
        nodes,
        golden_references: GOLDENS,
        approved_text_packages: APPROVED,
        approved_font_packages: &[],
        approved_image_packages: &[],
    }
}

static SCREEN: CompiledScreenPackage = screen(&[label("caption"), FIELD]);
static GROWN: CompiledScreenPackage = screen(&[label("caption"), FIELD, label("added")]);

/// A passing run: every obligation but the empty field's contrast, and `color_hash` as a backend
/// with (`Pass`) or without (`NoBaseline`) a baseline reports it.
fn run(
    screen: &'static CompiledScreenPackage,
    hash: CheckOutcome,
) -> Vec<(ObligationKey<'static>, CheckOutcome)> {
    enumerate_obligations(screen, &["en-US", "fr-FR"], &[])
        .filter(|key| !(key.node == "field" && key.check == CheckKind::TextContrast))
        .map(|key| match key.check {
            CheckKind::ColorHash => (key, hash),
            _ => (key, CheckOutcome::Pass),
        })
        .collect()
}

fn emit(
    screen: &CompiledScreenPackage,
    outcomes: &[(ObligationKey<'_>, CheckOutcome)],
) -> String {
    emit_screen_verification(screen, "ab", &[("shader/a", "cd".to_string())], outcomes)
}

#[test]
fn the_file_does_not_depend_on_the_backend_or_the_row_order() {
    let with_baseline = emit(&SCREEN, &run(&SCREEN, CheckOutcome::Pass));
    let mut rows = run(&SCREEN, CheckOutcome::NoBaseline);
    rows.reverse();
    assert_eq!(with_baseline, emit(&SCREEN, &rows));
    assert!(with_baseline.contains(r#""renderScopes": [
    "en-US",
    "fr-FR"
  ]"#));
    assert!(with_baseline.contains(
        r#"{"nodeId": "caption", "check": "color_hash", "scope": "en-US", "observationProfile": {"id": "trustsc.local/raw-image-digest", "version": 1}, "finding": "backend_scoped"}"#
    ));
    assert!(with_baseline.contains(
        r#""candidateProfile": {"profile": {"id": "MEDUI-PROFILE-RENDERED", "version": 1}, "check": {"id": "tint-composition", "version": 1}}, "finding": "held""#
    ));
    assert!(with_baseline.contains(
        r#""nodeId": "field", "check": "text_contrast", "scope": "en-US", "observationProfile": {"id": "trustsc.local/text-contrast", "version": 1}, "finding": "unmeasured""#
    ));
}

#[test]
fn a_failed_or_absent_row_is_not_held() {
    let mut rows = run(&SCREEN, CheckOutcome::Pass);
    rows[0].1 = CheckOutcome::Fail;
    rows.remove(1);
    let json = emit(&SCREEN, &rows);
    assert!(json.contains("\"finding\": \"failed\""));
    assert!(json.contains("\"finding\": \"missing\""));
}

#[test]
fn an_added_node_is_named_as_new_obligations() {
    let committed = emit(&SCREEN, &run(&SCREEN, CheckOutcome::Pass));
    let current = emit(&GROWN, &run(&GROWN, CheckOutcome::Pass));
    assert_eq!(verification_differences(&committed, &committed), Vec::<String>::new());
    let differences = verification_differences(&committed, &current);
    assert!(
        differences.iter().all(|line| line.starts_with("new obligation: {\"nodeId\": \"added\"")),
        "{differences:?}"
    );
    assert!(differences.iter().any(|line| line.contains("\"check\": \"ink_containment\"")));
    let reverse = verification_differences(&current, &committed);
    assert!(reverse.iter().all(|line| line.starts_with("no longer produced obligation: ")));
    assert_eq!(verification_differences(&committed, committed.trim_end()).len(), 1);
}
