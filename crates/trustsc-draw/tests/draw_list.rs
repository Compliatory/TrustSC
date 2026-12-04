use trustsc_draw::{
    DrawCommand, DrawError, DrawList, DrawMode, PrimitiveCost, QUAD_COST, RectI, Vertex,
};

const RECT: RectI = RectI {
    x: 2,
    y: 3,
    w: 10,
    h: 20,
};
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 128];
const UV: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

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

type Roomy = Storage<64, 96, 16>;

type Add = fn(&mut DrawList<'_>) -> Result<(), DrawError>;

const QUADS: [Add; 3] = [
    |list| list.add_solid_rect(RECT, RED),
    |list| list.add_coverage_quad(RECT, UV, RED, 1),
    |list| list.add_sampled_quad(RECT, UV, 1),
];

#[test]
fn each_primitive_costs_exactly_its_declared_cost() {
    for add in QUADS {
        let mut storage = Roomy::new();
        let mut list = storage.list();
        add(&mut list).unwrap();
        assert_eq!(list.used(), QUAD_COST);
        assert_eq!(list.vertices().len(), 4);
        assert_eq!(list.indices(), [0, 1, 2, 0, 2, 3]);
        assert_eq!(list.commands().len(), 1);
    }
}

#[test]
fn vertices_are_the_corners_in_ring_order() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_coverage_quad(RECT, UV, BLUE, 7).unwrap();
    let corner = |x, y, u, v| Vertex {
        x,
        y,
        u,
        v,
        rgba: BLUE,
    };
    assert_eq!(
        list.vertices(),
        [
            corner(2.0, 3.0, 0.25, 0.5),
            corner(12.0, 3.0, 0.75, 0.5),
            corner(12.0, 23.0, 0.75, 1.0),
            corner(2.0, 23.0, 0.25, 1.0),
        ]
    );
    assert_eq!(
        list.commands(),
        [DrawCommand {
            mode: DrawMode::Coverage,
            first_index: 0,
            index_count: 6,
            clip: None,
            texture: 7,
            color: Some(BLUE),
        }]
    );
    list.clear();
    list.add_solid_rect(RECT, RED).unwrap();
    assert!(list.vertices().iter().all(|v| (v.u, v.v) == (0.0, 0.0)));
    assert_eq!(list.commands()[0].color, None);
}

#[test]
fn like_quads_share_a_command_and_a_change_of_state_opens_one() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    // Solid colour is per vertex, so it does not split the run.
    list.add_solid_rect(RECT, RED).unwrap();
    list.add_solid_rect(RECT, BLUE).unwrap();
    assert_eq!(list.commands().len(), 1);
    assert_eq!(list.commands()[0].index_count, 12);
    assert_eq!(&list.indices()[6..], [4, 5, 6, 4, 6, 7]);

    list.add_coverage_quad(RECT, UV, RED, 1).unwrap(); // mode
    list.add_coverage_quad(RECT, UV, RED, 1).unwrap(); // merged
    list.add_coverage_quad(RECT, UV, RED, 2).unwrap(); // texture
    list.add_coverage_quad(RECT, UV, BLUE, 2).unwrap(); // coverage colour
    list.add_sampled_quad(RECT, UV, 2).unwrap(); // mode
    list.add_sampled_quad(RECT, UV, 2).unwrap(); // merged
    list.add_sampled_quad(RECT, UV, 3).unwrap(); // texture
    list.add_solid_rect(RECT, RED).unwrap(); // back to solid: never reordered

    let runs: Vec<_> = list
        .commands()
        .iter()
        .map(|c| (c.mode, c.texture, c.first_index, c.index_count))
        .collect();
    assert_eq!(
        runs,
        [
            (DrawMode::Solid, 0, 0, 12),
            (DrawMode::Coverage, 1, 12, 12),
            (DrawMode::Coverage, 2, 24, 6),
            (DrawMode::Coverage, 2, 30, 6),
            (DrawMode::Sampled, 2, 36, 12),
            (DrawMode::Sampled, 3, 48, 6),
            (DrawMode::Solid, 0, 54, 6),
        ]
    );
}

/// Records one solid quad into storage of the given size, then expects `add` to be refused with
/// `error` and to leave the counts and every element of the storage as they were.
fn assert_refused<const V: usize, const I: usize, const C: usize>(add: Add, error: DrawError) {
    let mut expected = Storage::<V, I, C>::new();
    expected.list().add_solid_rect(RECT, RED).unwrap();

    let mut storage = Storage::<V, I, C>::new();
    let mut list = storage.list();
    list.add_solid_rect(RECT, RED).unwrap();
    let used = list.used();
    assert_eq!(add(&mut list), Err(error));
    assert_eq!(list.used(), used);
    assert_eq!(storage.vertices, expected.vertices);
    assert_eq!(storage.indices, expected.indices);
    assert_eq!(storage.commands, expected.commands);
}

