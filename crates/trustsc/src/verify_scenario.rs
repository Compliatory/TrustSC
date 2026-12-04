//! The scenario plane (ADR-016 §4): authored TOML behavior scripts, compiled by `trustsc-build`
//! into `&'static` data — the ADR-008 doctrine applied to interaction scripts, the same way
//! `.medui` compiles to a `CompiledScreenPackage`. The types here are deliberately
//! const-constructible (every field is `&'static str`/numeric/a `&'static` slice) so a generated
//! module can declare a `ScenarioScript` as a plain static, no allocation, no runtime parsing.
//!
//! [`replay_scenario`] and its traced form [`run_scenario`] are the GPU-free half of the story: they replay a script's steps through the
//! *application's own* `with_input`/`with_realtime` closures (ADR-015's `FrameEvents` →
//! `FrameInputs` plane), asserting the echoed state and recording an event → expected → observed
//! trace for every step. `Capture` steps carry no assertion here — they are a named checkpoint
//! wave W6's offscreen renderer hooks into via `on_capture`; this runner only guarantees the
//! capture happens against the same settled state a real redraw would see.

use crate::input::{AppDirective, FrameEvents, WidgetEvent};
use crate::realtime::FrameInputs;

/// The wall-clock date/time a scenario pins for `Clock` nodes. Carried through to the trace for
/// wave W6's offscreen capture path; the GPU-free runner never reads it (there is no `Clock`
/// node to render without a screen).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScenarioClock {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
}

/// One scripted step. `Event` queues an ADR-015 `WidgetEvent` for the next settled frame;
/// `Advance` forces `frames` additional input+realtime settles right away (e.g. to fill a
/// sliding-window classifier's buffer one sample per tick — ADR-017/018's ML-driven examples need
/// this to reach a real depth-of-anesthesia state deterministically);
/// `ExpectText`/`ExpectStatus`/`ExpectNumber` assert against `FrameInputs`; `Capture` names a
/// checkpoint for the offscreen renderer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioStep {
    Event(WidgetEvent),
    Advance { frames: u32 },
    ExpectText { source: &'static str, value: &'static str },
    ExpectStatus { source: &'static str, value: u8 },
    ExpectNumber { source: &'static str, value: i64 },
    Capture { label: &'static str },
}

/// A compiled behavior script: authored TOML in, static data out (mirrors `CompiledScreenPackage`
/// for the `.medui` DSL). `requirement_ids` ties the scenario to the requirements it demonstrates,
/// for the evidence trace join wave W6/§5 builds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScenarioScript {
    pub id: &'static str,
    pub requirement_ids: &'static [&'static str],
    pub clock: ScenarioClock,
    pub steps: &'static [ScenarioStep],
}

