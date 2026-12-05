//! `trustsc.local/glyph-area-coverage` version 3 against the runs of the embedded standard text
//! package, drawn here as the renderer draws them: texel for texel, white blended on black.

use std::collections::BTreeMap;

use trustsc::TextPackage;
use trustsc_ui::{
    CompiledNode, CompiledNodeKind, CompiledScreenPackage, LabelSpec, LayoutKind, LayoutSpec, Rect,
};
use trustsc_ui_verify::{CheckKind, FrameExpectations, FramePixels, verify_frame};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 72;

/// Pixel to coverage, for the glyphs of a run that `keep` selects.
fn coverage(package: &TextPackage, run_id: &str, keep: usize) -> BTreeMap<(i32, i32), u8> {
    let run = package.find_run(run_id).unwrap();
    let bounds = package.measure_run_bounds(run).unwrap();
    let mut pixels = BTreeMap::new();
    for glyph in run.glyphs.iter().take(keep) {
        let atlas_glyph = package.find_glyph(glyph.atlas_index, glyph.glyph_id).unwrap();
        let atlas = &package.atlases[usize::from(atlas_glyph.atlas_index)];
        for row in 0..atlas_glyph.height {
            for column in 0..atlas_glyph.width {
                let texel = usize::from(atlas_glyph.y + row) * usize::from(atlas.width)
                    + usize::from(atlas_glyph.x + column);
                let at = (
                    glyph.x - bounds.min_x + i32::from(column),
                    glyph.y - bounds.min_y + i32::from(row),
                );
                let value = pixels.entry(at).or_insert(0u8);
                *value = (*value).max(atlas.pixels[texel]);
            }
        }
    }
    pixels
}

/// The `text_presence` outcome for `drawn` in a node expecting the run `run_id`.
fn passes(package: &TextPackage, run_id: &str, drawn: &BTreeMap<(i32, i32), u8>) -> bool {
    let nodes: &'static [CompiledNode] = Box::leak(Box::new([CompiledNode {
        id: "caption",
        bounds: Rect { x: 0, y: 0, width: WIDTH, height: HEIGHT },
        kind: CompiledNodeKind::Label(LabelSpec {
            text_key: "STR-CAPTION",
            color_token: "Theme.Colors.Title",
        }),
    }]));
    let screen = CompiledScreenPackage {
        screen_id: "Screen",
        layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 0, padding: 0 },
        nodes,
        golden_references: &[],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    };
    let mut rgba = [0, 0, 0, 255].repeat((WIDTH * HEIGHT) as usize);
    for (&(x, y), &value) in drawn {
        let at = (y as usize * WIDTH as usize + x as usize) * 4;
        rgba[at..at + 3].fill(value);
    }
    let ink = package.run_ink(package.find_run(run_id).unwrap()).unwrap();
    let expectations = FrameExpectations::new([0, 0, 0, 255]).with_run_ink(
        "caption",
        ink.visible,
        ink.painted,
    );
    let frame = FramePixels { width: WIDTH, height: HEIGHT, rgba: &rgba };
    verify_frame(&screen, frame, &expectations)
        .into_iter()
        .find(|check| check.kind == CheckKind::TextPresence)
        .unwrap()
        .outcome
        .is_pass()
}

fn run_ids(package: &TextPackage) -> Vec<String> {
    package.runs.iter().map(|run| run.id.clone()).collect()
}

#[test]
fn every_approved_run_drawn_correctly_passes_in_a_much_taller_box() {
    let package = trustsc::default_standard_text_package().unwrap();
    for run_id in run_ids(&package) {
        let drawn = coverage(&package, &run_id, usize::MAX);
        assert!(passes(&package, &run_id, &drawn), "{run_id}");
    }
}

#[test]
fn blank_half_missing_and_wrong_density_text_fails_for_every_approved_run() {
    let package = trustsc::default_standard_text_package().unwrap();
    for run_id in run_ids(&package) {
        let full = coverage(&package, &run_id, usize::MAX);
        let glyphs = package.find_run(&run_id).unwrap().glyphs.len();

        assert!(!passes(&package, &run_id, &BTreeMap::new()), "blank {run_id}");

        let half = coverage(&package, &run_id, glyphs / 2);
        assert!(!passes(&package, &run_id, &half), "half missing {run_id}");

        // Every second pixel: half the density.
        let sparse = full
            .iter()
            .filter(|((x, y), _)| (x + y) % 2 == 0)
            .map(|(at, value)| (*at, *value))
            .collect();
        assert!(!passes(&package, &run_id, &sparse), "sparse {run_id}");

        // Every glyph smeared one pixel to the right and down: a heavier face.
        let mut heavy = full.clone();
        for (&(x, y), &value) in &full {
            for at in [(x + 1, y), (x, y + 1), (x + 1, y + 1)] {
                if at.0 < WIDTH as i32 && at.1 < HEIGHT as i32 {
                    let pixel = heavy.entry(at).or_insert(0);
                    *pixel = (*pixel).max(value);
                }
            }
        }
        assert!(!passes(&package, &run_id, &heavy), "heavy {run_id}");

        // A filled replacement block in place of each glyph.
        let blocks = full_blocks(&package, &run_id, false);
        assert!(!passes(&package, &run_id, &blocks), "blocks {run_id}");
    }
}

/// Each glyph's bitmap rectangle, filled or as a one pixel outline (the usual "tofu").
fn full_blocks(package: &TextPackage, run_id: &str, hollow: bool) -> BTreeMap<(i32, i32), u8> {
    let run = package.find_run(run_id).unwrap();
    let bounds = package.measure_run_bounds(run).unwrap();
    let mut pixels = BTreeMap::new();
    for glyph in &run.glyphs {
        let atlas = package.find_glyph(glyph.atlas_index, glyph.glyph_id).unwrap();
        // A space has a bitmap with no ink; it gets no block.
        let width = i32::from(atlas.width);
        let height = i32::from(atlas.height);
        if width < 3 || height < 3 {
            continue;
        }
        for row in 0..height {
            for column in 0..width {
                if hollow && column > 0 && column < width - 1 && row > 0 && row < height - 1 {
                    continue;
                }
                let at = (glyph.x - bounds.min_x + column, glyph.y - bounds.min_y + row);
                pixels.insert(at, 255);
            }
        }
    }
    pixels
}

/// An outline box per glyph, the usual "tofu", fails for every run of this package. That is a
/// measured fact about these runs, not a property of the predicate, which only counts.
#[test]
fn outline_boxes_in_place_of_glyphs_fail_for_every_approved_run() {
    let package = trustsc::default_standard_text_package().unwrap();
    for run_id in run_ids(&package) {
        let tofu = full_blocks(&package, &run_id, true);
        assert!(!passes(&package, &run_id, &tofu), "tofu {run_id}");
    }
}

/// The stated blind spot of version 3 (ADR-026): another string with about as much ink passes.
#[test]
fn another_string_with_as_much_ink_is_not_told_apart() {
    let package = trustsc::default_standard_text_package().unwrap();
    let ids = run_ids(&package);
    let drawn: Vec<_> = ids.iter().map(|id| coverage(&package, id, usize::MAX)).collect();
    let swapped = ids.iter().enumerate().any(|(expected, run_id)| {
        drawn
            .iter()
            .enumerate()
            .any(|(other, pixels)| other != expected && passes(&package, run_id, pixels))
    });
    assert!(swapped);
}
