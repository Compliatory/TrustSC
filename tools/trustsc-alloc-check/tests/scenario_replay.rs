//! Every Class C monitor scenario, replayed through the monitor's own closures by the governed
//! runner, allocates nothing after construction. `run_scenario`'s trace is host evidence and
//! allocates by design.

use trustsc::realtime::{FrameInputs, ScreenBindings};
use trustsc::verify_scenario::{ScenarioStep, StepOutcome, replay_scenario};
use trustsc::FrameEvents;

mod support;
use support::allocations_during;

#[path = "../../../examples/class_c_monitor/src/app_logic.rs"]
mod app_logic;

trustsc::include_model!();
trustsc::include_medui_screen!();
trustsc::include_scenarios!();

#[test]
fn replaying_the_monitor_scenarios_allocates_nothing() {
    let bindings = ScreenBindings::from_screen(
        medui_screen::screen(),
        trustsc::default_standard_text_package().expect("standard package"),
        trustsc::default_display_text_packages().expect("display packages"),
        &trustsc::default_image_packages().expect("image packages"),
        "en-US",
    )
    .expect("bindings resolve");
    assert!(!verify_scenarios::SCENARIOS.is_empty());

    for scenario in verify_scenarios::SCENARIOS {
        let mut frame_inputs = FrameInputs::from_bindings(&bindings).expect("frame inputs");
        let mut events = FrameEvents::new();
        let (mut input, mut realtime) = app_logic::AppLogic::new().into_closures();
        let mut steps = 0;
        let mut captures = 0;

        let (allocations, summary) = allocations_during(|| {
            replay_scenario(
                scenario,
                &mut events,
                &mut frame_inputs,
                &mut input,
                &mut realtime,
                |_, _, outcome, _| {
                    steps += 1;
                    captures += usize::from(outcome == StepOutcome::Captured);
                },
            )
        });

        assert_eq!(allocations, 0, "scenario {}", scenario.id);
        assert!(summary.passed, "scenario {}", scenario.id);
        assert_eq!(steps, scenario.steps.len());
        assert_eq!(
            captures,
            scenario
                .steps
                .iter()
                .filter(|step| matches!(step, ScenarioStep::Capture { .. }))
                .count()
        );
    }
}