impl ScenarioScript {
    /// The authoring mistakes that make a replay worthless as evidence, one message each: an
    /// expectation before the first `Advance`, and a capture name used twice. A capture never
    /// reached and a dropped event are failures of the replay itself.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut advanced = false;
        let mut captures: Vec<&str> = Vec::new();
        for (index, step) in self.steps.iter().enumerate() {
            match *step {
                ScenarioStep::Advance { .. } => advanced = true,
                ScenarioStep::ExpectText { .. }
                | ScenarioStep::ExpectStatus { .. }
                | ScenarioStep::ExpectNumber { .. }
                    if !advanced =>
                {
                    problems.push(format!(
                        "scenario {}: step {index} expects before the first advance",
                        self.id
                    ));
                }
                ScenarioStep::Capture { label } => {
                    if captures.contains(&label) {
                        problems.push(format!(
                            "scenario {}: step {index} uses capture name {label} twice",
                            self.id
                        ));
                    }
                    captures.push(label);
                }
                _ => {}
            }
        }
        problems
    }

    /// The bytes that identify this script in committed evidence: one line per field and step, in
    /// script order. Strings are written as escaped literals, so no value can look like a line.
    pub fn canonical_text(&self) -> String {
        let clock = self.clock;
        let mut text = format!(
            "scenario {:?}\nclock {:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z\n",
            self.id,
            clock.year,
            clock.month,
            clock.day,
            clock.hours,
            clock.minutes,
            clock.seconds
        );
        for requirement in self.requirement_ids {
            text.push_str(&format!("requirement {requirement:?}\n"));
        }
        for step in self.steps {
            let line = match *step {
                ScenarioStep::Event(event) => match event {
                    WidgetEvent::ButtonPressed { source } => format!("button_pressed {source:?}"),
                    WidgetEvent::CriticalAction(trace) => format!(
                        "critical_action {:?} {:?} {:?} {}",
                        trace.node_id, trace.requirement, trace.event, trace.sequence
                    ),
                    WidgetEvent::CharTyped { source, character } => {
                        format!("char_typed {source:?} {character:?}")
                    }
                    WidgetEvent::Backspace { source } => format!("backspace {source:?}"),
                    WidgetEvent::Delete { source } => format!("delete {source:?}"),
                    WidgetEvent::CaretMoved { source, position } => {
                        format!("caret_moved {source:?} {position}")
                    }
                    WidgetEvent::TextCommitted { source } => format!("text_committed {source:?}"),
                    WidgetEvent::FocusChanged { source } => {
                        format!("focus_changed {:?}", source.unwrap_or(""))
                    }
                },
                ScenarioStep::Advance { frames } => format!("advance {frames}"),
                ScenarioStep::ExpectText { source, value } => {
                    format!("expect_text {source:?} {value:?}")
                }
                ScenarioStep::ExpectStatus { source, value } => {
                    format!("expect_status {source:?} {value}")
                }
                ScenarioStep::ExpectNumber { source, value } => {
                    format!("expect_number {source:?} {value}")
                }
                ScenarioStep::Capture { label } => format!("capture {label:?}"),
            };
            text.push_str(&line);
            text.push('\n');
        }
        text
    }
}

/// One step's evidence: what was scripted, what was expected (if anything), what was actually
/// observed, and whether the step passed. `Capture` steps always pass — there is nothing to
/// assert. `Event` steps pass unless the bounded `FrameEvents` queue was full and silently
/// dropped them (ADR-015); either way every step lands in the trace, so the full
/// event → expected → observed sequence is reconstructable from `ScenarioTrace::steps` alone.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StepTrace {
    pub index: usize,
    pub description: String,
    pub expected: Option<String>,
    pub observed: Option<String>,
    pub passed: bool,
}

/// The full replay trace of one scenario. `passed` is the conjunction of every step's `passed`;
/// a failed expectation never stops the replay, so a single run surfaces every divergence rather
/// than just the first one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioTrace {
    pub scenario_id: &'static str,
    pub steps: Vec<StepTrace>,
    pub passed: bool,
    /// Labels of `Capture` steps, in script order — wave W6's offscreen harness walks this to
    /// know which named frames to render, without re-deriving it from `steps`.
    pub capture_labels: Vec<&'static str>,
    /// The input closure returned [`AppDirective::RequestStop`]. As in the windowed loop, that
    /// update completes and no other runs: a later step that needs one fails.
    pub stop_requested: bool,
}

/// What replaying one step produced. It borrows from the [`FrameInputs`] and owns no heap storage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepOutcome<'a> {
    /// An `Event` step; `false` when the bounded queue dropped it.
    Queued(bool),
    /// An `Advance` step ran `ran` frames, which is `complete` unless a stop cut it short.
    Advanced { ran: u32, complete: bool },
    Text { observed: Option<&'a str>, passed: bool },
    Status { observed: Option<u8>, passed: bool },
    Number { observed: Option<i64>, passed: bool },
    /// A `Capture` step reached its settled state.
    Captured,
    /// The step needed an update after a stop request, so it was not replayed.
    Stopped,
}

impl StepOutcome<'_> {
    pub fn passed(&self) -> bool {
        match *self {
            Self::Queued(passed)
            | Self::Text { passed, .. }
            | Self::Status { passed, .. }
            | Self::Number { passed, .. } => passed,
            Self::Advanced { complete, .. } => complete,
            Self::Captured => true,
            Self::Stopped => false,
        }
    }
}

/// The verdict of [`replay_scenario`]; see the same fields of [`ScenarioTrace`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplaySummary {
    pub passed: bool,
    pub stop_requested: bool,
}

