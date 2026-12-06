//! The canonical encoding of a compiled screen and its digest (ADR-023 §1). The encoding is
//! defined in `docs/dsl/build-integration.md`; change both together, and bump `SCHEMA_VERSION`.

use trustsc_ui::{ClockFormat, CvCheckKind, LayoutKind, SystemEvent};
use trustsc_ui_verify::json::{field, int_value, render_array, render_object, str_value};
use trustsc_ui_verify::sha256_hex;

use crate::{
    CompiledNodeSpec, CompiledScreenSpec, GoldenReferenceSpec, NodeKind, PackageApprovalSpec,
    RectSpec, TextBudget,
};

const SCHEMA_VERSION: u32 = 2;

/// The canonical JSON of a compiled screen, with a trailing line feed.
pub fn emit_screen_package_json(screen: &CompiledScreenSpec) -> String {
    render_screen(screen, None)
}

/// The resolved intermediate representation: the package of [`emit_screen_package_json`] with
/// `surface.declaredInSource` and a final `textBudgets`.
pub fn emit_screen_ir_json(
    screen: &CompiledScreenSpec,
    declared_in_source: bool,
    budgets: &[TextBudget],
) -> String {
    render_screen(screen, Some((declared_in_source, budgets)))
}

fn render_screen(screen: &CompiledScreenSpec, ir: Option<(bool, &[TextBudget])>) -> String {
    let mut surface = vec![
        field(2, "width", int_value(screen.surface.0)),
        field(2, "height", int_value(screen.surface.1)),
    ];
    if let Some((declared, _)) = ir {
        surface.push(field(2, "declaredInSource", declared.to_string()));
    }
    let surface = render_object(1, surface);
    let layout_kind = match screen.layout.kind {
        LayoutKind::Vertical => "Vertical",
        LayoutKind::Horizontal => "Horizontal",
    };
    let layout = render_object(
        1,
        vec![
            field(2, "kind", str_value(layout_kind)),
            field(2, "spacing", int_value(screen.layout.spacing)),
            field(2, "padding", int_value(screen.layout.padding)),
        ],
    );
    let nodes = screen.nodes.iter().map(|node| node_value(2, node)).collect();
    let golden_references = screen
        .golden_references
        .iter()
        .map(|reference| golden_value(2, reference))
        .collect();
    let mut members = vec![
            field(1, "schemaVersion", int_value(SCHEMA_VERSION)),
            field(1, "id", str_value(&screen.id)),
            field(1, "surface", surface),
            field(1, "layout", layout),
            field(1, "nodes", render_array(1, nodes)),
            field(1, "goldenReferences", render_array(1, golden_references)),
            field(1, "approvedTextPackages", approvals_value(1, &screen.approved_text_packages)),
            field(1, "approvedFontPackages", approvals_value(1, &screen.approved_font_packages)),
            field(1, "approvedImagePackages", approvals_value(1, &screen.approved_image_packages)),
    ];
    if let Some((_, budgets)) = ir {
        let budgets = budgets.iter().map(|budget| budget_value(2, budget)).collect();
        members.push(field(1, "textBudgets", render_array(1, budgets)));
    }
    let mut json = render_object(0, members);
    json.push('\n');
    json
}

/// SHA-256 of [`emit_screen_package_json`]'s bytes, as 64 lowercase hexadecimal digits.
pub fn screen_digest(screen: &CompiledScreenSpec) -> String {
    sha256_hex(emit_screen_package_json(screen).as_bytes())
}

fn budget_value(level: usize, budget: &TextBudget) -> String {
    let inner = level + 1;
    let locales = budget
        .locales
        .iter()
        .map(|measure| {
            render_object(
                level + 2,
                vec![
                    field(level + 3, "locale", str_value(&measure.locale)),
                    field(level + 3, "width", int_value(measure.width)),
                    field(level + 3, "lines", int_value(measure.lines)),
                ],
            )
        })
        .collect();
    render_object(
        level,
        vec![
            field(inner, "nodeId", str_value(&budget.node_id)),
            field(inner, "textKey", optional_value(budget.text_key.as_deref())),
            field(inner, "boxWidth", int_value(budget.box_width)),
            field(inner, "locales", render_array(inner, locales)),
            field(inner, "widestLocale", str_value(&budget.widest_locale)),
        ],
    )
}

fn approvals_value(level: usize, approvals: &[PackageApprovalSpec]) -> String {
    let inner = level + 2;
    let values = approvals
        .iter()
        .map(|approval| {
            let sha256: String = approval.sha256.iter().map(|byte| format!("{byte:02x}")).collect();
            render_object(
                level + 1,
                vec![
                    field(inner, "locale", str_value(&approval.locale)),
                    field(inner, "packageId", str_value(&approval.package_id)),
                    field(inner, "sha256", str_value(&sha256)),
                ],
            )
        })
        .collect();
    render_array(level, values)
}

