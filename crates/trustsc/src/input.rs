//! Bounded outbound event plane (ADR-015): the mirror image of
//! [`crate::realtime::FrameInputs`]. Where `FrameInputs` carries application data one way *into*
//! the frame, [`FrameEvents`] carries operator interaction one way *out* of it — by data, not by
//! callback. The adapter fills the queue from hit-tested platform events; the application drains
//! it exactly once per frame and applies what it drained to its own state (for text entry,
//! typically through [`TextInputModel`]), then echoes the result back through
//! `FrameInputs::set_text`. The renderer stores nothing.
//!
//! Everything is sized at construction: the queue never reallocates, and on overflow the newest
//! event is dropped and counted — a visible, auditable fact, never a silent one.

use trustsc_ui::SystemEvent;

/// Default [`FrameEvents`] capacity: comfortably above what one frame of human interaction can
/// produce, small enough that the queue stays cache-resident.
pub const DEFAULT_FRAME_EVENT_CAPACITY: usize = 64;

/// The largest term, each way, of a physical-to-authored ratio (ADR-027 §3).
pub const MAX_COORDINATE_SCALE: u32 = 4096;

/// Why a physical coordinate has no authored position. Both are refusals: nothing is clamped,
/// wrapped or approximated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoordinateError {
    /// A ratio term outside `1..=MAX_COORDINATE_SCALE`, an empty extent, or a ratio that differs
    /// between the axes.
    MalformedScale,
    /// The authored coordinate does not fit in `i32`.
    CoordinateOutOfRange,
}

impl core::fmt::Display for CoordinateError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::MalformedScale => "malformed coordinate scale",
            Self::CoordinateOutOfRange => "coordinate out of range",
        })
    }
}

impl std::error::Error for CoordinateError {}

fn check_scale(term: u32) -> Result<i64, CoordinateError> {
    if (1..=MAX_COORDINATE_SCALE).contains(&term) {
        Ok(i64::from(term))
    } else {
        Err(CoordinateError::MalformedScale)
    }
}

/// `floor((physical - origin) * numerator / denominator)`, rounding toward negative infinity.
/// `denominator` is positive.
fn normalize_axis(
    physical: i64,
    origin: i32,
    numerator: i64,
    denominator: i64,
) -> Result<i32, CoordinateError> {
    // An intermediate that leaves `i64` is far beyond `i32` after division by at most 4096.
    let scaled = physical
        .checked_sub(i64::from(origin))
        .and_then(|offset| offset.checked_mul(numerator))
        .ok_or(CoordinateError::CoordinateOutOfRange)?;
    let quotient = scaled / denominator;
    // Integer division truncates toward zero: step down once for an inexact negative value.
    let floored = if scaled % denominator != 0 && scaled < 0 {
        quotient - 1
    } else {
        quotient
    };
    i32::try_from(floored).map_err(|_| CoordinateError::CoordinateOutOfRange)
}

/// Maps a physical pixel to authored coordinates, once (ADR-027 §3).
///
/// `numerator / denominator` is authored pixels per physical pixel; `origin` is the physical
/// pixel of the authored origin and is subtracted **before** scaling.
pub fn normalize_surface_point(
    phys_x: i64,
    phys_y: i64,
    numerator: u32,
    denominator: u32,
    origin_x: i32,
    origin_y: i32,
) -> Result<(i32, i32), CoordinateError> {
    let numerator = check_scale(numerator)?;
    let denominator = check_scale(denominator)?;
    Ok((
        normalize_axis(phys_x, origin_x, numerator, denominator)?,
        normalize_axis(phys_y, origin_y, numerator, denominator)?,
    ))
}

/// The physical-to-authored transform for one surface geometry: one ratio for both axes. An
/// adapter rebuilds it whenever the framebuffer size or scale factor changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SurfaceMapping {
    numerator: u32,
    denominator: u32,
    origin_x: i32,
    origin_y: i32,
}

