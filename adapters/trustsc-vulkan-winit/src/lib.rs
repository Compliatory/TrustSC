//! Reusable Vulkan 1.0 + winit presentation adapter for TrustSC applications (ADR-005/ADR-012 edge
//! adapter crate). Consumes only owned data from governed `trustsc` crates — a built `Framework` and
//! a `&'static CompiledScreenPackage` — and owns everything platform-specific (window creation,
//! the Vulkan instance/device/swapchain/pipeline, glyph-atlas upload, and the winit event loop)
//! so applications never need to depend on `ash`/`winit`/`shaderc` themselves.
//!
//! ```no_run
//! # fn build_framework() -> trustsc::TrustScResult<trustsc::Framework> { unimplemented!() }
//! # fn screen() -> &'static trustsc::CompiledScreenPackage { unimplemented!() }
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let framework = build_framework()?;
//! trustsc_vulkan_winit::App::new(framework, screen()).run_from_env()
//! # }
//! ```

mod manual_capture;
mod offscreen;
mod renderer;
mod verify;

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use trustsc::input::{CoordinateError, FrameEvents, SurfaceMapping, WidgetEvent};
use trustsc::realtime::{ButtonBinding, FrameInputs, ScreenBindings, TextInputBinding};
use trustsc::verify_scenario::ScenarioScript;
use trustsc::{
    screen_text::ScreenTextLayout, CompiledNodeKind, CompiledScreenPackage, Framework,
    GraphicsProfile, Rect, SystemEvent,
};
use renderer::{civil_from_unix, BoxError, VulkanRenderer};

pub use offscreen::{CapturedFrame, OffscreenRenderer};
pub use renderer::{InteractionSnapshot, WallClock};
pub use verify::{LocaleSelection, VerifyUiError};
use winit::{
    dpi::LogicalSize,
    event::{ElementState, Event, MouseButton, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::WindowBuilder,
};

/// Flags controlling how [`App::run`] behaves; [`App::run_from_env`] derives this from
/// `std::env::args()` so applications get a consistent CLI without wiring it up themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunOptions {
    /// Skip opening a window entirely (no Vulkan instance/device is created); prints the same
    /// framework diagnostics and exits. Intended for CI / non-graphical hosts.
    pub headless_smoke: bool,
    /// Close the window automatically after this duration, for scripted/manual smoke checks.
    pub auto_close_after: Option<Duration>,
    /// Run the ADR-016 automated verification path instead of opening a window: render the
    /// screen offscreen per locale, run the `trustsc-ui-verify` check suite, and write evidence
    /// reports under this directory. `None` means the flag was not passed (normal windowed run).
    pub verify_ui: Option<PathBuf>,
    /// With `verify_ui`, also derive the `<screen>.medui-evidence.json` envelope into this
    /// directory. Refused without it.
    pub medui_evidence_out: Option<PathBuf>,
    /// With `verify_ui`, write the screen's committed `verification.json` instead of comparing
    /// with it. Refused without it.
    pub bake_verification: bool,
    /// Run the ADR-016 §7 manual-capture path instead of opening a window: write per-locale PPM
    /// captures plus `capture-index.json` under this directory, for `trustsc-manual-gen`.
    pub manual_capture: Option<PathBuf>,
    /// Which locales `verify_ui` or `manual_capture` loops over. Ignored otherwise.
    pub locales: LocaleSelection,
    /// Narrows verification to one registered scenario by id. `None` runs every scenario
    /// [`App::with_scenarios`] registered. Ignored by the windowed and headless-smoke modes.
    pub scenario_filter: Option<String>,
}

/// Runs a compiled MedUI screen against a built [`Framework`] through a Vulkan-backed winit
/// window.
pub struct App {
    framework: Framework,
    screen: &'static CompiledScreenPackage,
    screen_digest: Option<&'static str>,
    verification_file: Option<PathBuf>,
    scenario_verification_dir: Option<PathBuf>,
    locale: String,
    realtime: Option<Box<dyn FnMut(&mut FrameInputs)>>,
    input: Option<Box<dyn FnMut(&mut FrameEvents, &mut FrameInputs)>>,
    scenarios: &'static [ScenarioScript],
    scenario_logic: Option<verify::ScenarioLogicFactory>,
}

impl App {
    pub fn new(framework: Framework, screen: &'static CompiledScreenPackage) -> Self {
        Self {
            framework,
            screen,
            screen_digest: None,
            verification_file: None,
            scenario_verification_dir: None,
            locale: "en-US".to_string(),
            realtime: None,
            input: None,
            scenarios: &[],
            scenario_logic: None,
        }
    }

