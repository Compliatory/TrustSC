//! ADR-016 `--verify-ui` run mode (wave W6, epic #91): wires the offscreen render path (§1), the
//! pure check engine `trustsc-ui-verify` (§2/§3), and the scenario plane (§4) into [`crate::App`] as
//! a verification run mode symmetric with `--headless-smoke`. Per locale: render the compiled
//! screen's static truth offscreen, run every `trustsc-ui-verify` check against it, replay every
//! registered scenario (capturing and re-checking each named step), and write the schema v1
//! evidence report (§5) plus PPM captures under the given directory. The outcomes are reconciled
//! with the obligations derived from the compiled screen and the request, and are baked into, or
//! compared with, the screen's committed `verification.json` (base capture) and each scenario's
//! `scenario-verification.json`. Returns a
//! [`VerifyUiError`] if any check or scenario step failed, or the reconciliation or that
//! comparison did — only after every report has been written, so CI can still upload the evidence
//! on failure.

use std::{fmt, fs, path::{Path, PathBuf}};

use trustsc::input::FrameEvents;
use trustsc::CompiledNode;
use trustsc::realtime::{FrameInputs, ScreenBindings};
use trustsc::screen_text::ScreenTextLayout;
use trustsc::verify_scenario::{ScenarioScript, ScenarioStep, ScenarioTrace, run_scenario};
use trustsc_ui_verify::evidence::{Asset, Producer, aggregate_evidence};
use trustsc_ui_verify::{
    CheckKind, CheckOutcome, CheckPayload, CheckResult, FrameExpectations, FramePixels,
    ExpectKind, Expectation, Ground, ObligationKey, Observation, PlannedCapture, ReconciliationSummary,
    RequestedScenario,
    RunIdentity, ScenarioTraceRow, Scope, TOOL_NAME, TOOL_VERSION, VerificationReport,
    derive_evidence, emit_evidence_json, emit_report_json, emit_scenario_verification,
    emit_screen_verification,
    enumerate_obligations, needs_ground, reconcile, render_scopes, sha256_hex, uniform_ground,
    unrequested_locales, verification_differences, verify_frame,
};

use crate::offscreen::OffscreenRenderer;
use crate::renderer::{
    BoxError, InteractionSnapshot, OFFSCREEN_PIXEL_FORMAT_NAME, SHADER_ARTIFACTS, WallClock,
    clear_color_bytes,
};
use crate::App;

/// The fixed clock the base (non-scenario) capture pins for `Clock` nodes — determinism the same
/// way a scenario's own `clock` field pins its captures (ADR-016 §1/§4): identical screen +
/// locale + inputs + backend always renders identical bytes.
pub(crate) const VERIFY_BASE_CLOCK: WallClock = WallClock {
    year: 2026,
    month: 1,
    day: 1,
    hours: 12,
    minutes: 0,
    seconds: 0,
};

/// Why a `--verify-ui` run did not pass. [`crate::App::run_from_env`] exits with
/// [`exit_code`](Self::exit_code); a caller of [`crate::App::run`] gets it as the boxed error.
#[derive(Debug)]
pub enum VerifyUiError {
    /// A check, a scenario step or the reconciliation failed.
    Failed(String),
    /// The request cannot be honoured as written.
    Usage(BoxError),
    /// The run could not be carried out: no device, an unreadable or unapproved package, a file
    /// that cannot be written.
    CouldNotRun(BoxError),
}

impl VerifyUiError {
    /// 0 is a pass; these are the other three.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Failed(_) => 1,
            Self::Usage(_) => 2,
            Self::CouldNotRun(_) => 3,
        }
    }

    /// `error` as it is if it already says which kind it is, else a run that could not happen.
    pub(crate) fn classify(error: BoxError) -> Self {
        match error.downcast::<Self>() {
            Ok(classified) => *classified,
            Err(other) => Self::CouldNotRun(other),
        }
    }
}

impl fmt::Display for VerifyUiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(message) => f.write_str(message),
            Self::Usage(error) => write!(f, "usage: {error}"),
            Self::CouldNotRun(error) => write!(f, "verification could not run: {error}"),
        }
    }
}

impl std::error::Error for VerifyUiError {}

fn usage(error: impl Into<BoxError>) -> BoxError {
    Box::new(VerifyUiError::Usage(error.into()))
}

/// One executed check, with what its obligation key needs.
struct Executed {
    locale: String,
    /// `None` for the base capture.
    scenario: Option<&'static str>,
    /// The capture label, `None` for the base capture and for a binding.
    capture: Option<String>,
    /// The expectation step of a binding.
    step: Option<u32>,
    node: String,
    check: CheckKind,
    outcome: CheckOutcome,
}

fn record(
    executed: &mut Vec<Executed>,
    locale: &str,
    step: Option<(&'static str, &str)>,
    checks: &[CheckResult],
) {
    executed.extend(checks.iter().map(|check| Executed {
        locale: locale.to_string(),
        scenario: step.map(|(scenario, _)| scenario),
        capture: step.map(|(_, label)| label.to_string()),
        step: None,
        node: check.node_id.clone(),
        check: check.kind,
        outcome: check.outcome,
    }));
}

fn keyed<'a>(
    screen: &'a trustsc::CompiledScreenPackage,
    executed: &'a [Executed],
) -> Vec<(ObligationKey<'a>, CheckOutcome)> {
    executed
        .iter()
        .map(|row| {
            let key = ObligationKey {
                screen: screen.screen_id,
                node: &row.node,
                check: row.check,
                scope: Scope::of(screen, &row.locale),
                scenario: row.scenario,
                capture: row.capture.as_deref(),
                step: row.step,
            };
            (key, row.outcome)
        })
        .collect()
}

fn requested_scenarios(scenarios: &[&ScenarioScript]) -> Vec<RequestedScenario<'static>> {
    scenarios
        .iter()
        .map(|scenario| RequestedScenario {
            id: scenario.id,
            captures: scenario
                .steps
                .iter()
                .filter_map(|step| match step {
                    ScenarioStep::Capture { label } => Some(*label),
                    _ => None,
                })
                .collect(),
            expectations: scenario.steps.iter().enumerate().filter_map(expectation).collect(),
        })
        .collect()
}

