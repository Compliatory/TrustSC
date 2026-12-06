//! The input path (ADR-027) must not touch the heap after construction: the two bounded queues,
//! the coordinate mapping, press resolution, the latch and the resolver, refusals included.

use trustsc::{
    ButtonSpec, CompiledNode, CompiledNodeKind, CompiledScreenPackage, CriticalButtonSpec,
    FocusKind, FrameEvents, InputEvent, InputQueue, InputResolver, KeyCode, KeyKind, LayoutKind,
    LayoutSpec, PointerKind, PressError, PressLatch, Rect, Resolution, SurfaceMapping, SystemEvent,
    TextFields, TextInputSpec, WidgetEvent, resolve_press,
};

mod support;
use support::allocations_during;

/// More text inputs than the default queue capacity.
const INPUTS: usize = 80;
const ROW: i32 = 10;

fn node(id: &'static str, row: usize, kind: CompiledNodeKind) -> CompiledNode {
    CompiledNode {
        id,
        bounds: Rect {
            x: 0,
            y: row as i32 * ROW,
            width: 100,
            height: ROW as u32,
        },
        kind,
    }
}

/// `INPUTS` text inputs, then a button, a critical button and an untraced critical button.
fn screen() -> &'static CompiledScreenPackage {
    let mut nodes: Vec<CompiledNode> = (0..INPUTS)
        .map(|row| {
            let name: &'static str = format!("field-{row}").leak();
            let spec = TextInputSpec {
                source: name,
                max_length: 4,
                glyph_set_id: "SET",
                color_token: "Theme.Colors.Title",
                requirement_id: None,
            };
            node(name, row, CompiledNodeKind::TextInput(spec))
        })
        .collect();
    nodes.push(node(
        "button",
        INPUTS,
        CompiledNodeKind::Button(ButtonSpec {
            text_key: "KEY",
            color_token: "Theme.Colors.PrimaryAction",
            source: "BUTTON",
            requirement_id: None,
        }),
    ));
    for (row, id, requirement_id) in [(1, "halt", "REQ-1"), (2, "untraced", "")] {
        nodes.push(node(
            id,
            INPUTS + row,
            CompiledNodeKind::CriticalButton(CriticalButtonSpec {
                text_key: "KEY",
                color_token: "Theme.Colors.PrimaryAction",
                requirement_id,
                on_press: SystemEvent::TriggerHalt,
            }),
        ));
    }
    Box::leak(Box::new(CompiledScreenPackage {
        screen_id: "InputPath",
        layout: LayoutSpec {
            kind: LayoutKind::Vertical,
            spacing: 0,
            padding: 0,
        },
        nodes: nodes.leak(),
        golden_references: &[],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    }))
}

struct Fields;

impl TextFields for Fields {
    fn content_len(&self, _source: &str) -> u16 {
        1
    }

    fn accepts(&self, _node_id: &str, character: char) -> bool {
        character.is_ascii_digit()
    }
}

#[test]
fn the_counter_moves_when_something_allocates() {
    // Without this the other checks could not fail.
    assert!(allocations_during(|| std::hint::black_box(Box::new(0_u64))).0 > 0);
}

#[test]
fn frame_events_allocate_nothing_up_to_and_beyond_capacity() {
    let mut events = FrameEvents::with_capacity(4);
    // A clone keeps the whole capacity, even when taken empty.
    let mut clone = events.clone();
    let mut saturating = FrameEvents::with_dropped_events(1, u32::MAX - 2);
    let event = WidgetEvent::ButtonPressed { source: "BUTTON" };

    let (allocations, ()) = allocations_during(|| {
        for queue in [&mut events, &mut clone] {
            for _ in 0..2 {
                for index in 0..10 {
                    assert_eq!(queue.push(event), index < 4);
                }
                assert_eq!(queue.drain().count(), 4);
            }
            assert_eq!(queue.dropped_events(), 12);
        }
        for _ in 0..8 {
            saturating.push(event);
        }
        assert_eq!(saturating.dropped_events(), u32::MAX);
    });
    assert_eq!(allocations, 0);
}

#[test]
fn the_input_queue_allocates_nothing_up_to_and_beyond_capacity() {
    let mut queue = InputQueue::with_capacity(4);
    let mut clone = queue.clone();
    let mut saturating = InputQueue::with_dropped_events(1, u32::MAX - 2);
    let moved = InputEvent::Pointer {
        kind: PointerKind::Move,
        x: 1,
        y: 1,
    };
    let leave = InputEvent::Focus {
        kind: FocusKind::Leave,
        node: None,
    };

    let (allocations, ()) = allocations_during(|| {
        for queue in [&mut queue, &mut clone] {
            // Consecutive moves merge into one.
            assert!(queue.push(moved) && queue.push(moved));
            assert_eq!(queue.len(), 1);
            for index in 0..8 {
                assert_eq!(queue.push(InputEvent::Text('1')), index < 3);
            }
            assert!(!queue.push(leave));
            assert!(queue.overflowed());
        }
        for _ in 0..8 {
            saturating.push(leave);
        }
        assert_eq!(saturating.dropped_events(), u32::MAX);
    });
    assert_eq!(allocations, 0);
}

