//! Rounded rectangle, border, line, arc and ring (ADR-028 §4 to §6): geometry, cost, refusals and vertex bits.

use trustsc_draw::{
    ARC_COST, ARC_SEGMENTS_PER_TURN, BORDER_COST, CORNER_SEGMENTS, DrawCommand, DrawError,
    DrawList, LINE_COST, PrimitiveCost, QUAD_COST, ROUNDED_RECT_COST, RectI, Vertex,
};
use trustsc_ui_verify::sha256_hex;

const COLOR: [u8; 4] = [10, 20, 30, 200];
const OUTLINE: usize = 4 * (CORNER_SEGMENTS as usize + 1);

type Add = fn(&mut DrawList<'_>) -> Result<(), DrawError>;

struct Storage<const V: usize, const I: usize, const C: usize> {
    vertices: [Vertex; V],
    indices: [u32; I],
    commands: [DrawCommand; C],
}

impl<const V: usize, const I: usize, const C: usize> Storage<V, I, C> {
    fn new() -> Self {
        Self {
            vertices: [Vertex::default(); V],
            indices: [0; I],
            commands: [DrawCommand::default(); C],
        }
    }

    fn list(&mut self) -> DrawList<'_> {
        DrawList::new(&mut self.vertices, &mut self.indices, &mut self.commands)
    }
}

type Roomy = Storage<512, 1024, 8>;

const fn rect(x: i32, y: i32, w: i32, h: i32) -> RectI {
    RectI { x, y, w, h }
}

fn positions(vertices: &[Vertex]) -> Vec<(f32, f32)> {
    vertices.iter().map(|v| (v.x, v.y)).collect()
}

fn assert_radius(points: &[(f32, f32)], centre: (f64, f64), radius: f64) {
    for &(x, y) in points {
        let distance = (f64::from(x) - centre.0).hypot(f64::from(y) - centre.1);
        assert!((distance - radius).abs() < 1e-5, "({x}, {y}): {distance}");
    }
}

#[test]
fn each_shape_costs_exactly_its_declared_cost() {
    let cost = |vertices, indices| PrimitiveCost {
        vertices,
        indices,
        commands: 1,
    };
    assert_eq!(ROUNDED_RECT_COST, cost(37, 108));
    assert_eq!(BORDER_COST, cost(72, 216));

    let cases: [(Add, PrimitiveCost); 3] = [
        (
            |l| l.add_rounded_rect(rect(0, 0, 40, 20), 6, COLOR),
            ROUNDED_RECT_COST,
        ),
        (
            |l| l.add_rounded_rect(rect(0, 0, 40, 20), 0, COLOR),
            QUAD_COST,
        ),
        // A sharp border costs as much as a rounded one.
        (
            |l| l.add_border(rect(0, 0, 40, 20), 0, 2, COLOR),
            BORDER_COST,
        ),
    ];
    for (add, expected) in cases {
        let mut storage = Roomy::new();
        let mut list = storage.list();
        add(&mut list).unwrap();
        assert_eq!(list.used(), expected);
        assert!(list.indices().iter().all(|&i| i < expected.vertices));
        assert!(list.vertices().iter().all(|v| v.rgba == COLOR));
        assert!(list.vertices().iter().all(|v| (v.u, v.v) == (0.0, 0.0)));
    }
}

#[test]
fn the_cardinal_outline_points_lie_exactly_on_the_edges() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_rounded_rect(rect(10, 30, 40, 20), 6, COLOR)
        .unwrap();
    let vertices = positions(list.vertices());
    assert_eq!(vertices[0], (30.0, 40.0));
    let outline = &vertices[1..];
    let ends: Vec<_> = outline
        .chunks(9)
        .flat_map(|corner| [corner[0], corner[8]])
        .collect();
    assert_eq!(
        ends,
        [
            (10.0, 36.0),
            (16.0, 30.0),
            (44.0, 30.0),
            (50.0, 36.0),
            (50.0, 44.0),
            (44.0, 50.0),
            (16.0, 50.0),
            (10.0, 44.0),
        ]
    );
    let centres = [(16.0, 36.0), (44.0, 36.0), (44.0, 44.0), (16.0, 44.0)];
    for (corner, centre) in outline.chunks(9).zip(centres) {
        assert_radius(corner, centre, 6.0);
    }
}