fn expectation((step, scripted): (usize, &ScenarioStep)) -> Option<Expectation<'static>> {
    let (kind, source, value) = match *scripted {
        ScenarioStep::ExpectText { source, value } => (ExpectKind::Text, source, value.to_string()),
        ScenarioStep::ExpectStatus { source, value } => {
            (ExpectKind::Status, source, value.to_string())
        }
        ScenarioStep::ExpectNumber { source, value } => {
            (ExpectKind::Number, source, value.to_string())
        }
        ScenarioStep::Event(_) | ScenarioStep::Advance { .. } | ScenarioStep::Capture { .. } => {
            return None;
        }
    };
    Some(Expectation { step: step as u32, kind, source, value })
}

/// Which locales `--verify-ui` verifies. `Default` preserves existing single-locale behavior for
/// callers that never touch this flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocaleSelection {
    /// The single locale [`crate::App::with_locale`] configured (or `en-US` if never called).
    Default,
    /// Every locale the default standard text package declares
    /// ([`trustsc::TextPackage::locales`]) — added automatically as new locales are baked in.
    All,
    /// An explicit, caller-supplied list.
    List(Vec<String>),
}

impl Default for LocaleSelection {
    fn default() -> Self {
        LocaleSelection::Default
    }
}

pub(crate) type ScenarioClosures = (
    crate::InputClosure,
    Box<dyn FnMut(&mut FrameInputs)>,
);
/// A factory [`crate::App::with_scenarios`] calls once per scenario replay to build a *fresh*
/// pair of closures — see that method's doc comment for why freshness matters.
pub(crate) type ScenarioLogicFactory = Box<dyn Fn() -> ScenarioClosures>;

