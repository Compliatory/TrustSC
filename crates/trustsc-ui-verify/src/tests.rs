//! Check-engine tests: everything runs on synthetic RGBA buffers built with [`FrameBuilder`] —
//! no GPU anywhere, per ADR-016 §2.

use trustsc_ui::{resolve_color_token, 
    ButtonSpec, CompiledNode, CompiledNodeKind, CompiledScreenPackage, CvCheckKind,
    GoldenReferenceEntry, LabelSpec, LayoutKind, LayoutSpec, PanelSpec, Rect, TextInputSpec,
};

use crate::checks::{chrome_color_check, color_hash_check, golden_bounds_check, ink_containment_check, text_presence_check};
use crate::{
    CheckOutcome, CheckPayload, CheckResult, FrameExpectations, FramePixels, color_hash, coverage_band_for_glyphs,
    coverage_band_for_lines, verify_frame,
};

/// A synthetic RGBA8 frame builder: fills a background, then lets tests stamp solid rects on top
/// — exactly the pixel shapes the check engine consumes, with no renderer involved.
struct FrameBuilder {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl FrameBuilder {
    fn new(width: u32, height: u32, background: [u8; 4]) -> Self {
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&background);
        }
        Self { width, height, pixels }
    }

    fn fill_rect(&mut self, rect: Rect, rgba: [u8; 4]) -> &mut Self {
        for y in rect.y..(rect.y + rect.height as i32) {
            for x in rect.x..(rect.x + rect.width as i32) {
                if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
                    continue;
                }
                let index = ((y as u32 * self.width + x as u32) as usize) * 4;
                self.pixels[index..index + 4].copy_from_slice(&rgba);
            }
        }
        self
    }

    fn frame(&self) -> FramePixels<'_> {
        FramePixels {
            width: self.width,
            height: self.height,
            rgba: &self.pixels,
        }
    }
}

const BACKGROUND: [u8; 4] = [10, 10, 10, 255];

// Theme.Colors.PrimaryAction = [0.14, 0.40, 0.80, 1.0] -> round(255 * component):
// 0.14*255=35.7 -> 36, 0.40*255=102 -> 102, 0.80*255=204 -> 204, alpha -> 255.
const PRIMARY_ACTION_RGBA: [u8; 4] = [36, 102, 204, 255];

// Theme.Colors.Neutral = [0.62, 0.66, 0.70, 1.0], scaled by 0.35 (unfocused TextInput field,
// adapters/trustsc-vulkan-winit/src/renderer.rs `create_interactive_rect_resources`):
// 0.62*0.35*255=55.335 -> 55, 0.66*0.35*255=58.905 -> 59, 0.70*0.35*255=62.475 -> 62.
const TEXT_INPUT_FIELD_RGBA: [u8; 4] = [55, 59, 62, 255];

fn button_node(bounds: Rect) -> CompiledNode {
    CompiledNode {
        id: "ack-button",
        bounds,
        kind: CompiledNodeKind::Button(ButtonSpec {
            text_key: "STR-NS-ACK",
            color_token: "Theme.Colors.PrimaryAction",
            source: "ACK_BUTTON",
            requirement_id: Some("REQ-NS-004"),
        }),
    }
}

fn text_input_node(bounds: Rect) -> CompiledNode {
    CompiledNode {
        id: "patient-id-input",
        bounds,
        kind: CompiledNodeKind::TextInput(TextInputSpec {
            source: "PATIENT_ID",
            max_length: 16,
            glyph_set_id: "SET-ASCII-TEXT",
            color_token: "Theme.Colors.Title",
            requirement_id: Some("REQ-NS-005"),
        }),
    }
}

const BUTTON_BOUNDS: Rect = Rect { x: 20, y: 20, width: 200, height: 64 };

// ---- ChromeColor -----------------------------------------------------------------------------

#[test]
fn chrome_color_passes_when_face_matches_theme_byte_exactly() {
    let mut builder = FrameBuilder::new(300, 200, BACKGROUND);
    builder.fill_rect(BUTTON_BOUNDS, PRIMARY_ACTION_RGBA);
    let node = button_node(BUTTON_BOUNDS);

    let result = chrome_color_check(&node, std::slice::from_ref(&node), &builder.frame(), Some("REQ-NS-004".to_string()))
        .expect("button has a chrome-samplable region");

    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::ChromeColor {
            expected_rgba,
            max_channel_delta,
            sample_count,
            ..
        } => {
            assert_eq!(expected_rgba, PRIMARY_ACTION_RGBA);
            assert_eq!(max_channel_delta, 0);
            assert!(sample_count > 0);
        }
        other => panic!("expected ChromeColor payload, got {other:?}"),
    }
}

#[test]
fn chrome_color_tolerance_edge_off_by_one_still_passes() {
    let mut builder = FrameBuilder::new(300, 200, BACKGROUND);
    let off_by_one = [
        PRIMARY_ACTION_RGBA[0] + 1,
        PRIMARY_ACTION_RGBA[1],
        PRIMARY_ACTION_RGBA[2],
        PRIMARY_ACTION_RGBA[3],
    ];
    builder.fill_rect(BUTTON_BOUNDS, off_by_one);
    let node = button_node(BUTTON_BOUNDS);

    let result = chrome_color_check(&node, std::slice::from_ref(&node), &builder.frame(), None).expect("chrome region");
    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::ChromeColor { max_channel_delta, .. } => assert_eq!(max_channel_delta, 1),
        other => panic!("expected ChromeColor payload, got {other:?}"),
    }
}

#[test]
fn chrome_color_fails_when_no_pixel_could_be_sampled() {
    // A 1x1 frame: every coordinate in the button's chrome bands falls outside width/height, so
    // frame.pixel() returns None everywhere and sample_count stays 0. This must fail, not read
    // as a Pass with max_channel_delta still at its untouched initial 0.
    let builder = FrameBuilder::new(1, 1, BACKGROUND);
    let node = button_node(BUTTON_BOUNDS);

    let result = chrome_color_check(&node, std::slice::from_ref(&node), &builder.frame(), None).expect("chrome region");

    assert_eq!(result.outcome, CheckOutcome::Fail);
    match result.payload {
        CheckPayload::ChromeColor { sample_count, max_channel_delta, .. } => {
            assert_eq!(sample_count, 0);
            assert_eq!(max_channel_delta, 0);
        }
        other => panic!("expected ChromeColor payload, got {other:?}"),
    }
}

