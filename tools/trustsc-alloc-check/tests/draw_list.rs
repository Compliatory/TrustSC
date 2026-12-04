//! Filling a draw list (ADR-028 §9), tessellated shapes and refusals included, must not touch the
//! heap.

use trustsc_draw::{DrawCommand, DrawError, DrawList, RectI, Vertex};

mod support;
use support::allocations_during;

#[test]
fn filling_a_draw_list_allocates_nothing() {
    let mut vertices = [Vertex::default(); 16];
    let mut indices = [0; 24];
    let mut commands = [DrawCommand::default(); 3];
    let rect = RectI {
        x: 0,
        y: 0,
        w: 8,
        h: 8,
    };
    let mut shape_vertices = [Vertex::default(); 109 + 4 + 34 + 128];
    let mut shape_indices = [0; 324 + 6 + 96 + 384];
    let mut shape_commands = [DrawCommand::default(); 1];

    let (allocations, ()) = allocations_during(|| {
        let mut list = DrawList::new(&mut vertices, &mut indices, &mut commands);
        for _ in 0..2 {
            list.add_solid_rect(rect, [1, 2, 3, 4]).unwrap();
            list.add_solid_rect(rect, [1, 2, 3, 4]).unwrap();
            list.add_coverage_quad(rect, [0.0, 0.0, 1.0, 1.0], [5; 4], 1)
                .unwrap();
            list.add_sampled_quad(rect, [0.0, 0.0, 1.0, 1.0], 2)
                .unwrap();
            assert_eq!(
                list.add_solid_rect(rect, [0; 4]),
                Err(DrawError::VertexBudgetExceeded)
            );
            assert_eq!(
                list.add_solid_rect(RectI::default(), [0; 4]),
                Err(DrawError::DegenerateShape)
            );
            assert_eq!(list.used().commands, 3);
            list.clip_to(rect).unwrap();
            list.set_opacity(127);
            assert_eq!(list.clip_to(RectI::default()), Err(DrawError::EmptyClip));
            assert_eq!(
                list.add_sampled_quad(rect, [0.0, 0.0, 1.0, 1.0], 2),
                Err(DrawError::UnsupportedOpacity)
            );
            list.clear();
            list.clip_to(rect).unwrap();
            list.set_opacity(127);
            list.add_coverage_quad(rect, [0.0, 0.0, 1.0, 1.0], [5; 4], 1)
                .unwrap();
            list.add_rounded_rect(rect, 0, [5; 4]).unwrap();
            list.reset_clip();
            list.clear();
        }

        let mut shapes =
            DrawList::new(&mut shape_vertices, &mut shape_indices, &mut shape_commands);
        shapes.add_rounded_rect(rect, 3, [1; 4]).unwrap();
        shapes.add_border(rect, 3, 1, [1; 4]).unwrap();
        shapes
            .add_line([0.0, 0.0], [8.0, 8.0], 1.0, [1; 4])
            .unwrap();
        shapes
            .add_arc([8.0, 8.0], 8.0, 2.0, 0.0, 90.0, [1; 4])
            .unwrap();
        shapes.add_ring([8.0, 8.0], 8.0, 2.0, [1; 4]).unwrap();
        assert_eq!(
            shapes.add_line([0.0, 0.0], [0.0, 0.0], 1.0, [1; 4]),
            Err(DrawError::DegenerateShape)
        );
        assert_eq!(
            shapes.add_ring([8.0, 8.0], 8.0, 2.0, [1; 4]),
            Err(DrawError::VertexBudgetExceeded)
        );
        assert_eq!(
            shapes.add_border(rect, 3, 1, [1; 4]),
            Err(DrawError::VertexBudgetExceeded)
        );
        assert_eq!(
            shapes.add_rounded_rect(rect, 5, [1; 4]),
            Err(DrawError::DegenerateShape)
        );
    });
    assert_eq!(allocations, 0);
}