/// Drives the whole `--verify-ui` run for one [`App`]: resolves locales, then per locale renders
/// the base capture, runs the check suite, replays every applicable scenario, and writes the
/// report. Consumes `app` — verification is a terminal run mode, like `--headless-smoke`.
pub(crate) fn run_verify(
    app: App,
    dir: &Path,
    locales: &LocaleSelection,
    scenario_filter: Option<&str>,
    medui_evidence_out: Option<&Path>,
    bake_verification: bool,
) -> Result<(), BoxError> {
    let App {
        framework,
        screen,
        screen_digest,
        verification_file,
        scenario_verification_dir,
        locale: default_locale,
        scenarios,
        scenario_logic,
        ..
    } = app;

    // The envelope of an earlier run must not outlive a run that does not replace it.
    let evidence_path = medui_evidence_out.map(|out| {
        out.join(format!(
            "{}.medui-evidence.json",
            sanitize_path_component(screen.screen_id)
        ))
    });
    if let Some(path) = &evidence_path {
        match fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {error}", path.display()).into());
            }
            _ => {}
        }
    }
    let scenarios_to_run = select_scenarios(scenarios, scenario_filter).map_err(usage)?;

    let standard_package = trustsc::default_standard_text_package()?;
    let display_packages = trustsc::default_display_text_packages()?;
    let image_packages = trustsc::default_image_packages()?;

    let mut resolved_locales = resolve_locales(locales, &default_locale, &standard_package)?;
    if screen.draws_text() {
        let approved = screen.approved_text_packages;
        if let Some(locale) = resolved_locales
            .iter()
            .find(|locale| !approved.iter().any(|approval| approval.locale == locale.as_str()))
        {
            return Err(usage(format!(
                "screen {} is not approved for locale {locale}",
                screen.screen_id
            )));
        }
    }
    let requested: Vec<&str> = resolved_locales.iter().map(String::as_str).collect();
    let locales_not_requested: Vec<String> = unrequested_locales(screen, &requested)
        .into_iter()
        .map(str::to_string)
        .collect();
    // A screen that draws no text owes one locale-free set of outcomes: it is rendered once.
    if !screen.draws_text() {
        resolved_locales.truncate(1);
    }
    let requested: Vec<&str> = resolved_locales.iter().map(String::as_str).collect();

    // Decided before anything renders, so that a request that cannot be honoured stops early.
    let verification = plan_verification_file(
        screen,
        screen_digest,
        verification_file,
        &requested,
        bake_verification,
    )?;
    let mut scenario_verifications = Vec::new();
    if let Some(root) = &scenario_verification_dir {
        for scenario in &scenarios_to_run {
            let path = scenario_verification_path(root, scenario.id)?;
            let plan = plan_verification_file(
                screen,
                screen_digest,
                Some(path),
                &requested,
                bake_verification,
            )?;
            scenario_verifications.push((*scenario, plan));
        }
    }

    let device = framework.device().clone();
    let trace_rows_gov = framework.trace_rows();
    let config = framework.ui_runtime().config().clone();
    let app_name = framework.identity().name.clone();

    // ADR-016 §5 documents evidence under generated/verification/<app>/<locale>/, keyed by the
    // device's software item, not the screen id (two different applications could compile the
    // same screen id) and not framework.identity(), which is a fixed "TrustSC" + crate version
    // shared by every application, never per-app.
    let screen_dir = dir.join(&device.software_item);
    let mut any_failure = false;
    for problem in scenarios_to_run.iter().flat_map(|scenario| scenario.problems()) {
        eprintln!("verify-ui: {problem}");
        any_failure = true;
    }

    // Planned from the compiled scenario scripts, before anything renders.
    let replayed: &[&ScenarioScript] =
        if scenario_logic.is_some() { &scenarios_to_run } else { &[] };
    let planned = planned_captures(&resolved_locales, replayed);
    let mut observations: Vec<Observation> = Vec::new();
    let mut evidence_backend = None;

    // Owed before anything renders, from the compiled screen and the request alone.
    let scenario_requests = requested_scenarios(&scenarios_to_run);
    let obligations: Vec<ObligationKey> =
        enumerate_obligations(screen, &requested, &scenario_requests).collect();
    let mut executed: Vec<Executed> = Vec::new();

    for locale in &resolved_locales {
        let layout = ScreenTextLayout::from_screen(screen, standard_package.clone(), locale)?;
        let bindings = ScreenBindings::from_screen(
            screen,
            standard_package.clone(),
            display_packages.clone(),
            &image_packages,
            locale,
        )?;
        let frame_inputs_template = FrameInputs::from_bindings(&bindings)?;

        // Static text nodes only (Label/Button/CriticalButton): dynamic content (Clock,
        // NumericDisplay, StatusIndicator, TextInput) has no compile-time-known glyph count, so
        // TextPresence is skipped for them here — GoldenBounds/ChromeColor/InkContainment still
        // fully cover their geometry and color.
        let mut glyph_counts: Vec<(&'static str, u32, u32)> = Vec::new();
        for node in screen.nodes {
            if node.kind.text_key().is_some() {
                if let Some(run) = layout.find_run(node.id) {
                    let compiled = standard_package.find_run(&run.run_id).ok_or_else(|| {
                        format!("run {} is not in the text package", run.run_id)
                    })?;
                    let lines = standard_package.measure_run(compiled)?.lines;
                    glyph_counts.push((node.id, run.commands.len() as u32, lines));
                }
            }
        }

        let mut renderer =
            OffscreenRenderer::new(&app_name, layout, bindings, config.width, config.height)?;
        let device_name = renderer.device_name().to_string();
        let backend_id = normalize_backend_id(&device_name);
        evidence_backend = Some(backend_id.clone());

        let locale_dir = screen_dir.join(locale);
        fs::create_dir_all(&locale_dir)?;

        let base_inputs = frame_inputs_template.clone();
        renderer.draw_frame(&base_inputs, VERIFY_BASE_CLOCK, InteractionSnapshot::default())?;
        let base_captured = renderer.read_pixels()?;

        let screenshot_bytes =
            encode_ppm(base_captured.width, base_captured.height, &base_captured.rgba);
        fs::write(locale_dir.join("screenshot.ppm"), &screenshot_bytes)?;
        let screenshot_sha256 = sha256_hex(&screenshot_bytes);

        // Tier 2 (ADR-016 §3): baselines are lavapipe-only. On any other backend the ColorHash
        // check reports NoBaseline, never a pass; here that also means we never load (or
        // bootstrap) a baseline file for a backend it was never meant to describe.
        let baseline_path = screen_dir.join("baselines").join("lavapipe").join(format!("{locale}.txt"));
        let baselines = if backend_id == "lavapipe" {
            load_baselines(&baseline_path)?
        } else {
            Vec::new()
        };
        let baseline_already_existed = baseline_path.exists();

        let mut expectations = FrameExpectations::new(clear_color_bytes());
        for (node_id, count, lines) in &glyph_counts {
            expectations = expectations
                .with_glyph_count(*node_id, *count)
                .with_line_count(*node_id, *lines);
        }
        for (node_id, hex) in &baselines {
            expectations = expectations.with_color_hash_baseline(node_id.clone(), hex.clone());
        }

        let driven_captures = scenario_logic.is_some() && !scenarios_to_run.is_empty();
        for node in screen.nodes {
            if screen.golden_references.iter().any(|entry| entry.node_id == node.id)
                && uniform_ground(screen.nodes, node).is_none()
            {
                println!(
                    "verify-ui: screen={} node={} has a golden reference but no uniform ground: ground-based checks are not claimed",
                    screen.screen_id, node.id
                );
            }
            if needs_ground(screen, node, driven_captures) {
                let ground = resolve_ground(screen.nodes, node, clear_color_bytes())?;
                expectations = expectations.with_ground(node.id, ground);
            }
        }
        // In a scenario capture the application's replayed logic feeds the data-driven content. Every
        // node is declared driven, whatever the scenario fed, so that the set of checks does not
        // depend on run data; the engine keeps the kinds ADR-026 lists.
        let mut driven_expectations = expectations.clone();
        for node in screen.nodes {
            driven_expectations = driven_expectations.with_driven_node(node.id);
        }

        let base_pixels = FramePixels {
            width: base_captured.width,
            height: base_captured.height,
            rgba: &base_captured.rgba,
        };
        let mut checks: Vec<CheckResult> = verify_frame(screen, base_pixels, &expectations);
        observe(&mut observations, &base_capture(locale), &checks);
        let locale_start = executed.len();
        record(&mut executed, locale, None, &checks);

        // Bootstrap: the very first lavapipe run for this (screen, locale) has no committed
        // baseline, so every ColorHash check above reported NoBaseline (never a pass). Writing
        // one now from what was just measured is what "self-bootstrapping" means here — a human
        // still reviews and commits the file; this only ever happens when none exists yet.
        let mut bootstrapped_this_run = false;
        if backend_id == "lavapipe" && !baseline_already_existed {
            bootstrapped_this_run = bootstrap_baselines(&baseline_path, &checks)?;
            if bootstrapped_this_run {
                println!(
                    "verify-ui: bootstrapped lavapipe ColorHash baselines for screen={} locale={} at {}",
                    screen.screen_id,
                    locale,
                    baseline_path.display()
                );
            }
        }

        let mut scenario_traces: Vec<ScenarioTraceRow> = Vec::new();
        if let Some(factory) = &scenario_logic {
            for scenario in scenarios_to_run.iter().copied() {
                let (mut input_closure, mut realtime_closure) = factory();
                let mut events = FrameEvents::new();
                let mut scenario_inputs = frame_inputs_template.clone();
                let scenario_clock = scenario_wall_clock(scenario);

                let mut capture_error: Option<BoxError> = None;
                let trace: ScenarioTrace = run_scenario(
                    scenario,
                    &mut events,
                    &mut scenario_inputs,
                    &mut *input_closure,
                    &mut *realtime_closure,
                    |label, frame_inputs| {
                        if capture_error.is_some() {
                            return;
                        }
                        let outcome = (|| -> Result<(), BoxError> {
                            renderer.draw_frame(
                                frame_inputs,
                                scenario_clock,
                                InteractionSnapshot::default(),
                            )?;
                            let captured = renderer.read_pixels()?;
                            let step_bytes =
                                encode_ppm(captured.width, captured.height, &captured.rgba);
                            fs::write(
                                locale_dir.join(format!(
                                    "step-{}-{}.ppm",
                                    sanitize_path_component(scenario.id),
                                    sanitize_path_component(label)
                                )),
                                &step_bytes,
                            )?;
                            let step_pixels = FramePixels {
                                width: captured.width,
                                height: captured.height,
                                rgba: &captured.rgba,
                            };
                            let mut step_checks = verify_frame(screen, step_pixels, &driven_expectations);
                            observe(
                                &mut observations,
                                &step_capture(locale, scenario, label),
                                &step_checks,
                            );
                            record(&mut executed, locale, Some((scenario.id, label)), &step_checks);
                            for check in &mut step_checks {
                                check.check_id =
                                    format!("{}::{label}::{}", scenario.id, check.check_id);
                            }
                            checks.extend(step_checks);
                            // The marker was reached and its frame rendered and checked.
                            executed.push(Executed {
                                locale: locale.clone(),
                                scenario: Some(scenario.id),
                                capture: Some(label.to_string()),
                                step: None,
                                node: String::new(),
                                check: CheckKind::ScenarioCapture,
                                outcome: CheckOutcome::Pass,
                            });
                            Ok(())
                        })();
                        if let Err(error) = outcome {
                            capture_error = Some(error);
                        }
                    },
                );

                if let Some(error) = capture_error {
                    return Err(error);
                }

                for step in &trace.steps {
                    scenario_traces.push(ScenarioTraceRow {
                        scenario_id: trace.scenario_id.to_string(),
                        step_index: step.index as u32,
                        description: step.description.clone(),
                        expected: step.expected.clone().unwrap_or_default(),
                        observed: step.observed.clone().unwrap_or_default(),
                        passed: step.passed,
                    });
                }
                if !trace.passed {
                    any_failure = true;
                }
                // One binding outcome per expectation step the replay reported.
                executed.extend(trace.steps.iter().filter_map(|step| {
                    let expected = expectation((step.index, scenario.steps.get(step.index)?))?;
                    Some(Executed {
                        locale: locale.clone(),
                        scenario: Some(scenario.id),
                        capture: None,
                        step: Some(expected.step),
                        node: expected.source.to_string(),
                        check: CheckKind::ScenarioBinding,
                        outcome: if step.passed { CheckOutcome::Pass } else { CheckOutcome::Fail },
                    })
                }));
            }
        }

        let report_trace_rows: Vec<trustsc_ui_verify::TraceRow> = trace_rows_gov
            .iter()
            .map(|gov_row| {
                let check_ids: Vec<String> = checks
                    .iter()
                    .filter(|check| check.requirement_id.as_deref() == Some(gov_row.requirement_id.as_str()))
                    .map(|check| check.check_id.clone())
                    .collect();
                trustsc_ui_verify::TraceRow {
                    requirement_id: gov_row.requirement_id.clone(),
                    verification_ids: gov_row.verification_ids.clone(),
                    check_ids,
                }
            })
            .collect();

        let failed_checks = checks.iter().filter(|check| check.outcome == CheckOutcome::Fail).count();
        if failed_checks > 0 {
            any_failure = true;
        }

        println!(
            "verify-ui screen={} locale={} backend={} checks={} failed={} scenarios={} bootstrapped_baselines={}",
            screen.screen_id,
            locale,
            backend_id,
            checks.len(),
            failed_checks,
            scenarios_to_run.len(),
            bootstrapped_this_run
        );

        let scope = Scope::of(screen, locale);
        let rows = keyed(screen, &executed[locale_start..]);
        let owed = obligations.iter().copied().filter(|key| key.scope == scope);
        let reconciliation = ReconciliationSummary::from(&reconcile(screen, owed, &rows));

        let report = VerificationReport {
            tool_name: TOOL_NAME.to_string(),
            tool_version: TOOL_VERSION.to_string(),
            software_item: device.software_item.clone(),
            safety_class: device.safety_class.to_string(),
            screen_id: screen.screen_id.to_string(),
            locale: locale.clone(),
            surface_width: base_captured.width,
            surface_height: base_captured.height,
            backend_id,
            device_name,
            pixel_format: OFFSCREEN_PIXEL_FORMAT_NAME.to_string(),
            clock: wall_clock_iso(VERIFY_BASE_CLOCK),
            screenshot_file: "screenshot.ppm".to_string(),
            screenshot_sha256,
            checks,
            scenario_traces,
            trace_rows: report_trace_rows,
            locales_not_requested: locales_not_requested.clone(),
            reconciliation,
        };
        fs::write(locale_dir.join("report.json"), emit_report_json(&report))?;
    }

    let rows = keyed(screen, &executed);
    let reconciliation = reconcile(screen, obligations.iter().copied(), &rows);
    let problems = reconciliation.problems();
    for problem in &problems {
        eprintln!("verify-ui: {problem}");
    }
    println!(
        "verify-ui reconcile screen={} obligations={} problems={} informational_no_baseline={} unmeasured={} locales_not_requested={}",
        screen.screen_id,
        reconciliation.obligations,
        problems.len(),
        reconciliation.informational_no_baseline.len(),
        reconciliation.unmeasured.len(),
        locales_not_requested.join(",")
    );
    any_failure |= !problems.is_empty();

    // A failed run bakes nothing, so decide on the run alone, before any file differs.
    let run_failed = any_failure;
    any_failure |= !settle_verification_file(
        &format!("screen={}", screen.screen_id),
        verification,
        run_failed,
        |digest| emit_screen_verification(screen, digest, &shader_digests(), &rows),
    )?;
    for (scenario, plan) in scenario_verifications {
        let Some(requested) =
            scenario_requests.iter().find(|requested| requested.id == scenario.id)
        else {
            continue;
        };
        let script_digest = sha256_hex(scenario.canonical_text().as_bytes());
        any_failure |= !settle_verification_file(
            &format!("scenario={}", scenario.id),
            plan,
            run_failed,
            |digest| {
                emit_scenario_verification(
                    screen,
                    digest,
                    &shader_digests(),
                    requested,
                    &script_digest,
                    &rows,
                )
            },
        )?;
    }

    // Reported, never part of the exit code: the checks above are the verdict of the run.
    if let (Some(path), Some(backend)) = (&evidence_path, evidence_backend) {
        // Without a digest the identity is malformed, and the derivation refuses.
        let artifact = screen_digest.unwrap_or_default();
        let run = run_identity(artifact, &backend, config.width, config.height);
        let written = derive_evidence(screen, &run, &planned, &observations)
            .map_err(BoxError::from)
            .and_then(|evidence| {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(path, emit_evidence_json(&evidence))?;
                Ok(evidence)
            });
        match written {
            Ok(evidence) => println!(
                "medui-evidence screen={} obligations={} rows={} excluded={} aggregate={:?} artifact={artifact} file={}",
                screen.screen_id,
                evidence.obligations.len(),
                evidence.rows.len(),
                evidence.excluded,
                aggregate_evidence(&evidence.obligations, &evidence.rows),
                path.display()
            ),
            Err(error) => println!(
                "medui-evidence screen={} not written: {error}",
                screen.screen_id
            ),
        }
    }

    if any_failure {
        return Err(Box::new(VerifyUiError::Failed(format!(
            "ui verification failed for screen {} — see reports under {}",
            screen.screen_id,
            dir.display()
        ))));
    }

    Ok(())
}