    /// The package digest of `screen`, which the generated module exposes as
    /// `medui_screen::GENERATED_MEDUI_SCREEN_DIGEST`. `--medui-evidence-out` names the observed
    /// screen by it and writes no envelope without it; the committed `verification.json` can be
    /// neither baked nor compared without it.
    pub fn with_screen_digest(mut self, digest: &'static str) -> Self {
        self.screen_digest = Some(digest);
        self
    }

    /// Where the screen's committed `verification.json` lives. A `--verify-ui` run over every
    /// approved locale compares with it, and fails if it is missing; `--bake-verification` writes
    /// it. Give an absolute path, such as one built on `env!("CARGO_MANIFEST_DIR")`, so that the
    /// comparison does not depend on the working directory.
    pub fn with_verification_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.verification_file = Some(path.into());
        self
    }

    /// Overrides the locale used to resolve the screen's approved text (default `en-US`).
    pub fn with_locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = locale.into();
        self
    }

    /// Registers the application's realtime closure, invoked once per frame before recording:
    /// write live values into the [`FrameInputs`] mailbox (`set_number`, `set_status`,
    /// `push_row`). The clock needs no code — the adapter feeds it from the platform clock.
    /// Without a closure, dynamic widgets render their initial values (zeros / first state).
    pub fn with_realtime(mut self, closure: impl FnMut(&mut FrameInputs) + 'static) -> Self {
        self.realtime = Some(Box::new(closure));
        self
    }

    /// Registers the application's input closure (ADR-015), invoked once per frame *before* the
    /// realtime closure: drain the [`FrameEvents`] queue, apply the drained events to your own
    /// state (typically a `TextInputModel` per text source), and echo text content back through
    /// [`FrameInputs::set_text`]. Without a closure, interaction events accumulate and are
    /// dropped-and-counted once the bounded queue fills; existing `with_realtime` applications
    /// compile and behave unchanged.
    pub fn with_input(
        mut self,
        closure: impl FnMut(&mut FrameEvents, &mut FrameInputs) + 'static,
    ) -> Self {
        self.input = Some(Box::new(closure));
        self
    }

    /// Where the committed scenario evidence lives: `<dir>/<scenario-id>/scenario-verification.json`.
    /// `--verify-ui` compares or bakes the file of each replayed scenario by the same rules as
    /// [`with_verification_file`](Self::with_verification_file).
    pub fn with_scenario_verification_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.scenario_verification_dir = Some(path.into());
        self
    }

    /// Registers the behavior scripts the ADR-016 `--verify-ui` path can replay (ADR-016 §4).
    /// `logic_factory` must build a *fresh* pair of input/realtime closures every time it is
    /// called — one call per scenario replay, so state from one scenario (a typed patient id, a
    /// latched alert) never leaks into the next. This is the same pattern
    /// `examples/class_c_monitor/tests/scenarios.rs` uses to test scenarios with no GPU:
    /// `App::with_scenarios(verify_scenarios::SCENARIOS, || AppLogic::new().into_closures())`.
    /// Applications that register no scenarios still verify the screen's static rendering; only
    /// scenario captures and behavior traces are skipped.
    pub fn with_scenarios<I, R>(
        mut self,
        scenarios: &'static [ScenarioScript],
        logic_factory: impl Fn() -> (I, R) + 'static,
    ) -> Self
    where
        I: FnMut(&mut FrameEvents, &mut FrameInputs) + 'static,
        R: FnMut(&mut FrameInputs) + 'static,
    {
        self.scenarios = scenarios;
        self.scenario_logic = Some(Box::new(move || {
            let (input, realtime) = logic_factory();
            (
                Box::new(input) as Box<dyn FnMut(&mut FrameEvents, &mut FrameInputs)>,
                Box::new(realtime) as Box<dyn FnMut(&mut FrameInputs)>,
            )
        }));
        self
    }

    /// Parses `--headless-smoke`, `--auto-close-ms=<millis>`, `--verify-ui=<dir>`,
    /// `--medui-evidence-out=<dir>`, `--bake-verification`,
    /// `--manual-capture=<dir>`, `--locales=all|<comma-separated list>` and `--scenario=<id>` from
    /// `std::env::args()` and calls [`run`](Self::run).
    ///
    /// With `--verify-ui`, a run that does not pass ends the process here with the exit code of
    /// its [`VerifyUiError`] (1 failed, 2 usage, 3 could not run) rather than returning.
    pub fn run_from_env(self) -> Result<(), BoxError> {
        let verifying = std::env::args().any(|argument| argument.starts_with("--verify-ui="));
        let result = self.parse_args_and_run();
        match result {
            Err(error) if verifying => {
                // Whatever `run` did not classify was refused while reading the arguments.
                let error = match error.downcast::<VerifyUiError>() {
                    Ok(classified) => *classified,
                    Err(other) => VerifyUiError::Usage(other),
                };
                eprintln!("Error: {error}");
                std::process::exit(error.exit_code());
            }
            other => other,
        }
    }

    fn parse_args_and_run(self) -> Result<(), BoxError> {
        let mut headless_smoke = false;
        let mut auto_close_after = None;
        let mut verify_ui = None;
        let mut medui_evidence_out = None;
        let mut bake_verification = false;
        let mut manual_capture = None;
        let mut locales = LocaleSelection::Default;
        let mut scenario_filter = None;

        for argument in std::env::args().skip(1) {
            if argument == "--headless-smoke" {
                headless_smoke = true;
            } else if let Some(value) = argument.strip_prefix("--auto-close-ms=") {
                let millis: u64 = value
                    .parse()
                    .map_err(|error| format!("invalid --auto-close-ms value '{value}': {error}"))?;
                auto_close_after = Some(Duration::from_millis(millis));
            } else if let Some(value) = argument.strip_prefix("--verify-ui=") {
                verify_ui = Some(PathBuf::from(value));
            } else if let Some(value) = argument.strip_prefix("--medui-evidence-out=") {
                medui_evidence_out = Some(PathBuf::from(value));
            } else if argument == "--bake-verification" {
                bake_verification = true;
            } else if let Some(value) = argument.strip_prefix("--manual-capture=") {
                manual_capture = Some(PathBuf::from(value));
            } else if let Some(value) = argument.strip_prefix("--locales=") {
                locales = verify::parse_locale_selection(value)?;
            } else if let Some(value) = argument.strip_prefix("--scenario=") {
                scenario_filter = Some(value.to_string());
            }
        }

        self.run(RunOptions {
            headless_smoke,
            auto_close_after,
            verify_ui,
            medui_evidence_out,
            bake_verification,
            manual_capture,
            locales,
            scenario_filter,
        })
    }

    /// Prints framework/compliance diagnostics, then either exits immediately
    /// (`options.headless_smoke`) or opens a window and drives the Vulkan renderer until closed.
    ///
    /// A framework carrying the `VulkanSc` graphics profile runs as an ADR-013 **host
    /// development preview**: the banner below is printed among the diagnostics and a
    /// `Runtime` audit event is recorded before anything renders, so every preview execution is
    /// self-documenting in the exported audit log. No governed validation is relaxed.
    pub fn run(mut self, options: RunOptions) -> Result<(), BoxError> {
        let exclusive_modes = [
            options.headless_smoke,
            options.verify_ui.is_some(),
            options.manual_capture.is_some(),
        ];
        if exclusive_modes.iter().filter(|selected| **selected).count() > 1 {
            let message =
                "--headless-smoke, --verify-ui and --manual-capture are mutually exclusive run modes";
            return Err(match options.verify_ui {
                Some(_) => Box::new(VerifyUiError::Usage(message.into())),
                None => message.into(),
            });
        }

        if options.medui_evidence_out.is_some() && options.verify_ui.is_none() {
            return Err("--medui-evidence-out requires --verify-ui".into());
        }
        if options.bake_verification && options.verify_ui.is_none() {
            return Err("--bake-verification requires --verify-ui".into());
        }

        let is_sc_preview =
            self.framework.ui_runtime().config().graphics_profile == GraphicsProfile::VulkanSc;
        if is_sc_preview {
            self.framework.record_runtime_event(
                "vulkan sc host preview: rendering on standard Vulkan for development only",
            );
        }

        println!(
            "screen id={} nodes={} golden_refs={}",
            self.screen.screen_id,
            self.screen.nodes.len(),
            self.screen.golden_references.len()
        );
        if is_sc_preview {
            println!(
                "profile=Vulkan SC (HOST PREVIEW on standard Vulkan — not the certified pipeline)"
            );
        }
        println!("{}", self.framework.release_summary());
        let frame = self.framework.render_preview_frame(1);
        println!(
            "preview_frame index={} draw_calls={} frame_time_ms={} dynamic_allocations={}",
            frame.frame_index, frame.draw_calls, frame.frame_time_ms, frame.dynamic_allocations
        );
        println!("trace_matrix\n{}", self.framework.trace_matrix_export());
        println!("audit_log\n{}", self.framework.audit_export());

        if options.headless_smoke {
            println!("headless_smoke=ok");
            return Ok(());
        }

        if let Some(dir) = options.verify_ui {
            return verify::run_verify(
                self,
                &dir,
                &options.locales,
                options.scenario_filter.as_deref(),
                options.medui_evidence_out.as_deref(),
                options.bake_verification,
            )
            .map_err(|error| Box::new(VerifyUiError::classify(error)) as BoxError);
        }

        if let Some(dir) = options.manual_capture {
            return manual_capture::run_manual_capture(
                self,
                &dir,
                &options.locales,
                options.scenario_filter.as_deref(),
            );
        }

        let standard_package = trustsc::default_standard_text_package()?;
        let display_packages = trustsc::default_display_text_packages()?;
        let image_packages = trustsc::default_image_packages()?;
        let layout =
            ScreenTextLayout::from_screen(self.screen, standard_package.clone(), &self.locale)?;
        let bindings = ScreenBindings::from_screen(
            self.screen,
            standard_package,
            display_packages,
            &image_packages,
            &self.locale,
        )?;
        let frame_inputs = FrameInputs::from_bindings(&bindings)?;
        let app_name = self.framework.identity().name.clone();
        let config = self.framework.ui_runtime().config().clone();

        // CriticalButtons carry no realtime binding (static text kinds), so their dispatch
        // targets are collected from the compiled screen directly.
        let critical_buttons: Vec<CriticalButtonTarget> = self
            .screen
            .nodes
            .iter()
            .filter_map(|node| match node.kind {
                CompiledNodeKind::CriticalButton(spec) => Some(CriticalButtonTarget {
                    node_id: node.id,
                    bounds: node.bounds,
                    on_press: spec.on_press,
                }),
                _ => None,
            })
            .collect();

        run_windowed(
            &app_name,
            config.width,
            config.height,
            layout,
            bindings,
            frame_inputs,
            self.realtime,
            self.input,
            critical_buttons,
            self.framework,
            options.auto_close_after,
        )
    }
}

