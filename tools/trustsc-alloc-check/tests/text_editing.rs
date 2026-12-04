//! Text editing (ADR-027 §6) must not touch the heap after construction, refusals included.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use trustsc::{
    EditOp, EditRefusal, FieldBounds, FocusKind, KeyCode, ScalarSet, TextInputModel, WidgetEvent,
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

/// Fills the field with four-byte scalars (the worst case) and runs every operation and refusal.
fn edit(model: &mut TextInputModel) {
    model.focus(FocusKind::Enter);
    for _ in 0..model.max_length() {
        model.apply_edit(EditOp::InsertScalar('\u{1f600}')).unwrap();
    }
    assert_eq!(
        model.apply_edit(EditOp::InsertScalar('\u{1f600}')),
        Err(EditRefusal::FieldAtCapacity)
    );
    model.apply_edit(EditOp::MoveCaret(1)).unwrap();
    model.apply_edit(EditOp::DeleteForward).unwrap();
    model.apply_edit(EditOp::DeleteBack).unwrap();
    assert_eq!(
        model.apply_edit(EditOp::InsertScalar('z')),
        Err(EditRefusal::ScalarNotInFont)
    );
    model.apply_edit(EditOp::InsertScalar('a')).unwrap();
    model.handle_key(KeyCode::CaretEnd).unwrap();
    for event in [
        WidgetEvent::FocusChanged { source: None },
        WidgetEvent::CharTyped {
            source: "name",
            character: 'a',
        },
        WidgetEvent::CaretMoved {
            source: "name",
            position: u16::MAX,
        },
        WidgetEvent::Backspace { source: "name" },
        WidgetEvent::Delete { source: "name" },
    ] {
        model.apply(&event).unwrap();
    }
}

#[test]
fn editing_allocates_nothing_after_construction() {
    let glyphs = ScalarSet::from_scalars(['a', '\u{1f600}']);
    let mut model = TextInputModel::new("name", 16, FieldBounds::new(glyphs.clone(), glyphs));
    // A clone reserves the full capacity too, whatever the content when it was taken.
    let mut clone = model.clone();

    assert_eq!(allocations_during(|| edit(&mut model)).0, 0);
    assert_eq!(allocations_during(|| edit(&mut clone)).0, 0);
}