/// `<root>/<id>/scenario-verification.json`. The id is the directory name as written: one that
/// would have to be rewritten is refused, since two such ids could then share a file.
fn scenario_verification_path(root: &Path, id: &str) -> Result<PathBuf, BoxError> {
    if sanitize_path_component(id) != id {
        return Err(format!(
            "scenario id {id:?} cannot name its evidence directory: use letters, digits, `-` and `_`"
        )
        .into());
    }
    Ok(root.join(id).join("scenario-verification.json"))
}

/// What a run is to do with the screen's committed `verification.json`.
#[derive(Debug)]
enum VerificationFile<'a> {
    Bake { path: PathBuf, digest: &'a str },
    /// `committed` is `None` when the declared file does not exist, which fails the run.
    Compare { path: PathBuf, digest: &'a str, committed: Option<String> },
    Skip(String),
}

/// The file covers every approved locale of the screen, so a run over fewer can neither bake nor
/// compare it. `path` is what [`App::with_verification_file`] declared.
fn plan_verification_file<'a>(
    screen: &trustsc::CompiledScreenPackage,
    digest: Option<&'a str>,
    path: Option<PathBuf>,
    requested: &[&str],
    bake: bool,
) -> Result<VerificationFile<'a>, BoxError> {
    let Some(path) = path else {
        if bake {
            return Err(usage("--bake-verification needs App::with_verification_file"));
        }
        return Ok(VerificationFile::Skip("the application declares no file".to_string()));
    };
    let left_out: Vec<&str> = render_scopes(screen)
        .into_iter()
        .filter_map(|scope| match scope {
            Scope::Locale(locale) if !requested.contains(&locale) => Some(locale),
            _ => None,
        })
        .collect();
    if !left_out.is_empty() {
        let reason = format!("approved locales not requested: {}", left_out.join(","));
        if bake {
            return Err(usage(format!("--bake-verification needs --locales=all; {reason}")));
        }
        return Ok(VerificationFile::Skip(reason));
    }
    let Some(digest) = digest else {
        return Err(format!(
            "{} needs the screen digest: call App::with_screen_digest",
            path.display()
        )
        .into());
    };
    if bake {
        return Ok(VerificationFile::Bake { path, digest });
    }
    let committed = match fs::read_to_string(&path) {
        Ok(committed) => Some(committed),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("{}: {error}", path.display()).into()),
    };
    Ok(VerificationFile::Compare { path, digest, committed })
}

