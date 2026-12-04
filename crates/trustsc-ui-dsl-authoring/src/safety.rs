//! The safety phase: what `@safety_critical` and traceability demand of a node. It needs no baked
//! package, so it runs on a screen whose names would not resolve.

use trustsc_ui::CvCheckKind;

use crate::{
    Diagnostic, NodeDefinition, NodeKind, ScreenDefinition, ScreenItem, code,
    diagnostic::coded_at, sort_diagnostics,
};

/// Reports every annotation, `cv_check` and requirement-promotion violation, ordered by position.
pub fn validate_safety(screen: &ScreenDefinition) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    validate_items(&screen.items, &mut errors);
    sort_diagnostics(errors)
}

fn validate_items(items: &[ScreenItem], errors: &mut Vec<Diagnostic>) {
    for item in items {
        match item {
            ScreenItem::Component(node) => validate_node(node, errors),
            // The rules for an annotated container arrive with its golden reference (#106);
            // until then layout refuses every screen that could carry one.
            ScreenItem::Container(container) => validate_items(&container.children, errors),
        }
    }
}

fn validate_node(node: &NodeDefinition, errors: &mut Vec<Diagnostic>) {
    let mut report = |span, code, message: String| {
        errors.push(Diagnostic::from_validation_error(&coded_at(span, code, message)));
    };

    // The parser already rejects `@safety_critical(cv_check: [])`, but a directly-built AST
    // (the studio's compile API) can carry an empty list — and would then serialize to a
    // `.medui` file that fails to re-parse.
    if let Some(safety) = &node.safety_critical {
        if safety.cv_checks.is_empty() {
            report(node.spans.annotation, code::MISSING_FIELD, format!(
                "component {} safety-critical annotation must declare at least one CV check",
                node.id
            ));
        }
        if let (NodeKind::Image { .. }, Some(index)) = (
            &node.kind,
            safety
                .cv_checks
                .iter()
                .position(|check| *check == CvCheckKind::ColorHash),
        ) {
            report(node.spans.cv_checks.get(index).copied(), code::UNKNOWN_CV_CHECK, format!(
                "Image {} cannot use the ColorHash CV check (image-content hashing is not a supported golden check); use Bounds",
                node.id
            ));
        }
    }

    // `@safety_critical` promotes an otherwise optional `requirement` to mandatory. Kinds whose
    // `requirement` is always mandatory report `MEDUI-E012`; the parser guarantees that for source
    // text, and this does for a directly built AST.
    let blank = |requirement: &str| requirement.trim().is_empty();
    match &node.kind {
        NodeKind::Button { requirement_id, .. } | NodeKind::TextInput { requirement_id, .. }
            if node.safety_critical.is_some()
                && requirement_id.as_deref().is_none_or(blank) =>
        {
            report(node.spans.annotation, code::SAFETY_CRITICAL_WITHOUT_REQUIREMENT, format!(
                "component {} is annotated @safety_critical but declares no `requirement`",
                node.id
            ));
        }
        NodeKind::CriticalButton { requirement_id, .. }
        | NodeKind::NumericDisplay { requirement_id, .. }
        | NodeKind::StatusIndicator { requirement_id, .. }
            if blank(requirement_id) =>
        {
            report(node.spans.value("requirement"), code::MISSING_FIELD, format!(
                "component {} must declare `requirement`",
                node.id
            ));
        }
        _ => {}
    }
}
