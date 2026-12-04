//! Text editing (ADR-027 §6) must not touch the heap after construction, refusals included.

use trustsc::{
    EditOp, EditRefusal, FieldBounds, FocusKind, KeyCode, ScalarSet, TextInputModel, WidgetEvent,
};

mod support;
use support::allocations_during;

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
    assert_eq!(
        model.apply_edit(EditOp::InsertScalar('b')),
        Err(EditRefusal::ScalarNotPermitted)
    );
    assert_eq!(
        model.apply_edit(EditOp::MoveCaret(usize::MAX)),
        Err(EditRefusal::CaretOutOfRange)
    );
    model.apply_edit(EditOp::InsertScalar('a')).unwrap();
    for code in [
        KeyCode::CaretLeft,
        KeyCode::CaretRight,
        KeyCode::CaretHome,
        KeyCode::CaretEnd,
        KeyCode::DeleteBack,
        KeyCode::DeleteForward,
    ] {
        assert_eq!(model.handle_key(code), Ok(true));
    }
    for code in [
        KeyCode::Commit,
        KeyCode::Cancel,
        KeyCode::FocusNext,
        KeyCode::FocusPrev,
    ] {
        assert_eq!(model.handle_key(code), Ok(false));
    }
    assert_eq!(
        model.edit_would_be_accepted(EditOp::InsertScalar('z')),
        Err(EditRefusal::ScalarNotInFont)
    );
    // Unfocused: every operation is refused and no key is consumed.
    model.focus(FocusKind::Leave);
    assert_eq!(
        model.apply_edit(EditOp::DeleteBack),
        Err(EditRefusal::NotFocused)
    );
    assert_eq!(model.handle_key(KeyCode::DeleteBack), Ok(false));
    model.focus(FocusKind::Enter);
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
    // Addressed to an unfocused field, then refused: the focus it took is undone.
    model.focus(FocusKind::Leave);
    assert_eq!(
        model.apply(&WidgetEvent::CharTyped {
            source: "name",
            character: 'z',
        }),
        Err(EditRefusal::ScalarNotInFont)
    );
}

#[test]
fn editing_allocates_nothing_after_construction() {
    let glyphs = ScalarSet::from_scalars(['a', '\u{1f600}']);
    // The node's set is narrower than the font by 'b'.
    let font = ScalarSet::from_scalars(['a', 'b', '\u{1f600}']);
    let mut model = TextInputModel::new("name", 16, FieldBounds::new(font, glyphs));
    // A clone reserves the full capacity too, whatever the content when it was taken.
    let mut clone = model.clone();

    assert_eq!(allocations_during(|| edit(&mut model)).0, 0);
    assert_eq!(allocations_during(|| edit(&mut clone)).0, 0);
}