/// Bakes or compares one committed file, `current` rendering it for the screen digest. `false`
/// when the committed file differs from the run.
fn settle_verification_file(
    subject: &str,
    plan: VerificationFile<'_>,
    run_failed: bool,
    current: impl FnOnce(&str) -> String,
) -> Result<bool, BoxError> {
    match plan {
        VerificationFile::Skip(reason) => {
            println!("verification-file {subject} not compared: {reason}");
        }
        VerificationFile::Bake { path, digest } => {
            if run_failed {
                eprintln!("verify-ui: {} not baked: the run failed", path.display());
            } else {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&path, current(digest))
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                println!("verification-file {subject} baked file={}", path.display());
            }
        }
        VerificationFile::Compare { path, digest, committed } => {
            let differences = match &committed {
                Some(committed) => verification_differences(committed, &current(digest)),
                None => vec!["no committed file".to_string()],
            };
            for difference in &differences {
                eprintln!("verify-ui: {}: {difference}", path.display());
            }
            if differences.is_empty() {
                println!("verification-file {subject} matches file={}", path.display());
            } else {
                eprintln!(
                    "verify-ui: {} differs from this run; if intended, re-bake it with --bake-verification and review the diff",
                    path.display()
                );
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn shader_digests() -> Vec<(&'static str, String)> {
    SHADER_ARTIFACTS.iter().map(|(id, bytes)| (*id, sha256_hex(bytes))).collect()
}

fn base_capture(locale: &str) -> PlannedCapture {
    PlannedCapture {
        locale: locale.to_string(),
        scenario: None,
        capture: "base".to_string(),
    }
}

/// The scenario digest covers the `Debug` rendering of the compiled script: every field of every
/// step, scoped to this producer and build.
fn step_capture(locale: &str, scenario: &ScenarioScript, label: &str) -> PlannedCapture {
    PlannedCapture {
        locale: locale.to_string(),
        scenario: Some(sha256_hex(format!("{scenario:?}").as_bytes())),
        capture: format!("{}/{label}", scenario.id),
    }
}

/// Every capture the run is to make: per locale, the base frame and each scripted capture step.
fn planned_captures(locales: &[String], scenarios: &[&ScenarioScript]) -> Vec<PlannedCapture> {
    let mut planned = Vec::new();
    for locale in locales {
        planned.push(base_capture(locale));
        for scenario in scenarios {
            for step in scenario.steps {
                if let ScenarioStep::Capture { label } = step {
                    planned.push(step_capture(locale, scenario, label));
                }
            }
        }
    }
    planned
}

fn observe(observations: &mut Vec<Observation>, capture: &PlannedCapture, checks: &[CheckResult]) {
    observations.extend(checks.iter().map(|check| Observation {
        capture: capture.clone(),
        node: check.node_id.clone(),
        check: check.kind.as_str().to_string(),
        outcome: check.outcome,
    }));
}

fn run_identity(artifact: &str, backend: &str, width: u32, height: u32) -> RunIdentity {
    let assets = trustsc::PACKAGE_DOCUMENTS
        .iter()
        .chain(SHADER_ARTIFACTS.iter())
        .map(|(id, bytes)| Asset {
            id: id.to_string(),
            digest: sha256_hex(bytes),
        })
        .collect();
    // Backend ids are `[a-z0-9-]` (`normalize_backend_id`), so none of these needs escaping.
    let configuration = format!(
        "{{\"backend\":\"{backend}\",\"format\":\"{OFFSCREEN_PIXEL_FORMAT_NAME}\",\"producerVersion\":\"{TOOL_VERSION}\",\"surface\":[{width},{height}]}}"
    );
    RunIdentity {
        contract: env!("TRUSTSC_CONTRACT_COMMIT").to_string(),
        producer: Producer {
            name: TOOL_NAME.to_string(),
            version: TOOL_VERSION.to_string(),
            source: env!("TRUSTSC_BUILD_COMMIT").to_string(),
        },
        artifact: artifact.to_string(),
        assets,
        backend: backend.to_string(),
        configuration: sha256_hex(configuration.as_bytes()),
    }
}

/// The colour of a node's [`uniform_ground`]. Refused for a node without one, which `needs_ground`
/// never asks for, and for a panel whose token does not resolve.
fn resolve_ground(
    nodes: &[CompiledNode],
    node: &CompiledNode,
    clear: [u8; 4],
) -> Result<[u8; 4], String> {
    match uniform_ground(nodes, node) {
        None => Err(format!("node {} has no single ground", node.id)),
        Some(Ground::Clear) => Ok(clear),
        Some(Ground::Panel { id, color_token }) => {
            let rgba = trustsc::resolve_color_token(color_token).ok_or_else(|| {
                format!("panel {id} references unknown theme color token {color_token}")
            })?;
            Ok(rgba.map(|component| (component * 255.0).round() as u8))
        }
    }
}

/// The registered scenarios a run mode replays: all of them, or the one `--scenario=<id>` names.
pub(crate) fn select_scenarios(
    scenarios: &'static [ScenarioScript],
    scenario_filter: Option<&str>,
) -> Result<Vec<&'static ScenarioScript>, BoxError> {
    let Some(id) = scenario_filter else {
        return Ok(scenarios.iter().collect());
    };
    let filtered: Vec<&ScenarioScript> =
        scenarios.iter().filter(|scenario| scenario.id == id).collect();
    if filtered.is_empty() {
        return Err(format!(
            "--scenario={id} does not match any scenario registered with App::with_scenarios"
        )
        .into());
    }
    Ok(filtered)
}

/// Parses the value of `--locales=`: the keyword `all`, or a comma-separated list of locale tags.
/// Entries are taken as written, never trimmed or case-folded; one outside the grammar of
/// [`trustsc::is_locale_tag`], an empty one included, is a [`trustsc::MALFORMED_LOCALE_TAG`]
/// [`trustsc::ValidationError`].
pub(crate) fn parse_locale_selection(value: &str) -> trustsc::TrustScResult<LocaleSelection> {
    // The keyword comes first: `all` would also pass the grammar.
    if value == "all" {
        return Ok(LocaleSelection::All);
    }
    let mut list: Vec<String> = Vec::new();
    for entry in value.split(',') {
        trustsc::validate_locale_tag("--locales entry", entry)?;
        if list.iter().any(|earlier| earlier == entry) {
            return Err(trustsc::ValidationError::new(format!(
                "--locales names {entry} twice"
            )));
        }
        list.push(entry.to_string());
    }
    Ok(LocaleSelection::List(list))
}

/// Expands a [`LocaleSelection`] into the concrete locale list a run mode loops over.
pub(crate) fn resolve_locales(
    locales: &LocaleSelection,
    default_locale: &str,
    standard_package: &trustsc::TextPackage,
) -> Result<Vec<String>, BoxError> {
    let resolved = match locales {
        LocaleSelection::Default => vec![default_locale.to_string()],
        LocaleSelection::All => standard_package.locales(),
        LocaleSelection::List(list) => list.clone(),
    };
    if resolved.is_empty() {
        return Err("no locales resolved — the standard text package declares none".into());
    }
    Ok(resolved)
}

pub(crate) fn scenario_wall_clock(scenario: &ScenarioScript) -> WallClock {
    WallClock {
        year: scenario.clock.year,
        month: scenario.clock.month,
        day: scenario.clock.day,
        hours: scenario.clock.hours,
        minutes: scenario.clock.minutes,
        seconds: scenario.clock.seconds,
    }
}

/// Renders `rgba` (tightly packed RGBA8) as a binary PPM (P6), dropping the alpha channel —
/// PPM is RGB-only and this is host-side evidence output, not a runtime path (ADR-005 boundary
/// unaffected).
pub(crate) fn encode_ppm(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
    bytes.reserve((width as usize) * (height as usize) * 3);
    for pixel in rgba.chunks_exact(4) {
        bytes.extend_from_slice(&pixel[0..3]);
    }
    bytes
}

/// Sanitizes an authored scenario id or step label for safe use as one path component: any
/// character that is not alphanumeric, `-` or `_` becomes `_` (so a literal `.` or `/` can never
/// reach the filesystem call, which also rules out a `..` component), and an empty result falls
/// back to `_`. Scenario ids and labels are compiled from authored TOML (ADR-016 §4), not runtime
/// input, but this still guards evidence writes against ever escaping `locale_dir`.
pub(crate) fn sanitize_path_component(value: &str) -> String {
    let sanitized: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "_".to_string()
    } else {
        sanitized
    }
}

/// Parses the deterministic `node_id<TAB>hex` baseline format (sorted by node id when
/// [`bootstrap_baselines`] writes one) — a hand-rolled format instead of adding a JSON dependency
/// to this crate for one small file. A missing file is not an error: it means "not bootstrapped
/// yet", handled by the caller.
fn load_baselines(path: &Path) -> Result<Vec<(String, String)>, BoxError> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format!("{}: {error}", path.display()).into());
        }
    };
    let mut baselines = Vec::with_capacity(contents.lines().count());
    for (index, line) in contents.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, '\t');
        let node_id = parts
            .next()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{}: line {} is missing a node id", path.display(), index + 1))?;
        let hex = parts
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{}: line {} is missing a hash", path.display(), index + 1))?;
        baselines.push((node_id.to_string(), hex.to_string()));
    }
    Ok(baselines)
}