impl SurfaceMapping {
    /// The mapping for an authored surface drawn over the whole framebuffer. The ratio
    /// `authored / framebuffer` of the width is reduced by its greatest common divisor, and the
    /// height must carry the identical ratio.
    pub fn create(framebuffer: (u32, u32), authored: (u32, u32)) -> Result<Self, CoordinateError> {
        if framebuffer.0 == 0 || framebuffer.1 == 0 || authored.0 == 0 || authored.1 == 0 {
            return Err(CoordinateError::MalformedScale);
        }
        let (mut a, mut b) = (authored.0, framebuffer.0);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let numerator = authored.0 / a;
        let denominator = framebuffer.0 / a;
        check_scale(numerator)?;
        check_scale(denominator)?;
        if u64::from(authored.1) * u64::from(denominator)
            != u64::from(framebuffer.1) * u64::from(numerator)
        {
            return Err(CoordinateError::MalformedScale);
        }
        Ok(Self {
            numerator,
            denominator,
            origin_x: 0,
            origin_y: 0,
        })
    }

    /// The same ratio with the authored origin at the given physical pixel.
    pub fn with_origin(self, origin_x: i32, origin_y: i32) -> Self {
        Self {
            origin_x,
            origin_y,
            ..self
        }
    }

    /// Maps one physical pixel; see [`normalize_surface_point`].
    pub fn normalize(&self, phys_x: i64, phys_y: i64) -> Result<(i32, i32), CoordinateError> {
        normalize_surface_point(
            phys_x,
            phys_y,
            self.numerator,
            self.denominator,
            self.origin_x,
            self.origin_y,
        )
    }
}