#[test]
fn chrome_color_fails_when_off_by_two_channels() {
    let mut builder = FrameBuilder::new(300, 200, BACKGROUND);
    let off_by_two = [
        PRIMARY_ACTION_RGBA[0] + 2,
        PRIMARY_ACTION_RGBA[1],
        PRIMARY_ACTION_RGBA[2],
        PRIMARY_ACTION_RGBA[3],
    ];
    builder.fill_rect(BUTTON_BOUNDS, off_by_two);
    let node = button_node(BUTTON_BOUNDS);

    let result = chrome_color_check(&node, std::slice::from_ref(&node), &builder.frame(), None).expect("chrome region");
    assert_eq!(result.outcome, CheckOutcome::Fail);
    match result.payload {
        CheckPayload::ChromeColor { max_channel_delta, .. } => assert_eq!(max_channel_delta, 2),
        other => panic!("expected ChromeColor payload, got {other:?}"),
    }
}

#[test]
fn chrome_color_text_input_expects_neutral_scaled_field_not_its_own_token() {
    let bounds = Rect { x: 20, y: 20, width: 200, height: 48 };
    let mut builder = FrameBuilder::new(300, 200, BACKGROUND);
    builder.fill_rect(bounds, TEXT_INPUT_FIELD_RGBA);
    let node = text_input_node(bounds);

    let result = chrome_color_check(&node, std::slice::from_ref(&node), &builder.frame(), None).expect("text input has a field band");
    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::ChromeColor {
            expected_token,
            expected_rgba,
            ..
        } => {
            assert_eq!(expected_token, "Theme.Colors.Neutral*0.35");
            assert_eq!(expected_rgba, TEXT_INPUT_FIELD_RGBA);
        }
        other => panic!("expected ChromeColor payload, got {other:?}"),
    }
}

#[test]
fn chrome_color_none_for_kinds_without_a_glyph_free_region() {
    let node = CompiledNode {
        id: "title",
        bounds: Rect { x: 0, y: 0, width: 100, height: 30 },
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-TITLE",
            color_token: "Theme.Colors.Title",
        }),
    };
    let builder = FrameBuilder::new(100, 30, BACKGROUND);
    assert!(chrome_color_check(&node, std::slice::from_ref(&node), &builder.frame(), None).is_none());
}

// ---- GoldenBounds -----------------------------------------------------------------------------

const GOLDEN_BOUNDS: Rect = Rect { x: 50, y: 50, width: 40, height: 20 };

#[test]
fn golden_bounds_passes_when_ink_stays_inside_entry_bounds() {
    let mut builder = FrameBuilder::new(200, 150, BACKGROUND);
    builder.fill_rect(GOLDEN_BOUNDS, [200, 200, 200, 255]);
    let entry = GoldenReferenceEntry {
        node_id: "sedation-index",
        bounds: GOLDEN_BOUNDS,
        text_key: None,
        color_token: None,
        cv_checks: &[CvCheckKind::Bounds],
    };
    let expectations = FrameExpectations::new(BACKGROUND);

    let result = golden_bounds_check(&entry, &[], &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::GoldenBounds { contained, measured_ink_bounds, .. } => {
            assert!(contained);
            assert_eq!(measured_ink_bounds, Some(GOLDEN_BOUNDS));
        }
        other => panic!("expected GoldenBounds payload, got {other:?}"),
    }
}

#[test]
fn golden_bounds_fails_when_ink_shifts_outside_entry_bounds() {
    let mut builder = FrameBuilder::new(200, 150, BACKGROUND);
    // Ink shifted 10px right of the declared bounds: still inside the search margin (so it is
    // detected, not cropped away), but no longer contained.
    let shifted = Rect { x: GOLDEN_BOUNDS.x + 10, ..GOLDEN_BOUNDS };
    builder.fill_rect(shifted, [200, 200, 200, 255]);
    let entry = GoldenReferenceEntry {
        node_id: "sedation-index",
        bounds: GOLDEN_BOUNDS,
        text_key: None,
        color_token: None,
        cv_checks: &[CvCheckKind::Bounds],
    };
    let expectations = FrameExpectations::new(BACKGROUND);

    let result = golden_bounds_check(&entry, &[], &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Fail);
    match result.payload {
        CheckPayload::GoldenBounds { contained, .. } => assert!(!contained),
        other => panic!("expected GoldenBounds payload, got {other:?}"),
    }
}

/// A golden node abutted on both sides by content nodes, as a control in a `Row` is (#189).
fn golden_between_neighbours() -> (Vec<CompiledNode>, GoldenReferenceEntry) {
    let node = |id, x, width| CompiledNode {
        id,
        bounds: Rect { x, y: 50, width, height: 20 },
        kind: CompiledNodeKind::Label(LabelSpec { text_key: "STR-X", color_token: "Theme.Colors.Title" }),
    };
    let nodes = vec![node("left", 10, 40), node("golden", 50, 40), node("right", 90, 40)];
    let entry = GoldenReferenceEntry {
        node_id: "golden",
        bounds: GOLDEN_BOUNDS,
        text_key: None,
        color_token: None,
        cv_checks: &[CvCheckKind::Bounds],
    };
    (nodes, entry)
}