fn bounds_value(level: usize, bounds: RectSpec) -> String {
    render_object(
        level,
        vec![
            field(level + 1, "x", int_value(bounds.x)),
            field(level + 1, "y", int_value(bounds.y)),
            field(level + 1, "width", int_value(bounds.width)),
            field(level + 1, "height", int_value(bounds.height)),
        ],
    )
}

fn optional_value(value: Option<&str>) -> String {
    value.map_or_else(|| "null".to_string(), str_value)
}

fn strings_value(level: usize, values: &[String]) -> String {
    render_array(level, values.iter().map(|value| str_value(value)).collect())
}

fn node_value(level: usize, node: &CompiledNodeSpec) -> String {
    let inner = level + 1;
    let text = |key: &str, value: &str| field(inner, key, str_value(value));
    let optional = |key: &str, value: &Option<String>| {
        field(inner, key, optional_value(value.as_deref()))
    };
    let (kind, properties) = match &node.kind {
        NodeKind::CriticalButton {
            requirement_id,
            label_text_key,
            color_token,
            on_press,
        } => {
            let on_press = match on_press {
                SystemEvent::NoOp => "NoOp",
                SystemEvent::TriggerHalt => "TriggerHalt",
            };
            (
                "CriticalButton",
                vec![
                    text("requirementId", requirement_id),
                    text("textKey", label_text_key),
                    text("colorToken", color_token),
                    text("onPress", on_press),
                ],
            )
        }
        NodeKind::VulkanViewport { stream_source } => (
            "VulkanViewport",
            vec![text("streamSource", stream_source)],
        ),
        NodeKind::SignalTrace {
            stream_source,
            color_token,
        } => (
            "SignalTrace",
            vec![
                text("streamSource", stream_source),
                text("colorToken", color_token),
            ],
        ),
        NodeKind::Label {
            text_key,
            color_token,
        } => (
            "Label",
            vec![text("textKey", text_key), text("colorToken", color_token)],
        ),
        NodeKind::Clock { format } => {
            let format = match format {
                ClockFormat::TimeSeconds => "TimeSeconds",
                ClockFormat::DateTimeSeconds => "DateTimeSeconds",
            };
            ("Clock", vec![text("format", format)])
        }
        NodeKind::NumericDisplay {
            requirement_id,
            template_id,
            source,
            color_token,
        } => (
            "NumericDisplay",
            vec![
                text("requirementId", requirement_id),
                text("templateId", template_id),
                text("source", source),
                text("colorToken", color_token),
            ],
        ),
        NodeKind::StatusIndicator {
            requirement_id,
            source,
            state_text_keys,
            color_tokens,
        } => (
            "StatusIndicator",
            vec![
                text("requirementId", requirement_id),
                text("source", source),
                field(inner, "stateTextKeys", strings_value(inner, state_text_keys)),
                field(inner, "colorTokens", strings_value(inner, color_tokens)),
            ],
        ),
        NodeKind::Panel { color_token } => ("Panel", vec![text("colorToken", color_token)]),
        NodeKind::Image { image_id } => ("Image", vec![text("imageId", image_id)]),
        NodeKind::Button {
            label_text_key,
            color_token,
            source,
            requirement_id,
        } => (
            "Button",
            vec![
                text("textKey", label_text_key),
                text("colorToken", color_token),
                text("source", source),
                optional("requirementId", requirement_id),
            ],
        ),
        NodeKind::TextInput {
            source,
            max_length,
            glyph_set_id,
            color_token,
            requirement_id,
        } => (
            "TextInput",
            vec![
                text("source", source),
                field(inner, "maxLength", int_value(max_length)),
                text("glyphSetId", glyph_set_id),
                text("colorToken", color_token),
                optional("requirementId", requirement_id),
            ],
        ),
    };
    let mut fields = vec![
        text("id", &node.id),
        text("kind", kind),
        field(inner, "bounds", bounds_value(inner, node.bounds)),
    ];
    fields.extend(properties);
    render_object(level, fields)
}

