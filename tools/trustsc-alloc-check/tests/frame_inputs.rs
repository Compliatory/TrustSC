//! The application-to-frame mailbox on the Class C monitor screen: writes, accepted (full rings
//! included) or refused, must not touch the heap after construction.

use trustsc::EditRefusal;
use trustsc::realtime::{FrameInputRefusal, FrameInputs, ScreenBindings};

mod support;
use support::allocations_during;

trustsc::include_medui_screen!();

fn frame_inputs() -> FrameInputs {
    let bindings = ScreenBindings::from_screen(
        medui_screen::screen(),
        trustsc::default_standard_text_package().expect("standard package"),
        trustsc::default_display_text_packages().expect("display packages"),
        &trustsc::default_image_packages().expect("image packages"),
        "en-US",
    )
    .expect("bindings resolve");
    FrameInputs::from_bindings(&bindings).expect("frame inputs")
}

#[test]
fn pushing_into_full_rings_and_echoing_values_allocates_nothing() {
    let mut original = frame_inputs();
    // Cloned while the text is empty: the capacity must come along.
    let mut clone = original.clone();
    let row = [0.5_f32; trustsc::realtime::DEFAULT_STREAM_BINS];

    let (allocations, ()) = allocations_during(|| {
        for frame in [&mut original, &mut clone] {
            for _ in 0..2 * trustsc::realtime::DEFAULT_STREAM_ROWS + 1 {
                frame.push_row("EEG_DSA", &row).unwrap();
            }
            for _ in 0..2 * trustsc::realtime::DEFAULT_TRACE_SAMPLES + 1 {
                frame.push_sample("EEG_TRACE", 0.25).unwrap();
            }
            frame.set_number("SEDATION_INDEX", 42).unwrap();
            frame.set_status("MONITOR_STATUS", 1).unwrap();
            for value in ["", "ABCDEFGHIJKLMNOP", "A"] {
                frame.set_text("PATIENT_ID", value).unwrap();
            }
            assert_eq!(frame.text("PATIENT_ID"), Some("A"));
            assert!(frame.stream("EEG_DSA").is_some() && frame.trace("EEG_TRACE").is_some());
        }
    });
    assert_eq!(allocations, 0);
}

/// One refusal per variant. The comparisons are inside the measurement, so building, returning
/// and dropping each refusal is counted.
#[test]
fn refused_values_allocate_nothing() {
    use FrameInputRefusal as Refusal;

    let mut frame = frame_inputs();
    frame.set_text("PATIENT_ID", "A").unwrap();

    let (allocations, ()) = allocations_during(|| {
        assert_eq!(frame.set_number("UNKNOWN", 1), Err(Refusal::UnknownNumericSource));
        assert_eq!(frame.set_status("UNKNOWN", 0), Err(Refusal::UnknownStatusSource));
        assert!(matches!(
            frame.set_status("MONITOR_STATUS", u8::MAX),
            Err(Refusal::StateOutOfRange { index: u8::MAX, .. })
        ));
        assert_eq!(frame.push_row("UNKNOWN", &[0.0]), Err(Refusal::UnknownStreamSource));
        assert!(matches!(
            frame.push_row("EEG_DSA", &[0.0]),
            Err(Refusal::RowWidth { length: 1, .. })
        ));
        assert_eq!(frame.push_sample("UNKNOWN", 0.0), Err(Refusal::UnknownTraceSource));
        assert_eq!(frame.set_text("UNKNOWN", "A"), Err(Refusal::UnknownTextSource));
        assert!(matches!(
            frame.set_text("PATIENT_ID", "ABCDEFGHIJKLMNOPQ"),
            Err(Refusal::TextTooLong { max_length: 16, length: 17, .. })
        ));
        assert!(matches!(
            frame.set_text("PATIENT_ID", "B\u{c9}"),
            Err(Refusal::TextScalar {
                scalar: '\u{c9}',
                refusal: EditRefusal::ScalarNotInFont,
                ..
            })
        ));
        assert_eq!(frame.text("PATIENT_ID"), Some("A"));
    });
    assert_eq!(allocations, 0);
}
