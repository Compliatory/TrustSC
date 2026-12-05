//! Primitive pixel tests (ADR-028 §9): each draws a list offscreen through the renderer's upload
//! and recording paths and compares every pixel with the ideal shape's signed distance at its
//! centre. At least 0.5 px inside must be filled, at least 0.5 px outside must be ground, and the
//! band between is not asserted.
//!
//! Without a Vulkan device a test reports that it was skipped, on the process's own stderr so the
//! test harness does not swallow it; with `TRUSTSC_REQUIRE_VULKAN` set, as CI does, it fails.

use std::io::Write;

use trustsc::realtime::{ImageBinding, PanelBinding, ScreenBindings};
use trustsc::screen_text::ScreenTextLayout;
use trustsc::{
    CompiledScreenPackage, DrawBudgetError, ImageEvidence, ImagePackage, LayoutKind, LayoutSpec,
    Rect, SolidList,
};
use trustsc_draw::{DrawError, DrawList, PrimitiveCost, RectI};

use crate::draw_list::{ListStorage, SOLID_LIST_CAPACITY};
use crate::renderer::{VulkanRenderer, clear_color_bytes, probe_vulkan_device};

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../crates/trustsc/test-support/approved.rs"
));

const EMPTY: CompiledScreenPackage = CompiledScreenPackage {
    screen_id: "PrimitivePixelTest",
    layout: LayoutSpec {
        kind: LayoutKind::Vertical,
        spacing: 0,
        padding: 0,
    },
    nodes: &[],
    golden_references: &[],
    approved_text_packages: &[],
    approved_font_packages: &[],
    approved_image_packages: &[],
};

const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];

fn parts() -> (ScreenTextLayout, ScreenBindings) {
    let standard = trustsc::default_standard_text_package().expect("standard package");
    let displays = trustsc::default_display_text_packages().expect("display packages");
    let layout =
        ScreenTextLayout::from_screen(approved(&EMPTY), standard.clone(), "en-US").expect("layout");
    let bindings = ScreenBindings::from_screen(approved(&EMPTY), standard, displays, &[], "en-US")
        .expect("bindings");
    (layout, bindings)
}

fn device_available() -> bool {
    match probe_vulkan_device() {
        Ok(()) => true,
        Err(error) => {
            assert!(
                std::env::var_os("TRUSTSC_REQUIRE_VULKAN").is_none(),
                "TRUSTSC_REQUIRE_VULKAN is set and there is no Vulkan device: {error}"
            );
            let test = std::thread::current();
            writeln!(
                std::io::stderr(),
                "SKIPPED {}: no Vulkan device: {error}",
                test.name().unwrap_or("primitive pixel test")
            )
            .expect("stderr");
            false
        }
    }
}

fn renderer_for(
    (layout, bindings): (ScreenTextLayout, ScreenBindings),
    width: u32,
    height: u32,
) -> VulkanRenderer {
    VulkanRenderer::new_offscreen("primitive-pixel-test", layout, bindings, width, height)
        .expect("a device exists, so the renderer must build")
}

