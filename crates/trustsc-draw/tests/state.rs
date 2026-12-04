//! Clip and constant opacity (ADR-028 §7).

use trustsc_draw::{DrawCommand, DrawError, DrawList, RectI, Vertex};

const fn rect(x: i32, y: i32, w: i32, h: i32) -> RectI {
    RectI { x, y, w, h }
}

const PARENT: RectI = rect(10, 10, 30, 20);
const SHAPE: RectI = rect(0, 0, 8, 8);
const UV: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const COLOR: [u8; 4] = [10, 20, 30, 255];

type Add = fn(&mut DrawList<'_>, [u8; 4]) -> Result<(), DrawError>;

/// Every primitive that has a colour, the radius-0 rounded rectangle's own path included.
const COLORED: [Add; 8] = [
    |list, color| list.add_solid_rect(SHAPE, color),
    |list, color| list.add_coverage_quad(SHAPE, UV, color, 1),
    |list, color| list.add_rounded_rect(SHAPE, 0, color),
    |list, color| list.add_rounded_rect(SHAPE, 2, color),
    |list, color| list.add_border(SHAPE, 2, 1, color),
    |list, color| list.add_line([0.0, 0.0], [9.0, 0.0], 1.0, color),
    |list, color| list.add_arc([9.0, 9.0], 5.0, 1.0, 0.0, 45.0, color),
    |list, color| list.add_ring([9.0, 9.0], 5.0, 1.0, color),
];

fn with_list(test: impl FnOnce(&mut DrawList<'_>)) {
    let mut vertices = [Vertex::default(); 512];
    let mut indices = [0; 1536];
    let mut commands = [DrawCommand::default(); 16];
    test(&mut DrawList::new(
        &mut vertices,
        &mut indices,
        &mut commands,
    ));
}

#[test]
fn a_clip_only_narrows() {
    with_list(|list| {
        assert_eq!(list.clip(), None);
        list.clip_to(PARENT).unwrap();
        assert_eq!(list.clip(), Some(PARENT));
        list.clip_to(rect(0, 20, 25, 40)).unwrap();
        assert_eq!(list.clip(), Some(rect(10, 20, 15, 10)));
        // A rectangle around the clip in force does not widen it.
        list.clip_to(rect(0, 0, 100, 100)).unwrap();
        assert_eq!(list.clip(), Some(rect(10, 20, 15, 10)));
        list.reset_clip();
        assert_eq!(list.clip(), None);
    });
}

#[test]
fn a_refused_clip_keeps_the_one_in_force() {
    const MAX: i32 = i32::MAX;
    let invalid = [
        rect(12, 12, 0, 5),
        rect(12, 12, 5, 0),
        rect(12, 12, -1, 5),
        rect(12, 12, 5, i32::MIN),
        rect(-1, 12, 50, 5),
        rect(12, -1, 5, 50),
        rect(MAX, 12, 1, 5),
        rect(12, MAX, 5, 1),
        rect(1, 12, MAX, 5),
        rect(12, 1, 5, MAX),
    ];
    // Valid on their own, but sharing no pixel with `PARENT`.
    let disjoint = [
        rect(40, 10, 5, 5),
        rect(10, 30, 5, 5),
        rect(5, 10, 5, 5),
        rect(10, 5, 5, 5),
        rect(100, 100, 5, 5),
        rect(MAX - 1, MAX - 1, 1, 1),
    ];
    with_list(|list| {
        for refused in invalid {
            assert_eq!(list.clip_to(refused), Err(DrawError::EmptyClip));
            assert_eq!(list.clip(), None, "{refused:?}");
        }
        list.clip_to(PARENT).unwrap();
        for refused in invalid.into_iter().chain(disjoint) {
            assert_eq!(list.clip_to(refused), Err(DrawError::EmptyClip));
            assert_eq!(list.clip(), Some(PARENT), "{refused:?}");
        }
        list.add_solid_rect(SHAPE, COLOR).unwrap();
        assert_eq!(list.commands()[0].clip, Some(PARENT));
    });
}

#[test]
fn the_far_edge_may_reach_the_largest_integer() {
    with_list(|list| {
        let whole = rect(0, 0, i32::MAX, i32::MAX);
        list.clip_to(whole).unwrap();
        assert_eq!(list.clip(), Some(whole));
        list.clip_to(rect(i32::MAX - 1, 0, 1, 1)).unwrap();
        assert_eq!(list.clip(), Some(rect(i32::MAX - 1, 0, 1, 1)));
    });
}

#[test]
fn every_primitive_carries_the_clip_and_the_faded_alpha() {
    for add in COLORED {
        with_list(|list| {
            list.clip_to(PARENT).unwrap();
            list.set_opacity(127);
            add(list, COLOR).unwrap();
            assert!(list.vertices().iter().all(|v| v.rgba == [10, 20, 30, 127]));
            let command = list.commands()[0];
            assert_eq!(command.clip, Some(PARENT));
            assert!(command.color.is_none_or(|c| c == [10, 20, 30, 127]));
        });
    }
}

#[test]
fn opacity_scales_alpha_in_integers() {
    // (alpha, then the result at opacity 0, 127 and 255)
    let table = [
        (0, [0, 0, 0]),
        (1, [0, 0, 1]),
        (128, [0, 64, 128]),
        (255, [0, 127, 255]),
    ];
    for (alpha, expected) in table {
        for (opacity, result) in [0, 127, 255].into_iter().zip(expected) {
            with_list(|list| {
                list.set_opacity(opacity);
                assert_eq!(list.opacity(), opacity);
                list.add_coverage_quad(SHAPE, UV, [1, 2, 3, alpha], 1)
                    .unwrap();
                let faded = [1, 2, 3, result];
                assert!(list.vertices().iter().all(|v| v.rgba == faded));
                assert_eq!(list.commands()[0].color, Some(faded));
                assert_eq!(list.used().vertices, 4);
            });
        }
    }
}

#[test]
fn state_changes_cost_nothing_and_a_clip_change_opens_a_command() {
    with_list(|list| {
        list.clip_to(PARENT).unwrap();
        list.set_opacity(9);
        list.reset_clip();
        assert_eq!(list.used(), Default::default());

        list.add_solid_rect(SHAPE, COLOR).unwrap();
        list.add_solid_rect(SHAPE, COLOR).unwrap();
        assert_eq!(list.commands().len(), 1);
        // Solid colour is in the vertices, so opacity alone does not split the run, and
        // what is already recorded keeps its alpha.
        list.set_opacity(255);
        list.add_solid_rect(SHAPE, COLOR).unwrap();
        assert_eq!(list.commands().len(), 1);
        assert_eq!(list.vertices()[0].rgba[3], 9);
        assert_eq!(list.vertices()[8].rgba[3], 255);

        list.clip_to(PARENT).unwrap();
        list.add_solid_rect(SHAPE, COLOR).unwrap();
        assert_eq!(list.commands().len(), 2);
        assert_eq!(list.commands()[0].clip, None);
        assert_eq!(list.commands()[1].clip, Some(PARENT));
        list.reset_clip();
        list.add_solid_rect(SHAPE, COLOR).unwrap();
        assert_eq!(list.commands().len(), 3);
        assert_eq!(list.commands()[2].clip, None);
    });
}

#[test]
fn coverage_runs_split_by_the_faded_colour() {
    with_list(|list| {
        list.add_coverage_quad(SHAPE, UV, COLOR, 1).unwrap();
        list.set_opacity(127);
        list.add_coverage_quad(SHAPE, UV, COLOR, 1).unwrap();
        assert_eq!(list.commands().len(), 2);
        list.add_coverage_quad(SHAPE, UV, COLOR, 1).unwrap();
        assert_eq!(list.commands().len(), 2);
    });
}

#[test]
fn a_sampled_quad_cannot_be_faded() {
    for opacity in [0, 127, 254] {
        with_list(|list| {
            list.set_opacity(opacity);
            assert_eq!(
                list.add_sampled_quad(SHAPE, UV, 1),
                Err(DrawError::UnsupportedOpacity)
            );
            assert_eq!(list.used(), Default::default());
            list.set_opacity(255);
            list.clip_to(PARENT).unwrap();
            list.add_sampled_quad(SHAPE, UV, 1).unwrap();
            assert_eq!(list.commands()[0].clip, Some(PARENT));
        });
    }
}

#[test]
fn clear_resets_the_clip_and_the_opacity() {
    with_list(|list| {
        list.clip_to(PARENT).unwrap();
        list.set_opacity(3);
        list.clear();
        assert_eq!((list.clip(), list.opacity()), (None, 255));
        list.add_solid_rect(SHAPE, COLOR).unwrap();
        assert_eq!(list.commands()[0].clip, None);
        assert_eq!(list.vertices()[0].rgba, COLOR);
    });
}