#[test]
fn the_fan_and_the_strip_have_the_declared_triangles() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_rounded_rect(rect(0, 0, 40, 20), 6, COLOR).unwrap();
    for (i, triangle) in list.indices().chunks(3).enumerate() {
        let i = i as u32;
        assert_eq!(triangle, [0, 1 + i, 1 + (i + 1) % 36]);
    }

    list.clear();
    list.add_border(rect(0, 0, 40, 20), 6, 2, COLOR).unwrap();
    for (i, quad) in list.indices().chunks(6).enumerate() {
        let (i, j) = (i as u32, (i as u32 + 1) % 36);
        assert_eq!(quad, [i, j, j + 36, i, j + 36, i + 36]);
    }
}

#[test]
fn a_border_is_a_band_of_constant_width_inside_its_rectangle() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_border(rect(0, 0, 40, 30), 8, 3, COLOR).unwrap();
    let vertices = positions(list.vertices());
    let (outer, inner) = vertices.split_at(OUTLINE);
    assert_eq!(outer[0], (0.0, 8.0));
    assert_eq!(inner[0], (3.0, 8.0));
    assert_eq!(inner[8], (8.0, 3.0));
    assert_radius(&outer[..9], (8.0, 8.0), 8.0);
    assert_radius(&inner[..9], (8.0, 8.0), 5.0);

    // Thicker than the corner radius: a sharp inner corner.
    list.clear();
    list.add_border(rect(10, 10, 20, 20), 2, 4, COLOR).unwrap();
    assert!(positions(&list.vertices()[OUTLINE..][..9]) == [(14.0, 14.0); 9]);
}

#[test]
fn a_radius_of_zero_is_a_solid_rectangle() {
    let (mut rounded, mut plain) = (Roomy::new(), Roomy::new());
    let (mut rounded, mut plain) = (rounded.list(), plain.list());
    let face = rect(3, 4, 5, 6);
    rounded.add_rounded_rect(face, 0, COLOR).unwrap();
    plain.add_solid_rect(face, COLOR).unwrap();
    assert_eq!(rounded.vertices(), plain.vertices());
    assert_eq!(rounded.indices(), plain.indices());
    assert_eq!(rounded.commands(), plain.commands());
}

#[test]
fn shapes_join_the_solid_run_with_absolute_indices() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_solid_rect(rect(0, 0, 4, 4), COLOR).unwrap();
    list.add_rounded_rect(rect(0, 0, 40, 20), 6, COLOR).unwrap();
    list.add_border(rect(0, 0, 40, 20), 6, 2, COLOR).unwrap();
    assert_eq!(list.commands().len(), 1);
    assert_eq!(list.commands()[0].index_count, 6 + 108 + 216);
    assert_eq!(list.indices()[6..9], [4, 5, 6]);
    assert_eq!(list.indices()[114..117], [41, 42, 78]);
}

