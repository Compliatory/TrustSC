//! Replays every compiled scenario (ADR-016 §4) against the same screen bindings and the same
//! `AppLogic` closures the windowed binary registers — a plain `cargo test`, no GPU, no Vulkan.

trustsc::include_medui_screen!();
trustsc::include_scenarios!();

use class_c_monitor::app_logic::AppLogic;
use trustsc::input::FrameEvents;
use trustsc::realtime::{FrameInputs, ScreenBindings};
use trustsc::screen_text::ScreenTextLayout;
use trustsc::verify_scenario::{ScenarioScript, ScenarioTrace, run_scenario};
use trustsc_ui_verify::sha256_hex;
use trustsc_vulkan_winit::{InteractionSnapshot, OffscreenRenderer, WallClock};

#[test]
fn every_compiled_scenario_passes() {
    let screen = medui_screen::screen();
    let standard = trustsc::default_standard_text_package().expect("standard text package");
    let displays = trustsc::default_display_text_packages().expect("display text packages");
    let images = trustsc::default_image_packages().expect("image packages");
    let bindings = ScreenBindings::from_screen(screen, standard, displays, &images, "en-US")
        .expect("screen bindings resolve");

    assert!(
        !verify_scenarios::SCENARIOS.is_empty(),
        "expected at least one compiled scenario"
    );

    for scenario in verify_scenarios::SCENARIOS {
        // Fresh application state and a fresh event queue per scenario: one scenario's replay
        // must never leak into another's starting conditions.
        let mut frame_inputs = FrameInputs::from_bindings(&bindings).expect("frame inputs");
        let mut events = FrameEvents::new();
        let (mut input, mut realtime) = AppLogic::new().into_closures();

        let trace = run_scenario(
            scenario,
            &mut events,
            &mut frame_inputs,
            &mut input,
            &mut realtime,
            |_label, _frame_inputs| {},
        );

        assert!(
            trace.passed,
            "scenario {:?} failed:\n{:#?}",
            scenario.id, trace.steps
        );
    }
}

#[test]
fn no_compiled_scenario_has_an_authoring_problem() {
    for scenario in verify_scenarios::SCENARIOS {
        assert_eq!(scenario.problems(), Vec::<String>::new());
    }
}

/// `--verify-ui` compares only the scenarios it replays, so a file left behind by a removed or
/// renamed script, or one never baked, is caught here.
#[test]
fn every_scenario_has_committed_evidence_and_no_other() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generated/scenarios");
    let mut committed: Vec<String> = std::fs::read_dir(&root)
        .expect("generated/scenarios")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.join("scenario-verification.json").exists())
        .filter_map(|path| path.file_name().and_then(|name| name.to_str()).map(str::to_string))
        .collect();
    committed.sort();
    let mut scripted: Vec<&str> =
        verify_scenarios::SCENARIOS.iter().map(|scenario| scenario.id).collect();
    scripted.sort_unstable();
    assert_eq!(committed, scripted);
}

/// One replay of `scenario` on `renderer`: its trace and, per capture, the digest of the frame.
fn replay(
    scenario: &ScenarioScript,
    template: &FrameInputs,
    renderer: &mut OffscreenRenderer,
) -> (ScenarioTrace, Vec<(String, String)>) {
    let mut frame_inputs = template.clone();
    let (mut input, mut realtime) = AppLogic::new().into_closures();
    let clock = WallClock {
        year: scenario.clock.year,
        month: scenario.clock.month,
        day: scenario.clock.day,
        hours: scenario.clock.hours,
        minutes: scenario.clock.minutes,
        seconds: scenario.clock.seconds,
    };
    let mut digests = Vec::new();
    let trace = run_scenario(
        scenario,
        &mut FrameEvents::new(),
        &mut frame_inputs,
        &mut input,
        &mut realtime,
        |label, inputs| {
            renderer
                .draw_frame(inputs, clock, InteractionSnapshot::default())
                .expect("draw");
            let frame = renderer.read_pixels().expect("read back");
            digests.push((label.to_string(), sha256_hex(&frame.rgba)));
        },
    );
    (trace, digests)
}

/// The same script and pinned clock give the same trace and the same frames, on a renderer that
/// has drawn other things in between. Needs a Vulkan device; skipped without one.
#[test]
fn a_replayed_scenario_renders_the_same_frames_twice() {
    let screen = medui_screen::screen();
    let standard = trustsc::default_standard_text_package().expect("standard text package");
    let displays = trustsc::default_display_text_packages().expect("display text packages");
    let images = trustsc::default_image_packages().expect("image packages");
    let layout = ScreenTextLayout::from_screen(screen, standard.clone(), "en-US").expect("layout");
    let bindings = ScreenBindings::from_screen(screen, standard, displays, &images, "en-US")
        .expect("screen bindings resolve");
    let template = FrameInputs::from_bindings(&bindings).expect("frame inputs");
    let (width, height) = medui_screen::GENERATED_MEDUI_SURFACE;
    let mut renderer =
        match OffscreenRenderer::new("determinism", layout, bindings, width, height) {
            Ok(renderer) => renderer,
            Err(error) => {
                eprintln!("skipping determinism test: no Vulkan device available: {error}");
                return;
            }
        };

    let scenario = verify_scenarios::SCENARIOS
        .iter()
        .find(|scenario| scenario.id == "burst-suppression-alert")
        .expect("burst-suppression-alert");
    let first = replay(scenario, &template, &mut renderer);
    let second = replay(scenario, &template, &mut renderer);
    assert_eq!(first.1.len(), 3);
    assert_eq!(first, second);
}
