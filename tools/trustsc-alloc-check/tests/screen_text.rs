//! `BoundedScreenTextLayout` must not touch the heap when it succeeds.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use trustsc::screen_text::{BoundedScreenTextLayout, ScreenTextLayout};
use trustsc::{
    ButtonSpec, CompiledNode, CompiledNodeKind, CompiledScreenPackage,
    DEFAULT_STANDARD_HELLO_WORLD_STRING_ID, LabelSpec, LayoutKind, LayoutSpec, Rect,
    default_standard_text_package,
};

thread_local! {
    // Per thread, so the test harness's own threads cannot disturb a measurement.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

// SAFETY: every method forwards its arguments unchanged to `System`; the only addition is a
// counter in const-initialized thread-local storage, which does not allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(pointer, layout, new_size) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn count() {
    // `try_with`: an allocation during thread teardown must not panic inside the allocator.
    let _ = ALLOCATIONS.try_with(|counter| counter.set(counter.get() + 1));
}

fn allocations_during<T>(work: impl FnOnce() -> T) -> (usize, T) {
    let before = ALLOCATIONS.with(Cell::get);
    let value = work();
    (ALLOCATIONS.with(Cell::get) - before, value)
}

// One top-left anchored node, one centered node and one node without text: every success path.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/trustsc/test-support/approved.rs"));

const SCREEN: CompiledScreenPackage = CompiledScreenPackage {
    screen_id: "AllocationCheck",
    layout: LayoutSpec {
        kind: LayoutKind::Vertical,
        spacing: 8,
        padding: 16,
    },
    nodes: &[
        CompiledNode {
            id: "label",
            bounds: Rect { x: 24, y: 40, width: 400, height: 80 },
            kind: CompiledNodeKind::Label(LabelSpec {
                text_key: DEFAULT_STANDARD_HELLO_WORLD_STRING_ID,
                color_token: "Theme.Colors.Title",
            }),
        },
        CompiledNode {
            id: "button",
            bounds: Rect { x: 24, y: 140, width: 400, height: 80 },
            kind: CompiledNodeKind::Button(ButtonSpec {
                requirement_id: None,
                text_key: DEFAULT_STANDARD_HELLO_WORLD_STRING_ID,
                color_token: "Theme.Colors.PrimaryAction",
                source: "BUTTON",
            }),
        },
        CompiledNode {
            id: "panel",
            bounds: Rect { x: 0, y: 0, width: 800, height: 20 },
            kind: CompiledNodeKind::Panel(trustsc::PanelSpec {
                color_token: "Theme.Colors.Neutral",
            }),
        },
    ],
    golden_references: &[],
    approved_text_packages: &[],
    approved_font_packages: &[],
    approved_image_packages: &[],
};

#[test]
fn bounded_screen_text_layout_does_not_allocate() {
    let screen = approved(&SCREEN);
    let package = default_standard_text_package().expect("standard package loads");

    let (allocations, layout) = allocations_during(|| {
        BoundedScreenTextLayout::<2, 64>::from_validated_package(screen, &package, "en-US")
    });
    let layout = layout.expect("bounded layout builds");

    assert_eq!(layout.runs().len(), 2);
    assert!(layout.runs().iter().all(|run| !run.commands.is_empty()));
    assert_eq!(allocations, 0);

    // Control: the counter does observe the allocating form.
    let owned = package.clone();
    let (allocations, reference) =
        allocations_during(|| ScreenTextLayout::from_screen(screen, owned, "en-US"));
    reference.expect("allocating layout builds");
    assert!(allocations > 0);
}