fn golden_between_neighbours_outcome(
    nodes: &[CompiledNode],
    entry: &GoldenReferenceEntry,
    ink: &[Rect],
) -> (CheckOutcome, Option<Rect>) {
    let mut builder = FrameBuilder::new(200, 150, BACKGROUND);
    for &rect in ink {
        builder.fill_rect(rect, [200, 200, 200, 255]);
    }
    let expectations = FrameExpectations::new(BACKGROUND);
    match golden_bounds_check(entry, nodes, &builder.frame(), &expectations, None) {
        CheckResult {
            outcome,
            payload: CheckPayload::GoldenBounds { measured_ink_bounds, .. },
            ..
        } => (outcome, measured_ink_bounds),
        other => panic!("expected GoldenBounds payload, got {other:?}"),
    }
}

#[test]
fn golden_bounds_does_not_count_an_abutting_node_s_ink() {
    let (nodes, entry) = golden_between_neighbours();
    let left = Rect { x: 40, y: 55, width: 10, height: 5 };
    let right = Rect { x: 90, y: 55, width: 10, height: 5 };
    let own = Rect { x: 55, y: 55, width: 30, height: 10 };
    assert_eq!(
        golden_between_neighbours_outcome(&nodes, &entry, &[left, own, right]),
        (CheckOutcome::Pass, Some(own))
    );
    // A node that drew nothing is still passed, as in version 1, and measures nothing of its
    // neighbours'.
    assert_eq!(
        golden_between_neighbours_outcome(&nodes, &entry, &[left, right]),
        (CheckOutcome::Pass, None)
    );
}

#[test]
fn golden_bounds_still_fails_on_ink_outside_every_content_node() {
    let (nodes, entry) = golden_between_neighbours();
    // Overflow below, and content displaced downwards: both leave the golden rectangle onto
    // pixels no content node holds, beside abutting neighbours with ink of their own.
    let right = Rect { x: 90, y: 55, width: 10, height: 5 };
    for ink in [Rect { x: 55, y: 55, width: 30, height: 16 }, Rect { x: 55, y: 72, width: 30, height: 5 }] {
        let (outcome, measured) = golden_between_neighbours_outcome(&nodes, &entry, &[ink, right]);
        assert_eq!((outcome, measured), (CheckOutcome::Fail, Some(ink)));
    }
}

#[test]
fn golden_bounds_still_fails_on_ink_spilling_onto_a_panel() {
    let (mut nodes, entry) = golden_between_neighbours();
    nodes.insert(
        0,
        CompiledNode {
            id: "under",
            bounds: Rect { x: 0, y: 0, width: 200, height: 150 },
            kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.TopbarBackground" }),
        },
    );
    let mut builder = FrameBuilder::new(200, 150, BACKGROUND);
    builder.fill_rect(nodes[0].bounds, [15, 23, 41, 255]);
    builder.fill_rect(Rect { x: 55, y: 45, width: 10, height: 10 }, [200, 200, 200, 255]);
    let expectations = FrameExpectations::new(BACKGROUND);
    let result = golden_bounds_check(&entry, &nodes, &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Fail);
}

/// The recorded limit of version 2 (ADR-026): what lies in a neighbour's rectangle is not
/// attributed, even when the golden node drew it.
#[test]
fn golden_bounds_does_not_see_a_spill_into_an_abutting_node() {
    let (nodes, entry) = golden_between_neighbours();
    let spill = Rect { x: 55, y: 55, width: 40, height: 5 };
    assert_eq!(
        golden_between_neighbours_outcome(&nodes, &entry, &[spill]),
        (CheckOutcome::Pass, Some(Rect { width: 35, ..spill }))
    );
}

// ---- TextPresence -----------------------------------------------------------------------------

const TEXT_BOUNDS: Rect = Rect { x: 0, y: 0, width: 100, height: 20 };

#[test]
fn text_presence_passes_within_the_expected_coverage_band() {
    let mut builder = FrameBuilder::new(100, 20, [255, 255, 255, 255]);
    // 5x10 = 50 ink pixels inside a 2000px area -> 25,000 ppm, inside the band for 5 glyphs.
    builder.fill_rect(Rect { x: 10, y: 5, width: 5, height: 10 }, [0, 0, 0, 255]);
    let node = CompiledNode {
        id: "clock",
        bounds: TEXT_BOUNDS,
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-CLOCK",
            color_token: "Theme.Colors.Title",
        }),
    };
    let expectations = FrameExpectations::new([255, 255, 255, 255]);

    let (min_ppm, max_ppm) = coverage_band_for_glyphs(5, TEXT_BOUNDS);
    let result = text_presence_check(&node, std::slice::from_ref(&node), 5, &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::TextPresence {
            coverage_ppm,
            expected_min_ppm,
            expected_max_ppm,
        } => {
            assert_eq!(coverage_ppm, 25_000);
            assert_eq!(expected_min_ppm, min_ppm);
            assert_eq!(expected_max_ppm, max_ppm);
        }
        other => panic!("expected TextPresence payload, got {other:?}"),
    }
}

#[test]
fn text_presence_fails_on_a_blank_region() {
    let builder = FrameBuilder::new(100, 20, [255, 255, 255, 255]);
    let node = CompiledNode {
        id: "clock",
        bounds: TEXT_BOUNDS,
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-CLOCK",
            color_token: "Theme.Colors.Title",
        }),
    };
    let expectations = FrameExpectations::new([255, 255, 255, 255]);

    let result = text_presence_check(&node, std::slice::from_ref(&node), 5, &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Fail);
    match result.payload {
        CheckPayload::TextPresence { coverage_ppm, .. } => assert_eq!(coverage_ppm, 0),
        other => panic!("expected TextPresence payload, got {other:?}"),
    }
}

#[test]
fn text_presence_fails_on_over_coverage() {
    let mut builder = FrameBuilder::new(100, 20, [255, 255, 255, 255]);
    builder.fill_rect(TEXT_BOUNDS, [0, 0, 0, 255]);
    let node = CompiledNode {
        id: "clock",
        bounds: TEXT_BOUNDS,
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-CLOCK",
            color_token: "Theme.Colors.Title",
        }),
    };
    let expectations = FrameExpectations::new([255, 255, 255, 255]);

    let result = text_presence_check(&node, std::slice::from_ref(&node), 5, &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Fail);
    match result.payload {
        CheckPayload::TextPresence { coverage_ppm, .. } => assert_eq!(coverage_ppm, 1_000_000),
        other => panic!("expected TextPresence payload, got {other:?}"),
    }
}