#[test]
fn impossible_shapes_are_refused_not_clamped() {
    let refused: [Add; 13] = [
        |l| l.add_rounded_rect(rect(0, 0, 0, 10), 0, COLOR),
        |l| l.add_rounded_rect(rect(0, 0, 10, -1), 0, COLOR),
        |l| l.add_rounded_rect(rect(0, 0, 20, 10), 6, COLOR),
        |l| l.add_rounded_rect(rect(0, 0, 20, 10), -1, COLOR),
        |l| l.add_rounded_rect(rect(0, 0, 20, 10), i32::MAX, COLOR),
        // Float's spacing there is 8 px: the vertices cover no area.
        |l| l.add_rounded_rect(rect(100_000_000, 0, 1, 10), 0, COLOR),
        |l| l.add_rounded_rect(rect(i32::MAX - 8, 0, 8, 8), 2, COLOR),
        |l| l.add_border(rect(0, 0, 20, 10), 0, 0, COLOR),
        |l| l.add_border(rect(0, 0, 20, 10), 0, 6, COLOR),
        |l| l.add_border(rect(0, 0, 20, 10), 6, 1, COLOR),
        |l| l.add_border(rect(0, 0, 20, 10), -1, 1, COLOR),
        |l| l.add_border(rect(0, 0, 5, -1), 0, 1, COLOR),
        |l| l.add_border(rect(100_000_000, 0, 2, 10), 0, 1, COLOR),
    ];
    for (case, add) in refused.iter().enumerate() {
        let mut storage = Roomy::new();
        let mut list = storage.list();
        assert_eq!(add(&mut list), Err(DrawError::DegenerateShape), "{case}");
        assert_eq!(list.used(), PrimitiveCost::default());
        assert_eq!(storage.vertices, Roomy::new().vertices);
        assert_eq!(storage.indices, Roomy::new().indices);
    }
}

#[test]
fn a_radius_or_thickness_of_half_the_shorter_side_is_accepted() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_rounded_rect(rect(0, 0, 20, 10), 5, COLOR).unwrap();
    // An odd side holds its half rounded down.
    list.add_rounded_rect(rect(0, 0, 11, 11), 5, COLOR).unwrap();
    list.add_border(rect(0, 0, 20, 10), 5, 5, COLOR).unwrap();
}

/// Expects `add` to fit `V` vertices, `I` indices and one command exactly, and to be refused,
/// writing nothing, by storage one element short of any of them.
fn assert_one_short<const V: usize, const I: usize>(add: Add) {
    assert_eq!(add(&mut Storage::<V, I, 1>::new().list()), Ok(()));
    for (v, i, c, error) in [
        (V - 1, I, 1, DrawError::VertexBudgetExceeded),
        (V, I - 1, 1, DrawError::IndexBudgetExceeded),
        (V, I, 0, DrawError::CommandBudgetExceeded),
    ] {
        let mut storage = Storage::<V, I, 1>::new();
        let mut list = DrawList::new(
            &mut storage.vertices[..v],
            &mut storage.indices[..i],
            &mut storage.commands[..c],
        );
        assert_eq!(add(&mut list), Err(error));
        assert_eq!(list.used(), PrimitiveCost::default());
        let untouched = Storage::<V, I, 1>::new();
        assert_eq!(storage.vertices, untouched.vertices);
        assert_eq!(storage.indices, untouched.indices);
        assert_eq!(storage.commands, untouched.commands);
    }
}

#[test]
fn a_list_one_element_short_refuses_and_stays_unchanged() {
    assert_one_short::<37, 108>(|l| l.add_rounded_rect(rect(0, 0, 20, 20), 4, COLOR));
    assert_one_short::<72, 216>(|l| l.add_border(rect(0, 0, 20, 20), 4, 2, COLOR));
}

/// The vertex bytes as an adapter on a little-endian target uploads them.
fn bytes(vertex: &Vertex) -> impl Iterator<Item = u8> {
    [vertex.x, vertex.y, vertex.u, vertex.v]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .chain(vertex.rgba)
}

/// TrustSC's own pin (ADR-028 §5): run in debug and in release, it must not move. A change of
/// tessellation changes it deliberately, in the same change.
#[test]
fn vertex_bytes_are_the_pinned_ones() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_rounded_rect(rect(3, 5, 41, 27), 9, COLOR).unwrap();
    list.add_border(rect(7, 2, 33, 61), 13, 5, COLOR).unwrap();
    list.add_rounded_rect(rect(-37, 1013, 200, 400), 96, COLOR)
        .unwrap();
    list.add_border(rect(0, 0, 40, 20), 2, 4, COLOR).unwrap();
    list.add_rounded_rect(rect(1, 2, 3, 4), 0, COLOR).unwrap();
    let all: Vec<u8> = list.vertices().iter().flat_map(bytes).collect();
    assert_eq!(
        sha256_hex(&all),
        "90acd569ed4298c23370181e49ed5edce8e05b0ba87ff1c8b55697446557f8e2"
    );
}

