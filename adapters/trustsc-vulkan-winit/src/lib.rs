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

mod draw_list;
mod manual_capture;
mod offscreen;
#[cfg(test)]
mod primitive_pixel_tests;
mod renderer;
mod verify;

/// The closure type [`App::with_input`] stores.
type InputClosure = Box<dyn FnMut(&mut FrameEvents, &mut FrameInputs) -> AppDirective>;

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use trustsc::input::{
    ActionTrace, AppDirective, trigger_halt_nodes, CoordinateError, DEFAULT_FRAME_EVENT_CAPACITY, FocusKind, FrameEvents, InputEvent, InputQueue,
    FieldBounds, InputResolver, KeyCode, KeyKind, PointerKind, Resolution, SurfaceMapping, TextFields,
    WidgetEvent,
};
use trustsc::realtime::{ButtonBinding, FrameInputs, ScreenBindings, TextInputBinding};
use trustsc::verify_scenario::ScenarioScript;
use trustsc::{
    screen_text::ScreenTextLayout, AuditEvent, CompiledScreenPackage, Framework, GraphicsProfile,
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

/// The closure type [`App::with_audit_sink`] stores.
type AuditSink = Box<dyn FnMut(&AuditEvent)>;

/// The audit side of a run (ADR-031): the host's sink, which receives every event as it is
/// recorded on the framework's bounded trail. Dropping it reports what no sink received, so
/// every way out of a run reports it.
struct AuditRecorder {
    sink: Option<AuditSink>,
    /// Without a sink: events the trail retains that the startup printout has not shown.
    unprinted: u64,
    /// Without a sink: events the full trail did not retain, which no printout can show.
    unretained: u64,
}

impl AuditRecorder {
    fn new(sink: Option<AuditSink>) -> Self {
        Self {
            sink,
            unprinted: 0,
            unretained: 0,
        }
    }

    /// Hands the sink the events recorded before the run, and reports those the trail had
    /// already dropped by then.
    fn replay(&mut self, framework: &Framework) {
        let dropped = framework.dropped_audit_events();
        if dropped > 0 {
            eprintln!("audit_events_dropped_before_run={dropped}");
        }
        match self.sink.as_mut() {
            Some(sink) => framework.audit_events().iter().for_each(sink),
            None => self.unprinted = framework.audit_events().len() as u64,
        }
    }

    /// The startup printout has shown the trail as it stands.
    fn trail_printed(&mut self) {
        self.unprinted = 0;
    }

    /// How many events nothing has received or shown.
    fn not_exported(&self) -> u64 {
        self.unprinted.saturating_add(self.unretained)
    }

    fn record(&mut self, framework: &mut Framework, message: impl Into<String>) {
        let dropped = framework.dropped_audit_events();
        let event = framework.record_and_return_runtime_event(message);
        match self.sink.as_mut() {
            Some(sink) => sink(&event),
            None => {
                if framework.dropped_audit_events() == dropped {
                    self.unprinted = self.unprinted.saturating_add(1);
                } else {
                    self.unretained = self.unretained.saturating_add(1);
                    eprintln!("audit_event_lost sequence={}", event.sequence);
                }
            }
        }
    }
}

impl Drop for AuditRecorder {
    fn drop(&mut self) {
        let not_exported = self.not_exported();
        if not_exported > 0 {
            eprintln!(
                "audit_events_not_exported={not_exported}: no App::with_audit_sink is registered"
            );
        }
    }
}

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
    audit_sink: Option<AuditSink>,
    screen: &'static CompiledScreenPackage,
    screen_digest: Option<&'static str>,
    verification_file: Option<PathBuf>,
    scenario_verification_dir: Option<PathBuf>,
    locale: String,
    realtime: Option<Box<dyn FnMut(&mut FrameInputs)>>,
    input: Option<InputClosure>,
    scenarios: &'static [ScenarioScript],
    scenario_logic: Option<verify::ScenarioLogicFactory>,
}