/// Writes a fresh baseline file from every `ColorHash` check's measured hash, sorted by node id
/// for a deterministic file. Returns `false` (writes nothing) when there is nothing to baseline —
/// a screen with no `ColorHash`-annotated golden references.
fn bootstrap_baselines(path: &Path, checks: &[CheckResult]) -> Result<bool, BoxError> {
    let mut rows: Vec<(String, String)> = checks
        .iter()
        .filter_map(|check| match &check.payload {
            CheckPayload::ColorHash { measured_hex, .. } => {
                Some((check.node_id.clone(), measured_hex.clone()))
            }
            _ => None,
        })
        .collect();
    if rows.is_empty() {
        return Ok(false);
    }
    rows.sort();

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut contents = String::new();
    for (node_id, hex) in rows {
        contents.push_str(&node_id);
        contents.push('\t');
        contents.push_str(&hex);
        contents.push('\n');
    }
    fs::write(path, contents)?;
    Ok(true)
}

/// Maps a Vulkan device name to the stable backend identity evidence is pinned against. Lavapipe
/// (Mesa's Vulkan software rasterizer, the CI reference backend) reports its device name as
/// `llvmpipe (LLVM ...)` after its rasterization core; every other name is lowercased with
/// non-alphanumeric runs collapsed to single dashes (e.g. `Apple M2` -> `apple-m2`).
pub(crate) fn normalize_backend_id(device_name: &str) -> String {
    if device_name.starts_with("llvmpipe") {
        return "lavapipe".to_string();
    }
    let mut normalized = String::with_capacity(device_name.len());
    let mut last_was_dash = true; // suppresses a leading dash
    for character in device_name.chars() {
        if character.is_ascii_alphanumeric() {
            normalized.push(character.to_ascii_lowercase());
            last_was_dash = false;
        } else if !last_was_dash {
            normalized.push('-');
            last_was_dash = true;
        }
    }
    while normalized.ends_with('-') {
        normalized.pop();
    }
    normalized
}

