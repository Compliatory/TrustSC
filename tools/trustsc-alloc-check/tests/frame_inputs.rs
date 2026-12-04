//! The application-to-frame mailbox on the Class C monitor screen: accepted values, full rings
//! included, must not touch the heap after construction.

use trustsc::realtime::{FrameInputs, ScreenBindings};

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

#[test]
#[ignore = "a refusal builds its message on the heap: #148"]
fn refused_values_allocate_nothing() {
    let mut frame = frame_inputs();

    let (allocations, ()) = allocations_during(|| {
        assert!(frame.set_number("UNKNOWN", 1).is_err());
        assert!(frame.set_status("MONITOR_STATUS", u8::MAX).is_err());
        assert!(frame.push_row("EEG_DSA", &[0.0]).is_err());
        assert!(frame.push_sample("UNKNOWN", 0.0).is_err());
        assert!(frame.set_text("PATIENT_ID", "ABCDEFGHIJKLMNOPQ").is_err());
    });
    assert_eq!(allocations, 0);
}