/// A `CriticalButton`'s dispatch target: unlike `Button`, its press semantics are
/// framework-governed (ADR-015 — `TriggerHalt` is audited and halts the loop; `NoOp` is
/// forwarded to the application).
struct CriticalButtonTarget {
    node_id: &'static str,
    bounds: Rect,
    on_press: SystemEvent,
}

/// What the pointer pressed on and has not yet released (standard button arming: the press is
/// delivered only when the release lands inside the same target).
#[derive(Clone, Copy, Eq, PartialEq)]
enum PressTarget {
    Button(usize),
    Critical(usize),
}

/// Fixed-size interaction bookkeeping owned by the event loop (ADR-015): pointer mapping and position,
/// armed press target, the single focus slot, and the caret — presentation state, like the
/// platform-fed clock, never application state. The application's authoritative caret lives in
/// its `TextInputModel`; both follow the same transition rules over the same event stream, and
/// this caret re-clamps against the echoed text every frame.
struct InteractionState {
    /// Physical-to-authored transform of the current surface geometry; `None` while that geometry
    /// has no valid one, and then no pointer position is accepted (ADR-027 §3).
    mapping: Option<SurfaceMapping>,
    /// Pointer position in authored coordinates; `None` until a move has been mapped.
    cursor: Option<(i32, i32)>,
    armed: Option<PressTarget>,
    focused_input: Option<usize>,
    caret: u16,
    /// Predicted character count of the focused input's content, resynced to the echoed text
    /// every frame. Used only to stop enqueuing `CharTyped` events the application's model
    /// would refuse anyway (queue-pressure relief); the model stays authoritative.
    text_length: u16,
}