impl App {
    pub fn new(framework: Framework, screen: &'static CompiledScreenPackage) -> Self {
        Self {
            framework,
            audit_sink: None,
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

    /// Registers the host's audit sink (ADR-031): [`run`](Self::run) calls it once for each
    /// audit event, in sequence order, first for those recorded before the run, also when
    /// `run` then refuses to start, and then for each one as it is recorded. A critical activation reaches the sink before the input
    /// closure sees it, so nothing remains to export when the window closes or after
    /// [`AppDirective::RequestStop`]. The sink also receives events the full in-memory trail
    /// does not retain.
    ///
    /// The toolkit persists nothing: storing the events durably, and detecting and handling a
    /// failure to do so, are the host's. The sink runs on the event loop thread, so a slow one
    /// delays frames. Without a sink, the run reports on stderr how many events it recorded
    /// that nothing received.
    ///
    /// ```no_run
    /// # fn app() -> trustsc_vulkan_winit::App { unimplemented!() }
    /// let (records, persisted) = std::sync::mpsc::channel();
    /// app().with_audit_sink(move |event| {
    ///     // A writer thread owns `persisted` and the device's storage policy.
    ///     if records.send(event.clone()).is_err() {
    ///         eprintln!("audit event {} not persisted", event.sequence);
    ///     }
    /// });
    /// # drop(persisted);
    /// ```
    pub fn with_audit_sink(mut self, sink: impl FnMut(&AuditEvent) + 'static) -> Self {
        self.audit_sink = Some(Box::new(sink));
        self
    }

    /// Registers the application's input closure (ADR-015), invoked once per frame *before* the
    /// realtime closure: drain the [`FrameEvents`] queue, apply the drained events to your own
    /// state (typically a `TextInputModel` per text source), and echo text content back through
    /// [`FrameInputs::set_text`]. Without a closure, interaction events accumulate and are
    /// dropped-and-counted once the bounded queue fills — so [`run`](Self::run) refuses a screen
    /// that declares `TriggerHalt` when no closure is registered.
    ///
    /// A critical activation arrives as [`WidgetEvent::CriticalAction`] (ADR-027 §8). The adapter
    /// records an audit event and executes nothing: **`TriggerHalt` does not stop the loop unless
    /// the closure returns [`AppDirective::RequestStop`]**, after which the current update
    /// completes and the window closes.
    ///
    /// ```no_run
    /// # fn app() -> trustsc_vulkan_winit::App { unimplemented!() }
    /// use trustsc::{AppDirective, SystemEvent, WidgetEvent};
    ///
    /// app().with_input(|events, _inputs| {
    ///     let mut directive = AppDirective::Continue;
    ///     for event in events.drain() {
    ///         if let WidgetEvent::CriticalAction(trace) = event {
    ///             if trace.event == SystemEvent::TriggerHalt {
    ///                 // Demonstrator behaviour, not a clinical policy: what a halt means for a
    ///                 // device, and how it is executed and audited, is the integrator's.
    ///                 directive = AppDirective::RequestStop;
    ///             }
    ///         }
    ///     }
    ///     directive
    /// });
    /// ```
    pub fn with_input(
        mut self,
        closure: impl FnMut(&mut FrameEvents, &mut FrameInputs) -> AppDirective + 'static,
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
        I: FnMut(&mut FrameEvents, &mut FrameInputs) -> AppDirective + 'static,
        R: FnMut(&mut FrameInputs) + 'static,
    {
        self.scenarios = scenarios;
        self.scenario_logic = Some(Box::new(move || {
            let (input, realtime) = logic_factory();
            (
                Box::new(input) as InputClosure,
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
    ///
    /// Every mode first refuses a screen with a `TriggerHalt` control and no
    /// [`with_input`](Self::with_input) closure: nothing could act on the halt (ADR-027 §8).
    pub fn run(mut self, options: RunOptions) -> Result<(), BoxError> {
        // First, so that a run refused below still hands over the events recorded before it.
        let mut audit = AuditRecorder::new(self.audit_sink.take());
        audit.replay(&self.framework);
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

        if self.input.is_none() {
            let halts: Vec<&str> = trigger_halt_nodes(self.screen).collect();
            if !halts.is_empty() {
                return Err(format!(
                    "screen {} declares TriggerHalt on {} but no input closure is registered: the \
                     toolkit does not execute a halt (ADR-027); register App::with_input, handle \
                     WidgetEvent::CriticalAction and, to stop, return AppDirective::RequestStop",
                    self.screen.screen_id,
                    halts.join(", ")
                )
                .into());
            }
        }

        let is_sc_preview =
            self.framework.ui_runtime().config().graphics_profile == GraphicsProfile::VulkanSc;
        if is_sc_preview {
            audit.record(
                &mut self.framework,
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
        audit.trail_printed();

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

        run_windowed(
            &app_name,
            config.width,
            config.height,
            layout,
            bindings,
            frame_inputs,
            self.realtime,
            self.input,
            self.screen,
            self.framework,
            audit,
            options.auto_close_after,
        )
    }
}

/// The platform side of input (ADR-027): the pointer mapping and position, the Shift state and
/// the bounded queue the winit events are translated into. Resolution is the governed
/// [`InputResolver`]'s.
struct InteractionState {
    /// Physical-to-authored transform of the current surface geometry; `None` while that geometry
    /// has no valid one, and then no pointer position is accepted (ADR-027 §3).
    mapping: Option<SurfaceMapping>,
    /// Pointer position in authored coordinates; `None` until a move has been mapped.
    cursor: Option<(i32, i32)>,
    shift: bool,
    /// Control, Alt or Super is held. With Shift this makes a key event `modified`: Enter then
    /// activates nothing (MEDUI-PROFILE-KEYBOARD K02).
    chord: bool,
    queue: InputQueue,
}

impl InteractionState {
    fn new() -> Self {
        Self {
            mapping: None,
            cursor: None,
            shift: false,
            chord: false,
            queue: InputQueue::new(),
        }
    }

    /// Queues a pointer `Cancel` and forgets the pointer position.
    fn cancel_pointer(&mut self) {
        self.cursor = None;
        self.queue.push(InputEvent::Pointer {
            kind: PointerKind::Cancel,
            x: 0,
            y: 0,
        });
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
    /// Without a mapping nothing is queued; a coordinate that cannot be mapped cancels the
    /// pointer.
    fn pointer_moved(&mut self, x: f64, y: f64) -> Result<(), CoordinateError> {
        let Some(mapping) = self.mapping else {
            // Reported, and the pointer cancelled, when the mapping was refused. Queuing a
            // `Cancel` per motion would fill the queue and cost keyboard input.
            return Ok(());
        };
        let point = if x.is_finite() && y.is_finite() {
            // `as` saturates, and a saturated value is refused as out of range.
            mapping.normalize(x.floor() as i64, y.floor() as i64)
        } else {
            Err(CoordinateError::CoordinateOutOfRange)
        };
        match point {
            Ok((x, y)) => {
                self.cursor = Some((x, y));
                self.queue.push(InputEvent::Pointer {
                    kind: PointerKind::Move,
                    x,
                    y,
                });
                Ok(())
            }
            Err(error) => {
                self.cancel_pointer();
                Err(error)
            }
        }
    }

    /// The primary button went down or up. With no mapped position it is no pointer event.
    fn primary_button(&mut self, state: ElementState) {
        let Some((x, y)) = self.cursor else {
            return;
        };
        let kind = match state {
            ElementState::Pressed => PointerKind::Down,
            ElementState::Released => PointerKind::Up,
        };
        self.queue.push(InputEvent::Pointer { kind, x, y });
    }

    /// Also forgets the pointer position: a click needs a fresh one after focus returns.
    fn window_focus_lost(&mut self) {
        self.cursor = None;
        self.queue.push(InputEvent::Focus {
            kind: FocusKind::Leave,
            node: None,
        });
    }

    /// Translates one keyboard event. A synthetic one, which the platform makes up for keys
    /// already held when the window gains or loses focus, is ignored. Enter is queued going down
    /// and coming up, an auto-repeat and a transition with a modifier held marked as such, for
    /// the resolver to give them no effect (MEDUI-PROFILE-KEYBOARD K02). Of every other key only
    /// the presses are queued, and a repeat only of caret movement and deletion, where holding
    /// the key means doing it again: a repeated character, traversal or Escape is dropped.
    fn keyboard(&mut self, state: ElementState, logical_key: &Key, repeat: bool, synthetic: bool) {
        if synthetic {
            return;
        }
        if *logical_key == Key::Named(NamedKey::Enter) {
            let kind = match state {
                ElementState::Pressed => KeyKind::Down,
                ElementState::Released => KeyKind::Up,
            };
            self.queue.push(InputEvent::Key {
                kind,
                code: KeyCode::Commit,
                repeat: repeat && kind == KeyKind::Down,
                modified: self.shift || self.chord,
            });
        } else if state == ElementState::Pressed {
            self.key_pressed(logical_key, repeat);
        }
    }

    /// Translates one pressed key (ADR-027 §1), Enter apart.
    fn key_pressed(&mut self, logical_key: &Key, repeat: bool) {
        let code = match logical_key {
            Key::Named(NamedKey::Tab | NamedKey::Escape) if repeat => return,
            Key::Named(NamedKey::Space) | Key::Character(_) if repeat => return,
            Key::Named(NamedKey::Tab) if self.shift => KeyCode::FocusPrev,
            Key::Named(NamedKey::Tab) => KeyCode::FocusNext,
            Key::Named(NamedKey::Escape) => KeyCode::Cancel,
            Key::Named(NamedKey::Backspace) => KeyCode::DeleteBack,
            Key::Named(NamedKey::Delete) => KeyCode::DeleteForward,
            Key::Named(NamedKey::ArrowLeft) => KeyCode::CaretLeft,
            Key::Named(NamedKey::ArrowRight) => KeyCode::CaretRight,
            Key::Named(NamedKey::Home) => KeyCode::CaretHome,
            Key::Named(NamedKey::End) => KeyCode::CaretEnd,
            Key::Named(NamedKey::Space) => {
                self.queue.push(InputEvent::Text(' '));
                return;
            }
            Key::Character(text) => {
                for character in text.chars() {
                    self.queue.push(InputEvent::Text(character));
                }
                return;
            }
            _ => return,
        };
        self.queue.push(InputEvent::Key {
            kind: KeyKind::Down,
            code,
            repeat,
            modified: false,
        });
    }
}

/// The application's echoed text and each input's bounds (font repertoire and node set), as the
/// resolver sees them. A character outside them therefore never reaches the application.
struct EchoedFields<'a> {
    frame_inputs: &'a FrameInputs,
    inputs: &'a [TextInputBinding],
    bounds: &'a [FieldBounds],
}

impl TextFields for EchoedFields<'_> {
    fn content_len(&self, source: &str) -> u16 {
        self.frame_inputs
            .text(source)
            .map(|text| text.chars().count().min(usize::from(u16::MAX)) as u16)
            .unwrap_or(0)
    }

    fn accepts(&self, node_id: &str, character: char) -> bool {
        self.inputs
            .iter()
            .zip(self.bounds)
            .any(|(input, bounds)| input.node_id == node_id && bounds.check(character).is_ok())
    }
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
    mut input: Option<InputClosure>,
    screen: &'static CompiledScreenPackage,
    mut framework: Framework,
    mut audit: AuditRecorder,
    auto_close_after: Option<Duration>,
) -> Result<(), BoxError> {
    let title = format!("{app_name} - Vulkan");
    let event_loop = EventLoop::new()?;
    let window = WindowBuilder::new()
        .with_title(&title)
        .with_inner_size(LogicalSize::new(width as f64, height as f64))
        .build(&event_loop)?;

    // Taken from the bindings before they move into the renderer: the order the renderer
    // indexes buttons and text inputs by, and each input's bounds.
    let button_targets: Vec<ButtonBinding> = bindings.buttons.clone();
    let input_targets: Vec<TextInputBinding> = bindings.text_inputs.clone();
    let input_bounds: Vec<FieldBounds> = input_targets
        .iter()
        .map(|binding| bindings.field_bounds(binding))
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
    let mut resolver = InputResolver::new(screen);
    // Twice the platform queue, as one platform event yields at most two widget events, plus one
    // for a focus loss the queue had to drop.
    let mut events = FrameEvents::with_capacity(2 * DEFAULT_FRAME_EVENT_CAPACITY + 1);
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
                    report_input_drops(&interaction.queue, &events);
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
                WindowEvent::CursorLeft { .. } => interaction.cancel_pointer(),
                WindowEvent::Focused(false) => interaction.window_focus_lost(),
                WindowEvent::ModifiersChanged(modifiers) => {
                    let state = modifiers.state();
                    interaction.shift = state.shift_key();
                    interaction.chord =
                        state.control_key() || state.alt_key() || state.super_key();
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => interaction.primary_button(state),
                WindowEvent::KeyboardInput {
                    event: key_event,
                    is_synthetic,
                    ..
                } => interaction.keyboard(
                    key_event.state,
                    &key_event.logical_key,
                    key_event.repeat,
                    is_synthetic,
                ),
                WindowEvent::RedrawRequested => {
                    if let Some(active_renderer) = renderer.as_mut() {
                        // Per-frame order (ADR-027 §7): resolve the accepted batch, apply it
                        // (the application echoes text), then the realtime closure, then draw.
                        if interaction.queue.overflowed() {
                            eprintln!(
                                "input_overflow dropped_total={} activation_suppressed=true",
                                interaction.queue.dropped_events()
                            );
                        }
                        let mut halt = None;
                        resolver.resolve(
                            &mut interaction.queue,
                            screen,
                            &EchoedFields {
                                frame_inputs: &frame_inputs,
                                inputs: &input_targets,
                                bounds: &input_bounds,
                            },
                            |resolution| match resolution {
                                Resolution::Widget(event) => {
                                    if let Some(trace) =
                                        deliver(event, &mut framework, &mut audit, &mut events)
                                    {
                                        halt = Some(trace);
                                    }
                                }
                                Resolution::Refused { x, y, error } => {
                                    eprintln!("press_refused x={x} y={y} error={error}");
                                }
                            },
                        );
                        let directive = input.as_mut().map_or(AppDirective::Continue, |input| {
                            input(&mut events, &mut frame_inputs)
                        });
                        if let (Some(trace), AppDirective::Continue) = (halt, directive) {
                            eprintln!(
                                "critical_halt_not_requested node={} sequence={}: the application \
                                 returned Continue and the loop keeps running",
                                trace.node_id, trace.sequence
                            );
                        }
                        resolver.resync(&EchoedFields {
                            frame_inputs: &frame_inputs,
                            inputs: &input_targets,
                            bounds: &input_bounds,
                        });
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
                        let pressed = resolver.pressed_node(screen);
                        let focused = resolver.focused_node();
                        let snapshot = InteractionSnapshot {
                            pressed_button: button_targets
                                .iter()
                                .position(|target| Some(target.node_id) == pressed),
                            focused_input: input_targets
                                .iter()
                                .position(|target| Some(target.node_id) == focused),
                            caret: resolver.caret(),
                            // A text input shows its focus through `focused_input`.
                            focused_button: focused.filter(|id| {
                                input_targets.iter().all(|target| target.node_id != *id)
                            }),
                        };
                        if let Err(error) =
                            active_renderer.draw_frame(&window, &frame_inputs, clock, snapshot)
                        {
                            eprintln!("failed to render frame: {error}");
                            *render_error_for_closure.borrow_mut() = Some(error);
                            report_input_drops(&interaction.queue, &events);
                            shutdown_renderer(&mut renderer);
                            event_loop_window_target.exit();
                        }
                        // The update the application asked to stop in is complete.
                        if directive == AppDirective::RequestStop {
                            println!("application_requested_stop");
                            report_input_drops(&interaction.queue, &events);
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
                        report_input_drops(&interaction.queue, &events);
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

/// Queues one widget event for the application. A critical activation is recorded on the audit
/// trail first (ADR-027 §8); nothing is executed. Returns the trace of a `TriggerHalt`.
fn deliver(
    event: WidgetEvent,
    framework: &mut Framework,
    audit: &mut AuditRecorder,
    events: &mut FrameEvents,
) -> Option<ActionTrace<'static>> {
    let WidgetEvent::CriticalAction(trace) = event else {
        events.push(event);
        return None;
    };
    let description = format!(
        "critical action sequence={} node={} requirement={} event={:?}",
        trace.sequence, trace.node_id, trace.requirement, trace.event
    );
    audit.record(framework, description.clone());
    println!("{description} (runtime audit event recorded)");
    if !events.push(event) {
        // Only an application that leaves events undrained gets here.
        let lost = format!(
            "critical action sequence={} not delivered: widget event queue full",
            trace.sequence
        );
        eprintln!("{lost}");
        audit.record(framework, lost);
    }
    (trace.event == trustsc::SystemEvent::TriggerHalt).then_some(trace)
}

/// Surfaces the bounded queue's overflow counter at exit (ADR-015: a dropped burst is a
/// visible, auditable fact, never a silent one).
fn report_input_drops(queue: &InputQueue, events: &FrameEvents) {
    let dropped = queue
        .dropped_events()
        .saturating_add(events.dropped_events());
    if dropped > 0 {
        println!("input_dropped_events={dropped}");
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

    /// The queued events, in order, as the resolver would receive them.
    fn queued(interaction: &mut InteractionState) -> Vec<InputEvent> {
        let events = interaction.queue.events().to_vec();
        interaction.queue = InputQueue::new();
        events
    }

    const CANCEL: InputEvent = InputEvent::Pointer {
        kind: PointerKind::Cancel,
        x: 0,
        y: 0,
    };

    #[test]
    fn a_geometry_change_cancels_the_press_and_a_refused_one_ignores_the_pointer() {
        let mut interaction = InteractionState::new();
        interaction.surface_changed(AUTHORED, AUTHORED).unwrap();
        interaction.pointer_moved(10.0, 10.0).unwrap();
        queued(&mut interaction);
        interaction.surface_changed(AUTHORED, AUTHORED).unwrap();
        assert_eq!(interaction.cursor, None);
        assert_eq!(queued(&mut interaction), [CANCEL]);

        assert_eq!(
            interaction.surface_changed((1920, 1000), AUTHORED),
            Err(CoordinateError::MalformedScale)
        );
        assert_eq!(queued(&mut interaction), [CANCEL]);
        interaction.pointer_moved(10.0, 10.0).unwrap();
        interaction.primary_button(ElementState::Pressed);
        assert_eq!(interaction.cursor, None);
        assert_eq!(queued(&mut interaction), []);
    }

    #[test]
    fn a_coordinate_that_cannot_be_mapped_cancels_the_press() {
        let mut interaction = InteractionState::new();
        interaction.surface_changed(AUTHORED, AUTHORED).unwrap();
        for x in [f64::NAN, f64::INFINITY, 1e30] {
            interaction.pointer_moved(10.0, 10.0).unwrap();
            queued(&mut interaction);
            assert_eq!(
                interaction.pointer_moved(x, 10.0),
                Err(CoordinateError::CoordinateOutOfRange)
            );
            assert_eq!(interaction.cursor, None);
            assert_eq!(queued(&mut interaction), [CANCEL]);
        }
    }

    #[test]
    fn window_events_are_translated_into_the_platform_vocabulary() {
        let mut interaction = InteractionState::new();
        interaction.surface_changed(AUTHORED, AUTHORED).unwrap();
        queued(&mut interaction);
        interaction.pointer_moved(10.0, 20.0).unwrap();
        interaction.primary_button(ElementState::Pressed);
        interaction.primary_button(ElementState::Released);
        interaction.cancel_pointer();
        interaction.window_focus_lost();
        interaction.key_pressed(&Key::Named(NamedKey::Tab), false);
        interaction.shift = true;
        interaction.key_pressed(&Key::Named(NamedKey::Tab), false);
        interaction.key_pressed(&Key::Named(NamedKey::Escape), false);
        interaction.key_pressed(&Key::Named(NamedKey::Space), false);
        interaction.key_pressed(&Key::Character("ab".into()), false);

        let pointer = |kind| InputEvent::Pointer { kind, x: 10, y: 20 };
        let key = |code| InputEvent::Key {
            kind: KeyKind::Down,
            code,
            repeat: false,
            modified: false,
        };
        assert_eq!(
            queued(&mut interaction),
            [
                pointer(PointerKind::Move),
                pointer(PointerKind::Down),
                pointer(PointerKind::Up),
                CANCEL,
                InputEvent::Focus {
                    kind: FocusKind::Leave,
                    node: None
                },
                key(KeyCode::FocusNext),
                key(KeyCode::FocusPrev),
                key(KeyCode::Cancel),
                InputEvent::Text(' '),
                InputEvent::Text('a'),
                InputEvent::Text('b'),
            ]
        );

        interaction.pointer_moved(10.0, 20.0).unwrap();
        interaction.window_focus_lost();
        queued(&mut interaction);
        interaction.primary_button(ElementState::Pressed);
        assert_eq!(queued(&mut interaction), []);
    }

    const HALT_SCREEN: CompiledScreenPackage =
        critical_screen(&[critical_node(trustsc::SystemEvent::TriggerHalt)]);
    const NOTE_SCREEN: CompiledScreenPackage =
        critical_screen(&[critical_node(trustsc::SystemEvent::NoOp)]);

    const fn critical_screen(nodes: &'static [trustsc::CompiledNode]) -> CompiledScreenPackage {
        CompiledScreenPackage {
            screen_id: "Critical",
            layout: trustsc::LayoutSpec {
                kind: trustsc::LayoutKind::Vertical,
                spacing: 0,
                padding: 0,
            },
            nodes,
            golden_references: &[],
            approved_text_packages: &[],
            approved_font_packages: &[],
            approved_image_packages: &[],
        }
    }

    const fn critical_node(event: trustsc::SystemEvent) -> trustsc::CompiledNode {
        trustsc::CompiledNode {
            id: "halt",
            bounds: trustsc::Rect {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            },
            kind: trustsc::CompiledNodeKind::CriticalButton(trustsc::CriticalButtonSpec {
                requirement_id: "REQ-1",
                text_key: "STR",
                color_token: "Theme.Colors.PrimaryAction",
                on_press: event,
            }),
        }
    }

    fn framework() -> Framework {
        let device =
            trustsc::DeviceContext::new("Acme", "Test", "test", "0.1.0", trustsc::SafetyClass::B)
                .unwrap();
        let id = trustsc::RequirementId::new("REQ-1").unwrap();
        let mut compliance = trustsc::ComplianceProgram::new(device.clone());
        compliance.add_requirement(
            trustsc::Requirement::new(id.clone(), "Halt", "IEC62304-5.2", "Test").unwrap(),
        );
        compliance.add_verification(
            trustsc::VerificationCase::new(
                "VER-1",
                id.clone(),
                trustsc::VerificationMethod::Test,
                "Test",
            )
            .unwrap(),
        );
        trustsc::FrameworkBuilder::new()
            .with_device(device)
            .with_compliance(compliance)
            .with_ui(trustsc::UiSdkConfig::vulkan_class_b(800, 480, 16))
            .add_component(
                trustsc::UiComponent::new(
                    "screen-main",
                    "Test",
                    vec![id],
                )
                .unwrap(),
            )
            .build()
            .expect("framework")
    }

    #[test]
    fn a_halt_screen_without_an_input_closure_is_refused_at_startup() {
        let smoke = || RunOptions {
            headless_smoke: true,
            ..RunOptions::default()
        };
        let refusal = App::new(framework(), &HALT_SCREEN)
            .run(smoke())
            .expect_err("nothing could act on the halt");
        assert!(refusal.to_string().contains("TriggerHalt on halt"), "{refusal}");
        // The windowed mode is refused before any window is created.
        assert!(
            App::new(framework(), &HALT_SCREEN)
                .run(RunOptions::default())
                .is_err()
        );
        App::new(framework(), &HALT_SCREEN)
            .with_input(|_, _| AppDirective::Continue)
            .run(smoke())
            .expect("a registered closure is accepted");
        App::new(framework(), &NOTE_SCREEN)
            .run(smoke())
            .expect("NoOp needs no closure");
    }

    #[test]
    fn every_critical_activation_is_audited_then_queued_and_never_executed() {
        let mut framework = framework();
        let mut events = FrameEvents::with_capacity(2);
        let mut audit = AuditRecorder::new(None);
        for (sequence, event) in [
            (1, trustsc::SystemEvent::NoOp),
            (2, trustsc::SystemEvent::TriggerHalt),
            (3, trustsc::SystemEvent::TriggerHalt),
        ] {
            let activation = WidgetEvent::CriticalAction(ActionTrace {
                node_id: "halt",
                requirement: "REQ-1",
                event,
                sequence,
            });
            let halt = deliver(activation, &mut framework, &mut audit, &mut events);
            assert_eq!(halt.is_some(), event == trustsc::SystemEvent::TriggerHalt);
        }
        assert_eq!(events.drain().count(), 2);
        let audit = framework.audit_export();
        for sequence in 1..=3 {
            assert!(
                audit.contains(&format!("critical action sequence={sequence} node=halt")),
                "{audit}"
            );
        }
        assert!(audit.contains("sequence=3 not delivered"), "{audit}");
    }

    #[test]
    fn enter_is_queued_with_repeat_and_modifiers_marked_and_never_synthetic() {
        use ElementState::{Pressed, Released};
        let mut interaction = InteractionState::new();
        let enter = Key::Named(NamedKey::Enter);
        interaction.keyboard(Pressed, &enter, false, false);
        interaction.keyboard(Pressed, &enter, true, false);
        interaction.keyboard(Released, &enter, false, false);
        interaction.keyboard(Pressed, &enter, false, true);
        interaction.keyboard(Released, &enter, false, true);
        let commit = |kind, repeat, modified| InputEvent::Key {
            kind,
            code: KeyCode::Commit,
            repeat,
            modified,
        };
        assert_eq!(
            queued(&mut interaction),
            [
                commit(KeyKind::Down, false, false),
                commit(KeyKind::Down, true, false),
                commit(KeyKind::Up, false, false),
            ]
        );
        // Shift, or Control, Alt or Super, at either end marks the transition.
        for (shift, chord) in [(true, false), (false, true)] {
            interaction.shift = shift;
            interaction.chord = chord;
            interaction.keyboard(Pressed, &enter, false, false);
            interaction.keyboard(Released, &enter, false, false);
            assert_eq!(
                queued(&mut interaction),
                [
                    commit(KeyKind::Down, false, true),
                    commit(KeyKind::Up, false, true)
                ]
            );
        }
        interaction.shift = false;
        interaction.chord = false;

        // Other keys: presses only, and a repeat only of caret movement and deletion.
        let tab = Key::Named(NamedKey::Tab);
        interaction.keyboard(Pressed, &tab, true, false);
        interaction.keyboard(Released, &tab, false, false);
        interaction.keyboard(Pressed, &tab, false, true);
        interaction.keyboard(Pressed, &Key::Named(NamedKey::Escape), true, false);
        interaction.keyboard(Pressed, &Key::Character("a".into()), true, false);
        interaction.keyboard(Pressed, &Key::Named(NamedKey::Space), true, false);
        assert_eq!(queued(&mut interaction), []);
        for (named, code) in [
            (NamedKey::Backspace, KeyCode::DeleteBack),
            (NamedKey::Delete, KeyCode::DeleteForward),
            (NamedKey::ArrowLeft, KeyCode::CaretLeft),
        ] {
            interaction.keyboard(Pressed, &Key::Named(named), true, false);
            assert_eq!(
                queued(&mut interaction),
                [InputEvent::Key {
                    kind: KeyKind::Down,
                    code,
                    repeat: true,
                    modified: false,
                }]
            );
        }
    }

    /// For a screen without text inputs.
    struct NoFields;

    impl TextFields for NoFields {
        fn content_len(&self, _source: &str) -> u16 {
            0
        }

        fn accepts(&self, _node_id: &str, _character: char) -> bool {
            false
        }
    }

    #[test]
    fn a_halt_activated_by_keyboard_takes_the_audited_path() {
        use ElementState::{Pressed, Released};
        let mut framework = framework();
        let mut events = FrameEvents::with_capacity(4);
        let mut audit = AuditRecorder::new(None);
        let mut interaction = InteractionState::new();
        // No surface mapping: the pointer is refused, the keyboard is not.
        let mut resolver = InputResolver::new(&HALT_SCREEN);
        interaction.keyboard(Pressed, &Key::Named(NamedKey::Tab), false, false);
        interaction.keyboard(Pressed, &Key::Named(NamedKey::Enter), false, false);
        interaction.keyboard(Released, &Key::Named(NamedKey::Enter), false, false);
        let mut halt = None;
        resolver.resolve(&mut interaction.queue, &HALT_SCREEN, &NoFields, |resolution| {
            if let Resolution::Widget(event) = resolution {
                halt = deliver(event, &mut framework, &mut audit, &mut events);
            }
        });
        assert_eq!(halt.map(|trace| trace.sequence), Some(1));
        assert_eq!(events.len(), 1);
        assert!(framework
            .audit_export()
            .contains("critical action sequence=1 node=halt"));
    }

    /// A sink and the messages it received.
    fn collecting_sink() -> (Rc<RefCell<Vec<AuditEvent>>>, impl FnMut(&AuditEvent)) {
        let received = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&received);
        (received, move |event: &AuditEvent| {
            sink.borrow_mut().push(event.clone())
        })
    }

    #[test]
    fn the_sink_receives_every_event_even_when_the_trail_is_full() {
        let mut framework = framework();
        let before = framework.audit_events().to_vec();
        let (received, sink) = collecting_sink();
        let mut recorder = AuditRecorder::new(Some(Box::new(sink)));
        recorder.replay(&framework);
        assert_eq!(*received.borrow(), before);

        // More activations than the default trail retains.
        let mut events = FrameEvents::with_capacity(1);
        let total = trustsc::DEFAULT_AUDIT_CAPACITY as u64;
        for sequence in 1..=total {
            let activation = WidgetEvent::CriticalAction(ActionTrace {
                node_id: "halt",
                requirement: "REQ-1",
                event: trustsc::SystemEvent::TriggerHalt,
                sequence,
            });
            deliver(activation, &mut framework, &mut recorder, &mut events);
            events.drain().for_each(drop);
            // Received at once, so any way out of the run leaves nothing to export.
            assert!(received
                .borrow()
                .last()
                .is_some_and(|event| event.message.contains(&format!("sequence={sequence} "))));
        }

        assert_eq!(framework.dropped_audit_events(), before.len() as u64);
        let received = received.borrow();
        assert_eq!(received.len() as u64, before.len() as u64 + total);
        assert!(received.windows(2).all(|pair| pair[1].sequence == pair[0].sequence + 1));
        assert_eq!(recorder.not_exported(), 0);
    }

    #[test]
    fn without_a_sink_the_events_nothing_received_are_counted() {
        let mut framework = framework();
        let mut recorder = AuditRecorder::new(None);
        let before = framework.audit_events().len() as u64;
        recorder.replay(&framework);
        // A run refused here would report the events recorded before it.
        assert_eq!(recorder.not_exported(), before);
        recorder.trail_printed();
        recorder.record(&mut framework, "first");
        recorder.record(&mut framework, "second");
        assert_eq!(recorder.not_exported(), 2);
    }

    #[test]
    fn an_event_the_full_trail_did_not_keep_stays_counted_after_the_printout() {
        let mut framework = framework();
        let mut recorder = AuditRecorder::new(None);
        // The default trail, filled to its capacity.
        for _ in framework.audit_events().len()..trustsc::DEFAULT_AUDIT_CAPACITY {
            framework.record_runtime_event("filler");
        }
        recorder.record(&mut framework, "not retained");
        recorder.trail_printed();
        assert_eq!(recorder.not_exported(), 1);
    }

    #[test]
    fn a_refused_run_still_hands_the_sink_the_events_recorded_before_it() {
        let headless = RunOptions {
            headless_smoke: true,
            ..RunOptions::default()
        };
        let invalid = RunOptions {
            bake_verification: true,
            ..RunOptions::default()
        };
        for (screen, options) in [(&HALT_SCREEN, headless), (&NOTE_SCREEN, invalid)] {
            let (received, sink) = collecting_sink();
            let app = App::new(framework(), screen).with_audit_sink(sink);
            let before = app.framework.audit_events().to_vec();
            app.run(options).expect_err("refused");
            assert_eq!(*received.borrow(), before);
        }
    }

    #[test]
    fn a_run_hands_the_sink_the_events_recorded_before_it() {
        let (received, sink) = collecting_sink();
        let app = App::new(framework(), &NOTE_SCREEN).with_audit_sink(sink);
        let before = app.framework.audit_events().to_vec();
        app.run(RunOptions {
            headless_smoke: true,
            ..RunOptions::default()
        })
        .expect("headless run");
        assert!(!before.is_empty());
        assert_eq!(*received.borrow(), before);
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