#[test]
fn coverage_band_for_glyphs_is_zero_width_with_no_glyphs_or_area() {
    assert_eq!(coverage_band_for_glyphs(0, TEXT_BOUNDS), (0, 0));
    assert_eq!(coverage_band_for_glyphs(5, Rect { x: 0, y: 0, width: 0, height: 20 }), (0, 0));
}

#[test]
fn a_run_of_several_lines_is_banded_by_the_height_of_one() {
    let two_lines = Rect { x: 0, y: 0, width: 200, height: 40 };
    let one_line = Rect { height: 20, ..two_lines };
    // Half the cell side, a quarter of the cell, over twice the area of one line.
    assert_eq!(coverage_band_for_lines(10, 1, one_line), coverage_band_for_glyphs(10, one_line));
    let (min, max) = coverage_band_for_lines(10, 2, two_lines);
    let (line_min, line_max) = coverage_band_for_glyphs(10, one_line);
    assert_eq!((min, max), (line_min / 2, line_max / 2));
}

// ---- InkContainment ---------------------------------------------------------------------------

#[test]
fn ink_containment_passes_when_ink_stays_inside_the_node() {
    let node_a = CompiledNode {
        id: "node-a",
        bounds: Rect { x: 30, y: 30, width: 50, height: 50 },
        kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.Neutral" }),
    };
    let mut builder = FrameBuilder::new(200, 100, BACKGROUND);
    builder.fill_rect(node_a.bounds, [200, 200, 200, 255]);
    let expectations = FrameExpectations::new(BACKGROUND);

    let result = ink_containment_check(&node_a, std::slice::from_ref(&node_a), &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::InkContainment { outside_ink_pixels } => assert_eq!(outside_ink_pixels, 0),
        other => panic!("expected InkContainment payload, got {other:?}"),
    }
}

#[test]
fn ink_containment_fails_on_out_of_bounds_ink() {
    let node_a = CompiledNode {
        id: "node-a",
        bounds: Rect { x: 30, y: 30, width: 50, height: 50 },
        kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.Neutral" }),
    };
    // Unrelated, far-away node so the leaked ink pixel below is not legitimized as belonging to
    // another node.
    let node_far = CompiledNode {
        id: "node-far",
        bounds: Rect { x: 150, y: 0, width: 20, height: 20 },
        kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.Neutral" }),
    };
    let mut builder = FrameBuilder::new(200, 100, BACKGROUND);
    builder.fill_rect(node_a.bounds, [200, 200, 200, 255]);
    // One leaked ink pixel just outside node_a's left edge, still inside its containment margin.
    builder.fill_rect(Rect { x: 25, y: 40, width: 1, height: 1 }, [200, 200, 200, 255]);
    let expectations = FrameExpectations::new(BACKGROUND);
    let nodes = [node_a.clone(), node_far.clone()];

    let result = ink_containment_check(&node_a, &nodes, &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Fail);
    match result.payload {
        CheckPayload::InkContainment { outside_ink_pixels } => assert_eq!(outside_ink_pixels, 1),
        other => panic!("expected InkContainment payload, got {other:?}"),
    }
}

#[test]
fn ink_containment_allows_ink_that_belongs_to_an_adjacent_node() {
    let node_a = CompiledNode {
        id: "node-a",
        bounds: Rect { x: 30, y: 30, width: 50, height: 50 },
        kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.Neutral" }),
    };
    // Node C sits directly against node A's right edge (statically disjoint, per ADR-014).
    let node_c = CompiledNode {
        id: "node-c",
        bounds: Rect { x: 80, y: 30, width: 50, height: 50 },
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-TITLE",
            color_token: "Theme.Colors.Title",
        }),
    };
    let mut builder = FrameBuilder::new(200, 100, BACKGROUND);
    builder.fill_rect(node_a.bounds, [200, 200, 200, 255]);
    // Ink belonging to node_c, inside node_a's containment margin (margin reaches x in [22,88)).
    builder.fill_rect(Rect { x: 82, y: 32, width: 2, height: 2 }, [200, 200, 200, 255]);
    let expectations = FrameExpectations::new(BACKGROUND);
    let nodes = [node_a.clone(), node_c.clone()];

    let result = ink_containment_check(&node_a, &nodes, &builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::InkContainment { outside_ink_pixels } => assert_eq!(outside_ink_pixels, 0),
        other => panic!("expected InkContainment payload, got {other:?}"),
    }
}

/// A label and its neighbour, both on one panel painted with its theme colour.
fn two_labels_on_a_panel() -> ([CompiledNode; 3], FrameBuilder) {
    let label = |id, x| CompiledNode {
        id,
        bounds: Rect { x, y: 30, width: 50, height: 20 },
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-TITLE",
            color_token: "Theme.Colors.Title",
        }),
    };
    let panel = CompiledNode {
        id: "panel",
        bounds: Rect { x: 10, y: 10, width: 150, height: 70 },
        kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.TopbarBackground" }),
    };
    let fill = resolve_color_token("Theme.Colors.TopbarBackground")
        .unwrap()
        .map(|component| (component * 255.0 + 0.5).floor() as u8);
    let mut builder = FrameBuilder::new(200, 100, BACKGROUND);
    builder.fill_rect(panel.bounds, fill);
    ([panel, label("label", 30), label("neighbour", 82)], builder)
}

fn outside_ink(nodes: &[CompiledNode], builder: &FrameBuilder) -> (CheckOutcome, u32) {
    let expectations = FrameExpectations::new(BACKGROUND);
    let result = ink_containment_check(&nodes[1], nodes, &builder.frame(), &expectations, None);
    match result.payload {
        CheckPayload::InkContainment { outside_ink_pixels } => (result.outcome, outside_ink_pixels),
        other => panic!("expected InkContainment payload, got {other:?}"),
    }
}

