//! Paint layers (ADR-029 §7). The renderer paints by pass, a press is resolved in reverse node
//! order (ADR-027 §4); wherever two nodes overlap, layering makes the later one both painted on
//! top and hit first. A pure function of the compiled node list, computed once at bind: nothing
//! is stored in the package and the frame path only reads the result.

use trustsc_ui::{CompiledNodeKind, CompiledScreenPackage, Rect};

/// The layer of every node of a screen. The renderer draws layer 0 through all its passes, then
/// layer 1, and so on.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PaintLayers {
    /// Only the nodes above layer 0: none on a screen where only panels lie under content.
    raised: Vec<(&'static str, u32)>,
    top: u32,
}

impl PaintLayers {
    /// How many layers there are, at least one.
    pub fn count(&self) -> u32 {
        self.top + 1
    }

    /// The layer of a node; 0 for one the screen does not raise. Allocation-free.
    pub fn of(&self, node_id: &str) -> u32 {
        self.raised
            .iter()
            .find(|(id, _)| *id == node_id)
            .map_or(0, |(_, layer)| *layer)
    }
}

/// The first and last pass a node is painted in: 0 underlay, 1 viewport, 2 image, 3 trace,
/// 4 chrome, 5 text.
fn passes(kind: &CompiledNodeKind) -> (u8, u8) {
    match kind {
        CompiledNodeKind::Panel(_) => (0, 0),
        CompiledNodeKind::VulkanViewport(_) => (1, 1),
        CompiledNodeKind::Image(_) => (2, 2),
        CompiledNodeKind::SignalTrace(_) => (3, 3),
        CompiledNodeKind::Button(_)
        | CompiledNodeKind::CriticalButton(_)
        | CompiledNodeKind::TextInput(_) => (4, 5),
        CompiledNodeKind::Label(_)
        | CompiledNodeKind::Clock(_)
        | CompiledNodeKind::NumericDisplay(_)
        | CompiledNodeKind::StatusIndicator(_) => (5, 5),
    }
}

/// Whether two rectangles share a pixel under the half-open rule of ADR-027 §4.
fn share_a_pixel(a: Rect, b: Rect) -> bool {
    let axis = |a_start: i32, a_length: u32, b_start: i32, b_length: u32| {
        let end = (i64::from(a_start) + i64::from(a_length))
            .min(i64::from(b_start) + i64::from(b_length));
        i64::from(a_start.max(b_start)) < end
    };
    axis(a.x, a.width, b.x, b.width) && axis(a.y, a.height, b.y, b.height)
}