/// The pixels of a `width` x `height` surface showing only what `draw` records, or `None` when the
/// test is skipped.
fn render(
    width: u32,
    height: u32,
    draw: impl FnOnce(&mut DrawList<'_>) -> Result<(), DrawError>,
) -> Option<Frame> {
    if !device_available() {
        return None;
    }
    let mut renderer = renderer_for(parts(), width, height);
    Some(draw_on(&mut renderer, width, height, draw))
}

fn draw_on(
    renderer: &mut VulkanRenderer,
    width: u32,
    height: u32,
    draw: impl FnOnce(&mut DrawList<'_>) -> Result<(), DrawError>,
) -> Frame {
    let mut storage = ListStorage::new(SOLID_LIST_CAPACITY);
    let mut list = storage.list();
    draw(&mut list).expect("the list should accept the shape");
    let rgba = renderer
        .render_list_offscreen(&list)
        .expect("the list should render");
    Frame {
        width,
        height,
        rgba,
    }
}

struct Frame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// Signed distance to an ideal shape: negative inside.
type Shape = Box<dyn Fn(f64, f64) -> f64>;

impl Frame {
    /// Checks every pixel against `layers`, later ones painted over earlier ones. `slack` is the
    /// per-channel difference allowed, for blended colours.
    fn mismatch(&self, layers: &[(Shape, [u8; 4])], slack: u8) -> Option<String> {
        let mut filled = vec![0_u32; layers.len()];
        for y in 0..self.height {
            for x in 0..self.width {
                let (cx, cy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                // The topmost layer that does not clearly miss this pixel decides it.
                let top = layers
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(index, (shape, colour))| (index, shape(cx, cy), *colour))
                    .find(|(_, distance, _)| *distance < 0.5);
                let expected = match top {
                    None => clear_color_bytes(),
                    Some((index, distance, colour)) if distance <= -0.5 => {
                        filled[index] += 1;
                        colour
                    }
                    Some(_) => continue,
                };
                let at = (y * self.width + x) as usize * 4;
                let actual = &self.rgba[at..at + 4];
                if actual
                    .iter()
                    .zip(expected)
                    .any(|(a, e)| a.abs_diff(e) > slack)
                {
                    return Some(format!("pixel ({x}, {y}) is {actual:?}, not {expected:?}"));
                }
            }
        }
        // A layer none of whose pixels was asserted would pass whatever was drawn.
        filled
            .iter()
            .position(|count| *count == 0)
            .map(|index| format!("layer {index} has no asserted pixel"))
    }

    fn assert_matches(&self, layers: &[(Shape, [u8; 4])]) {
        if let Some(mismatch) = self.mismatch(layers, 0) {
            panic!("{mismatch}");
        }
    }
}

fn rounded(x: f64, y: f64, w: f64, h: f64, radius: f64) -> Shape {
    Box::new(move |px, py| {
        let qx = (px - (x + w / 2.0)).abs() - (w / 2.0 - radius);
        let qy = (py - (y + h / 2.0)).abs() - (h / 2.0 - radius);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
    })
}

fn boxed(x: f64, y: f64, w: f64, h: f64) -> Shape {
    rounded(x, y, w, h, 0.0)
}

fn bordered(x: f64, y: f64, w: f64, h: f64, radius: f64, thickness: f64) -> Shape {
    let outer = rounded(x, y, w, h, radius);
    let inner = rounded(
        x + thickness,
        y + thickness,
        w - 2.0 * thickness,
        h - 2.0 * thickness,
        (radius - thickness).max(0.0),
    );
    Box::new(move |px, py| outer(px, py).max(-inner(px, py)))
}

fn butt_line(from: (f64, f64), to: (f64, f64), width: f64) -> Shape {
    let length = (to.0 - from.0).hypot(to.1 - from.1);
    let (ux, uy) = ((to.0 - from.0) / length, (to.1 - from.1) / length);
    Box::new(move |px, py| {
        let (dx, dy) = (px - from.0, py - from.1);
        let qx = (dx * ux + dy * uy - length / 2.0).abs() - length / 2.0;
        let qy = (dy * ux - dx * uy).abs() - width / 2.0;
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)
    })
}

fn annulus(cx: f64, cy: f64, outer: f64, thickness: f64) -> Shape {
    Box::new(move |px, py| {
        let distance = (px - cx).hypot(py - cy);
        (distance - outer).max(outer - thickness - distance)
    })
}

fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    (p.0 - a.0 - t * vx).hypot(p.1 - a.1 - t * vy)
}