#[test]
fn ink_containment_does_not_count_the_enclosing_panel_s_own_fill() {
    let (nodes, builder) = two_labels_on_a_panel();
    assert_eq!(outside_ink(&nodes, &builder), (CheckOutcome::Pass, 0));
}

#[test]
fn ink_containment_fails_on_text_spilling_onto_an_enclosing_panel() {
    let (nodes, mut builder) = two_labels_on_a_panel();
    // Crosses the label's right edge (x = 80) by two columns, short of the neighbour at 82.
    builder.fill_rect(Rect { x: 70, y: 35, width: 12, height: 3 }, [240, 245, 255, 255]);
    assert_eq!(outside_ink(&nodes, &builder), (CheckOutcome::Fail, 6));
}

#[test]
fn ink_containment_does_not_count_a_neighbour_s_own_ink_on_a_panel() {
    let (nodes, mut builder) = two_labels_on_a_panel();
    builder.fill_rect(Rect { x: 82, y: 35, width: 6, height: 3 }, [240, 245, 255, 255]);
    assert_eq!(outside_ink(&nodes, &builder), (CheckOutcome::Pass, 0));
}

#[test]
fn ink_containment_counts_ink_on_a_neighbouring_panel() {
    let (mut nodes, mut builder) = two_labels_on_a_panel();
    // The neighbour is now a panel: its fill is ground, other ink on it is not.
    nodes[2].kind = CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.Neutral" });
    let fill = resolve_color_token("Theme.Colors.Neutral")
        .unwrap()
        .map(|component| (component * 255.0 + 0.5).floor() as u8);
    builder.fill_rect(nodes[2].bounds, fill);
    assert_eq!(outside_ink(&nodes, &builder), (CheckOutcome::Pass, 0));
    builder.fill_rect(Rect { x: 82, y: 35, width: 1, height: 1 }, [240, 245, 255, 255]);
    assert_eq!(outside_ink(&nodes, &builder), (CheckOutcome::Fail, 1));
}

// ---- ColorHash --------------------------------------------------------------------------------

const HASH_BOUNDS: Rect = Rect { x: 0, y: 0, width: 2, height: 2 };
// sha256([10,20,30,255] repeated 4 times) — cross-checked independently with Python's hashlib.
const HASH_FIXTURE_HEX: &str = "850ddc69d6a093082c28269fd232b7543f8133b013b4820a4f15ebfe769d18d4";

#[test]
fn color_hash_matches_an_independently_computed_known_answer() {
    let mut builder = FrameBuilder::new(2, 2, [0, 0, 0, 255]);
    builder.fill_rect(HASH_BOUNDS, [10, 20, 30, 255]);
    assert_eq!(color_hash(builder.frame(), HASH_BOUNDS), HASH_FIXTURE_HEX);
}

#[test]
fn color_hash_check_passes_when_it_matches_the_committed_baseline() {
    let mut builder = FrameBuilder::new(2, 2, [0, 0, 0, 255]);
    builder.fill_rect(HASH_BOUNDS, [10, 20, 30, 255]);
    let entry = GoldenReferenceEntry {
        node_id: "sedation-index",
        bounds: HASH_BOUNDS,
        text_key: None,
        color_token: None,
        cv_checks: &[CvCheckKind::ColorHash],
    };
    let expectations = FrameExpectations::new([0, 0, 0, 255])
        .with_color_hash_baseline("sedation-index", HASH_FIXTURE_HEX);

    let result = color_hash_check(&entry, builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::ColorHash { expected_hex, measured_hex } => {
            assert_eq!(expected_hex.as_deref(), Some(HASH_FIXTURE_HEX));
            assert_eq!(measured_hex, HASH_FIXTURE_HEX);
        }
        other => panic!("expected ColorHash payload, got {other:?}"),
    }
}

#[test]
fn color_hash_check_fails_on_mismatch() {
    let mut builder = FrameBuilder::new(2, 2, [0, 0, 0, 255]);
    builder.fill_rect(HASH_BOUNDS, [11, 20, 30, 255]);
    let entry = GoldenReferenceEntry {
        node_id: "sedation-index",
        bounds: HASH_BOUNDS,
        text_key: None,
        color_token: None,
        cv_checks: &[CvCheckKind::ColorHash],
    };
    let expectations = FrameExpectations::new([0, 0, 0, 255])
        .with_color_hash_baseline("sedation-index", HASH_FIXTURE_HEX);

    let result = color_hash_check(&entry, builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::Fail);
}

#[test]
fn color_hash_check_reports_no_baseline_and_it_is_never_a_pass() {
    let mut builder = FrameBuilder::new(2, 2, [0, 0, 0, 255]);
    builder.fill_rect(HASH_BOUNDS, [10, 20, 30, 255]);
    let entry = GoldenReferenceEntry {
        node_id: "sedation-index",
        bounds: HASH_BOUNDS,
        text_key: None,
        color_token: None,
        cv_checks: &[CvCheckKind::ColorHash],
    };
    let expectations = FrameExpectations::new([0, 0, 0, 255]);

    let result = color_hash_check(&entry, builder.frame(), &expectations, None);
    assert_eq!(result.outcome, CheckOutcome::NoBaseline);
    assert!(!result.outcome.is_pass());
    match result.payload {
        CheckPayload::ColorHash { expected_hex, .. } => assert_eq!(expected_hex, None),
        other => panic!("expected ColorHash payload, got {other:?}"),
    }
}

// ---- Panel-local background (a node rendered over a themed Panel underlay) ---------------------