/// One operator interaction, delivered to the application by `source` key (the same keying
/// discipline as `FrameInputs`). `CaretMoved` carries the *target* caret position; consumers
/// clamp it to their buffer length, so `Home`/`End` need no dedicated variants (position `0` /
/// `u16::MAX`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WidgetEvent {
    /// A `Button` was pressed and released inside its bounds.
    ButtonPressed { source: &'static str },
    /// A `CriticalButton` was pressed. `TriggerHalt` is dispatched by the framework itself
    /// (audited orderly shutdown); the application only ever observes `NoOp` here.
    CriticalButtonPressed {
        node_id: &'static str,
        action: SystemEvent,
    },
    /// A printable character was typed into the focused `TextInput`.
    CharTyped {
        source: &'static str,
        character: char,
    },
    /// Backspace in the focused `TextInput`: remove the character before the caret.
    Backspace { source: &'static str },
    /// Delete in the focused `TextInput`: remove the character at the caret.
    Delete { source: &'static str },
    /// The caret of the focused `TextInput` should move to `position` (clamped by the consumer).
    CaretMoved { source: &'static str, position: u16 },
    /// Entry in the focused `TextInput` was committed (Enter).
    TextCommitted { source: &'static str },
    /// Focus moved to `source`, or cleared (`None`).
    FocusChanged { source: Option<&'static str> },
}

/// The bounded event queue. Capacity is allocated once at construction and never grows; pushing
/// into a full queue drops the incoming event and increments a saturating counter that the
/// diagnostics surface, so a dropped burst is evidence rather than a mystery.
#[derive(Clone, Debug)]
pub struct FrameEvents {
    events: Vec<WidgetEvent>,
    capacity: usize,
    dropped: u32,
}

impl FrameEvents {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_FRAME_EVENT_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            events: Vec::with_capacity(capacity),
            capacity,
            dropped: 0,
        }
    }

    /// Queues `event`, or drops it (returning `false` and counting the drop) when the queue is
    /// full. Drop-newest is deliberate: under a burst, the interactions already accepted keep
    /// their order and meaning.
    pub fn push(&mut self, event: WidgetEvent) -> bool {
        if self.events.len() == self.capacity {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        self.events.push(event);
        true
    }

    /// Drains every queued event in arrival order. Called by the application closure once per
    /// frame; the drop counter is *not* reset — it accumulates for the diagnostics.
    pub fn drain(&mut self) -> std::vec::Drain<'_, WidgetEvent> {
        self.events.drain(..)
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Total events dropped to overflow since construction (saturating).
    pub fn dropped_events(&self) -> u32 {
        self.dropped
    }
}

impl Default for FrameEvents {
    fn default() -> Self {
        Self::new()
    }
}

/// Bounded editing model for one `TextInput` source: the application-owned buffer of the
/// controlled component (ADR-015). Full caret editing from the first version — insert-at-caret,
/// backspace, delete, and absolute caret moves (arrows/Home/End arrive as [`WidgetEvent::CaretMoved`]).
/// The buffer is reserved at construction and never reallocates; `max_length` is enforced here
/// and re-enforced (with the charset) at the `FrameInputs::set_text` boundary.
#[derive(Clone, Debug)]
pub struct TextInputModel {
    source: &'static str,
    buffer: String,
    /// Caret as a character index, `0..=len`.
    caret: usize,
    max_length: usize,
}

impl TextInputModel {
    pub fn new(source: &'static str, max_length: u16) -> Self {
        let max_length = usize::from(max_length);
        Self {
            source,
            // Reserved for the worst UTF-8 case so insertions never reallocate.
            buffer: String::with_capacity(max_length * 4),
            caret: 0,
            max_length,
        }
    }

    pub fn source(&self) -> &'static str {
        self.source
    }

    pub fn as_str(&self) -> &str {
        &self.buffer
    }

    /// Caret position as a character index.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Current length in characters.
    pub fn len(&self) -> usize {
        self.buffer.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn max_length(&self) -> usize {
        self.max_length
    }

    /// Applies one drained event. Events for other sources and non-editing events are ignored.
    /// Returns `true` when the model's state (buffer or caret) changed.
    pub fn apply(&mut self, event: &WidgetEvent) -> bool {
        match *event {
            WidgetEvent::CharTyped { source, character } if source == self.source => {
                if self.len() >= self.max_length {
                    return false;
                }
                let at = self.byte_index(self.caret);
                self.buffer.insert(at, character);
                self.caret += 1;
                true
            }
            WidgetEvent::Backspace { source } if source == self.source => {
                if self.caret == 0 {
                    return false;
                }
                let at = self.byte_index(self.caret - 1);
                self.buffer.remove(at);
                self.caret -= 1;
                true
            }
            WidgetEvent::Delete { source } if source == self.source => {
                if self.caret >= self.len() {
                    return false;
                }
                let at = self.byte_index(self.caret);
                self.buffer.remove(at);
                true
            }
            WidgetEvent::CaretMoved { source, position } if source == self.source => {
                let clamped = usize::from(position).min(self.len());
                if clamped == self.caret {
                    return false;
                }
                self.caret = clamped;
                true
            }
            _ => false,
        }
    }

    fn byte_index(&self, char_index: usize) -> usize {
        self.buffer
            .char_indices()
            .nth(char_index)
            .map(|(index, _)| index)
            .unwrap_or(self.buffer.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inputs and expected outputs copied from `conformance/profiles/<name>.json` of the pinned
    /// MedUI contract (rule I01). The vectors state the scale as device pixels per authored pixel,
    /// so `scaleNumerator` is our denominator and `scaleDenominator` our numerator. No interaction
    /// profile is claimed.
    #[test]
    fn reproduces_the_shared_normalize_vectors() {
        // normalize-fraction.json
        assert_eq!(normalize_surface_point(3, 3, 1, 2, 0, 0), Ok((1, 1)));
        // normalize-negative-floor.json
        assert_eq!(normalize_surface_point(-1, -1, 1, 2, 0, 0), Ok((-1, -1)));
        // normalize-negative-nonunit.json
        assert_eq!(normalize_surface_point(-3, -5, 1, 2, 0, 0), Ok((-2, -3)));
        // normalize-origin.json: scale 3/2, origin subtracted before scaling.
        assert_eq!(normalize_surface_point(13, 13, 2, 3, 10, 10), Ok((2, 2)));
        // normalize-invalid-scalenumerator.json: scaleNumerator 0, scaleDenominator 1.
        assert_eq!(
            normalize_surface_point(3, 3, 1, 0, 0, 0),
            Err(CoordinateError::MalformedScale)
        );
        // normalize-invalid-scaledenominator.json: scaleNumerator 2, scaleDenominator -1. A
        // negative term cannot be expressed in `u32`; its bit pattern is refused too.
        assert!(u32::try_from(-1_i32).is_err());
        assert_eq!(
            normalize_surface_point(3, 3, (-1_i32) as u32, 2, 0, 0),
            Err(CoordinateError::MalformedScale)
        );
    }

    #[test]
    fn floors_toward_negative_infinity_at_the_sign_boundary() {
        // -1, -0.5 and 0 authored pixels.
        assert_eq!(normalize_surface_point(-1, 0, 1, 1, 0, 0), Ok((-1, 0)));
        assert_eq!(normalize_surface_point(-1, 1, 1, 2, 0, 0), Ok((-1, 0)));
        assert_eq!(normalize_surface_point(-2, -3, 1, 2, 0, 0), Ok((-1, -2)));
    }

    #[test]
    fn scale_terms_outside_the_bounds_are_refused() {
        for term in [0, MAX_COORDINATE_SCALE + 1] {
            for (numerator, denominator) in [(term, 1), (1, term)] {
                assert_eq!(
                    normalize_surface_point(1, 1, numerator, denominator, 0, 0),
                    Err(CoordinateError::MalformedScale)
                );
            }
        }
        assert_eq!(
            normalize_surface_point(2, 1, MAX_COORDINATE_SCALE, MAX_COORDINATE_SCALE, 0, 0),
            Ok((2, 1))
        );
    }

    #[test]
    fn a_result_outside_i32_is_refused_never_wrapped() {
        let max = i64::from(i32::MAX);
        let min = i64::from(i32::MIN);
        assert_eq!(
            normalize_surface_point(max, min, 1, 1, 0, 0),
            Ok((i32::MAX, i32::MIN))
        );
        for (x, y, numerator, origin) in [
            (max + 1, 0, 1, 0),
            (0, min - 1, 1, 0),
            (max, 0, 2, 0),
            (max, 0, 1, -1),
            (i64::MAX, 0, 1, -1),
            (i64::MIN, 0, MAX_COORDINATE_SCALE, 0),
        ] {
            assert_eq!(
                normalize_surface_point(x, y, numerator, 1, origin, 0),
                Err(CoordinateError::CoordinateOutOfRange)
            );
        }
    }

    #[test]
    fn surface_mapping_requires_one_reduced_ratio_for_both_axes() {
        let authored = (1920, 1080);
        // 1x, 2x, 1.5x and a window clamped to half size.
        for (framebuffer, expected) in [
            ((1920, 1080), (1919, 1079)),
            ((3840, 2160), (959, 539)),
            ((2880, 1620), (1279, 719)),
            ((960, 540), (3838, 2158)),
        ] {
            let mapping = SurfaceMapping::create(framebuffer, authored).unwrap();
            assert_eq!(mapping.normalize(1919, 1079), Ok(expected));
        }
        assert_eq!(
            SurfaceMapping::create(authored, authored)
                .unwrap()
                .with_origin(10, 20)
                .normalize(9, 20),
            Ok((-1, 0))
        );
        for (framebuffer, authored) in [
            ((1920, 1000), authored),       // differs between the axes
            ((1920, 1081), authored),       // off by one pixel
            ((0, 1080), authored),          // minimised
            ((1920, 0), authored),
            (authored, (0, 1080)),
            (authored, (1920, 0)),
            ((4097, 4097), (1, 1)),         // reduced term above the bound
            ((1, 1), (4097, 4097)),
        ] {
            assert_eq!(
                SurfaceMapping::create(framebuffer, authored),
                Err(CoordinateError::MalformedScale),
                "{framebuffer:?} {authored:?}"
            );
        }
        assert!(SurfaceMapping::create((4096, 4096), (1, 1)).is_ok());
    }

    #[test]
    fn frame_events_drop_newest_on_overflow_and_count_saturating() {
        let mut events = FrameEvents::with_capacity(2);
        assert!(events.push(WidgetEvent::ButtonPressed { source: "A" }));
        assert!(events.push(WidgetEvent::ButtonPressed { source: "B" }));
        assert!(!events.push(WidgetEvent::ButtonPressed { source: "C" }));
        assert_eq!(events.len(), 2);
        assert_eq!(events.dropped_events(), 1);

        // The accepted events keep arrival order; the overflow victim is the newest.
        let drained: Vec<_> = events.drain().collect();
        assert_eq!(
            drained,
            vec![
                WidgetEvent::ButtonPressed { source: "A" },
                WidgetEvent::ButtonPressed { source: "B" },
            ]
        );

        // Draining frees capacity but never resets the audit counter.
        assert!(events.is_empty());
        assert_eq!(events.dropped_events(), 1);
        assert!(events.push(WidgetEvent::TextCommitted { source: "A" }));
    }

    #[test]
    fn text_input_model_edits_at_the_caret_within_bounds() {
        let mut model = TextInputModel::new("PATIENT_ID", 4);

        for character in ['A', 'B', 'D'] {
            assert!(model.apply(&WidgetEvent::CharTyped { source: "PATIENT_ID", character }));
        }
        assert_eq!(model.as_str(), "ABD");
        assert_eq!(model.caret(), 3);

        // Move the caret back and insert: caret editing, not append-only.
        assert!(model.apply(&WidgetEvent::CaretMoved { source: "PATIENT_ID", position: 2 }));
        assert!(model.apply(&WidgetEvent::CharTyped { source: "PATIENT_ID", character: 'C' }));
        assert_eq!(model.as_str(), "ABCD");
        assert_eq!(model.caret(), 3);

        // The buffer is full: further insertions are refused.
        assert!(!model.apply(&WidgetEvent::CharTyped { source: "PATIENT_ID", character: 'E' }));
        assert_eq!(model.as_str(), "ABCD");

        // Delete removes at the caret, backspace before it.
        assert!(model.apply(&WidgetEvent::Delete { source: "PATIENT_ID" }));
        assert_eq!(model.as_str(), "ABC");
        assert!(model.apply(&WidgetEvent::Backspace { source: "PATIENT_ID" }));
        assert_eq!(model.as_str(), "AB");
        assert_eq!(model.caret(), 2);

        // Home / End arrive as absolute positions, clamped to the buffer length.
        assert!(model.apply(&WidgetEvent::CaretMoved { source: "PATIENT_ID", position: 0 }));
        assert_eq!(model.caret(), 0);
        assert!(!model.apply(&WidgetEvent::Backspace { source: "PATIENT_ID" }));
        assert!(model.apply(&WidgetEvent::CaretMoved {
            source: "PATIENT_ID",
            position: u16::MAX,
        }));
        assert_eq!(model.caret(), 2);
        assert!(!model.apply(&WidgetEvent::Delete { source: "PATIENT_ID" }));
    }

    #[test]
    fn text_input_model_ignores_other_sources_and_non_editing_events() {
        let mut model = TextInputModel::new("PATIENT_ID", 8);

        assert!(!model.apply(&WidgetEvent::CharTyped { source: "OTHER", character: 'X' }));
        assert!(!model.apply(&WidgetEvent::ButtonPressed { source: "PATIENT_ID" }));
        assert!(!model.apply(&WidgetEvent::TextCommitted { source: "PATIENT_ID" }));
        assert!(!model.apply(&WidgetEvent::FocusChanged { source: Some("PATIENT_ID") }));
        assert!(model.is_empty());
        assert_eq!(model.caret(), 0);
    }
}
