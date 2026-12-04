//! Synthetic-frame tests of the ground-based checks.

use trustsc_ui::{
    ButtonSpec, CompiledScreenPackage, CvCheckKind, LabelSpec, LayoutKind, LayoutSpec, PanelSpec,
    SignalTraceSpec,
};

use super::*;
use crate::arithmetic::blend;
use crate::{FrameExpectations, verify_frame};

const GROUND: [u8; 4] = [10, 20, 30, 255];
const WIDTH: u32 = 16;
const BOUNDS: Rect = Rect { x: 4, y: 4, width: 6, height: 4 };

fn token(name: &str) -> [u8; 4] {
    theme_bytes(resolve_color_token(name).expect("theme token"))
}

fn title() -> [u8; 4] {
    token("Theme.Colors.Title")
}

fn frame_with(pixels: &[(i32, i32, [u8; 4])]) -> Vec<u8> {
    let mut rgba = GROUND.repeat((WIDTH * WIDTH) as usize);
    for &(x, y, colour) in pixels {
        let index = ((y as u32 * WIDTH + x as u32) * 4) as usize;
        rgba[index..index + 4].copy_from_slice(&colour);
    }
    rgba
}

fn filled(rect: Rect, colour: [u8; 4]) -> Vec<(i32, i32, [u8; 4])> {
    (rect.y..rect.y + rect.height as i32)
        .flat_map(|y| (rect.x..rect.x + rect.width as i32).map(move |x| (x, y, colour)))
        .collect()
}

fn frame(rgba: &[u8]) -> FramePixels<'_> {
    FramePixels { width: WIDTH, height: WIDTH, rgba }
}

fn entry(bounds: Rect, color_token: Option<&'static str>) -> GoldenReferenceEntry {
    GoldenReferenceEntry {
        node_id: "node",
        bounds,
        text_key: None,
        color_token,
        cv_checks: &[CvCheckKind::Bounds, CvCheckKind::ColorHash],
    }
}

fn extent_finding(rgba: &[u8], bounds: Rect) -> Option<Finding> {
    let result = extent_equality_check(&entry(bounds, None), &frame(rgba), GROUND, None);
    let CheckPayload::ExtentEquality { finding, .. } = result.payload else {
        panic!("unexpected payload");
    };
    assert_eq!(result.outcome.is_pass(), finding.is_none());
    finding
}

fn tint_finding(rgba: &[u8], color_token: Option<&'static str>) -> Option<Finding> {
    let result = tint_composition_check(&entry(BOUNDS, color_token), &frame(rgba), GROUND, 1, None);
    let CheckPayload::TintComposition { finding, .. } = result.payload else {
        panic!("unexpected payload");
    };
    assert_eq!(result.outcome.is_pass(), finding.is_none());
    finding
}

#[test]
fn extent_equality_wants_the_painted_extent_to_be_the_rectangle() {
    // One step from the ground is already painted.
    assert_eq!(extent_finding(&frame_with(&filled(BOUNDS, [11, 20, 30, 255])), BOUNDS), None);
    // Opposite corners are enough to span the extent.
    assert_eq!(extent_finding(&frame_with(&[(4, 4, title()), (9, 7, title())]), BOUNDS), None);
    // An inset fails.
    let inset = Rect { x: 5, width: 5, ..BOUNDS };
    assert_eq!(extent_finding(&frame_with(&filled(inset, title())), BOUNDS), Some(Finding::BoundsDiffer));
}

#[test]
fn extent_equality_fails_on_a_golden_moved_by_one_pixel() {
    let rgba = frame_with(&filled(BOUNDS, title()));
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let moved = Rect { x: BOUNDS.x + dx, y: BOUNDS.y + dy, ..BOUNDS };
        assert_eq!(extent_finding(&rgba, moved), Some(Finding::BoundsDiffer), "{dx},{dy}");
    }
}

/// The limit that keeps this check unmapped to R01 (ADR-026 §7.2): nothing outside the rectangle
/// is measured.
#[test]
fn extent_equality_does_not_see_content_spilling_out_of_a_filled_rectangle() {
    let spilling = Rect { x: BOUNDS.x - 1, y: BOUNDS.y - 1, width: BOUNDS.width + 2, height: BOUNDS.height + 2 };
    assert_eq!(extent_finding(&frame_with(&filled(spilling, title())), BOUNDS), None);
}