#[test]
fn golden_bounds_and_text_presence_use_the_panel_fill_as_local_background() {
    // Theme.Colors.TopbarBackground = [0.06, 0.09, 0.16, 1.0] -> round(255 * component):
    // 0.06*255=15.3 -> 15, 0.09*255=22.95 -> 23, 0.16*255=40.8 -> 41.
    const PANEL_FILL: [u8; 4] = [15, 23, 41, 255];
    let panel = CompiledNode {
        id: "topbar-background",
        bounds: Rect { x: 0, y: 0, width: 300, height: 200 },
        kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.TopbarBackground" }),
    };
    let label_bounds = Rect { x: 10, y: 10, width: 100, height: 20 };
    let label = CompiledNode {
        id: "device-title",
        bounds: label_bounds,
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-TITLE",
            color_token: "Theme.Colors.Title",
        }),
    };
    let nodes = [panel, label.clone()];

    // The frame's clear color is far from the panel's fill, so if a check wrongly compares
    // against the global clear color instead of the panel's local fill, the entire panel area
    // reads as "ink" and both checks below would fail.
    let mut builder = FrameBuilder::new(300, 200, [0, 0, 0, 255]);
    builder.fill_rect(nodes[0].bounds, PANEL_FILL);
    // A small dark glyph stamped on the panel, inside the label's bounds.
    builder.fill_rect(Rect { x: 15, y: 15, width: 5, height: 10 }, [0, 0, 0, 255]);

    let expectations = FrameExpectations::new([0, 0, 0, 255]);

    let entry = GoldenReferenceEntry {
        node_id: "device-title",
        bounds: label_bounds,
        text_key: Some("STR-TITLE"),
        color_token: Some("Theme.Colors.Title"),
        cv_checks: &[CvCheckKind::Bounds],
    };
    let bounds_result = golden_bounds_check(&entry, &nodes, &builder.frame(), &expectations, None);
    assert_eq!(bounds_result.outcome, CheckOutcome::Pass);
    match bounds_result.payload {
        CheckPayload::GoldenBounds { contained, .. } => assert!(contained),
        other => panic!("expected GoldenBounds payload, got {other:?}"),
    }

    let presence_result = text_presence_check(&label, &nodes, 1, &builder.frame(), &expectations, None);
    match presence_result.payload {
        CheckPayload::TextPresence { coverage_ppm, .. } => assert!(coverage_ppm > 0 && coverage_ppm < 1_000_000),
        other => panic!("expected TextPresence payload, got {other:?}"),
    }
}

#[test]
fn chrome_color_check_on_a_panel_excludes_pixels_covered_by_content_on_top_of_it() {
    let panel_bounds = Rect { x: 0, y: 0, width: 100, height: 100 };
    let panel = CompiledNode {
        id: "topbar-background",
        bounds: panel_bounds,
        kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.Neutral" }),
    };
    // A node drawn on top of the panel, entirely inside the panel's own inset sampling region.
    let overlay_bounds = Rect { x: 1, y: 1, width: 98, height: 98 };
    let overlay = CompiledNode {
        id: "device-title",
        bounds: overlay_bounds,
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-TITLE",
            color_token: "Theme.Colors.Title",
        }),
    };
    let nodes = [panel.clone(), overlay];

    // Fill the whole frame with a color that is NOT the panel's theme color: if the check
    // samples any of these overlay pixels, sample_count would be > 0 with a huge measured delta.
    let builder = FrameBuilder::new(100, 100, [1, 2, 3, 255]);
    let result = chrome_color_check(&panel, &nodes, &builder.frame(), None)
        .expect("panel has a chrome-samplable region");
    match result.payload {
        CheckPayload::ChromeColor { sample_count, .. } => assert_eq!(sample_count, 0),
        other => panic!("expected ChromeColor payload, got {other:?}"),
    }
}

#[test]
fn chrome_color_check_on_a_panel_skips_a_later_panel_but_not_an_earlier_one() {
    let panel = |id, bounds, color_token| CompiledNode {
        id,
        bounds,
        kind: CompiledNodeKind::Panel(PanelSpec { color_token }),
    };
    let outer = panel("outer", Rect { x: 0, y: 0, width: 100, height: 100 }, "Theme.Colors.Neutral");
    let inner = panel("inner", Rect { x: 10, y: 10, width: 20, height: 20 }, "Theme.Colors.Nominal");
    let nodes = [outer.clone(), inner.clone()];
    let neutral = crate::checks::theme_bytes(resolve_color_token("Theme.Colors.Neutral").unwrap());
    // The frame is the outer colour everywhere, so the inner panel was never painted.
    let builder = FrameBuilder::new(100, 100, neutral);
    let samples = |node: &CompiledNode| {
        let result = chrome_color_check(node, &nodes, &builder.frame(), None).expect("samplable");
        match result.payload {
            CheckPayload::ChromeColor { sample_count, .. } => (result.outcome.is_pass(), sample_count),
            other => panic!("expected ChromeColor payload, got {other:?}"),
        }
    };
    assert_eq!(samples(&outer), (true, 98 * 98 - 20 * 20));
    assert_eq!(samples(&inner), (false, 18 * 18));
}

// ---- FramePixels --------------------------------------------------------------------------------

#[test]
fn frame_pixels_returns_none_outside_bounds() {
    let builder = FrameBuilder::new(4, 4, BACKGROUND);
    let frame = builder.frame();
    assert_eq!(frame.pixel(0, 0), Some(BACKGROUND));
    assert_eq!(frame.pixel(-1, 0), None);
    assert_eq!(frame.pixel(0, -1), None);
    assert_eq!(frame.pixel(4, 0), None);
    assert_eq!(frame.pixel(0, 4), None);
}

// ---- verify_frame integration ------------------------------------------------------------------

