//! The worst-case draw cost of a screen's migrated geometry (ADR-028 §3), per list the renderer
//! keeps.
//!
//! Paint is by pass, so there are two solid lists: the underlay (panels) and the chrome (button
//! faces, critical button faces, input fields, one caret and one focus ring). Text, images, the signal trace and
//! the waterfall do not go through a list yet and cost nothing here. Merging can only lower the
//! command count, so every primitive is charged one.

use core::fmt;

use trustsc_draw::{PrimitiveCost, QUAD_COST};
use trustsc_ui::{CompiledNodeKind, CompiledScreenPackage};

use crate::focus_ring::FOCUS_RING_QUADS;
use crate::realtime::ScreenBindings;

/// One of the solid lists the renderer keeps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SolidList {
    /// Panels, painted before viewports, images and traces.
    Underlay,
    /// Interactive chrome, painted after them and before text.
    Chrome,
}

/// The worst-case cost of each list.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ScreenDrawCost {
    pub underlay: PrimitiveCost,
    pub chrome: PrimitiveCost,
}

impl ScreenDrawCost {
    /// Checks each list against `capacity`, the underlay first.
    pub fn check(&self, capacity: PrimitiveCost) -> Result<(), DrawBudgetError> {
        for (list, cost) in [
            (SolidList::Underlay, self.underlay),
            (SolidList::Chrome, self.chrome),
        ] {
            if cost.vertices > capacity.vertices
                || cost.indices > capacity.indices
                || cost.commands > capacity.commands
            {
                return Err(DrawBudgetError {
                    list,
                    cost,
                    capacity,
                });
            }
        }
        Ok(())
    }
}

/// A list's worst-case cost does not fit its capacity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DrawBudgetError {
    pub list: SolidList,
    pub cost: PrimitiveCost,
    pub capacity: PrimitiveCost,
}

impl fmt::Display for DrawBudgetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = match self.list {
            SolidList::Underlay => "underlay",
            SolidList::Chrome => "chrome",
        };
        let numbers = |cost: PrimitiveCost| [cost.vertices, cost.indices, cost.commands];
        let [vertices, indices, commands] = numbers(self.cost);
        let [max_vertices, max_indices, max_commands] = numbers(self.capacity);
        write!(
            formatter,
            "the {list} draw list needs {vertices} vertices, {indices} indices and {commands} \
             commands, above its capacity of {max_vertices} vertices, {max_indices} indices and \
             {max_commands} commands"
        )
    }
}

impl core::error::Error for DrawBudgetError {}

fn quads(count: usize) -> PrimitiveCost {
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    PrimitiveCost {
        vertices: QUAD_COST.vertices.saturating_mul(count),
        indices: QUAD_COST.indices.saturating_mul(count),
        commands: QUAD_COST.commands.saturating_mul(count),
    }
}

fn cost(panels: usize, faces: usize, text_inputs: usize) -> ScreenDrawCost {
    // One caret for the focused input, whichever it is.
    let caret = usize::from(text_inputs > 0);
    // One ring for the focused button, whichever it is.
    let ring = if faces > 0 { FOCUS_RING_QUADS } else { 0 };
    ScreenDrawCost {
        underlay: quads(panels),
        chrome: quads(
            faces
                .saturating_add(text_inputs)
                .saturating_add(caret)
                .saturating_add(ring),
        ),
    }
}

/// The worst-case cost of `screen`, from its compiled nodes.
pub fn screen_draw_cost(screen: &CompiledScreenPackage) -> ScreenDrawCost {
    let (mut panels, mut faces, mut text_inputs) = (0, 0, 0);
    for node in screen.nodes {
        match node.kind {
            CompiledNodeKind::Panel(_) => panels += 1,
            CompiledNodeKind::Button(_) | CompiledNodeKind::CriticalButton(_) => faces += 1,
            CompiledNodeKind::TextInput(_) => text_inputs += 1,
            CompiledNodeKind::VulkanViewport(_)
            | CompiledNodeKind::SignalTrace(_)
            | CompiledNodeKind::Label(_)
            | CompiledNodeKind::Clock(_)
            | CompiledNodeKind::NumericDisplay(_)
            | CompiledNodeKind::StatusIndicator(_)
            | CompiledNodeKind::Image(_) => {}
        }
    }
    cost(panels, faces, text_inputs)
}

impl ScreenBindings {
    /// [`screen_draw_cost`] of what these bindings hold, which is what a renderer draws from.
    pub fn draw_cost(&self) -> ScreenDrawCost {
        cost(
            self.panels.len(),
            self.buttons
                .len()
                .saturating_add(self.critical_button_chrome.len()),
            self.text_inputs.len(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trustsc_ui::{CompiledNode, LayoutKind, LayoutSpec, PanelSpec, Rect, TextInputSpec};

    const PANEL: CompiledNode = CompiledNode {
        id: "panel",
        bounds: Rect {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
        },
        kind: CompiledNodeKind::Panel(PanelSpec {
            color_token: "Theme.Colors.Neutral",
        }),
    };
    const INPUT: CompiledNode = CompiledNode {
        id: "input",
        bounds: PANEL.bounds,
        kind: CompiledNodeKind::TextInput(TextInputSpec {
            source: "NAME",
            max_length: 4,
            glyph_set_id: crate::DEFAULT_STANDARD_DIGITS_GLYPH_SET_ID,
            color_token: "Theme.Colors.Title",
            requirement_id: None,
        }),
    };
    const SCREEN: CompiledScreenPackage = CompiledScreenPackage {
        screen_id: "BudgetTest",
        layout: LayoutSpec {
            kind: LayoutKind::Vertical,
            spacing: 0,
            padding: 0,
        },
        nodes: &[PANEL, INPUT, INPUT],
        golden_references: &[],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    };

    #[test]
    fn charges_one_quad_per_node_and_one_caret() {
        let cost = screen_draw_cost(&SCREEN);
        assert_eq!(cost.underlay, QUAD_COST);
        assert_eq!(
            cost.chrome,
            QUAD_COST + QUAD_COST + QUAD_COST,
            "two fields and one caret"
        );
    }

    #[test]
    fn a_list_above_capacity_is_refused_with_both_numbers() {
        let cost = screen_draw_cost(&SCREEN);
        assert_eq!(cost.check(cost.chrome), Ok(()));
        for short in [
            PrimitiveCost {
                vertices: 11,
                ..cost.chrome
            },
            PrimitiveCost {
                indices: 17,
                ..cost.chrome
            },
            PrimitiveCost {
                commands: 2,
                ..cost.chrome
            },
        ] {
            let error = cost.check(short).unwrap_err();
            assert_eq!(error.list, SolidList::Chrome);
            assert_eq!((error.cost, error.capacity), (cost.chrome, short));
        }
        let message = cost
            .check(PrimitiveCost::default())
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("underlay draw list needs 4 vertices"),
            "{message}"
        );
        assert!(message.contains("capacity of 0 vertices"), "{message}");
    }

    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/test-support/approved.rs"
    ));

    #[test]
    fn bindings_cost_what_their_screen_costs() {
        let bindings = ScreenBindings::from_screen(
            approved(&SCREEN),
            crate::default_standard_text_package().unwrap(),
            crate::default_display_text_packages().unwrap(),
            &[],
            "en-US",
        )
        .unwrap();
        assert_eq!(bindings.draw_cost(), screen_draw_cost(&SCREEN));
    }
}