impl InteractionState {
    fn new() -> Self {
        Self {
            mapping: None,
            cursor: None,
            armed: None,
            focused_input: None,
            caret: 0,
            text_length: 0,
        }
    }
}

impl InteractionState {
    /// Forgets the pointer position and the pending press.
    fn cancel_pointer(&mut self) {
        self.cursor = None;
        self.armed = None;
    }

    /// Rebuilds the mapping after a resize or scale-factor change and cancels the pointer. The
    /// framebuffer is the window's physical inner size: the renderer scales authored geometry
    /// over all of it. On refusal the caller reports the error.
    fn surface_changed(
        &mut self,
        framebuffer: (u32, u32),
        authored: (u32, u32),
    ) -> Result<(), CoordinateError> {
        self.cancel_pointer();
        let mapping = SurfaceMapping::create(framebuffer, authored);
        self.mapping = mapping.ok();
        mapping.map(|_| ())
    }

    /// Accepts a platform pointer position. This is the only place a float coordinate is
    /// handled: it is floored to a physical pixel once, then mapped with integer arithmetic.
    /// Without a mapping, or for a coordinate that cannot be mapped, the pointer is cancelled.
    fn pointer_moved(&mut self, x: f64, y: f64) -> Result<(), CoordinateError> {
        let Some(mapping) = self.mapping else {
            // Already reported when the mapping was refused.
            self.cancel_pointer();
            return Ok(());
        };
        let point = if x.is_finite() && y.is_finite() {
            // `as` saturates, and a saturated value is refused as out of range.
            mapping.normalize(x.floor() as i64, y.floor() as i64)
        } else {
            Err(CoordinateError::CoordinateOutOfRange)
        };
        match point {
            Ok(point) => {
                self.cursor = Some(point);
                Ok(())
            }
            Err(error) => {
                self.cancel_pointer();
                Err(error)
            }
        }
    }