// `CompiledScreenPackage`'s fields are `&'static`, matching the real compiler output (screens
// are `&'static` data baked into application binaries) — as in `trustsc-ui/src/lib.rs`'s own tests,
// the fixture is a `const` of inline literals rather than built from the non-`const`
// `panel_node`/`button_node` helpers used elsewhere in this file.
const INTEGRATION_SCREEN: CompiledScreenPackage = CompiledScreenPackage {
    screen_id: "TestScreen",
    layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 8, padding: 16 },
    nodes: &[
        CompiledNode {
            id: "topbar-background",
            bounds: Rect { x: 0, y: 0, width: 300, height: 200 },
            kind: CompiledNodeKind::Panel(PanelSpec {
                color_token: "Theme.Colors.TopbarBackground",
            }),
        },
        CompiledNode {
            id: "ack-button",
            bounds: BUTTON_BOUNDS,
            kind: CompiledNodeKind::Button(ButtonSpec {
                text_key: "STR-NS-ACK",
                color_token: "Theme.Colors.PrimaryAction",
                source: "ACK_BUTTON",
                requirement_id: Some("REQ-NS-004"),
            }),
        },
    ],
    golden_references: &[GoldenReferenceEntry {
        node_id: "ack-button",
        bounds: BUTTON_BOUNDS,
        text_key: Some("STR-NS-ACK"),
        color_token: Some("Theme.Colors.PrimaryAction"),
        cv_checks: &[CvCheckKind::Bounds, CvCheckKind::ColorHash],
    }],
    approved_text_packages: &[],
    approved_font_packages: &[],
    approved_image_packages: &[],
};

#[test]
fn verify_frame_skips_ink_containment_for_panels_and_runs_every_other_check() {
    // Theme.Colors.TopbarBackground = [0.06, 0.09, 0.16, 1.0] -> round(255 * component):
    // 0.06*255=15.3 -> 15, 0.09*255=22.95 -> 23, 0.16*255=40.8 -> 41.
    let mut builder = FrameBuilder::new(300, 200, [15, 23, 41, 255]);
    builder.fill_rect(BUTTON_BOUNDS, PRIMARY_ACTION_RGBA);

    let expectations = FrameExpectations::new([15, 23, 41, 255])
        .with_color_hash_baseline("ack-button", color_hash(builder.frame(), BUTTON_BOUNDS));

    let results = verify_frame(&INTEGRATION_SCREEN, builder.frame(), &expectations);

    let panel_ink_containment = results
        .iter()
        .find(|result| result.node_id == "topbar-background" && result.kind == crate::CheckKind::InkContainment);
    assert!(panel_ink_containment.is_none(), "Panel is exempt from InkContainment");

    let button_ink_containment = results
        .iter()
        .find(|result| result.node_id == "ack-button" && result.kind == crate::CheckKind::InkContainment)
        .expect("non-panel nodes get InkContainment");
    assert_eq!(button_ink_containment.outcome, CheckOutcome::Pass);

    let button_chrome = results
        .iter()
        .find(|result| result.node_id == "ack-button" && result.kind == crate::CheckKind::ChromeColor)
        .expect("button has ChromeColor");
    assert_eq!(button_chrome.requirement_id.as_deref(), Some("REQ-NS-004"));
    assert_eq!(button_chrome.outcome, CheckOutcome::Pass);

    let golden_bounds = results
        .iter()
        .find(|result| result.node_id == "ack-button" && result.kind == crate::CheckKind::GoldenBounds)
        .expect("golden reference declares Bounds");
    assert_eq!(golden_bounds.outcome, CheckOutcome::Pass);

    let hash_check = results
        .iter()
        .find(|result| result.node_id == "ack-button" && result.kind == crate::CheckKind::ColorHash)
        .expect("golden reference declares ColorHash");
    assert_eq!(hash_check.outcome, CheckOutcome::Pass);
}

// ---- TextContrast -------------------------------------------------------------------------------

fn title_label() -> CompiledNode {
    CompiledNode {
        id: "device-title",
        bounds: Rect { x: 10, y: 10, width: 100, height: 20 },
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-TITLE",
            color_token: "Theme.Colors.Title",
        }),
    }
}

fn contrast_of(background: [u8; 4], glyph: Option<[u8; 4]>, node: &CompiledNode) -> Option<(CheckOutcome, u32)> {
    let mut builder = FrameBuilder::new(200, 100, background);
    if let Some(glyph) = glyph {
        builder.fill_rect(Rect { x: 15, y: 15, width: 5, height: 10 }, glyph);
    }
    let expectations = FrameExpectations::new(background);
    let result = crate::checks::text_contrast_check(node, std::slice::from_ref(node), &builder.frame(), &expectations, None)?;
    match result.payload {
        CheckPayload::TextContrast { ratio_x100, .. } => Some((result.outcome, ratio_x100)),
        other => panic!("expected TextContrast payload, got {other:?}"),
    }
}

#[test]
fn text_contrast_judges_what_was_drawn_against_what_is_behind_it() {
    let (light_bar, white) = ([209, 214, 219, 255], [247, 250, 255, 255]);
    let label = title_label();

    // Near-white on the former light top bar, the defect this check exists to catch.
    let (outcome, ratio) = contrast_of(light_bar, Some(white), &label).expect("a text node");
    assert_eq!((outcome, ratio), (CheckOutcome::Fail, 139));

    let (outcome, _) = contrast_of([15, 23, 41, 255], Some(white), &label).expect("a text node");
    assert_eq!(outcome, CheckOutcome::Pass);

    // Mandatory text that is missing altogether is a failure, not a vacuous pass.
    let (outcome, ratio) = contrast_of(light_bar, None, &label).expect("a text node");
    assert_eq!((outcome, ratio), (CheckOutcome::Fail, 100));

}

#[test]
fn one_bright_pixel_cannot_vouch_for_faint_text() {
    let background = [15, 23, 41, 255];
    let label = title_label();
    let mut builder = FrameBuilder::new(200, 100, background);
    builder.fill_rect(Rect { x: 15, y: 15, width: 5, height: 10 }, [40, 50, 70, 255]);
    builder.fill_rect(Rect { x: 60, y: 15, width: 1, height: 1 }, [255, 255, 255, 255]);
    // Fainter than the ink threshold, plus eight bright strays: still not legible.
    builder.fill_rect(Rect { x: 20, y: 12, width: 30, height: 12 }, [20, 28, 46, 255]);
    builder.fill_rect(Rect { x: 70, y: 15, width: 8, height: 1 }, [255, 255, 255, 255]);
    let expectations = FrameExpectations::new(background);

    let result =
        crate::checks::text_contrast_check(&label, std::slice::from_ref(&label), &builder.frame(), &expectations, None)
            .expect("a text node");

    assert_eq!(result.outcome, CheckOutcome::Fail);
}