/// Each node gets the lowest layer from which it is painted above every earlier node it overlaps:
/// that node's own layer when its last pass comes before this one's first pass (or both are
/// panels, which one list fills in node order), the next layer otherwise.
pub fn paint_layers(screen: &CompiledScreenPackage) -> PaintLayers {
    let mut layers: Vec<u32> = Vec::with_capacity(screen.nodes.len());
    let mut result = PaintLayers::default();
    for (index, node) in screen.nodes.iter().enumerate() {
        let (first, _) = passes(&node.kind);
        let panel = matches!(node.kind, CompiledNodeKind::Panel(_));
        let layer = screen.nodes[..index]
            .iter()
            .zip(&layers)
            .filter(|(earlier, _)| share_a_pixel(earlier.bounds, node.bounds))
            .map(|(earlier, &below)| {
                let (_, last) = passes(&earlier.kind);
                let both_panels = panel && matches!(earlier.kind, CompiledNodeKind::Panel(_));
                below + u32::from(last >= first && !both_panels)
            })
            .max()
            .unwrap_or(0);
        layers.push(layer);
        if layer > 0 {
            result.raised.push((node.id, layer));
            result.top = result.top.max(layer);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use trustsc_ui::{
        ButtonSpec, CompiledNode, ImageSpec, LabelSpec, LayoutKind, LayoutSpec, PanelSpec,
        ViewportReservation,
    };

    const PANEL: CompiledNodeKind = CompiledNodeKind::Panel(PanelSpec {
        color_token: "Theme.Colors.Neutral",
    });
    const VIEWPORT: CompiledNodeKind =
        CompiledNodeKind::VulkanViewport(ViewportReservation { stream_source: "S" });
    const IMAGE: CompiledNodeKind = CompiledNodeKind::Image(ImageSpec { image_id: "I" });
    const BUTTON: CompiledNodeKind = CompiledNodeKind::Button(ButtonSpec {
        text_key: "K",
        color_token: "Theme.Colors.Neutral",
        source: "S",
        requirement_id: None,
    });
    const LABEL: CompiledNodeKind = CompiledNodeKind::Label(LabelSpec {
        text_key: "K",
        color_token: "Theme.Colors.Title",
    });

    const fn node(id: &'static str, x: i32, kind: CompiledNodeKind) -> CompiledNode {
        CompiledNode {
            id,
            bounds: Rect {
                x,
                y: 0,
                width: 10,
                height: 10,
            },
            kind,
        }
    }

    fn layers(nodes: &'static [CompiledNode]) -> Vec<u32> {
        let screen = CompiledScreenPackage {
            screen_id: "Layers",
            layout: LayoutSpec {
                kind: LayoutKind::Vertical,
                spacing: 0,
                padding: 0,
            },
            nodes,
            golden_references: &[],
            approved_text_packages: &[],
            approved_font_packages: &[],
            approved_image_packages: &[],
        };
        let paint = paint_layers(&screen);
        let layers = nodes
            .iter()
            .map(|node| paint.of(node.id))
            .collect::<Vec<_>>();
        assert_eq!(paint.count(), layers.iter().max().map_or(1, |top| top + 1));
        layers
    }

    #[test]
    fn content_over_panels_stays_in_one_layer() {
        const NODES: &[CompiledNode] = &[
            node("outer", 0, PANEL),
            node("inner", 0, PANEL),
            node("button", 0, BUTTON),
            node("beside", 10, BUTTON),
        ];
        assert_eq!(layers(NODES), [0, 0, 0, 0]);
    }

    #[test]
    fn a_dialog_over_a_control_is_a_layer_above() {
        // Image (pass 2) over a button (passes 4 to 5) would be painted under it in one layer.
        const NODES: &[CompiledNode] = &[
            node("button", 0, BUTTON),
            node("dialog", 0, PANEL),
            node("logo", 0, IMAGE),
            node("caption", 0, LABEL),
        ];
        assert_eq!(layers(NODES), [0, 1, 1, 1]);
    }

    #[test]
    fn a_pass_order_that_already_agrees_needs_no_layer() {
        const NODES: &[CompiledNode] = &[
            node("plot", 0, VIEWPORT),
            node("logo", 0, IMAGE),
            node("control", 0, BUTTON),
        ];
        assert_eq!(layers(NODES), [0, 0, 0]);
    }

    #[test]
    fn the_same_pass_twice_takes_two_layers() {
        const NODES: &[CompiledNode] = &[
            node("a", 0, VIEWPORT),
            node("b", 9, VIEWPORT),
            node("c", 30, LABEL),
            node("d", 30, LABEL),
        ];
        assert_eq!(layers(NODES), [0, 1, 0, 1]);
    }

    /// For every overlapping pair of every ordering of kinds, the later node is painted later.
    #[test]
    fn paint_agrees_with_node_order_wherever_nodes_overlap() {
        const KINDS: [CompiledNodeKind; 5] = [PANEL, VIEWPORT, IMAGE, BUTTON, LABEL];
        const IDS: [&str; 4] = ["a", "b", "c", "d"];
        for choice in 0..KINDS.len().pow(4) {
            let nodes: &'static [CompiledNode] = Box::leak(
                IDS.iter()
                    .enumerate()
                    .map(|(index, &id)| {
                        let kind = &KINDS[choice / KINDS.len().pow(index as u32) % KINDS.len()];
                        node(id, index as i32 * 3, kind.clone())
                    })
                    .collect(),
            );
            let layers = layers(nodes);
            for (index, later) in nodes.iter().enumerate() {
                for (earlier, below) in nodes[..index].iter().zip(&layers) {
                    if !share_a_pixel(earlier.bounds, later.bounds) {
                        continue;
                    }
                    let both_panels = earlier.kind == PANEL && later.kind == PANEL;
                    let above = layers[index] > *below
                        || (layers[index] == *below
                            && (both_panels || passes(&earlier.kind).1 < passes(&later.kind).0));
                    assert!(
                        above,
                        "{} under {} in choice {choice}",
                        later.id, earlier.id
                    );
                }
            }
        }
    }
}