fn wall_clock_iso(clock: WallClock) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        clock.year, clock.month, clock.day, clock.hours, clock.minutes, clock.seconds
    )
}

#[cfg(test)]
mod tests {
    use trustsc::CompiledNodeKind;
    use super::*;

    #[test]
    fn ground_is_the_panel_underneath_else_the_clear_colour() {
        let rect = |x, y, width, height| trustsc::Rect { x, y, width, height };
        let panel = |id, bounds, color_token| CompiledNode {
            id,
            bounds,
            kind: CompiledNodeKind::Panel(trustsc::PanelSpec { color_token }),
        };
        let label = |bounds| CompiledNode {
            id: "label",
            bounds,
            kind: CompiledNodeKind::Label(trustsc::LabelSpec {
                text_key: "STR",
                color_token: "Theme.Colors.Title",
            }),
        };
        let clear = [1, 2, 3, 255];
        let nodes = [
            panel("outer", rect(0, 0, 100, 100), "Theme.Colors.TopbarBackground"),
            panel("inner", rect(0, 0, 50, 50), "Theme.Colors.PrimaryAction"),
        ];

        // The topmost containing panel wins; edges touching are inside.
        assert_eq!(resolve_ground(&nodes, &label(rect(0, 0, 50, 50)), clear), Ok([36, 102, 204, 255]));
        assert_eq!(resolve_ground(&nodes, &label(rect(60, 60, 10, 10)), clear), Ok([15, 23, 41, 255]));
        assert_eq!(resolve_ground(&nodes, &label(rect(100, 0, 10, 10)), clear), Ok(clear));
        assert_eq!(resolve_ground(&[], &label(rect(0, 0, 10, 10)), clear), Ok(clear));
        assert!(resolve_ground(&nodes, &label(rect(40, 40, 20, 20)), clear).is_err());
        let unknown = [panel("bad", rect(0, 0, 10, 10), "Theme.Colors.Nope")];
        assert!(resolve_ground(&unknown, &label(rect(0, 0, 10, 10)), clear).is_err());
    }

    #[test]
    fn locales_argument_is_all_or_a_list_of_well_formed_tags() {
        assert_eq!(parse_locale_selection("all"), Ok(LocaleSelection::All));
        assert_eq!(
            parse_locale_selection("en-US,fr-FR"),
            Ok(LocaleSelection::List(vec!["en-US".into(), "fr-FR".into()]))
        );
        for value in ["", "en_US", "en-US,", "en-US, fr-FR", "EN-us ", " all", "en-US,,fr-FR"] {
            let error = parse_locale_selection(value).expect_err(value);
            assert_eq!(error.code(), Some(trustsc::MALFORMED_LOCALE_TAG), "{value:?}");
        }
    }

    #[test]
    fn a_repeated_locale_is_refused() {
        assert!(parse_locale_selection("en-US,en-US").is_err());
    }

    #[test]
    fn exit_codes_tell_failure_usage_and_could_not_run_apart() {
        let failed: BoxError = Box::new(VerifyUiError::Failed("x".to_string()));
        assert_eq!(VerifyUiError::classify(failed).exit_code(), 1);
        assert_eq!(VerifyUiError::classify(usage("x")).exit_code(), 2);
        assert_eq!(VerifyUiError::classify("no device".into()).exit_code(), 3);
    }

    #[test]
    fn captures_are_planned_per_locale_from_the_scripts() {
        static SCRIPT: ScenarioScript = ScenarioScript {
            id: "flow",
            requirement_ids: &[],
            clock: trustsc::verify_scenario::ScenarioClock {
                year: 2026,
                month: 1,
                day: 1,
                hours: 0,
                minutes: 0,
                seconds: 0,
            },
            steps: &[
                ScenarioStep::Capture { label: "a" },
                ScenarioStep::Advance { frames: 1 },
                ScenarioStep::Capture { label: "b" },
            ],
        };
        let locales = ["en-US".to_string(), "fr-FR".to_string()];
        let planned = planned_captures(&locales, &[&SCRIPT]);
        let names: Vec<&str> = planned.iter().map(|c| c.capture.as_str()).collect();
        assert_eq!(names, ["base", "flow/a", "flow/b", "base", "flow/a", "flow/b"]);
        assert_eq!(planned[1].scenario.as_ref().map(String::len), Some(64));
    }