#[test]
fn a_list_one_element_short_refuses_and_stays_unchanged() {
    for add in QUADS {
        assert_refused::<7, 12, 2>(add, DrawError::VertexBudgetExceeded);
        assert_refused::<8, 11, 2>(add, DrawError::IndexBudgetExceeded);
    }
    // A second solid quad would merge, so the command budget is tried with the other modes.
    for add in &QUADS[1..] {
        assert_refused::<8, 12, 1>(*add, DrawError::CommandBudgetExceeded);
    }
}

#[test]
fn a_merged_quad_needs_no_command_and_an_exact_fit_is_accepted() {
    let mut storage = Storage::<8, 12, 1>::new();
    let mut list = storage.list();
    list.add_solid_rect(RECT, RED).unwrap();
    list.add_solid_rect(RECT, RED).unwrap();
    assert_eq!(list.used().commands, 1);
}

#[test]
fn empty_storage_refuses_everything() {
    for add in QUADS {
        assert_eq!(
            add(&mut Storage::<0, 6, 1>::new().list()),
            Err(DrawError::VertexBudgetExceeded)
        );
        assert_eq!(
            add(&mut Storage::<4, 0, 1>::new().list()),
            Err(DrawError::IndexBudgetExceeded)
        );
        assert_eq!(
            add(&mut Storage::<4, 6, 0>::new().list()),
            Err(DrawError::CommandBudgetExceeded)
        );
    }
}

#[test]
fn degenerate_shapes_are_refused_and_record_nothing() {
    let rect = |x, y, w, h| RectI { x, y, w, h };
    let degenerate = [
        rect(0, 0, 0, 5),
        rect(0, 0, 5, 0),
        rect(0, 0, -1, 5),
        rect(0, 0, 5, -1),
        // f32 cannot separate the edges this far out.
        rect(1 << 30, 0, 1, 5),
        rect(0, i32::MIN, 5, 1),
    ];
    let mut storage = Roomy::new();
    let mut list = storage.list();
    for rect in degenerate {
        assert_eq!(
            list.add_solid_rect(rect, RED),
            Err(DrawError::DegenerateShape),
            "{rect:?}"
        );
    }
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            list.add_coverage_quad(RECT, [0.0, 0.0, bad, 1.0], RED, 0),
            Err(DrawError::DegenerateShape)
        );
        assert_eq!(
            list.add_sampled_quad(RECT, [bad, 0.0, 1.0, 1.0], 0),
            Err(DrawError::DegenerateShape)
        );
    }
    assert_eq!(list.used(), PrimitiveCost::default());
}

#[test]
fn extreme_coordinates_do_not_overflow() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    list.add_solid_rect(
        RectI {
            x: i32::MAX,
            y: i32::MIN,
            w: i32::MAX,
            h: i32::MAX,
        },
        RED,
    )
    .unwrap();
}

#[test]
fn costs_sum_without_wrapping() {
    let mut storage = Roomy::new();
    let mut list = storage.list();
    let mut total = PrimitiveCost::default();
    for add in QUADS {
        add(&mut list).unwrap();
        total = total + QUAD_COST;
    }
    assert_eq!(list.used(), total);
    assert_eq!(
        total,
        PrimitiveCost {
            vertices: 12,
            indices: 18,
            commands: 3
        }
    );
    let huge = PrimitiveCost {
        vertices: u32::MAX,
        indices: u32::MAX,
        commands: u32::MAX,
    };
    assert_eq!(huge + QUAD_COST, huge);
}

#[test]
fn clear_empties_the_list_for_the_next_frame() {
    let mut storage = Storage::<4, 6, 1>::new();
    let mut list = storage.list();
    list.add_solid_rect(RECT, RED).unwrap();
    list.clear();
    assert_eq!(list.used(), PrimitiveCost::default());
    assert!(list.vertices().is_empty() && list.indices().is_empty() && list.commands().is_empty());
    list.add_sampled_quad(RECT, UV, 4).unwrap();
    assert_eq!(list.commands()[0].first_index, 0);
}

#[test]
fn a_command_is_never_merged_across_the_end_of_a_run() {
    let mut vertices = [Vertex::default(); 16];
    let mut indices = [0; 24];
    let mut commands = [DrawCommand::default(); 4];
    let mut list = DrawList::new(&mut vertices, &mut indices, &mut commands);
    let rect = RectI { x: 0, y: 0, w: 4, h: 4 };
    let add = |list: &mut DrawList<'_>| list.add_solid_rect(rect, [1, 2, 3, 4]).unwrap();
    add(&mut list);
    add(&mut list);
    assert_eq!(list.commands().len(), 1);
    list.end_run();
    list.end_run();
    add(&mut list);
    add(&mut list);
    let runs = list
        .commands()
        .iter()
        .map(|command| (command.first_index, command.index_count))
        .collect::<Vec<_>>();
    assert_eq!(runs, [(0, 12), (12, 12)]);
    list.clear();
    add(&mut list);
    add(&mut list);
    assert_eq!(list.commands().len(), 1);
}