/// The five shapes of the reference's `draw-tessellation-bits` (`tests/draw/PrimitiveTests.cpp` at
/// commit `83eab2d`), hashed as the reference hashes them (FNV-1a over its 24-byte vertex: ours
/// followed by a zero mode word). The expected value is the one the reference pins there; it is not
/// one of the shared vectors of MduX#424, which are not published.
#[test]
fn vertex_bits_are_those_the_reference_pins() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_rounded_rect(rect(3, 5, 41, 27), 9, COLOR).unwrap();
    list.add_border(rect(7, 2, 33, 61), 13, 5, COLOR).unwrap();
    list.add_line([1.25, 7.5], [93.0, 41.75], 2.5, COLOR)
        .unwrap();
    list.add_arc([61.5, 40.25], 37.0, 6.5, -137.3, 271.9, COLOR)
        .unwrap();
    list.add_ring([100.0, 100.0], 81.0, 3.0, COLOR).unwrap();
    let digest = list
        .vertices()
        .iter()
        .flat_map(|vertex| bytes(vertex).chain([0; 4]))
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    assert_eq!(digest, 0x020e_f9d4_d207_98e8);
}

fn drawn(add: Add) -> Roomy {
    let mut storage = Roomy::new();
    add(&mut storage.list()).unwrap();
    storage
}

fn used(add: Add) -> PrimitiveCost {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    add(&mut list).unwrap();
    list.used()
}

#[test]
fn a_line_is_one_quad_centred_on_its_segment() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_line([2.0, 10.0], [20.0, 10.0], 4.0, COLOR)
        .unwrap();
    assert_eq!(list.used(), LINE_COST);
    assert_eq!(list.indices(), [0, 1, 2, 0, 2, 3]);
    assert_eq!(
        positions(list.vertices()),
        [(2.0, 12.0), (20.0, 12.0), (20.0, 8.0), (2.0, 8.0)]
    );

    // A 3-4-5 slope: the unit normal is (-0.8, 0.6).
    list.clear();
    list.add_line([0.0, 0.0], [30.0, 40.0], 2.0, COLOR).unwrap();
    assert_eq!(
        positions(list.vertices()),
        [(-0.8, 0.6), (29.2, 40.6), (30.8, 39.4), (0.8, -0.6)]
    );
}

#[test]
fn an_arc_costs_by_its_sweep() {
    assert_eq!(ARC_SEGMENTS_PER_TURN, 64);
    let cost = |vertices, indices| PrimitiveCost {
        vertices,
        indices,
        commands: 1,
    };
    assert_eq!(LINE_COST, cost(4, 6));
    assert_eq!(ARC_COST, cost(130, 384));
    let cases: [(Add, PrimitiveCost); 8] = [
        (
            |l| l.add_arc([50.0; 2], 20.0, 5.0, 0.0, 1.0, COLOR),
            cost(4, 6),
        ),
        (
            |l| l.add_arc([50.0; 2], 20.0, 5.0, 0.0, 90.0, COLOR),
            cost(34, 96),
        ),
        (
            |l| l.add_arc([50.0; 2], 20.0, 5.0, 0.0, -90.0, COLOR),
            cost(34, 96),
        ),
        (
            |l| l.add_arc([50.0; 2], 20.0, 5.0, 0.0, 359.0, COLOR),
            ARC_COST,
        ),
        (
            |l| l.add_arc([50.0; 2], 20.0, 5.0, 0.0, 360.0, COLOR),
            cost(128, 384),
        ),
        (
            |l| l.add_arc([50.0; 2], 20.0, 5.0, 0.0, -360.0, COLOR),
            cost(128, 384),
        ),
        (|l| l.add_ring([50.0; 2], 20.0, 5.0, COLOR), cost(128, 384)),
        // However small the sweep, one segment.
        (
            |l| l.add_arc([0.0; 2], 1e30, 1e30, 0.0, 1e-6, COLOR),
            cost(4, 6),
        ),
    ];
    for (case, (add, expected)) in cases.into_iter().enumerate() {
        assert_eq!(used(add), expected, "{case}");
    }
}