#[test]
fn a_pressed_button_is_judged_against_the_face_it_shows() {
    let bounds = Rect { x: 10, y: 10, width: 100, height: 40 };
    let button = CompiledNode {
        id: "ack",
        bounds,
        kind: CompiledNodeKind::Button(ButtonSpec {
            text_key: "STR-ACK",
            color_token: "Theme.Colors.PrimaryAction",
            source: "ACK",
            requirement_id: None,
        }),
    };
    let background = [15, 23, 41, 255];
    let mut builder = FrameBuilder::new(200, 100, background);
    builder.fill_rect(bounds, [29, 78, 153, 255]);
    builder.fill_rect(Rect { x: 40, y: 20, width: 5, height: 10 }, [247, 250, 255, 255]);
    let expectations = FrameExpectations::new(background);

    let result =
        crate::checks::text_contrast_check(&button, std::slice::from_ref(&button), &builder.frame(), &expectations, None)
            .expect("a text node");

    assert_eq!(result.outcome, CheckOutcome::Pass);
    match result.payload {
        CheckPayload::TextContrast { background_rgba, .. } => {
            assert_eq!(background_rgba, [29, 78, 153, 255]);
        }
        other => panic!("expected TextContrast payload, got {other:?}"),
    }
}

#[test]
fn a_small_button_is_still_judged_against_its_own_face() {
    // Too short for chrome sampling bands, drawn with a caption as light as its face.
    let bounds = Rect { x: 10, y: 10, width: 60, height: 14 };
    let button = CompiledNode {
        id: "small",
        bounds,
        kind: CompiledNodeKind::Button(ButtonSpec {
            text_key: "STR-OK",
            color_token: "Theme.Colors.Title",
            source: "OK",
            requirement_id: None,
        }),
    };
    let background = [15, 23, 41, 255];
    let mut builder = FrameBuilder::new(200, 100, background);
    builder.fill_rect(bounds, [240, 245, 255, 255]);
    builder.fill_rect(Rect { x: 20, y: 12, width: 5, height: 10 }, [255, 255, 255, 255]);
    let expectations = FrameExpectations::new(background);

    let result =
        crate::checks::text_contrast_check(&button, std::slice::from_ref(&button), &builder.frame(), &expectations, None)
            .expect("a text node");

    assert_eq!(result.outcome, CheckOutcome::Fail);
}

#[test]
fn text_contrast_of_an_input_ignores_the_caret_and_follows_the_focused_fill() {
    let bounds = Rect { x: 10, y: 10, width: 100, height: 20 };
    let input = CompiledNode {
        id: "patient-id-input",
        bounds,
        kind: CompiledNodeKind::TextInput(TextInputSpec {
            source: "PATIENT_ID",
            max_length: 16,
            glyph_set_id: "SET-ASCII-TEXT",
            color_token: "Theme.Colors.Title",
            requirement_id: None,
        }),
    };
    // A focused fill, a caret in Theme.Colors.Title, and optionally one echoed glyph.
    let (fill, caret) = ([87, 93, 98, 255], [240, 245, 255, 255]);
    let judge = |glyph: Option<[u8; 4]>| {
        let mut builder = FrameBuilder::new(200, 100, [31, 46, 89, 255]);
        builder.fill_rect(bounds, fill);
        builder.fill_rect(Rect { x: 40, y: 12, width: 2, height: 16 }, caret);
        if let Some(glyph) = glyph {
            builder.fill_rect(Rect { x: 15, y: 15, width: 5, height: 10 }, glyph);
        }
            let expectations = FrameExpectations::new([31, 46, 89, 255])
            .with_excluded_region("patient-id-input", Rect { x: 40, y: 12, width: 2, height: 16 });
        crate::checks::text_contrast_check(&input, std::slice::from_ref(&input), &builder.frame(), &expectations, None)
            .map(|result| result.outcome)
    };

    assert_eq!(judge(None), None, "a caret alone is not text");
    // Barely different, but still something other than an empty field.
    assert_eq!(judge(Some([88, 94, 99, 255])), Some(CheckOutcome::Fail));
    // Text in the caret's own color is text: only the caret's place is left out.
    assert_eq!(judge(Some(caret)), Some(CheckOutcome::Pass));
    assert_eq!(judge(Some([100, 106, 112, 255])), Some(CheckOutcome::Fail));
    assert_eq!(judge(Some([247, 250, 255, 255])), Some(CheckOutcome::Pass));
}

#[test]
fn a_label_spanning_two_backgrounds_is_not_vouched_for_by_their_boundary() {
    let label = title_label();
    let panel = CompiledNode {
        id: "half",
        bounds: Rect { x: 80, y: 0, width: 120, height: 100 },
        kind: CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.TopbarBackground" }),
    };
    let nodes = [panel.clone(), label.clone()];
    let background = [15, 23, 41, 255];
    let mut builder = FrameBuilder::new(200, 100, background);
    builder.fill_rect(panel.bounds, [255, 255, 255, 255]);
    let expectations = FrameExpectations::new(background);

    let result = crate::checks::text_contrast_check(&label, &nodes, &builder.frame(), &expectations, None)
        .expect("a text node");

    assert_eq!(result.outcome, CheckOutcome::Fail, "no text was drawn at all");
}

#[test]
fn color_hash_still_zero_fills_what_lies_outside_the_frame() {
    let mut builder = FrameBuilder::new(2, 2, [0, 0, 0, 255]);
    builder.fill_rect(HASH_BOUNDS, [10, 20, 30, 255]);
    let overhanging = Rect { x: 1, y: 0, width: 2, height: 1 };
    assert_eq!(
        color_hash(builder.frame(), overhanging),
        crate::sha256_hex(&[10, 20, 30, 255, 0, 0, 0, 0])
    );
}