/// An annular sector, angles in degrees from +x, clockwise on screen, `sweep` positive.
fn sector(cx: f64, cy: f64, outer: f64, thickness: f64, start: f64, sweep: f64) -> Shape {
    let inner = outer - thickness;
    let end = |degrees: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        (
            (cx + inner * cos, cy + inner * sin),
            (cx + outer * cos, cy + outer * sin),
        )
    };
    let ends = [end(start), end(start + sweep)];
    Box::new(move |px, py| {
        let distance = (px - cx).hypot(py - cy);
        let angle = (py - cy).atan2(px - cx).to_degrees();
        let within = (angle - start).rem_euclid(360.0) <= sweep;
        let mut boundary = ends
            .iter()
            .map(|&(a, b)| segment_distance((px, py), a, b))
            .fold(f64::INFINITY, f64::min);
        if within {
            boundary = boundary
                .min((distance - outer).abs())
                .min((distance - inner).abs());
        }
        if within && (inner..=outer).contains(&distance) {
            -boundary
        } else {
            boundary
        }
    })
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectI {
    RectI { x, y, w, h }
}

#[test]
fn rounded_rectangle() {
    let Some(frame) = render(128, 96, |list| {
        list.add_rounded_rect(rect(10, 12, 100, 70), 24, WHITE)
    }) else {
        return;
    };
    frame.assert_matches(&[(rounded(10.0, 12.0, 100.0, 70.0, 24.0), WHITE)]);
}

#[test]
fn border() {
    let Some(frame) = render(128, 96, |list| {
        list.add_border(rect(10, 12, 100, 70), 24, 6, WHITE)
    }) else {
        return;
    };
    frame.assert_matches(&[(bordered(10.0, 12.0, 100.0, 70.0, 24.0, 6.0), WHITE)]);
}

#[test]
fn line() {
    let Some(frame) = render(128, 96, |list| {
        list.add_line([12.0, 80.0], [112.0, 17.0], 7.0, WHITE)
    }) else {
        return;
    };
    frame.assert_matches(&[(butt_line((12.0, 80.0), (112.0, 17.0), 7.0), WHITE)]);
}

#[test]
fn arc() {
    let Some(frame) = render(128, 128, |list| {
        list.add_arc([64.0, 64.0], 56.0, 12.0, 135.0, 270.0, WHITE)
    }) else {
        return;
    };
    frame.assert_matches(&[(sector(64.0, 64.0, 56.0, 12.0, 135.0, 270.0), WHITE)]);
}

#[test]
fn ring() {
    let Some(frame) = render(128, 128, |list| {
        list.add_ring([64.0, 64.0], 56.0, 9.0, WHITE)
    }) else {
        return;
    };
    frame.assert_matches(&[(annulus(64.0, 64.0, 56.0, 9.0), WHITE)]);
}

#[test]
fn clipped_quad() {
    let Some(frame) = render(128, 96, |list| {
        list.clip_to(rect(30, 20, 50, 40))?;
        // A refused clip keeps the one in force, and its content is not drawn.
        assert_eq!(
            list.clip_to(rect(100, 70, 10, 10)),
            Err(DrawError::EmptyClip)
        );
        list.add_solid_rect(rect(0, 0, 128, 40), WHITE)?;
        // Wholly outside the surface: an empty scissor, not the whole surface.
        list.reset_clip();
        list.clip_to(rect(200, 200, 10, 10))?;
        list.add_solid_rect(rect(0, 0, 128, 96), RED)?;
        // No clip restores the whole surface.
        list.reset_clip();
        list.add_solid_rect(rect(100, 80, 20, 10), RED)
    }) else {
        return;
    };
    frame.assert_matches(&[
        (boxed(30.0, 20.0, 50.0, 20.0), WHITE),
        (boxed(100.0, 80.0, 20.0, 10.0), RED),
    ]);
}