#[test]
fn an_arc_runs_between_its_radii_and_angles() {
    let storage = drawn(|l| l.add_arc([50.0, 50.0], 20.0, 5.0, 0.0, 90.0, COLOR));
    let vertices = positions(&storage.vertices[..34]);
    assert_eq!(vertices[..2], [(70.0, 50.0), (65.0, 50.0)]);
    assert_eq!(vertices[32..], [(50.0, 70.0), (50.0, 65.0)]);
    for pair in vertices.chunks(2) {
        assert_radius(&pair[..1], (50.0, 50.0), 20.0);
        assert_radius(&pair[1..], (50.0, 50.0), 15.0);
    }
    assert_eq!(storage.indices[..6], [0, 2, 3, 0, 3, 1]);
    assert_eq!(storage.indices[90..96], [30, 32, 33, 30, 33, 31]);
}

#[test]
fn an_arc_ends_on_the_requested_angle_not_on_a_step() {
    for sweep in [37.5_f32, -37.5] {
        let mut storage = Roomy::new();
        let mut list = storage.list();
        list.add_arc([0.0, 0.0], 100.0, 10.0, -90.0, sweep, COLOR)
            .unwrap();
        // ceil(37.5 / 360 * 64) = 7 segments, 8 pairs.
        assert_eq!(list.used().vertices, 16);
        assert_eq!(positions(list.vertices())[0], (0.0, -100.0));
        // The last pair has the bits of an arc that starts on the end angle.
        list.add_arc([0.0, 0.0], 100.0, 10.0, -90.0 + sweep, 1.0, COLOR)
            .unwrap();
        assert_eq!(list.vertices()[14..16], list.vertices()[16..18]);
    }
}

#[test]
fn a_start_many_turns_away_draws_as_its_reduction() {
    assert_eq!(1e6_f32 % 360.0, 280.0);
    let far = drawn(|l| l.add_arc([50.0; 2], 20.0, 5.0, 1e6, 90.0, COLOR));
    let near = drawn(|l| l.add_arc([50.0; 2], 20.0, 5.0, 280.0, 90.0, COLOR));
    assert_eq!(far.vertices, near.vertices);

    // Where a segment's offset is below the spacing of the numbers around the start.
    let far = drawn(|l| l.add_arc([50.0; 2], 20.0, 5.0, 1e20, 90.0, COLOR));
    let mut storage = Roomy::new();
    let reduced = (f64::from(1e20_f32) % 360.0) as f32;
    storage
        .list()
        .add_arc([50.0; 2], 20.0, 5.0, reduced, 90.0, COLOR)
        .unwrap();
    assert_eq!(far.vertices, storage.vertices);
    assert_ne!(far.vertices[0], far.vertices[32]);
}

#[test]
fn a_ring_closes_on_its_first_pair_and_a_full_thickness_is_a_disc() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_ring([32.0, 32.0], 16.0, 4.0, COLOR).unwrap();
    assert_eq!(list.indices()[378..], [126, 0, 1, 126, 1, 127]);

    list.clear();
    list.add_ring([32.0, 32.0], 16.0, 16.0, COLOR).unwrap();
    let inner = list.vertices().iter().skip(1).step_by(2);
    assert!(inner.into_iter().all(|v| (v.x, v.y) == (32.0, 32.0)));
}

