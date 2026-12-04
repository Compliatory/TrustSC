//! Renders the fixture offscreen and compares it with the compiled rectangles (ADR-029 §7).
//!
//! `ExtentEquality` does not apply to a `Panel` (ADR-026 §7), so the backgrounds are compared pixel
//! by pixel instead: outside every image, a pixel has the colour of the last panel in node order
//! that holds it, else the clear colour. The images are then checked with `ExtentEquality` over
//! those grounds.
//!
//! Without a Vulkan device the test reports that it was skipped; with `TRUSTSC_REQUIRE_VULKAN`
//! set, as CI does, it fails.

use std::io::Write;

use trustsc::realtime::{FrameInputs, ScreenBindings};
use trustsc::screen_text::ScreenTextLayout;
use trustsc::{
    CompiledNode, CompiledNodeKind, CompiledScreenPackage, CvCheckKind, GoldenReferenceEntry, Rect,
    resolve_color_token,
};
use trustsc_ui_verify::{CheckKind, FrameExpectations, FramePixels, uniform_ground, verify_frame};
use trustsc_vulkan_winit::{InteractionSnapshot, OffscreenRenderer, WallClock};

const WIDTH: u32 = 528;
const HEIGHT: u32 = 400;
const CLEAR: [u8; 4] = [31, 46, 89, 255];

fn render(screen: &'static CompiledScreenPackage) -> Option<Vec<u8>> {
    let standard = trustsc::default_standard_text_package().expect("standard package");
    let displays = trustsc::default_display_text_packages().expect("display packages");
    let images = trustsc::default_image_packages().expect("image packages");
    let layout =
        ScreenTextLayout::from_screen(screen, standard.clone(), "en-US").expect("layout");
    let bindings = ScreenBindings::from_screen(screen, standard, displays, &images, "en-US")
        .expect("bindings");
    let inputs = FrameInputs::from_bindings(&bindings).expect("inputs");
    let mut renderer =
        match OffscreenRenderer::new("container-layout-test", layout, bindings, WIDTH, HEIGHT) {
            Ok(renderer) => renderer,
            Err(error) => {
                assert!(
                    std::env::var_os("TRUSTSC_REQUIRE_VULKAN").is_none(),
                    "TRUSTSC_REQUIRE_VULKAN is set and rendering is unavailable: {error}"
                );
                writeln!(std::io::stderr(), "SKIPPED: no Vulkan device: {error}").expect("stderr");
                return None;
            }
        };
    let clock = WallClock {
        year: 2026,
        month: 1,
        day: 1,
        hours: 12,
        minutes: 0,
        seconds: 0,
    };
    renderer
        .draw_frame(&inputs, clock, InteractionSnapshot::default())
        .expect("draw");
    Some(renderer.read_pixels().expect("read back").rgba)
}

fn holds(rect: Rect, x: i32, y: i32) -> bool {
    x >= rect.x && y >= rect.y && x < rect.x + rect.width as i32 && y < rect.y + rect.height as i32
}

fn theme_bytes(token: &str) -> [u8; 4] {
    resolve_color_token(token)
        .expect("theme token")
        .map(|channel| (channel * 255.0).round() as u8)
}

/// The colour the panels give the pixel, ignoring every other node.
fn panel_colour(nodes: &[CompiledNode], x: i32, y: i32) -> [u8; 4] {
    nodes
        .iter()
        .rev()
        .find_map(|node| match node.kind {
            CompiledNodeKind::Panel(spec) if holds(node.bounds, x, y) => {
                Some(theme_bytes(spec.color_token))
            }
            _ => None,
        })
        .unwrap_or(CLEAR)
}

#[test]
fn the_rendered_pixels_fill_the_compiled_rectangles() {
    let screen = super::medui_screen::screen();
    let Some(rgba) = render(screen) else {
        return;
    };
    let frame = FramePixels {
        width: WIDTH,
        height: HEIGHT,
        rgba: &rgba,
    };
    let images: Vec<&CompiledNode> = screen
        .nodes
        .iter()
        .filter(|node| matches!(node.kind, CompiledNodeKind::Image(_)))
        .collect();
    assert_eq!(images.len(), 5);
    assert_eq!(screen.nodes.len() - images.len(), 3, "three backgrounds");

    for y in 0..HEIGHT as i32 {
        for x in 0..WIDTH as i32 {
            if images.iter().any(|image| holds(image.bounds, x, y)) {
                continue;
            }
            let measured = frame.pixel(x, y).expect("inside the frame");
            let expected = panel_colour(screen.nodes, x, y);
            // One step, as `chrome_color` allows for the rounding of a theme float.
            assert!(
                measured.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                "({x},{y}) is {measured:?}, expected {expected:?}"
            );
        }
    }

    let golden: Vec<GoldenReferenceEntry> = images
        .iter()
        .map(|image| GoldenReferenceEntry {
            node_id: image.id,
            bounds: image.bounds,
            text_key: None,
            color_token: None,
            cv_checks: &[CvCheckKind::Bounds],
        })
        .collect();
    let with_goldens = CompiledScreenPackage {
        golden_references: golden.leak(),
        ..*screen
    };
    let mut expectations = FrameExpectations::new(CLEAR);
    for image in &images {
        assert!(uniform_ground(screen.nodes, image).is_some(), "{}", image.id);
        let ground = panel_colour(screen.nodes, image.bounds.x, image.bounds.y);
        // The ground is compared exactly, so take the bytes the device wrote beside the image.
        let beside = frame.pixel(image.bounds.x - 1, image.bounds.y).expect("beside");
        assert!(beside.iter().zip(ground).all(|(a, b)| a.abs_diff(b) <= 1), "{}", image.id);
        expectations = expectations.with_ground(image.id, beside);
    }
    let extents: Vec<_> = verify_frame(&with_goldens, frame, &expectations)
        .into_iter()
        .filter(|result| result.kind == CheckKind::ExtentEquality)
        .collect();
    assert_eq!(extents.len(), 5);
    for result in extents {
        assert!(result.outcome.is_pass(), "{result:?}");
    }
}