#[test]
fn an_empty_node_paints_nothing() {
    let rgba = frame_with(&[(0, 0, title())]);
    assert_eq!(extent_finding(&rgba, BOUNDS), Some(Finding::NothingPainted));
    assert_eq!(tint_finding(&rgba, Some("Theme.Colors.Title")), Some(Finding::NothingPainted));
    assert_eq!(extent_finding(&rgba, Rect { width: 0, ..BOUNDS }), Some(Finding::NothingPainted));
}

#[test]
fn a_rectangle_the_frame_does_not_hold_is_outside_it() {
    let rgba = frame_with(&[]);
    for bounds in [
        Rect { x: -1, ..BOUNDS },
        Rect { y: -1, ..BOUNDS },
        Rect { x: 11, ..BOUNDS },
        Rect { y: 13, ..BOUNDS },
        Rect { width: u32::MAX, ..BOUNDS },
    ] {
        assert_eq!(extent_finding(&rgba, bounds), Some(Finding::RegionOutsideFrame), "{bounds:?}");
    }
    // A truncated buffer holds no whole rectangle either.
    assert_eq!(extent_finding(&rgba[..64], BOUNDS), Some(Finding::RegionOutsideFrame));
}

#[test]
fn tint_composition_accepts_blends_that_reach_the_tint() {
    let tint = title();
    let rgba = frame_with(&[(4, 4, tint), (5, 4, blend(GROUND, tint, 100)), (6, 5, blend(GROUND, tint, 3))]);
    assert_eq!(tint_finding(&rgba, Some("Theme.Colors.Title")), None);
}

#[test]
fn tint_composition_fails_on_a_wrong_tint() {
    let rgba = frame_with(&filled(BOUNDS, token("Theme.Colors.Alert")));
    assert_eq!(tint_finding(&rgba, Some("Theme.Colors.Title")), Some(Finding::ForeignColour));
}

#[test]
fn tint_composition_fails_when_full_coverage_is_never_reached() {
    let rgba = frame_with(&filled(BOUNDS, blend(GROUND, title(), 200)));
    assert_eq!(tint_finding(&rgba, Some("Theme.Colors.Title")), Some(Finding::TintAbsent));
}

#[test]
fn tint_composition_fails_on_an_impossible_cross_channel_blend() {
    let tint = title();
    // Every channel lies between ground and tint, but no one coverage explains all three.
    let impossible = [tint[0], GROUND[1], tint[2], 255];
    let rgba = frame_with(&[(4, 4, tint), (7, 6, impossible)]);
    let result = tint_composition_check(&entry(BOUNDS, Some("Theme.Colors.Title")), &frame(&rgba), GROUND, 1, None);
    assert!(matches!(
        result.payload,
        CheckPayload::TintComposition {
            finding: Some(Finding::ForeignColour),
            foreign_pixel: Some(PixelSample { x: 7, y: 6, .. }),
            ..
        }
    ));
}

#[test]
fn tint_composition_needs_a_resolvable_token() {
    let rgba = frame_with(&filled(BOUNDS, title()));
    assert_eq!(tint_finding(&rgba, None), Some(Finding::NoTintToCompare));
    assert_eq!(tint_finding(&rgba, Some("Theme.Colors.Nope")), Some(Finding::NoTintToCompare));
}

const NODES: &[CompiledNode] = &[
    CompiledNode {
        id: "caption",
        bounds: Rect { x: 0, y: 0, width: 4, height: 4 },
        kind: CompiledNodeKind::Label(LabelSpec { text_key: "STR", color_token: "Theme.Colors.Title" }),
    },
    CompiledNode {
        id: "button",
        bounds: Rect { x: 4, y: 0, width: 4, height: 4 },
        kind: CompiledNodeKind::Button(ButtonSpec {
            text_key: "STR",
            color_token: "Theme.Colors.PrimaryAction",
            source: "SRC",
            requirement_id: None,
        }),
    },
    CompiledNode {
        id: "trace",
        bounds: Rect { x: 8, y: 0, width: 4, height: 4 },
        kind: CompiledNodeKind::SignalTrace(SignalTraceSpec {
            stream_source: "SRC",
            color_token: "Theme.Colors.Nominal",
        }),
    },
];