    /// Whether the pointer has a position and it lies in `bounds`.
    fn pointer_over(&self, bounds: &Rect) -> bool {
        self.cursor
            .is_some_and(|point| rect_contains_point(bounds, point))
    }
}

/// Half-open containment in authored pixels, with 64-bit sums (ADR-027 §4).
fn rect_contains_point(bounds: &Rect, (x, y): (i32, i32)) -> bool {
    let (x, y) = (i64::from(x), i64::from(y));
    let (left, top) = (i64::from(bounds.x), i64::from(bounds.y));
    x >= left
        && y >= top
        && x < left + i64::from(bounds.width)
        && y < top + i64::from(bounds.height)
}

/// Rebuilds the pointer mapping for the window's current geometry and reports a refusal.
fn remap_surface(interaction: &mut InteractionState, framebuffer: (u32, u32), authored: (u32, u32)) {
    if let Err(error) = interaction.surface_changed(framebuffer, authored) {
        eprintln!(
            "pointer_input_refused framebuffer={}x{} authored={}x{} error={error}",
            framebuffer.0, framebuffer.1, authored.0, authored.1
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn run_windowed(
    app_name: &str,
    width: u32,
    height: u32,
    layout: ScreenTextLayout,
    bindings: ScreenBindings,
    mut frame_inputs: FrameInputs,
    mut realtime: Option<Box<dyn FnMut(&mut FrameInputs)>>,
    mut input: Option<Box<dyn FnMut(&mut FrameEvents, &mut FrameInputs)>>,
    critical_buttons: Vec<CriticalButtonTarget>,
    mut framework: Framework,
    auto_close_after: Option<Duration>,
) -> Result<(), BoxError> {
    let title = format!("{app_name} - Vulkan");
    let event_loop = EventLoop::new()?;
    let window = WindowBuilder::new()
        .with_title(&title)
        .with_inner_size(LogicalSize::new(width as f64, height as f64))
        .build(&event_loop)?;

    // Interaction targets are cloned out of the bindings before they move into the renderer:
    // hit-test bounds for buttons and text inputs, plus each input's allowed characters (the
    // adapter filters typed characters against the baked charset so an out-of-charset key can
    // never reach the application's echo path).
    let button_targets: Vec<ButtonBinding> = bindings.buttons.clone();
    let input_targets: Vec<TextInputBinding> = bindings.text_inputs.clone();
    let input_charsets: Vec<Vec<char>> = input_targets
        .iter()
        .map(|binding| {
            bindings
                .standard
                .find_numeric_glyph_set(&binding.glyph_set_id)
                .map(|glyph_set| {
                    glyph_set.entries.iter().map(|entry| entry.character).collect::<Vec<char>>()
                })
                .ok_or_else(|| -> BoxError {
                    format!(
                        "text input {} references glyph set {} missing from the standard package (inconsistent screen bindings)",
                        binding.node_id, binding.glyph_set_id
                    )
                    .into()
                })
        })
        .collect::<Result<_, _>>()?;

    let mut renderer = Some(VulkanRenderer::new(
        &window, app_name, layout, bindings, width, height,
    )?);
    println!(
        "vulkan_device={}",
        renderer
            .as_ref()
            .map(VulkanRenderer::device_name)
            .unwrap_or("unknown")
    );

    let started_at = Instant::now();
    let window_id = window.id();
    let render_error: Rc<RefCell<Option<BoxError>>> = Rc::new(RefCell::new(None));
    let render_error_for_closure = Rc::clone(&render_error);

    let mut interaction = InteractionState::new();
    let mut events = FrameEvents::new();
    let size = window.inner_size();
    remap_surface(&mut interaction, (size.width, size.height), (width, height));

    event_loop.run(move |event, event_loop_window_target| {
        event_loop_window_target.set_control_flow(ControlFlow::Poll);

        match event {
            Event::WindowEvent {
                window_id: id,
                event,
            } if id == window_id => match event {
                WindowEvent::CloseRequested => {
                    report_input_drops(&events);
                    shutdown_renderer(&mut renderer);
                    event_loop_window_target.exit();
                }
                WindowEvent::Resized(size) => {
                    remap_surface(&mut interaction, (size.width, size.height), (width, height));
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    // A size that changes with the factor arrives as a following `Resized`.
                    let size = window.inner_size();
                    remap_surface(&mut interaction, (size.width, size.height), (width, height));
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Err(error) = interaction.pointer_moved(position.x, position.y) {
                        eprintln!("pointer_input_refused error={error}");
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    // A press with no mapped position is no pointer event at all.
                    let Some(point) = interaction.cursor else {
                        return;
                    };
                    interaction.armed = button_targets
                        .iter()
                        .position(|target| rect_contains_point(&target.bounds, point))
                        .map(PressTarget::Button)
                        .or_else(|| {
                            critical_buttons
                                .iter()
                                .position(|target| rect_contains_point(&target.bounds, point))
                                .map(PressTarget::Critical)
                        });

                    // Single focus slot: clicking an input focuses it (caret at the end of the
                    // echoed content); clicking anywhere else clears focus.
                    let hit_input = input_targets
                        .iter()
                        .position(|target| rect_contains_point(&target.bounds, point));
                    if hit_input != interaction.focused_input {
                        interaction.focused_input = hit_input;
                        events.push(WidgetEvent::FocusChanged {
                            source: hit_input.map(|index| input_targets[index].source),
                        });
                        if let Some(index) = hit_input {
                            let source = input_targets[index].source;
                            interaction.text_length = echoed_len(&frame_inputs, source);
                            interaction.caret = interaction.text_length;
                            events.push(WidgetEvent::CaretMoved {
                                source,
                                position: interaction.caret,
                            });
                        }
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => {
                    if let Some(armed) = interaction.armed.take() {
                        match armed {
                            PressTarget::Button(index)
                                if interaction.pointer_over(&button_targets[index].bounds) =>
                            {
                                events.push(WidgetEvent::ButtonPressed {
                                    source: button_targets[index].source,
                                });
                            }
                            PressTarget::Critical(index)
                                if interaction.pointer_over(&critical_buttons[index].bounds) =>
                            {
                                let target = &critical_buttons[index];
                                match target.on_press {
                                    // Framework-governed dispatch (ADR-015): the halt is
                                    // audited evidence, then the loop exits in order.
                                    SystemEvent::TriggerHalt => {
                                        framework.record_runtime_event(format!(
                                            "critical button {} pressed: trigger halt — orderly shutdown",
                                            target.node_id
                                        ));
                                        println!(
                                            "critical_halt node={} (runtime audit event recorded)",
                                            target.node_id
                                        );
                                        report_input_drops(&events);
                                        shutdown_renderer(&mut renderer);
                                        event_loop_window_target.exit();
                                    }
                                    SystemEvent::NoOp => {
                                        events.push(WidgetEvent::CriticalButtonPressed {
                                            node_id: target.node_id,
                                            action: SystemEvent::NoOp,
                                        });
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                WindowEvent::KeyboardInput { event: key_event, .. }
                    if key_event.state == ElementState::Pressed =>
                {
                    match &key_event.logical_key {
                        Key::Named(NamedKey::Tab) => {
                            // Tab cycles focus through text inputs in document order.
                            if !input_targets.is_empty() {
                                let next = interaction
                                    .focused_input
                                    .map(|index| (index + 1) % input_targets.len())
                                    .unwrap_or(0);
                                interaction.focused_input = Some(next);
                                let source = input_targets[next].source;
                                interaction.text_length = echoed_len(&frame_inputs, source);
                                interaction.caret = interaction.text_length;
                                events.push(WidgetEvent::FocusChanged { source: Some(source) });
                                events.push(WidgetEvent::CaretMoved {
                                    source,
                                    position: interaction.caret,
                                });
                            }
                        }
                        Key::Named(NamedKey::Escape) => {
                            if interaction.focused_input.take().is_some() {
                                events.push(WidgetEvent::FocusChanged { source: None });
                            }
                        }
                        logical_key => {
                            if let Some(index) = interaction.focused_input {
                                handle_editing_key(
                                    logical_key,
                                    &input_targets[index],
                                    &input_charsets[index],
                                    &mut interaction,
                                    &mut events,
                                );
                            }
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let Some(active_renderer) = renderer.as_mut() {
                        // Per-frame order (ADR-015): drain events into the application, echo
                        // text, then the realtime closure, then draw.
                        if let Some(input) = input.as_mut() {
                            input(&mut events, &mut frame_inputs);
                        }
                        if let Some(index) = interaction.focused_input {
                            // The echoed text is authoritative (the application may transform
                            // or reject content): resync the predictions after the echo.
                            interaction.text_length =
                                echoed_len(&frame_inputs, input_targets[index].source);
                            interaction.caret = interaction.caret.min(interaction.text_length);
                        }
                        if let Some(realtime) = realtime.as_mut() {
                            realtime(&mut frame_inputs);
                        }
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|elapsed| elapsed.as_secs() as i64)
                            .unwrap_or(0);
                        let clock = civil_from_unix(now);
                        // A button face renders pressed while armed AND still under the
                        // pointer — releasing outside disarms visually, matching dispatch.
                        let snapshot = InteractionSnapshot {
                            pressed_button: match interaction.armed {
                                Some(PressTarget::Button(index))
                                    if interaction.pointer_over(&button_targets[index].bounds) =>
                                {
                                    Some(index)
                                }
                                _ => None,
                            },
                            focused_input: interaction.focused_input,
                            caret: interaction.caret,
                        };
                        if let Err(error) =
                            active_renderer.draw_frame(&window, &frame_inputs, clock, snapshot)
                        {
                            eprintln!("failed to render frame: {error}");
                            *render_error_for_closure.borrow_mut() = Some(error);
                            report_input_drops(&events);
                            shutdown_renderer(&mut renderer);
                            event_loop_window_target.exit();
                        }
                    }
                }
                _ => {}
            },
            Event::AboutToWait => {
                if let Some(auto_close_after) = auto_close_after {
                    if started_at.elapsed() >= auto_close_after {
                        report_input_drops(&events);
                        shutdown_renderer(&mut renderer);
                        event_loop_window_target.exit();
                    }
                }

                window.request_redraw();
            }
            _ => {}
        }
    })?;

    if let Some(error) = render_error.borrow_mut().take() {
        return Err(error);
    }

    Ok(())
}

/// Routes one pressed key to the focused text input: editing keys become `WidgetEvent`s and the
/// adapter-side caret mirrors the transition the application's `TextInputModel` will apply to
/// the same event. Typed characters are filtered against the input's baked charset here, so an
/// out-of-charset key never reaches the application's echo path. Caret movement clamps only to
/// `max_length` — never to the (possibly stale) echoed length, whose consumer-side clamp is
/// `CaretMoved`'s contract — and the per-frame resync against the fresh echo pulls the
/// presentation caret back to reality.
fn handle_editing_key(
    logical_key: &Key,
    binding: &TextInputBinding,
    allowed: &[char],
    interaction: &mut InteractionState,
    events: &mut FrameEvents,
) {
    let source = binding.source;
    match logical_key {
        Key::Named(NamedKey::Backspace) => {
            if interaction.caret > 0 {
                interaction.caret -= 1;
                interaction.text_length = interaction.text_length.saturating_sub(1);
            }
            events.push(WidgetEvent::Backspace { source });
        }
        Key::Named(NamedKey::Delete) => {
            if interaction.text_length > interaction.caret {
                interaction.text_length -= 1;
            }
            events.push(WidgetEvent::Delete { source });
        }
        Key::Named(NamedKey::ArrowLeft) => {
            interaction.caret = interaction.caret.saturating_sub(1);
            events.push(WidgetEvent::CaretMoved { source, position: interaction.caret });
        }
        Key::Named(NamedKey::ArrowRight) => {
            interaction.caret = interaction.caret.saturating_add(1).min(binding.max_length);
            events.push(WidgetEvent::CaretMoved { source, position: interaction.caret });
        }
        Key::Named(NamedKey::Home) => {
            interaction.caret = 0;
            events.push(WidgetEvent::CaretMoved { source, position: 0 });
        }
        Key::Named(NamedKey::End) => {
            interaction.caret = binding.max_length;
            events.push(WidgetEvent::CaretMoved { source, position: binding.max_length });
        }
        Key::Named(NamedKey::Enter) => {
            events.push(WidgetEvent::TextCommitted { source });
        }
        Key::Named(NamedKey::Space) => {
            push_character(' ', binding, allowed, interaction, events);
        }
        Key::Character(text) => {
            for character in text.chars() {
                push_character(character, binding, allowed, interaction, events);
            }
        }
        _ => {}
    }
}

/// Enqueues one typed character when it belongs to the baked charset AND the predicted content
/// still has room — a full field enqueues nothing, so bursts past `max_length` never pressure
/// the bounded queue with events the model would refuse.
fn push_character(
    character: char,
    binding: &TextInputBinding,
    allowed: &[char],
    interaction: &mut InteractionState,
    events: &mut FrameEvents,
) {
    if !allowed.contains(&character) {
        return;
    }
    if interaction.text_length >= binding.max_length {
        return;
    }
    interaction.text_length += 1;
    interaction.caret = interaction.caret.saturating_add(1).min(binding.max_length);
    events.push(WidgetEvent::CharTyped { source: binding.source, character });
}

/// Character count of a text source's last echoed content.
fn echoed_len(frame_inputs: &FrameInputs, source: &str) -> u16 {
    frame_inputs
        .text(source)
        .map(|text| text.chars().count().min(usize::from(u16::MAX)) as u16)
        .unwrap_or(0)
}

/// Surfaces the bounded queue's overflow counter at exit (ADR-015: a dropped burst is a
/// visible, auditable fact, never a silent one).
fn report_input_drops(events: &FrameEvents) {
    if events.dropped_events() > 0 {
        println!("input_dropped_events={}", events.dropped_events());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTHORED: (u32, u32) = (1920, 1080);

    #[test]
    fn pointer_is_floored_once_then_mapped_into_the_authored_surface() {
        let mut interaction = InteractionState::new();
        interaction.surface_changed((3840, 2160), AUTHORED).unwrap();
        interaction.pointer_moved(2784.9, 1440.0).unwrap();
        assert_eq!(interaction.cursor, Some((1392, 720)));
        // -0.5 is physical pixel -1, never pixel 0.
        interaction.pointer_moved(-0.5, 0.0).unwrap();
        assert_eq!(interaction.cursor, Some((-1, 0)));

        interaction.surface_changed((960, 540), AUTHORED).unwrap();
        interaction.pointer_moved(696.0, 360.0).unwrap();
        assert_eq!(interaction.cursor, Some((1392, 720)));
    }

    #[test]
    fn a_geometry_change_cancels_the_press_and_a_refused_one_ignores_the_pointer() {
        let mut interaction = InteractionState::new();
        interaction.surface_changed(AUTHORED, AUTHORED).unwrap();
        interaction.pointer_moved(10.0, 10.0).unwrap();
        interaction.armed = Some(PressTarget::Button(0));
        interaction.surface_changed(AUTHORED, AUTHORED).unwrap();
        assert!(interaction.armed.is_none() && interaction.cursor.is_none());

        assert_eq!(
            interaction.surface_changed((1920, 1000), AUTHORED),
            Err(CoordinateError::MalformedScale)
        );
        interaction.armed = Some(PressTarget::Button(0));
        interaction.pointer_moved(10.0, 10.0).unwrap();
        assert!(interaction.armed.is_none() && interaction.cursor.is_none());
    }

    #[test]
    fn a_coordinate_that_cannot_be_mapped_cancels_the_press() {
        let mut interaction = InteractionState::new();
        interaction.surface_changed(AUTHORED, AUTHORED).unwrap();
        for x in [f64::NAN, f64::INFINITY, 1e30] {
            interaction.pointer_moved(10.0, 10.0).unwrap();
            interaction.armed = Some(PressTarget::Button(0));
            assert_eq!(
                interaction.pointer_moved(x, 10.0),
                Err(CoordinateError::CoordinateOutOfRange)
            );
            assert!(interaction.armed.is_none() && interaction.cursor.is_none());
        }
    }

    #[test]
    fn rectangles_are_half_open_and_do_not_overflow() {
        let bounds = Rect { x: -2, y: 3, width: 4, height: 5 };
        assert!(rect_contains_point(&bounds, (-2, 3)));
        assert!(rect_contains_point(&bounds, (1, 7)));
        for point in [(-3, 3), (2, 3), (-2, 2), (-2, 8)] {
            assert!(!rect_contains_point(&bounds, point), "{point:?}");
        }
        let far = Rect { x: i32::MAX, y: 0, width: u32::MAX, height: 1 };
        assert!(rect_contains_point(&far, (i32::MAX, 0)));
    }
}

/// Drops the renderer (releasing every Vulkan resource through `VulkanRenderer::drop`) while the
/// window's platform resources are still alive, before asking the event loop to exit.
///
/// Historical note (issue #28): this used to `mem::forget` the renderer because dropping it
/// segfaulted inside `vkDestroyDevice` on real hardware. The root cause was not a driver or
/// teardown-ordering bug: `VulkanRenderer::new` let ash's `Entry` — which owns the dlopened
/// libvulkan — drop at the end of the constructor, unmapping the Vulkan loader while direct-ICD
/// device calls kept working. The first loader-trampoline call (`vkDestroyDevice`) then jumped
/// into unmapped memory. The renderer now keeps the `Entry` alive for its whole lifetime, and
/// normal drops are safe again.
fn shutdown_renderer(renderer: &mut Option<VulkanRenderer>) {
    *renderer = None;
}