#[test]
fn half_opacity_quad() {
    let Some(frame) = render(64, 64, |list| {
        list.set_opacity(128);
        list.add_solid_rect(rect(8, 8, 40, 40), WHITE)
    }) else {
        return;
    };
    let ground = clear_color_bytes();
    let blend = |source: u8, under: u8| {
        ((u32::from(source) * 128 + u32::from(under) * 127 + 127) / 255) as u8
    };
    let expected = [
        blend(255, ground[0]),
        blend(255, ground[1]),
        blend(255, ground[2]),
        255,
    ];
    assert_ne!(expected, WHITE);
    let layers = [(boxed(8.0, 8.0, 40.0, 40.0), expected)];
    if let Some(mismatch) = frame.mismatch(&layers, 1) {
        panic!("{mismatch}");
    }
}

#[test]
fn rounded_rectangle_over_a_border() {
    let Some(frame) = render(128, 96, |list| {
        list.add_border(rect(10, 12, 100, 70), 20, 10, RED)?;
        list.add_rounded_rect(rect(15, 17, 60, 40), 12, WHITE)
    }) else {
        return;
    };
    frame.assert_matches(&[
        (bordered(10.0, 12.0, 100.0, 70.0, 20.0, 10.0), RED),
        (rounded(15.0, 17.0, 60.0, 40.0, 12.0), WHITE),
    ]);
}

/// The largest radii for which ADR-028 §9 claims the tolerance.
#[test]
fn the_largest_radii_the_tolerance_is_claimed_for() {
    let Some(corners) = render(256, 256, |list| {
        list.add_rounded_rect(rect(8, 8, 240, 240), 96, WHITE)?;
        list.add_border(rect(8, 8, 240, 240), 96, 8, RED)
    }) else {
        return;
    };
    corners.assert_matches(&[
        (rounded(8.0, 8.0, 240.0, 240.0, 96.0), WHITE),
        (bordered(8.0, 8.0, 240.0, 240.0, 96.0, 8.0), RED),
    ]);

    let Some(curves) = render(800, 800, |list| {
        list.add_ring([400.0, 400.0], 384.0, 10.0, WHITE)?;
        list.add_arc([400.0, 400.0], 360.0, 10.0, 17.0, 301.0, RED)
    }) else {
        return;
    };
    curves.assert_matches(&[
        (annulus(400.0, 400.0, 384.0, 10.0), WHITE),
        (sector(400.0, 400.0, 360.0, 10.0, 17.0, 301.0), RED),
    ]);
}

/// The comparison itself: a shape that is not what was drawn is reported.
#[test]
fn a_wrong_ideal_shape_is_reported() {
    let Some(frame) = render(128, 96, |list| {
        list.add_rounded_rect(rect(10, 12, 100, 70), 24, WHITE)
    }) else {
        return;
    };
    for wrong in [
        boxed(10.0, 12.0, 100.0, 70.0),
        rounded(12.0, 12.0, 100.0, 70.0, 24.0),
        rounded(10.0, 12.0, 100.0, 70.0, 16.0),
    ] {
        assert!(frame.mismatch(&[(wrong, WHITE)], 0).is_some());
    }
}

#[test]
fn a_coverage_quad_masks_its_command_colour_from_the_atlas() {
    if !device_available() {
        return;
    }
    let (layout, bindings) = parts();
    let atlas = &layout.package.atlases[0];
    let opaque = atlas
        .pixels
        .iter()
        .position(|&alpha| alpha == 255)
        .expect("the atlas has an opaque texel");
    let width = usize::from(atlas.width);
    let u = ((opaque % width) as f32 + 0.5) / f32::from(atlas.width);
    let v = ((opaque / width) as f32 + 0.5) / f32::from(atlas.height);
    let mut renderer = renderer_for((layout, bindings), 64, 64);
    let frame = draw_on(&mut renderer, 64, 64, |list| {
        list.add_coverage_quad(rect(8, 8, 20, 20), [u, v, u, v], RED, 0)?;
        list.add_solid_rect(rect(36, 36, 20, 20), WHITE)
    });
    frame.assert_matches(&[
        (boxed(8.0, 8.0, 20.0, 20.0), RED),
        (boxed(36.0, 36.0, 20.0, 20.0), WHITE),
    ]);
}