fn golden_value(level: usize, reference: &GoldenReferenceSpec) -> String {
    let inner = level + 1;
    let mut checks: Vec<&str> = reference
        .cv_checks
        .iter()
        .map(|check| match check {
            CvCheckKind::Bounds => "Bounds",
            CvCheckKind::ColorHash => "ColorHash",
        })
        .collect();
    checks.sort_unstable();
    let checks = checks.into_iter().map(str_value).collect();
    render_object(
        level,
        vec![
            field(inner, "nodeId", str_value(&reference.node_id)),
            field(inner, "bounds", bounds_value(inner, reference.bounds)),
            field(inner, "textKey", optional_value(reference.text_key.as_deref())),
            field(inner, "colorToken", optional_value(reference.color_token.as_deref())),
            field(inner, "cvChecks", render_array(inner, checks)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CompileOptions, ImagePackages, TextPackages, compile_medui_source};

    const SOURCE: &str = "Screen Probe {
    layout: Vertical { spacing: 8px; padding: 4px; }
    @safety_critical(cv_check: [Bounds, ColorHash])
    CriticalButton {
        id: halt;
        requirement: \"REQ-1\";
        width: Fill;
        height: 48px;
        label: t(\"STR-HELLO-WORLD\");
        color: Theme.Colors.PrimaryAction;
        on_press: NoOp;
    }
}
";

    fn compile(source: &str) -> CompiledScreenSpec {
        let standard = trustsc::default_standard_text_package().expect("text package");
        // The dev-dependency cycle gives `trustsc` its own copy of the schema crates only, so
        // the package is usable here as it is.
        compile_medui_source(
            source,
            &CompileOptions::new(800, 480),
            TextPackages::standard_only(&standard),
            ImagePackages::none(),
        )
        .expect("compiles")
    }

    #[test]
    fn the_encoding_is_the_documented_one() {
        let expected = r#"{
  "schemaVersion": 2,
  "id": "Probe",
  "surface": {
    "width": 800,
    "height": 480
  },
  "layout": {
    "kind": "Vertical",
    "spacing": 8,
    "padding": 4
  },
  "nodes": [
    {
      "id": "halt",
      "kind": "CriticalButton",
      "bounds": {
        "x": 4,
        "y": 4,
        "width": 792,
        "height": 48
      },
      "requirementId": "REQ-1",
      "textKey": "STR-HELLO-WORLD",
      "colorToken": "Theme.Colors.PrimaryAction",
      "onPress": "NoOp"
    }
  ],
  "goldenReferences": [
    {
      "nodeId": "halt",
      "bounds": {
        "x": 4,
        "y": 4,
        "width": 792,
        "height": 48
      },
      "textKey": "STR-HELLO-WORLD",
      "colorToken": "Theme.Colors.PrimaryAction",
      "cvChecks": [
        "Bounds",
        "ColorHash"
      ]
    }
  ],
  "approvedTextPackages": [
    {
      "locale": "en-US",
      "packageId": "Roboto-16px",
      "sha256": "124f2d9f679edaeac97026e5908df3f4a4c362d1393ca247908525a1a5997072"
    },
    {
      "locale": "fr-FR",
      "packageId": "Roboto-16px",
      "sha256": "124f2d9f679edaeac97026e5908df3f4a4c362d1393ca247908525a1a5997072"
    },
    {
      "locale": "ru-RU",
      "packageId": "Roboto-16px",
      "sha256": "124f2d9f679edaeac97026e5908df3f4a4c362d1393ca247908525a1a5997072"
    },
    {
      "locale": "vi-VN",
      "packageId": "Roboto-16px",
      "sha256": "124f2d9f679edaeac97026e5908df3f4a4c362d1393ca247908525a1a5997072"
    }
  ],
  "approvedFontPackages": [],
  "approvedImagePackages": []
}
"#;
        assert_eq!(emit_screen_package_json(&compile(SOURCE)), expected);
    }

    #[test]
    fn authored_order_and_comments_do_not_change_the_package() {
        let reordered = "// A comment.
Screen Probe {
    layout: Vertical { padding: 4px; spacing: 8px; }
    // Another one.
    @safety_critical(cv_check: [ColorHash, Bounds])
    CriticalButton {
        on_press: NoOp;
        color: Theme.Colors.PrimaryAction;
        label: t(\"STR-HELLO-WORLD\");
        height: 48px;
        width: Fill;
        requirement: \"REQ-1\";
        id: halt;
    }
}
";
        let (first, second) = (compile(SOURCE), compile(reordered));
        assert_eq!(emit_screen_package_json(&first), emit_screen_package_json(&second));
        assert_eq!(screen_digest(&first), screen_digest(&second));
        assert_eq!(screen_digest(&first), screen_digest(&compile(SOURCE)));
    }

    #[test]
    fn a_nodes_checks_are_a_set_in_canonical_order() {
        // MEDUI-DEC-009: repeated and reordered checks compile to `Bounds`, `ColorHash` once each.
        let repeated = SOURCE.replace(
            "cv_check: [Bounds, ColorHash]",
            "cv_check: [ColorHash, Bounds, ColorHash, Bounds]",
        );
        let screen = compile(&repeated);
        assert_eq!(
            screen.golden_references[0].cv_checks,
            [CvCheckKind::Bounds, CvCheckKind::ColorHash]
        );
        assert_eq!(emit_screen_package_json(&screen), emit_screen_package_json(&compile(SOURCE)));
    }

    #[test]
    fn one_changed_bound_changes_the_digest() {
        let changed = SOURCE.replace("height: 48px;", "height: 49px;");
        assert_ne!(screen_digest(&compile(SOURCE)), screen_digest(&compile(&changed)));
    }
}
