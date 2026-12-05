//! Every approved button face/label pair, resting and pressed, in every theme (`THEME_COLORS` is
//! the only one today), drawn with the glyphs of the standard text package as the renderer blends
//! them and judged by `text_contrast`.

use trustsc::{DEFAULT_STANDARD_HELLO_WORLD_RUN_ID, default_standard_text_package};
use trustsc_ui::{
    ButtonSpec, CompiledNode, CompiledNodeKind, CompiledScreenPackage, CriticalButtonSpec,
    LayoutKind, LayoutSpec, OVERLAY_TEXT_COLOR, Rect, SystemEvent, THEME_COLORS,
    button_label_color_token, pressed_face_color, resolve_color_token,
};
use trustsc_ui_verify::{
    CheckKind, FrameExpectations, FramePixels, MIN_TEXT_CONTRAST_X100, contrast_ratio_x100,
    verify_frame,
};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 64;

fn bytes(rgba: [f32; 4]) -> [u8; 4] {
    rgba.map(|component| (component * 255.0).round() as u8)
}

fn label_color(face_token: &str) -> [f32; 4] {
    match button_label_color_token(face_token) {
        Some(token) => resolve_color_token(token).expect("an approved label token"),
        None => OVERLAY_TEXT_COLOR,
    }
}

/// The `text_contrast` outcome and ratio of `kind` drawn as a `face` with `label` glyphs.
fn drawn_contrast(kind: CompiledNodeKind, face: [f32; 4], label: [f32; 4]) -> (bool, String) {
    let package = default_standard_text_package().expect("standard package");
    let run = package.find_run(DEFAULT_STANDARD_HELLO_WORLD_RUN_ID).expect("run");
    let bounds = package.measure_run_bounds(run).expect("bounds");
    let (face, label) = (bytes(face), bytes(label));
    let mut rgba = face.repeat((WIDTH * HEIGHT) as usize);
    for glyph in &run.glyphs {
        let atlas_glyph = package.find_glyph(glyph.atlas_index, glyph.glyph_id).expect("glyph");
        let atlas = &package.atlases[usize::from(atlas_glyph.atlas_index)];
        for row in 0..atlas_glyph.height {
            for column in 0..atlas_glyph.width {
                let texel = usize::from(atlas_glyph.y + row) * usize::from(atlas.width)
                    + usize::from(atlas_glyph.x + column);
                let coverage = u32::from(atlas.pixels[texel]);
                if coverage == 0 {
                    continue;
                }
                let x = 8 + glyph.x - bounds.min_x + i32::from(column);
                let y = 8 + glyph.y - bounds.min_y + i32::from(row);
                let at = (y as usize * WIDTH as usize + x as usize) * 4;
                for channel in 0..3 {
                    let blended = u32::from(label[channel]) * coverage
                        + u32::from(face[channel]) * (255 - coverage);
                    rgba[at + channel] = ((blended + 127) / 255) as u8;
                }
            }
        }
    }
    let screen = CompiledScreenPackage {
        screen_id: "Screen",
        layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
        nodes: Box::leak(Box::new([CompiledNode {
            id: "button",
            bounds: Rect { x: 0, y: 0, width: WIDTH, height: HEIGHT },
            kind,
        }])),
        golden_references: &[],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    };
    let frame = FramePixels { width: WIDTH, height: HEIGHT, rgba: &rgba };
    let check = verify_frame(&screen, frame, &FrameExpectations::new([0, 0, 0, 255]))
        .into_iter()
        .find(|check| check.kind == CheckKind::TextContrast)
        .expect("a button draws text");
    (check.outcome.is_pass(), format!("{:?}", check.payload))
}

#[test]
fn every_face_and_its_label_meet_the_minimum_resting_and_pressed() {
    for &(token, face) in THEME_COLORS {
        let label = label_color(token);
        for (state, face) in [("resting", face), ("pressed", pressed_face_color(token, face))] {
            let ratio = contrast_ratio_x100(bytes(face), bytes(label));
            assert!(ratio >= MIN_TEXT_CONTRAST_X100, "{token} {state}: {ratio}");

            let button = CompiledNodeKind::Button(ButtonSpec {
                text_key: "STR-A",
                color_token: token,
                source: "A",
                requirement_id: None,
            });
            let critical = CompiledNodeKind::CriticalButton(CriticalButtonSpec {
                requirement_id: "REQ-1",
                text_key: "STR-A",
                color_token: token,
                on_press: SystemEvent::NoOp,
            });
            for kind in [button, critical] {
                let (pass, measured) = drawn_contrast(kind, face, label);
                assert!(pass, "{token} {state}: {measured}");
            }
        }
    }
}

/// The pairs the issue reported: the check itself is unchanged and still refuses them.
#[test]
fn the_near_white_label_still_fails_on_fault_and_neutral() {
    for token in ["Theme.Colors.Fault", "Theme.Colors.Neutral"] {
        let face = resolve_color_token(token).expect("token");
        let kind = CompiledNodeKind::Button(ButtonSpec {
            text_key: "STR-A",
            color_token: token,
            source: "A",
            requirement_id: None,
        });
        let (pass, measured) = drawn_contrast(kind, face, OVERLAY_TEXT_COLOR);
        assert!(!pass, "{token}: {measured}");
    }
}
