//! Filling a draw list (ADR-028 §9) must not touch the heap, refusals included.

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
            list.clear();
        }
    });
    assert_eq!(allocations, 0);
}