/// The governed half of scenario replay: it runs `script` through the application's closures and
/// hands each step's outcome to `on_step`, with the settled [`FrameInputs`]. It allocates nothing
/// itself, so a replay allocates only what the closures and `on_step` do.
///
/// It mirrors the presentation adapter's per-frame order (see `adapters/trustsc-vulkan-winit`'s
/// `RedrawRequested` handler): the input closure drains `FrameEvents` and echoes state first,
/// then the realtime closure runs — there is no second, diverging "test" ordering.
///
/// **Frame-batching semantics.** An `Event` step only enqueues into `events`; it never runs a
/// frame by itself. Consecutive `Event` steps therefore batch: `Event, Event, ExpectText` drains
/// both queued events in a single frame immediately before the assertion, exactly like a burst of
/// real keystrokes settling before the next redraw. A frame runs exactly once, lazily, the moment
/// an `Expect*`/`Capture` step needs settled state that hasn't been produced yet; once that frame
/// has run, further `Expect*`/`Capture` steps in a row read the *same* settled state without
/// re-invoking `realtime_closure` again, until another `Event` step queues new work. A frame also
/// runs before the very first expectation/capture even if no `Event` preceded it, so a scenario
/// can assert the screen's initial state.
///
/// **`Advance` is the one exception to laziness.** Unlike every other step, `Advance { frames }`
/// runs `frames` input+realtime settles immediately, unconditionally — it exists specifically to
/// drive time-dependent realtime state (a deterministic simulator's tick counter, a sliding
/// window filling up one sample per frame) forward by an exact count, which a scenario cannot
/// express through `Event`/`Expect*` alone since those only ever settle *one* frame.
///
/// **Stop requests.** Once the input closure returns [`AppDirective::RequestStop`], the update it
/// ran in completes (so later `Expect*`/`Capture` steps may still read it) and no further update
/// runs. A later step needing one — an `Event` or an `Advance` — fails, and so does every check
/// after it.
pub fn replay_scenario(
    script: &ScenarioScript,
    events: &mut FrameEvents,
    frame_inputs: &mut FrameInputs,
    input_closure: &mut dyn FnMut(&mut FrameEvents, &mut FrameInputs) -> AppDirective,
    realtime_closure: &mut dyn FnMut(&mut FrameInputs),
    mut on_step: impl FnMut(usize, &ScenarioStep, StepOutcome<'_>, &FrameInputs),
) -> ReplaySummary {
    let mut passed = true;
    // A frame must settle before the very first expectation/capture even when no `Event` step
    // precedes it (asserting the screen's initial state), so this starts true.
    let mut needs_frame = true;
    let mut stop_requested = false;

    for (index, step) in script.steps.iter().enumerate() {
        // A step that would need an update after the stop request cannot be replayed.
        let needs_update = match step {
            ScenarioStep::Event(_) => true,
            ScenarioStep::Advance { frames } => *frames > 0,
            _ => needs_frame,
        };
        if stop_requested && needs_update {
            passed = false;
            // What follows a refused step would read a state the script did not ask for.
            needs_frame = true;
            on_step(index, step, StepOutcome::Stopped, frame_inputs);
            continue;
        }
        // Settles the pending frame before a check or a capture.
        if matches!(
            step,
            ScenarioStep::ExpectText { .. }
                | ScenarioStep::ExpectStatus { .. }
                | ScenarioStep::ExpectNumber { .. }
                | ScenarioStep::Capture { .. }
        ) {
            stop_requested |= settle_frame(
                &mut needs_frame,
                events,
                frame_inputs,
                input_closure,
                realtime_closure,
            );
        }
        let outcome = match *step {
            ScenarioStep::Event(event) => {
                // FrameEvents is a bounded queue (ADR-015): a dropped event must fail the step
                // rather than let the scenario "pass" while silently never delivering the
                // scripted input.
                needs_frame = true;
                StepOutcome::Queued(events.push(event))
            }
            ScenarioStep::Advance { frames } => {
                // Reuses settle_frame (rather than duplicating its input-then-realtime call
                // order) by forcing needs_frame = true before every iteration, so Advance can't
                // silently drift from the normal Expect*/Capture settling semantics if that order
                // ever changes.
                let mut ran = 0;
                while ran < frames && !stop_requested {
                    needs_frame = true;
                    stop_requested |= settle_frame(
                        &mut needs_frame,
                        events,
                        frame_inputs,
                        input_closure,
                        realtime_closure,
                    );
                    ran += 1;
                }
                let complete = ran == frames;
                // The state after a cut-short advance is not the scripted one: refuse its checks.
                needs_frame |= !complete;
                StepOutcome::Advanced { ran, complete }
            }
            ScenarioStep::ExpectText { source, value } => {
                let observed = frame_inputs.text(source);
                StepOutcome::Text {
                    observed,
                    passed: observed == Some(value),
                }
            }
            ScenarioStep::ExpectStatus { source, value } => {
                let observed = frame_inputs.status_index(source);
                StepOutcome::Status {
                    observed,
                    passed: observed == Some(value),
                }
            }
            ScenarioStep::ExpectNumber { source, value } => {
                let observed = frame_inputs.number(source);
                StepOutcome::Number {
                    observed,
                    passed: observed == Some(value),
                }
            }
            ScenarioStep::Capture { .. } => StepOutcome::Captured,
        };
        passed &= outcome.passed();
        on_step(index, step, outcome, frame_inputs);
    }

    ReplaySummary {
        passed,
        stop_requested,
    }
}

/// [`replay_scenario`] with a host-side trace and no GPU or offscreen rendering. The trace is
/// allocated: this is evidence tooling, not part of the input path.
///
/// `capture` steps carry no pass/fail of their own; `on_capture` is invoked with the step's label
/// and the settled `FrameInputs` so a caller (a test, or wave W6's offscreen renderer) can inspect
/// or render at that point.
pub fn run_scenario(
    script: &ScenarioScript,
    events: &mut FrameEvents,
    frame_inputs: &mut FrameInputs,
    input_closure: &mut dyn FnMut(&mut FrameEvents, &mut FrameInputs) -> AppDirective,
    realtime_closure: &mut dyn FnMut(&mut FrameInputs),
    mut on_capture: impl FnMut(&str, &FrameInputs),
) -> ScenarioTrace {
    let mut steps = Vec::with_capacity(script.steps.len());
    let mut capture_labels = Vec::new();
    let summary = replay_scenario(
        script,
        events,
        frame_inputs,
        input_closure,
        realtime_closure,
        |index, step, outcome, frame_inputs| {
            if let (ScenarioStep::Capture { label }, StepOutcome::Captured) = (*step, outcome) {
                on_capture(label, frame_inputs);
                capture_labels.push(label);
            }
            steps.push(step_trace(index, step, outcome));
        },
    );

    ScenarioTrace {
        scenario_id: script.id,
        steps,
        passed: summary.passed,
        capture_labels,
        stop_requested: summary.stop_requested,
    }
}

/// The host-side record of one outcome.
fn step_trace(index: usize, step: &ScenarioStep, outcome: StepOutcome<'_>) -> StepTrace {
    let description = match (*step, outcome) {
        (_, StepOutcome::Stopped) => format!("{step:?}"),
        (ScenarioStep::Event(event), _) => format!("event {event:?}"),
        (ScenarioStep::Advance { frames }, _) => format!("advance frames={frames}"),
        (ScenarioStep::ExpectText { source, .. }, _) => format!("expect_text source={source}"),
        (ScenarioStep::ExpectStatus { source, .. }, _) => format!("expect_status source={source}"),
        (ScenarioStep::ExpectNumber { source, .. }, _) => format!("expect_number source={source}"),
        (ScenarioStep::Capture { label }, _) => format!("capture {label}"),
    };
    let expected = match (*step, outcome) {
        (_, StepOutcome::Stopped) => None,
        (ScenarioStep::ExpectText { value, .. }, _) => Some(value.to_string()),
        (ScenarioStep::ExpectStatus { value, .. }, _) => Some(value.to_string()),
        (ScenarioStep::ExpectNumber { value, .. }, _) => Some(value.to_string()),
        _ => None,
    };
    let observed = match outcome {
        StepOutcome::Queued(false) => Some("dropped: FrameEvents queue is full".to_string()),
        StepOutcome::Advanced {
            ran,
            complete: false,
        } => Some(format!("{STOPPED} after {ran} frames")),
        StepOutcome::Text { observed, .. } => observed.map(str::to_string),
        StepOutcome::Status { observed, .. } => observed.map(|value| value.to_string()),
        StepOutcome::Number { observed, .. } => observed.map(|value| value.to_string()),
        StepOutcome::Stopped => Some(STOPPED.to_string()),
        StepOutcome::Queued(true) | StepOutcome::Advanced { .. } | StepOutcome::Captured => None,
    };
    StepTrace {
        index,
        description,
        expected,
        observed,
        passed: outcome.passed(),
    }
}

const STOPPED: &str = "not replayed: the application requested a stop";

/// Runs exactly one frame (input closure, then realtime closure — ADR-015 order) when
/// `*needs_frame` is set, then clears the flag. A no-op when the current state is already
/// settled, which is what lets consecutive `Expect*`/`Capture` steps share one frame's output.
/// Returns `true` when that frame asked for a stop.
fn settle_frame(
    needs_frame: &mut bool,
    events: &mut FrameEvents,
    frame_inputs: &mut FrameInputs,
    input_closure: &mut dyn FnMut(&mut FrameEvents, &mut FrameInputs) -> AppDirective,
    realtime_closure: &mut dyn FnMut(&mut FrameInputs),
) -> bool {
    if !*needs_frame {
        return false;
    }
    let directive = input_closure(events, frame_inputs);
    realtime_closure(frame_inputs);
    *needs_frame = false;
    directive == AppDirective::RequestStop
}

#[cfg(test)]
mod tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/test-support/approved.rs"));
    use super::*;
    use crate::realtime::ScreenBindings;
    use crate::{
        ButtonSpec, CompiledNode, CompiledNodeKind, CompiledScreenPackage, LayoutKind, LayoutSpec,
        FieldBounds, Rect, StatusIndicatorSpec, TextInputModel, TextInputSpec, default_display_text_packages,
        default_standard_text_package,
    };

    const TEST_SCREEN: CompiledScreenPackage = CompiledScreenPackage {
        screen_id: "ScenarioRunnerTest",
        layout: LayoutSpec {
            kind: LayoutKind::Vertical,
            spacing: 8,
            padding: 16,
        },
        nodes: &[
            CompiledNode {
                id: "patient-id-input",
                bounds: Rect { x: 16, y: 16, width: 512, height: 48 },
                kind: CompiledNodeKind::TextInput(TextInputSpec {
                    source: "PATIENT_ID",
                    max_length: 16,
                    glyph_set_id: "SET-ASCII-TEXT",
                    color_token: "Theme.Colors.Title",
                    requirement_id: None,
                }),
            },
            CompiledNode {
                id: "ack-button",
                bounds: Rect { x: 16, y: 80, width: 240, height: 64 },
                kind: CompiledNodeKind::Button(ButtonSpec {
                    text_key: "STR-NS-ACK",
                    color_token: "Theme.Colors.PrimaryAction",
                    source: "ACK_BUTTON",
                    requirement_id: None,
                }),
            },
            CompiledNode {
                id: "system-status",
                bounds: Rect { x: 16, y: 160, width: 200, height: 48 },
                kind: CompiledNodeKind::StatusIndicator(StatusIndicatorSpec {
                    requirement_id: "REQ-TEST-001",
                    source: "MONITOR_STATUS",
                    state_text_keys: &["STR-NS-NOMINAL", "STR-NS-ALERT"],
                    color_tokens: &["Theme.Colors.A", "Theme.Colors.B"],
                }),
            },
        ],
        golden_references: &[],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    };

    fn bindings() -> ScreenBindings {
        ScreenBindings::from_screen(
            approved(&TEST_SCREEN),
            default_standard_text_package().expect("standard package"),
            default_display_text_packages().expect("display packages"),
            &[],
            "en-US",
        )
        .expect("bindings resolve")
    }

    #[test]
    fn consecutive_events_batch_into_one_frame_and_later_checks_reuse_it() {
        let bindings = bindings();
        let mut frame_inputs = FrameInputs::from_bindings(&bindings).expect("frame inputs");
        let mut events = FrameEvents::new();

        let package = default_standard_text_package().expect("standard package");
        let field_bounds = FieldBounds::resolve(&package, "SET-ASCII-TEXT").expect("glyph set");
        let mut patient_id = TextInputModel::new("PATIENT_ID", 16, field_bounds);
        let realtime_calls = std::rc::Rc::new(std::cell::Cell::new(0u32));
        let realtime_calls_for_closure = std::rc::Rc::clone(&realtime_calls);

        let mut input = move |events: &mut FrameEvents, frame: &mut FrameInputs| {
            for event in events.drain() {
                patient_id.apply(&event).expect("scripted edit");
            }
            frame.set_text("PATIENT_ID", patient_id.as_str()).expect("PATIENT_ID wiring");
            AppDirective::Continue
        };
        let mut realtime = move |frame: &mut FrameInputs| {
            realtime_calls_for_closure.set(realtime_calls_for_closure.get() + 1);
            frame.set_status("MONITOR_STATUS", 0).expect("MONITOR_STATUS wiring");
        };

        let script = ScenarioScript {
            id: "batching-test",
            requirement_ids: &[],
            clock: ScenarioClock { year: 2026, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 },
            steps: &[
                ScenarioStep::Event(WidgetEvent::CharTyped { source: "PATIENT_ID", character: 'A' }),
                ScenarioStep::Event(WidgetEvent::CharTyped { source: "PATIENT_ID", character: 'B' }),
                ScenarioStep::ExpectText { source: "PATIENT_ID", value: "AB" },
                ScenarioStep::ExpectStatus { source: "MONITOR_STATUS", value: 0 },
                ScenarioStep::Capture { label: "after-typing" },
            ],
        };

        let mut captured = Vec::new();
        let trace = run_scenario(
            &script,
            &mut events,
            &mut frame_inputs,
            &mut input,
            &mut realtime,
            |label, _frame_inputs| captured.push(label.to_string()),
        );

        assert!(trace.passed, "{trace:#?}");
        assert_eq!(trace.steps.len(), 5);
        assert_eq!(trace.capture_labels, vec!["after-typing"]);
        assert_eq!(captured, vec!["after-typing".to_string()]);
        // Two queued CharTyped events settle in one frame; the ExpectStatus and Capture steps
        // that follow read the same settled state without ticking realtime again.
        assert_eq!(realtime_calls.get(), 1);
    }

    #[test]
    fn a_failed_expectation_fails_the_trace_but_replay_continues() {
        let bindings = bindings();
        let mut frame_inputs = FrameInputs::from_bindings(&bindings).expect("frame inputs");
        let mut events = FrameEvents::new();

        let mut input = |events: &mut FrameEvents, frame: &mut FrameInputs| {
            for event in events.drain() {
                if let WidgetEvent::CharTyped { source, character } = event {
                    let mut current = frame.text(source).unwrap_or("").to_string();
                    current.push(character);
                    frame.set_text(source, &current).expect("PATIENT_ID wiring");
                }
            }
            AppDirective::Continue
        };
        let mut realtime = |frame: &mut FrameInputs| {
            frame.set_status("MONITOR_STATUS", 1).expect("MONITOR_STATUS wiring");
        };

        let script = ScenarioScript {
            id: "failure-test",
            requirement_ids: &[],
            clock: ScenarioClock { year: 2026, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 },
            steps: &[
                ScenarioStep::Event(WidgetEvent::CharTyped { source: "PATIENT_ID", character: 'A' }),
                // Wrong on purpose: the model above only ever appends, so this never holds.
                ScenarioStep::ExpectText { source: "PATIENT_ID", value: "WRONG" },
                ScenarioStep::ExpectStatus { source: "MONITOR_STATUS", value: 1 },
            ],
        };

        let trace = run_scenario(
            &script,
            &mut events,
            &mut frame_inputs,
            &mut input,
            &mut realtime,
            |_label, _frame_inputs| {},
        );

        assert!(!trace.passed);
        assert_eq!(trace.steps.len(), 3);
        assert!(!trace.steps[1].passed);
        assert_eq!(trace.steps[1].observed.as_deref(), Some("A"));
        assert_eq!(trace.steps[1].expected.as_deref(), Some("WRONG"));
        // Replay continues past the failed expectation, and the still-true one still passes.
        assert!(trace.steps[2].passed);
    }

    #[test]
    fn advance_runs_exactly_n_settles_immediately() {
        let bindings = bindings();
        let mut frame_inputs = FrameInputs::from_bindings(&bindings).expect("frame inputs");
        let mut events = FrameEvents::new();

        let realtime_calls = std::rc::Rc::new(std::cell::Cell::new(0u32));
        let realtime_calls_for_closure = std::rc::Rc::clone(&realtime_calls);

        let mut input = |_events: &mut FrameEvents, _frame: &mut FrameInputs| AppDirective::Continue;
        let mut realtime = move |frame: &mut FrameInputs| {
            let tick = realtime_calls_for_closure.get() + 1;
            realtime_calls_for_closure.set(tick);
            // Only the 5th (final) settle should flip status to ALERT — proves each Advance
            // iteration genuinely re-invokes the realtime closure rather than settling once.
            frame
                .set_status("MONITOR_STATUS", if tick >= 5 { 1 } else { 0 })
                .expect("MONITOR_STATUS wiring");
        };

        let script = ScenarioScript {
            id: "advance-test",
            requirement_ids: &[],
            clock: ScenarioClock { year: 2026, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 },
            steps: &[
                ScenarioStep::Advance { frames: 5 },
                ScenarioStep::ExpectStatus { source: "MONITOR_STATUS", value: 1 },
            ],
        };

        let trace = run_scenario(
            &script,
            &mut events,
            &mut frame_inputs,
            &mut input,
            &mut realtime,
            |_label, _frame_inputs| {},
        );

        // Five explicit settles from Advance, then the ExpectStatus step must not trigger a
        // sixth (state is already settled).
        assert_eq!(realtime_calls.get(), 5, "{trace:#?}");
        assert_eq!(trace.steps[0].description, "advance frames=5");
        assert!(trace.steps[0].passed);
    }

    const fn script(steps: &'static [ScenarioStep]) -> ScenarioScript {
        ScenarioScript {
            id: "s",
            requirement_ids: &[],
            clock: ScenarioClock { year: 2026, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 },
            steps,
        }
    }

    const EXPECT: ScenarioStep = ScenarioStep::ExpectStatus { source: "A", value: 0 };
    const ADVANCE: ScenarioStep = ScenarioStep::Advance { frames: 1 };

    #[test]
    fn an_expectation_before_the_first_advance_is_a_problem() {
        let early = script(&[ScenarioStep::Capture { label: "a" }, EXPECT, ADVANCE, EXPECT]);
        assert_eq!(early.problems(), ["scenario s: step 1 expects before the first advance"]);
        assert!(script(&[ADVANCE, EXPECT]).problems().is_empty());
    }

    #[test]
    fn a_capture_name_used_twice_is_a_problem() {
        let twice = script(&[
            ScenarioStep::Capture { label: "a" },
            ScenarioStep::Capture { label: "b" },
            ScenarioStep::Capture { label: "a" },
        ]);
        assert_eq!(twice.problems(), ["scenario s: step 2 uses capture name a twice"]);
    }

    #[test]
    fn the_canonical_text_changes_with_the_script() {
        let full = script(&[ADVANCE, EXPECT]).canonical_text();
        assert_eq!(
            full,
            "scenario \"s\"\nclock 2026-01-01T00:00:00Z\nadvance 1\nexpect_status \"A\" 0\n"
        );
        assert_ne!(full, script(&[ADVANCE]).canonical_text());
    }

    #[test]
    fn a_dropped_event_fails_its_step_instead_of_silently_passing() {
        let bindings = bindings();
        let mut frame_inputs = FrameInputs::from_bindings(&bindings).expect("frame inputs");
        // Capacity 1: the second queued event has nowhere to go before the frame settles.
        let mut events = FrameEvents::with_capacity(1);

        // Neither closure runs: with no Expect*/Capture step in the script, settle_frame is
        // never called, so both Event steps push directly into the still-full queue.
        let mut input = |_events: &mut FrameEvents, _frame: &mut FrameInputs| AppDirective::Continue;
        let mut realtime = |_frame: &mut FrameInputs| {};

        let script = ScenarioScript {
            id: "overflow-test",
            requirement_ids: &[],
            clock: ScenarioClock { year: 2026, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 },
            steps: &[
                ScenarioStep::Event(WidgetEvent::CharTyped { source: "PATIENT_ID", character: 'A' }),
                ScenarioStep::Event(WidgetEvent::CharTyped { source: "PATIENT_ID", character: 'B' }),
            ],
        };

        let trace = run_scenario(
            &script,
            &mut events,
            &mut frame_inputs,
            &mut input,
            &mut realtime,
            |_label, _frame_inputs| {},
        );

        assert!(!trace.passed, "a dropped event must fail the scenario, not pass silently");
        assert!(trace.steps[0].passed, "the first event fit in the queue and should pass");
        assert!(!trace.steps[1].passed, "the second event was dropped and must fail");
        assert_eq!(
            trace.steps[1].observed.as_deref(),
            Some("dropped: FrameEvents queue is full")
        );
    }

    #[test]
    fn a_stop_that_cuts_an_advance_short_refuses_the_checks_after_it() {
        const SCRIPT: ScenarioScript = ScenarioScript {
            id: "cut-short",
            requirement_ids: &[],
            clock: ScenarioClock { year: 2026, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 },
            steps: &[
                ScenarioStep::Advance { frames: 3 },
                ScenarioStep::ExpectStatus { source: "MONITOR_STATUS", value: 0 },
                ScenarioStep::Capture { label: "partial" },
            ],
        };
        let bindings = bindings();
        let mut frame_inputs = FrameInputs::from_bindings(&bindings).expect("frame inputs");
        let trace = run_scenario(
            &SCRIPT,
            &mut FrameEvents::new(),
            &mut frame_inputs,
            &mut |_, _| AppDirective::RequestStop,
            &mut |_| {},
            |_, _| panic!("nothing to capture"),
        );
        assert!(trace.steps.iter().all(|step| !step.passed));
        assert!(trace.capture_labels.is_empty());
    }

    #[test]
    fn a_halt_stops_the_replay_only_when_the_application_asks() {
        use crate::input::ActionTrace;
        const HALT: ScenarioStep = ScenarioStep::Event(WidgetEvent::CriticalAction(ActionTrace {
            node_id: "halt",
            requirement: "REQ-TEST-001",
            event: crate::SystemEvent::TriggerHalt,
            sequence: 1,
        }));
        const SCRIPT: ScenarioScript = ScenarioScript {
            id: "halt",
            requirement_ids: &[],
            clock: ScenarioClock { year: 2026, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 },
            steps: &[
                HALT,
                ScenarioStep::Capture { label: "halted" },
                ScenarioStep::Advance { frames: 2 },
                ScenarioStep::Capture { label: "after" },
            ],
        };
        let bindings = bindings();
        for (answer, updates) in [(AppDirective::Continue, 3), (AppDirective::RequestStop, 1)] {
            let mut frame_inputs = FrameInputs::from_bindings(&bindings).expect("frame inputs");
            let mut ran = 0;
            let mut input = |events: &mut FrameEvents, _frame: &mut FrameInputs| {
                let halted = events
                    .drain()
                    .any(|event| matches!(event, WidgetEvent::CriticalAction(_)));
                if halted { answer } else { AppDirective::Continue }
            };
            let trace = run_scenario(
                &SCRIPT,
                &mut FrameEvents::new(),
                &mut frame_inputs,
                &mut input,
                &mut |_| ran += 1,
                |_, _| {},
            );
            let stops = answer == AppDirective::RequestStop;
            assert_eq!(ran, updates);
            assert_eq!(trace.stop_requested, stops);
            assert_eq!(trace.passed, !stops);
            // The update the stop was asked in still settles and can be captured.
            assert!(trace.steps[1].passed);
            if stops {
                assert_eq!(trace.capture_labels, ["halted"]);
                assert!(!trace.steps[2].passed && !trace.steps[3].passed);
            }
        }
    }
}