#[test]
fn a_sampled_quad_shows_its_image() {
    if !device_available() {
        return;
    }
    let (layout, mut bindings) = parts();
    bindings.images.push(ImageBinding {
        node_id: "green",
        // Off the surface: the image pass itself shows nothing.
        bounds: Rect {
            x: 1000,
            y: 1000,
            width: 1,
            height: 1,
        },
        image: ImagePackage {
            id: "green".to_string(),
            width: 1,
            height: 1,
            pixels: vec![0, 255, 0, 255],
            evidence: ImageEvidence {
                package_sha256: String::new(),
                source_sha256: String::new(),
                toolchain_id: String::new(),
                build_recipe_sha256: String::new(),
            },
        },
    });
    let mut renderer = renderer_for((layout, bindings), 64, 64);
    let frame = draw_on(&mut renderer, 64, 64, |list| {
        list.add_sampled_quad(rect(8, 8, 20, 20), [0.0, 0.0, 1.0, 1.0], 0)
    });
    frame.assert_matches(&[(boxed(8.0, 8.0, 20.0, 20.0), [0, 255, 0, 255])]);
}

#[test]
fn a_list_larger_than_the_buffers_or_naming_a_missing_texture_is_refused() {
    if !device_available() {
        return;
    }
    let mut renderer = renderer_for(parts(), 64, 64);
    let larger = PrimitiveCost {
        vertices: SOLID_LIST_CAPACITY.vertices + 4,
        indices: SOLID_LIST_CAPACITY.indices + 6,
        commands: SOLID_LIST_CAPACITY.commands,
    };
    let mut storage = ListStorage::new(larger);
    let mut list = storage.list();
    for _ in 0..=SOLID_LIST_CAPACITY.vertices / 4 {
        list.add_solid_rect(rect(0, 0, 8, 8), WHITE).unwrap();
    }
    let error = renderer.render_list_offscreen(&list).unwrap_err();
    let error = error
        .downcast_ref::<DrawBudgetError>()
        .expect("a typed budget error");
    assert_eq!(error.cost, list.used());
    assert_eq!(error.capacity, SOLID_LIST_CAPACITY);

    list.clear();
    list.add_sampled_quad(rect(0, 0, 8, 8), [0.0, 0.0, 1.0, 1.0], 0)
        .unwrap();
    assert!(renderer.render_list_offscreen(&list).is_err());
}

/// Needs no device: the budget is checked before any Vulkan object is made.
#[test]
fn a_screen_above_a_list_capacity_fails_at_bind_naming_both_numbers() {
    let (layout, mut bindings) = parts();
    let panel = PanelBinding {
        node_id: "panel",
        bounds: Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
        rgba: [1.0; 4],
    };
    let panels = SOLID_LIST_CAPACITY.vertices as usize / 4 + 1;
    bindings.panels = vec![panel; panels];
    let cost = bindings.draw_cost().underlay;
    let error = VulkanRenderer::new_offscreen("budget-test", layout, bindings, 64, 64)
        .err()
        .expect("the screen does not fit");
    assert_eq!(
        error.downcast_ref::<DrawBudgetError>(),
        Some(&DrawBudgetError {
            list: SolidList::Underlay,
            cost,
            capacity: SOLID_LIST_CAPACITY,
        })
    );
    let message = error.to_string();
    assert!(
        message.contains(&cost.vertices.to_string())
            && message.contains(&SOLID_LIST_CAPACITY.vertices.to_string()),
        "{message}"
    );
}