    #[test]
    fn the_run_identity_is_well_formed() {
        let run = run_identity("", "lavapipe", 800, 480);
        assert_eq!(run.contract.len(), 40);
        let mut ids: Vec<&str> = run.assets.iter().map(|asset| asset.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), run.assets.len());
        assert!(ids.contains(&"image/acme-logo"));
        assert_ne!(run.configuration, run_identity("", "lavapipe", 801, 480).configuration);
    }

    #[test]
    fn a_partial_or_digestless_request_cannot_bake_the_verification_file() {
        static APPROVED: [trustsc::PackageApproval; 2] = [
            trustsc::PackageApproval { locale: "en-US", package_id: "font", sha256: [0; 32] },
            trustsc::PackageApproval { locale: "fr-FR", package_id: "font", sha256: [0; 32] },
        ];
        static NODES: [CompiledNode; 1] = [CompiledNode {
            id: "caption",
            bounds: trustsc::Rect { x: 0, y: 0, width: 1, height: 1 },
            kind: CompiledNodeKind::Label(trustsc::LabelSpec {
                text_key: "STR",
                color_token: "Theme.Colors.Title",
            }),
        }];
        static SCREEN: trustsc::CompiledScreenPackage = trustsc::CompiledScreenPackage {
            screen_id: "NoSuchScreen",
            layout: trustsc::LayoutSpec {
                kind: trustsc::LayoutKind::Vertical,
                spacing: 0,
                padding: 0,
            },
            nodes: &NODES,
            golden_references: &[],
            approved_text_packages: &APPROVED,
            approved_font_packages: &[],
            approved_image_packages: &[],
        };
        let file = || Some(PathBuf::from("/nonexistent/verification.json"));
        let plan = |digest, locales: &[&str], bake| {
            plan_verification_file(&SCREEN, digest, file(), locales, bake)
                .map_err(|error| VerifyUiError::classify(error).exit_code())
        };
        let all = ["en-US", "fr-FR"];
        assert!(matches!(
            plan(Some("ab"), &all, false),
            Ok(VerificationFile::Compare { committed: None, .. })
        ));
        assert!(matches!(plan(Some("ab"), &all[..1], false), Ok(VerificationFile::Skip(_))));
        let undeclared = |bake| {
            plan_verification_file(&SCREEN, Some("ab"), None, &all, bake)
                .map_err(|error| VerifyUiError::classify(error).exit_code())
        };
        assert!(matches!(undeclared(false), Ok(VerificationFile::Skip(_))));
        assert!(matches!(undeclared(true), Err(2)));
        assert!(matches!(plan(Some("ab"), &all, true), Ok(VerificationFile::Bake { .. })));
        assert!(matches!(plan(Some("ab"), &all[..1], true), Err(2)));
        assert!(matches!(plan(None, &all, true), Err(3)));
    }

    #[test]
    fn a_scenario_id_names_its_directory_as_written_or_is_refused() {
        let root = Path::new("r");
        assert_eq!(
            scenario_verification_path(root, "ack-flow_2").expect("plain id"),
            Path::new("r/ack-flow_2/scenario-verification.json")
        );
        for id in ["a/b", "a.b", "..", ""] {
            assert!(scenario_verification_path(root, id).is_err(), "{id:?}");
        }
    }

    #[test]
    fn encodes_a_minimal_ppm_dropping_alpha() {
        let rgba = [10, 20, 30, 255, 40, 50, 60, 128];
        let ppm = encode_ppm(2, 1, &rgba);
        assert_eq!(ppm, b"P6\n2 1\n255\n\x0a\x14\x1e\x28\x32\x3c".to_vec());
    }

    #[test]
    fn sanitize_path_component_passes_through_ordinary_ids() {
        assert_eq!(sanitize_path_component("ack-flow_typed"), "ack-flow_typed");
    }

    #[test]
    fn sanitize_path_component_neutralizes_traversal_and_separators() {
        assert_eq!(sanitize_path_component("../../etc/passwd"), "______etc_passwd");
        assert_eq!(sanitize_path_component("a/b"), "a_b");
        assert_eq!(sanitize_path_component(".."), "__");
        assert_eq!(sanitize_path_component(""), "_");
    }

    #[test]
    fn normalizes_lavapipe_and_other_device_names() {
        assert_eq!(normalize_backend_id("llvmpipe (LLVM 17.0.0, 256 bits)"), "lavapipe");
        assert_eq!(normalize_backend_id("Apple M2"), "apple-m2");
        assert_eq!(normalize_backend_id("NVIDIA GeForce RTX 4090"), "nvidia-geforce-rtx-4090");
    }

    #[test]
    fn formats_wall_clock_as_iso8601_utc() {
        assert_eq!(
            wall_clock_iso(WallClock { year: 2026, month: 1, day: 1, hours: 12, minutes: 0, seconds: 0 }),
            "2026-01-01T12:00:00Z"
        );
    }

    /// A per-process, per-thread unique temp path component: `cargo test` runs tests
    /// concurrently within one process, so a PID alone is not enough to keep two tests (or two
    /// runs racing a stale leftover) from colliding on the same path.
    fn unique_temp_name(label: &str) -> String {
        format!("{label}-{:?}-{}", std::thread::current().id(), std::process::id())
    }

    #[test]
    fn baseline_round_trip_bootstraps_then_loads() {
        let dir = std::env::temp_dir().join(unique_temp_name("trustsc-verify-baseline-test"));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("en-US.txt");
        let checks = vec![CheckResult {
            check_id: "sedation-index::color_hash".to_string(),
            node_id: "sedation-index".to_string(),
            kind: trustsc_ui_verify::CheckKind::ColorHash,
            requirement_id: None,
            outcome: CheckOutcome::NoBaseline,
            payload: CheckPayload::ColorHash {
                expected_hex: None,
                measured_hex: "abc123".to_string(),
            },
        }];

        assert!(bootstrap_baselines(&path, &checks).expect("bootstrap should succeed"));
        let loaded = load_baselines(&path).expect("baseline file should parse");
        assert_eq!(loaded, vec![("sedation-index".to_string(), "abc123".to_string())]);

        fs::remove_dir_all(&dir).expect("test temp dir should be removable");
    }

    #[test]
    fn missing_baseline_file_loads_as_empty_not_an_error() {
        let path = std::env::temp_dir()
            .join(unique_temp_name("trustsc-verify-baseline-does-not-exist"))
            .with_extension("txt");
        let _ = fs::remove_file(&path);
        assert_eq!(load_baselines(&path).expect("missing file is not an error"), Vec::new());
    }
}
