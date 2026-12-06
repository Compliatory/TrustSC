//! The text budget of MEDUI-DEC-012, stated on supplied measurements.
//!
//! The contract's budget for a keyed text node is the worst case over the approved locales of the
//! width and of the number of lines: the node's box must hold that width and
//! `(lines - 1) * lineAdvance + lineHeight`, and either overflow is `MEDUI-E050` at the text value.
//! A conformance case supplies the line metrics and what each key measures in each locale
//! (`lineMetrics`, `textMeasurements`), so the rule is checkable without a font.
//!
//! The compiler's own budget (`compile_screen`) measures the baked runs instead; the two are
//! compared in the ADR-010 amendment of 2026-12-06.

use crate::{
    CompiledScreenSpec, Diagnostic, NodeDefinition, NodeKind, ScreenDefinition, ScreenItem, code,
    diagnostic::coded_at,
};

/// The advance between two lines and the height of one line of the text font.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LineMetrics {
    pub advance: u32,
    pub height: u32,
}

/// What one key measures in one approved locale.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyMeasurement {
    pub locale: String,
    pub key: String,
    pub width: u32,
    /// At least 1.
    pub lines: u32,
}

/// The measurements a case supplies in place of a font.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SuppliedText {
    /// The approved locales: every key needs a measurement in each.
    pub locales: Vec<String>,
    pub line_metrics: LineMetrics,
    pub measurements: Vec<KeyMeasurement>,
}

impl LineMetrics {
    /// The height `lines` lines need: `(lines - 1) * advance + height` (MEDUI-DEC-012 item 1).
    /// Widened to `u64`, so that no supplied value overflows.
    pub fn required_height(self, lines: u32) -> u64 {
        u64::from(lines.max(1) - 1) * u64::from(self.advance) + u64::from(self.height)
    }
}

/// The box a key needs: the widest and the tallest of its measurements over the locales. `None`
/// when nothing was supplied for the key.
fn worst_case(supplied: &SuppliedText, key: &str) -> Option<(u32, u64)> {
    supplied
        .measurements
        .iter()
        .filter(|measurement| {
            measurement.key == key && supplied.locales.contains(&measurement.locale)
        })
        .map(|measurement| {
            (
                measurement.width,
                supplied.line_metrics.required_height(measurement.lines),
            )
        })
        .reduce(|worst, next| (worst.0.max(next.0), worst.1.max(next.1)))
}

/// Checks every keyed text node of a laid-out screen against the supplied measurements and reports
/// `MEDUI-E050` at the text value of each node whose box is too narrow or too short. `compiled`
/// must be the resolution of `screen`. Clocks, numeric displays and typed text are not keyed and
/// are not checked here (MEDUI-DEC-012 item 5).
///
/// The measurements must cover every key the nodes show (item 5: "every packaged key in every
/// approved locale"); a key with none is an error naming it, never an unchecked pass.
pub fn check_supplied_text_budget(
    screen: &ScreenDefinition,
    compiled: &CompiledScreenSpec,
    supplied: &SuppliedText,
) -> Result<Vec<Diagnostic>, String> {
    let mut diagnostics = Vec::new();
    for placed in &compiled.nodes {
        let Some(node) = find_node(&screen.items, &placed.id) else {
            continue;
        };
        let (field, keys): (&str, Vec<(&str, Option<usize>)>) = match &node.kind {
            NodeKind::Label { text_key, .. } => ("text", vec![(text_key, None)]),
            NodeKind::Button { label_text_key, .. }
            | NodeKind::CriticalButton { label_text_key, .. } => {
                ("label", vec![(label_text_key, None)])
            }
            NodeKind::StatusIndicator {
                state_text_keys, ..
            } => (
                "states",
                state_text_keys
                    .iter()
                    .enumerate()
                    .map(|(i, key)| (key.as_str(), Some(i)))
                    .collect(),
            ),
            _ => continue,
        };
        for (key, element) in keys {
            if let Some(locale) = supplied.locales.iter().find(|locale| {
                !supplied
                    .measurements
                    .iter()
                    .any(|m| m.key == key && m.locale == **locale)
            }) {
                return Err(format!(
                    "no measurement is supplied for text key {key} of component {} in locale {locale}",
                    node.id
                ));
            }
            let Some((width, height)) = worst_case(supplied, key) else {
                return Err(format!(
                    "no measurement is supplied for text key {key} of component {}",
                    node.id
                ));
            };
            let overflow = if width > placed.bounds.width {
                Some(format!(
                    "needs {width}px of width, and the box is {}px",
                    placed.bounds.width
                ))
            } else if height > u64::from(placed.bounds.height) {
                Some(format!(
                    "needs {height}px of height, and the box is {}px",
                    placed.bounds.height
                ))
            } else {
                None
            };
            if let Some(overflow) = overflow {
                let span = match element {
                    Some(index) => node.spans.element(field, index),
                    None => node.spans.value(field),
                };
                let error = coded_at(
                    span,
                    code::TEXT_BUDGET_EXCEEDED,
                    format!(
                        "text key {key} of component {} {overflow} in its worst approved locale",
                        node.id
                    ),
                );
                diagnostics.push(Diagnostic::from_validation_error(&error));
            }
        }
    }
    Ok(diagnostics)
}

fn find_node<'a>(items: &'a [ScreenItem], id: &str) -> Option<&'a NodeDefinition> {
    items.iter().find_map(|item| match item {
        ScreenItem::Component(node) => (node.id == id).then_some(node),
        ScreenItem::Container(container) => find_node(&container.children, id),
    })
}