/// A light face under a dark label: the pair a focus ring must leave legible.
const FOCUSABLE: CompiledScreenPackage = CompiledScreenPackage {
    screen_id: "FocusRingPixelTest",
    layout: LayoutSpec {
        kind: LayoutKind::Vertical,
        spacing: 0,
        padding: 0,
    },
    nodes: &[trustsc::CompiledNode {
        id: "halt",
        bounds: Rect {
            x: 8,
            y: 8,
            width: 240,
            height: 48,
        },
        kind: trustsc::CompiledNodeKind::CriticalButton(trustsc::CriticalButtonSpec {
            requirement_id: "REQ-1",
            text_key: trustsc::DEFAULT_STANDARD_HELLO_WORLD_STRING_ID,
            color_token: "Theme.Colors.Fault",
            on_press: trustsc::SystemEvent::NoOp,
        }),
    }],
    golden_references: &[],
    approved_text_packages: &[],
    approved_font_packages: &[],
    approved_image_packages: &[],
};

#[test]
fn the_focus_ring_changes_the_face_edge_only_and_leaves_the_label_as_it_was() {
    if !device_available() {
        return;
    }
    let screen = approved(&FOCUSABLE);
    let standard = || trustsc::default_standard_text_package().expect("standard package");
    let bindings = || {
        ScreenBindings::from_screen(
            screen,
            standard(),
            trustsc::default_display_text_packages().expect("display packages"),
            &[],
            "en-US",
        )
        .expect("bindings")
    };
    let layout = ScreenTextLayout::from_screen(screen, standard(), "en-US").expect("layout");
    let run = layout.find_run("halt").expect("label");
    let left = run.commands.iter().map(|glyph| glyph.x).min().expect("glyphs");
    let top = run.commands.iter().map(|glyph| glyph.y).min().expect("glyphs");
    let right = run
        .commands
        .iter()
        .map(|glyph| glyph.x + i32::from(glyph.width))
        .max()
        .expect("glyphs");
    let bottom = run
        .commands
        .iter()
        .map(|glyph| glyph.y + i32::from(glyph.height))
        .max()
        .expect("glyphs");

    let mut renderer =
        crate::OffscreenRenderer::new("focus-ring", layout, bindings(), 256, 64).expect("renderer");
    let inputs = trustsc::realtime::FrameInputs::from_bindings(&bindings()).expect("inputs");
    let clock = crate::WallClock {
        year: 2026,
        month: 1,
        day: 1,
        hours: 12,
        minutes: 0,
        seconds: 0,
    };
    let mut frame = |focused_button| {
        let snapshot = crate::InteractionSnapshot {
            focused_button,
            ..Default::default()
        };
        renderer.draw_frame(&inputs, clock, snapshot).expect("draw");
        renderer.read_pixels().expect("pixels").rgba
    };
    let plain = frame(None);
    let focused = frame(Some("halt"));
    assert_eq!(plain, frame(Some("no such node")));

    let at = |pixels: &[u8], x: i32, y: i32| -> [u8; 4] {
        let offset = (y * 256 + x) as usize * 4;
        pixels[offset..offset + 4].try_into().expect("a pixel")
    };
    let theme = |token| {
        crate::draw_list::quantise(trustsc::resolve_color_token(token).expect("token"))
    };
    // The light band at the face's edge, the dark one inside it, then the untouched face.
    assert_eq!(
        at(&focused, 8, 32),
        crate::draw_list::quantise(trustsc::OVERLAY_TEXT_COLOR)
    );
    assert_eq!(at(&focused, 11, 32), theme("Theme.Colors.TopbarBackground"));
    assert_eq!(at(&focused, 14, 32), theme("Theme.Colors.Fault"));
    for y in 0..64 {
        for x in 0..256 {
            if at(&plain, x, y) == at(&focused, x, y) {
                continue;
            }
            let inside_face = (8..248).contains(&x) && (8..56).contains(&y);
            let inside_label = (left..right).contains(&x) && (top..bottom).contains(&y);
            assert!(inside_face && !inside_label, "({x}, {y}) changed");
        }
    }
}