const fn golden(index: usize) -> GoldenReferenceEntry {
    GoldenReferenceEntry {
        node_id: NODES[index].id,
        bounds: NODES[index].bounds,
        text_key: None,
        color_token: Some("Theme.Colors.Title"),
        cv_checks: &[CvCheckKind::Bounds, CvCheckKind::ColorHash],
    }
}

const SCREEN: CompiledScreenPackage = CompiledScreenPackage {
    screen_id: "Painted",
    layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
    nodes: NODES,
    golden_references: &[golden(0), golden(1), golden(2)],
    approved_text_packages: &[],
    approved_font_packages: &[],
    approved_image_packages: &[],
};

fn emitted(expectations: &FrameExpectations) -> Vec<String> {
    let rgba = frame_with(&[]);
    verify_frame(&SCREEN, frame(&rgba), expectations)
        .into_iter()
        .filter(|check| {
            matches!(
                check.kind,
                CheckKind::ExtentEquality | CheckKind::TintComposition | CheckKind::RegionPainted
            )
        })
        .map(|check| check.check_id)
        .collect()
}

#[test]
fn verify_frame_applies_each_check_to_its_node_kinds_only() {
    let mut expectations = FrameExpectations::new(GROUND);
    assert_eq!(emitted(&expectations), Vec::<String>::new());

    for node in NODES {
        expectations = expectations.with_ground(node.id, GROUND);
    }
    assert_eq!(emitted(&expectations), ["caption::tint_composition", "button::extent_equality"]);

    for node in NODES {
        expectations = expectations.with_driven_node(node.id);
    }
    assert_eq!(
        emitted(&expectations),
        ["trace::region_painted", "caption::tint_composition", "button::extent_equality"]
    );
}

#[test]
fn a_ground_is_needed_only_where_a_check_can_apply() {
    let needed = |screen: &CompiledScreenPackage, driven| {
        NODES.iter().map(|node| needs_ground(screen, node, driven)).collect::<Vec<_>>()
    };
    assert_eq!(needed(&SCREEN, false), [true, true, false]);
    assert_eq!(needed(&SCREEN, true), [true, true, true]);
    let unreferenced = CompiledScreenPackage { golden_references: &[], ..SCREEN };
    assert_eq!(needed(&unreferenced, true), [false, false, true]);
}

#[test]
fn the_scene_driven_kinds_are_those_with_a_data_binding() {
    use trustsc_ui::{
        ClockFormat, ClockSpec, NumericDisplaySpec, SignalTraceSpec, StatusIndicatorSpec,
        TextInputSpec, ViewportReservation,
    };
    let driven = [
        CompiledNodeKind::NumericDisplay(NumericDisplaySpec {
            requirement_id: "R",
            template_id: "T",
            source: "S",
            color_token: "C",
        }),
        CompiledNodeKind::Clock(ClockSpec { format: ClockFormat::DateTimeSeconds }),
        CompiledNodeKind::StatusIndicator(StatusIndicatorSpec {
            requirement_id: "R",
            source: "S",
            state_text_keys: &[],
            color_tokens: &[],
        }),
        CompiledNodeKind::TextInput(TextInputSpec {
            source: "S",
            max_length: 1,
            glyph_set_id: "G",
            color_token: "C",
            requirement_id: None,
        }),
        CompiledNodeKind::SignalTrace(SignalTraceSpec { stream_source: "S", color_token: "C" }),
        CompiledNodeKind::VulkanViewport(ViewportReservation { stream_source: "S" }),
    ];
    assert!(driven.iter().all(scene_driven));
    // The static kinds of `NODES` are not.
    assert!(!scene_driven(&NODES[0].kind));
    assert!(!scene_driven(&NODES[1].kind));
}