#[test]
fn mapping_hit_testing_and_the_latch_allocate_nothing() {
    let screen = screen();
    let row = |row: usize| row as i32 * ROW;

    let (allocations, ()) = allocations_during(|| {
        let mapping = SurfaceMapping::create((3840, 2160), (1920, 1080))
            .unwrap()
            .with_origin(2, 2);
        assert_eq!(mapping.normalize(12, 22), Ok((5, 10)));
        assert!(mapping.normalize(i64::MAX, 0).is_err());
        assert!(SurfaceMapping::create((0, 0), (1920, 1080)).is_err());

        assert!(resolve_press(screen, 0, 0).unwrap().is_some());
        assert!(resolve_press(screen, 0, row(INPUTS)).unwrap().is_some());
        assert!(resolve_press(screen, 0, row(INPUTS + 1)).unwrap().is_some());
        assert_eq!(
            resolve_press(screen, 0, row(INPUTS + 2)),
            Err(PressError::UntracedCriticalControl)
        );
        assert_eq!(resolve_press(screen, -1, -1), Ok(None));

        let mut latch = PressLatch::new();
        latch.arm("button");
        assert!(latch.release("button"));
        latch.arm("button");
        latch.cancel();
        assert!(!latch.release("button"));
        latch.arm("button");
        assert!(!latch.release("halt"));
        latch.arm("");
        assert_eq!(latch.armed(), None);
    });
    assert_eq!(allocations, 0);
}

/// Every kind of platform event, plus an edit in every field in one batch.
fn drive(resolver: &mut InputResolver, queue: &mut InputQueue, screen: &'static CompiledScreenPackage) {
    let key = |code| InputEvent::Key {
        kind: KeyKind::Down,
        code,
        repeat: false,
        modified: false,
    };
    let pointer = |kind, row: usize| InputEvent::Pointer {
        kind,
        x: 0,
        y: row as i32 * ROW,
    };
    let mut activations = 0;
    let mut refusals = 0;
    let mut typed = 0;
    let mut emit = |resolution| match resolution {
        Resolution::Widget(WidgetEvent::ButtonPressed { .. } | WidgetEvent::CriticalAction(_)) => {
            activations += 1;
        }
        Resolution::Widget(WidgetEvent::CharTyped { .. }) => typed += 1,
        Resolution::Widget(_) => {}
        Resolution::Refused { .. } => refusals += 1,
    };

    for _ in 0..INPUTS {
        queue.push(key(KeyCode::FocusNext));
        queue.push(InputEvent::Text('1'));
        queue.push(InputEvent::Text('x'));
    }
    resolver.resolve(queue, screen, &Fields, &mut emit);
    resolver.resync(&Fields);

    for code in [
        KeyCode::CaretLeft,
        KeyCode::CaretRight,
        KeyCode::CaretHome,
        KeyCode::CaretEnd,
        KeyCode::DeleteBack,
        KeyCode::DeleteForward,
        KeyCode::Commit,
        KeyCode::FocusPrev,
        KeyCode::Cancel,
    ] {
        queue.push(key(code));
    }
    // Keyboard operation: from nothing, back through the untraced control (refused), the halt
    // and the button, each activated by Enter.
    let enter = |kind| InputEvent::Key {
        kind,
        code: KeyCode::Commit,
        repeat: false,
        modified: false,
    };
    queue.push(enter(KeyKind::Up));
    for _ in 0..3 {
        queue.push(key(KeyCode::FocusPrev));
        queue.push(enter(KeyKind::Down));
        queue.push(enter(KeyKind::Up));
    }
    for row in [INPUTS, INPUTS + 1, INPUTS + 2] {
        queue.push(pointer(PointerKind::Down, row));
        queue.push(pointer(PointerKind::Up, row));
    }
    queue.push(pointer(PointerKind::Down, 0));
    queue.push(pointer(PointerKind::Move, 1));
    queue.push(pointer(PointerKind::Cancel, 0));
    for kind in [FocusKind::Enter, FocusKind::Leave] {
        queue.push(InputEvent::Focus {
            kind,
            node: Some("field-3"),
        });
    }
    queue.push(pointer(PointerKind::Down, INPUTS));
    resolver.resolve(queue, screen, &Fields, &mut emit);
    assert_eq!(resolver.pressed_node(screen), Some("button"));

    // An overflowed batch that lost the surface focus.
    while queue.push(pointer(PointerKind::Up, INPUTS)) {}
    queue.push(InputEvent::Focus {
        kind: FocusKind::Leave,
        node: None,
    });
    resolver.resolve(queue, screen, &Fields, &mut emit);
    assert_eq!(resolver.pressed_node(screen), None);

    assert_eq!((activations, refusals, typed), (4, 3, INPUTS));
}

#[test]
fn the_resolver_allocates_nothing_even_with_more_fields_than_the_default_capacity() {
    let screen = screen();
    let mut resolver = InputResolver::new(screen);
    let mut clone = resolver.clone();
    let mut queue = InputQueue::with_capacity(3 * INPUTS);
    let mut other = queue.clone();

    assert_eq!(allocations_during(|| drive(&mut resolver, &mut queue, screen)).0, 0);
    assert_eq!(allocations_during(|| drive(&mut clone, &mut other, screen)).0, 0);
}