#[test]
fn impossible_lines_and_arcs_are_refused() {
    const NAN: f32 = f32::NAN;
    const INF: f32 = f32::INFINITY;
    const C: [f32; 2] = [10.0, 10.0];
    let refused: [Add; 24] = [
        |l| l.add_line([5.0, 5.0], [5.0, 5.0], 2.0, COLOR),
        |l| l.add_line([0.0, 0.0], [5.0, 5.0], 0.0, COLOR),
        |l| l.add_line([0.0, 0.0], [5.0, 5.0], -1.0, COLOR),
        |l| l.add_line([0.0, 0.0], [5.0, 5.0], NAN, COLOR),
        |l| l.add_line([0.0, 0.0], [5.0, 5.0], INF, COLOR),
        |l| l.add_line([NAN, 0.0], [5.0, 5.0], 1.0, COLOR),
        |l| l.add_line([0.0, 0.0], [INF, 5.0], 1.0, COLOR),
        // Float's spacing there is 8 px: two edges in f64, one in f32.
        |l| l.add_line([0.0, 1e8], [50.0, 1e8], 1.0, COLOR),
        // Corners outside f32.
        |l| l.add_line([-3e38, 3e38], [3e38, 3e38], 3e38, COLOR),
        |l| l.add_arc(C, 0.0, 0.0, 0.0, 90.0, COLOR),
        |l| l.add_arc(C, 10.0, 0.0, 0.0, 90.0, COLOR),
        |l| l.add_arc(C, 10.0, 11.0, 0.0, 90.0, COLOR),
        |l| l.add_arc(C, 10.0, 2.0, 0.0, 0.0, COLOR),
        |l| l.add_arc(C, 10.0, 2.0, 0.0, -0.0, COLOR),
        |l| l.add_arc(C, 10.0, 2.0, 0.0, 360.5, COLOR),
        |l| l.add_arc(C, 10.0, 2.0, 0.0, -361.0, COLOR),
        |l| l.add_arc(C, 10.0, 2.0, NAN, 90.0, COLOR),
        |l| l.add_arc(C, 10.0, 2.0, 0.0, INF, COLOR),
        |l| l.add_arc([NAN, 0.0], 10.0, 2.0, 0.0, 90.0, COLOR),
        |l| l.add_arc(C, INF, 2.0, 0.0, 90.0, COLOR),
        |l| l.add_arc(C, 10.0, NAN, 0.0, 90.0, COLOR),
        // Vertices outside f32.
        |l| l.add_arc([3e38, 0.0], 3e38, 1e38, 0.0, 90.0, COLOR),
        |l| l.add_ring(C, -4.0, 2.0, COLOR),
        // A disc smaller than float's spacing at its centre collapses to a point.
        |l| l.add_ring([1e8, 1e8], 1.0, 1.0, COLOR),
    ];
    for (case, add) in refused.iter().enumerate() {
        let mut storage = Roomy::new();
        let mut list = storage.list();
        assert_eq!(add(&mut list), Err(DrawError::DegenerateShape), "{case}");
        assert_eq!(list.used(), PrimitiveCost::default());
        assert_eq!(storage.vertices, Roomy::new().vertices);
        assert_eq!(storage.indices, Roomy::new().indices);
    }
}

#[test]
fn a_line_or_arc_one_element_short_is_refused() {
    assert_one_short::<4, 6>(|l| l.add_line([0.0, 0.0], [9.0, 0.0], 1.0, COLOR));
    assert_one_short::<130, 384>(|l| l.add_arc([50.0; 2], 20.0, 5.0, 0.0, 359.0, COLOR));
    assert_one_short::<128, 384>(|l| l.add_ring([50.0; 2], 20.0, 5.0, COLOR));
}

/// TrustSC's own pin for the line, arc and ring, on the terms of [`vertex_bytes_are_the_pinned_ones`].
#[test]
fn line_and_arc_vertex_bytes_are_the_pinned_ones() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_line([1.25, 7.5], [93.0, 41.75], 2.5, COLOR)
        .unwrap();
    list.add_arc([61.5, 40.25], 37.0, 6.5, -137.3, 271.9, COLOR)
        .unwrap();
    list.add_ring([100.0, 100.0], 81.0, 3.0, COLOR).unwrap();
    list.add_arc([-12.5, 900.75], 384.0, 0.5, 1e6, -123.4, COLOR)
        .unwrap();
    let all: Vec<u8> = list.vertices().iter().flat_map(bytes).collect();
    assert_eq!(
        sha256_hex(&all),
        "84f3e599f366c8756c4826769e180b64bc55a8b151bd22e8ab986209bb7e7fbe"
    );
}
