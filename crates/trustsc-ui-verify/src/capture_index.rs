//! `capture-index.json` (ADR-016 §7, stage 1): what an application's `--manual-capture` run mode
//! writes next to its PPM captures, so the host-side manual generator places callouts from the
//! same node bounds and approved strings the device renders from. Same hand-rolled, deterministic
//! JSON discipline as the verification report: fixed key order, integers only, LF endings.

use trustsc_ui::Rect;

use crate::report::{
    field, int_value, opt_str_value, render_array, render_object, render_rect, str_value,
};

const SCHEMA_VERSION: u32 = 1;
const INDEX_KIND: &str = "trustsc-manual-capture";

/// One compiled screen node, with its approved text already resolved for the index's locale.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureNode {
    pub id: String,
    pub bounds: Rect,
    /// The statically rendered approved string, for text-bearing node kinds.
    pub label: Option<String>,
    /// The approved string of every state, in state order, for status indicators.
    pub state_labels: Vec<String>,
    pub requirement_id: Option<String>,
}

/// One captured frame. The base (non-scenario) capture has neither `scenario_id` nor `label`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureEntry {
    pub file: String,
    pub scenario_id: Option<String>,
    pub label: Option<String>,
}

/// Everything one `(application, locale)` capture run produced.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureIndex {
    pub software_item: String,
    pub screen_id: String,
    pub locale: String,
    pub surface_width: u32,
    pub surface_height: u32,
    pub backend_id: String,
    pub nodes: Vec<CaptureNode>,
    pub captures: Vec<CaptureEntry>,
}

/// Renders the index as byte-reproducible JSON, with a trailing newline.
pub fn emit_capture_index_json(index: &CaptureIndex) -> String {
    let nodes = index
        .nodes
        .iter()
        .map(|node| {
            render_object(
                2,
                vec![
                    field(3, "id", str_value(&node.id)),
                    field(3, "bounds", render_rect(3, node.bounds)),
                    field(3, "label", opt_str_value(&node.label)),
                    field(
                        3,
                        "state_labels",
                        render_array(3, node.state_labels.iter().map(|label| str_value(label)).collect()),
                    ),
                    field(3, "requirement_id", opt_str_value(&node.requirement_id)),
                ],
            )
        })
        .collect();
    let captures = index
        .captures
        .iter()
        .map(|capture| {
            render_object(
                2,
                vec![
                    field(3, "file", str_value(&capture.file)),
                    field(3, "scenario_id", opt_str_value(&capture.scenario_id)),
                    field(3, "label", opt_str_value(&capture.label)),
                ],
            )
        })
        .collect();

    let mut json = render_object(
        0,
        vec![
            field(1, "schema_version", int_value(SCHEMA_VERSION)),
            field(1, "index_kind", str_value(INDEX_KIND)),
            field(1, "software_item", str_value(&index.software_item)),
            field(1, "screen_id", str_value(&index.screen_id)),
            field(1, "locale", str_value(&index.locale)),
            field(1, "surface_width", int_value(index.surface_width)),
            field(1, "surface_height", int_value(index.surface_height)),
            field(1, "backend_id", str_value(&index.backend_id)),
            field(1, "nodes", render_array(1, nodes)),
            field(1, "captures", render_array(1, captures)),
        ],
    );
    json.push('\n');
    json
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_a_deterministic_escaped_index() {
        let index = CaptureIndex {
            software_item: "item".to_string(),
            screen_id: "Screen".to_string(),
            locale: "fr-FR".to_string(),
            surface_width: 4,
            surface_height: 2,
            backend_id: "lavapipe".to_string(),
            nodes: vec![CaptureNode {
                id: "ack".to_string(),
                bounds: Rect { x: 1, y: 0, width: 2, height: 1 },
                label: Some("Dit \"oui\"".to_string()),
                state_labels: Vec::new(),
                requirement_id: None,
            }],
            captures: vec![CaptureEntry {
                file: "base.ppm".to_string(),
                scenario_id: None,
                label: None,
            }],
        };

        let json = emit_capture_index_json(&index);
        assert_eq!(json, emit_capture_index_json(&index));
        assert!(json.starts_with("{\n  \"schema_version\": 1,\n"));
        assert!(json.contains("\"label\": \"Dit \\\"oui\\\"\""));
        assert!(json.contains("\"state_labels\": []"));
        assert!(json.ends_with("}\n"));
    }
}