#[test]
fn region_painted_needs_one_pixel_off_the_ground() {
    let node = &NODES[2];
    let blank = frame_with(&[]);
    assert!(matches!(
        region_painted_check(node, &frame(&blank), GROUND, None).payload,
        CheckPayload::RegionPainted { finding: Some(Finding::NothingPainted), .. }
    ));
    let one = frame_with(&[(11, 3, [10, 20, 31, 255])]);
    assert!(region_painted_check(node, &frame(&one), GROUND, None).outcome.is_pass());
    let narrow = FramePixels { width: 10, height: 16, rgba: &one };
    assert!(matches!(
        region_painted_check(node, &narrow, GROUND, None).payload,
        CheckPayload::RegionPainted { finding: Some(Finding::RegionOutsideFrame), .. }
    ));
}

#[test]
fn a_ground_is_uniform_only_over_panels_and_under_nothing() {
    const fn at(id: &'static str, x: i32, width: u32, panel: bool) -> CompiledNode {
        CompiledNode {
            id,
            bounds: Rect { x, y: 0, width, height: 4 },
            kind: if panel {
                CompiledNodeKind::Panel(PanelSpec { color_token: "Theme.Colors.Title" })
            } else {
                CompiledNodeKind::Label(LabelSpec { text_key: "STR", color_token: "Theme.Colors.Title" })
            },
        }
    }
    let subject = at("subject", 4, 4, false);
    let under = |panel| Some(Ground::Panel { id: panel, color_token: "Theme.Colors.Title" });
    let ground = |nodes: &[CompiledNode]| uniform_ground(nodes, &subject);

    assert_eq!(ground(&[subject]), Some(Ground::Clear));
    assert_eq!(ground(&[at("apart", 8, 4, false), subject]), Some(Ground::Clear));
    assert_eq!(ground(&[at("wide", 0, 12, true), subject]), under("wide"));
    // The last panel decides: nested backgrounds give the nearest one.
    assert_eq!(ground(&[at("wide", 0, 12, true), at("near", 4, 4, true), subject]), under("near"));
    assert_eq!(ground(&[at("part", 0, 6, true), at("wide", 0, 12, true), subject]), under("wide"));
    assert_eq!(ground(&[at("wide", 0, 12, true), at("part", 0, 6, true), subject]), None);
    // Content beneath, even under a panel that hides it, and anything painted over the node.
    assert_eq!(ground(&[at("text", 6, 4, false), subject]), None);
    assert_eq!(ground(&[at("text", 6, 4, false), at("wide", 0, 12, true), subject]), None);
    assert_eq!(ground(&[subject, at("cover", 6, 4, false)]), None);
    assert_eq!(ground(&[subject, at("veil", 0, 12, true)]), None);
}

#[test]
fn no_ground_based_check_is_owed_or_emitted_without_a_uniform_ground() {
    // The same screen, with an image-like node beneath every other one.
    const BENEATH: CompiledNode = CompiledNode {
        id: "beneath",
        bounds: Rect { x: 0, y: 0, width: 16, height: 16 },
        kind: CompiledNodeKind::Label(LabelSpec { text_key: "STR", color_token: "Theme.Colors.Title" }),
    };
    let nodes: &'static [CompiledNode] =
        Box::leak([&[BENEATH][..], NODES].concat().into_boxed_slice());
    let covered = CompiledScreenPackage { nodes, ..SCREEN };
    let mut expectations = FrameExpectations::new(GROUND);
    for node in nodes {
        expectations = expectations.with_ground(node.id, GROUND).with_driven_node(node.id);
        assert!(!needs_ground(&covered, node, true), "{}", node.id);
    }
    let rgba = frame_with(&[]);
    let emitted = verify_frame(&covered, frame(&rgba), &expectations);
    let grounded = [CheckKind::ExtentEquality, CheckKind::TintComposition, CheckKind::RegionPainted];
    assert!(emitted.iter().all(|check| !grounded.contains(&check.kind)));
    let owed = crate::obligations::capture_checks(&covered, true);
    assert!(owed.iter().all(|(_, check)| !grounded.contains(check)));
    // The golden references themselves are still owed.
    assert!(owed.iter().any(|(_, check)| *check == CheckKind::ColorHash));
}
