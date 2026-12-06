//! Runs the pinned `Compliatory/MedUI` conformance cases against this implementation.
//!
//! Every expectation is read from the pinned checkout's `case.json` — never from a hand-written
//! copy here — so a change to the shared contract shows up as a failure rather than as a silent
//! divergence between the two repositories.
//!
//! `MEDUI-DEC-005` requires that a consumer "must not silently skip a claimed phase". Two rules
//! follow from that and are enforced below:
//!
//! - CI, which does have the pinned checkout, *fails* when it is missing rather than skipping.
//!   A developer without the checkout gets an explicit skip notice; `CI=1` turns that into a
//!   hard error, so the evidence-producing run can never be vacuous.
//! - Every capability claimed by `medui-conformance.toml` must be backed by at least one pinned
//!   case that actually executed, and the claim must name a phase this harness knows how to
//!   observe. Claiming a phase with no adapter fails the suite instead of passing silently.
//! - A pinned position is checked against the precision the manifest declares, per
//!   `spec/diagnostics.md`. A phase claimed at reduced precision is still claimed, and reporting
//!   more position than declared is a failure, so precision cannot move without a manifest edit.
//!
//! - A case this implementation does not pass is not a silent skip: [`KNOWN_FAILURES`] is the one
//!   reviewed list, each entry naming the open issue that owns the fix, and the run fails both for
//!   an unlisted failure and for a listed case that passes. A case whose `inputs` member no check
//!   reads yet is reported as not judged ([`KNOWN_NOT_JUDGED`]), never as passed (#237).
//!
//! A valid case that pins `expected.compiled` (MEDUI-DEC-009) is also compared with what `resolve_layout`
//! compiles: the surface and the node set exactly, the order only between overlapping nodes, and the
//! goldens as a set keyed by node (#243).
//!
//! One adapter per phase calls exactly the production entry points that phase names:
//!
//! - `syntax`: `parse`.
//! - `semantics`: `parse`, then `analyze` with the case's `inputs` and nothing else.
//! - `layout`: `parse`; then `analyze` over names collected from the source itself, so that it
//!   cannot report a missing token or locale, then `resolve_layout` on the declared surface or none.
//! - `safety`: `parse`, then `validate_safety` only.

use std::{
    collections::BTreeSet,
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};

use trustsc_conformance_support::{
    Json, Manifest, Positions, assert_checkout_matches, conformance_root, repo_root,
};
use trustsc_text_static::layout::{clock_characters, date_characters};
use trustsc_ui::{ClockFormat, CvCheckKind};
use trustsc_ui_dsl_authoring::{
    ALIGNMENTS, CLOCK_FORMATS, DISTRIBUTIONS, SYSTEM_EVENTS, VERTICAL_ALIGNMENTS,
    Diagnostic, KeyMeasurement, NodeKind, ScreenDefinition, ScreenItem, SemanticInputs, SemanticTextPackage,
    SuppliedText, analyze, check_supplied_text_budget, code, local_code, parse, resolve_layout, row_schema, validate_safety, widget_catalog,
};

/// Phases this harness can genuinely observe. Anything else claimed in `medui-conformance.toml`
/// is a claim without an adapter behind it.
const RUNNABLE_CAPABILITIES: &[&str] = &["syntax", "semantics", "layout", "safety"];

#[test]
fn pinned_shared_conformance_cases() {
    let manifest = Manifest::read(&repo_root().join("medui-conformance.toml"));

    assert_supported_claims(&manifest);

    let Some(root) = conformance_root() else {
        return;
    };
    assert_checkout_matches(&root, &manifest.commit);

    let cases = load_cases(&root);
    assert!(
        !cases.is_empty(),
        "no conformance cases found under {}; is MEDUI_CONFORMANCE_DIR pointing at a \
         Compliatory/MedUI checkout?",
        root.display()
    );

    let mut executed = BTreeSet::new();
    let mut skipped = Vec::new();
    let mut judgements = Vec::new();
    for case in &cases {
        if manifest.capabilities.contains(&case.phase) {
            let judgement = judge(case, &manifest);
            if judgement == Judgement::Passed {
                executed.insert(case.phase.clone());
            }
            judgements.push((case, judgement));
        } else {
            skipped.push(format!("{} ({})", case.id, case.phase));
        }
    }
    assert_known_outcomes(&judgements);

    for capability in &manifest.capabilities {
        assert!(
            executed.contains(capability),
            "capability `{capability}` is claimed, but no case in the pinned contract exercised \
             it. Either the pin is wrong or the claim is unsupported."
        );
    }

    let counts = RUNNABLE_CAPABILITIES
        .iter()
        .map(|phase| {
            let count = cases
                .iter()
                .filter(|case| case.phase == *phase && manifest.capabilities.contains(&case.phase))
                .count();
            format!("{phase} {count}")
        })
        .collect::<Vec<_>>()
        .join(" / ");
    eprintln!("MedUI conformance: per phase: {counts}");

    eprintln!(
        "MedUI conformance: {} claimed / {} compiler case(s) at {}; claimed {:?}; unclaimed and not asserted: {}",
        cases.len() - skipped.len(),
        cases.len(),
        manifest.commit,
        manifest.capabilities,
        if skipped.is_empty() {
            "none".to_string()
        } else {
            skipped.join(", ")
        }
    );
}

fn assert_supported_claims(manifest: &Manifest) {
    for capability in &manifest.capabilities {
        assert!(
            RUNNABLE_CAPABILITIES.contains(&capability.as_str()),
            "medui-conformance.toml claims `{capability}`, but this harness can only observe \
             {RUNNABLE_CAPABILITIES:?}. Add the adapter that checks that phase's normalized \
             observations before claiming it."
        );
    }
}

/// What running one case came to.
#[derive(Debug, PartialEq)]
enum Judgement {
    /// This implementation's observation is what the case pins.
    Passed,
    /// It is not, and nothing about the case's inputs excuses that.
    Failed { message: String, observed: String },
    /// The case carries an input no adapter consumes yet, and the observation is either an
    /// acceptance (which proves nothing about a rule that needs the input) or a disagreement that
    /// may stem from not reading it. Never counted as a pass.
    NotJudged { reason: String, observed: String },
}

/// The `inputs` members this harness hands to a check that reads them. A member in
/// [`Case::logical_inputs`] that is not listed here is parsed and kept, but nothing yet looks at it,
/// so a case carrying it cannot be judged (#237). Listing a member moves its cases out of
/// [`KNOWN_NOT_JUDGED`] into the verdicts, which that list's test enforces.
const CONSUMED_LOGICAL_INPUTS: &[&str] = &["lineMetrics", "textMeasurements"];

/// The budget reads `lineMetrics` and `textMeasurements` together and only in the `layout` phase:
/// one without the other, or either in another phase, is read by no check, whatever [`CONSUMED_LOGICAL_INPUTS`] says.
fn is_unpaired(case: &Case, name: &str) -> bool {
    matches!(name, "lineMetrics" | "textMeasurements")
        && (case.phase != "layout" || supplied_text(case).is_none())
}

/// Runs `case` and classifies the outcome; a panic of an assertion is its failure.
fn judge(case: &Case, manifest: &Manifest) -> Judgement {
    let outcome = catch_unwind(AssertUnwindSafe(|| run_case(case, manifest))).map_err(|panic| {
        panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("a panic without a message")
            .to_string()
    });
    classify(case, outcome, observed_signature(case))
}

/// What this implementation reported for the case, as `accepted` or its diagnostics in order
/// (`CODE@line:column`). A known failure is recorded with this, so that it can only fail the way
/// it was reviewed to: a different report, a missing source or a crash is a new failure.
fn observed_signature(case: &Case) -> String {
    let observed = catch_unwind(AssertUnwindSafe(|| {
        let source = fs::read(&case.source)
            .map_err(|error| format!("unobservable: {:?} does not read: {error}", case.source))?;
        let (screen, diagnostics) = observe(case, &source);
        Ok::<_, String>(if diagnostics.is_empty() {
            // An accepted source whose compiled screen differs says which observable does.
            let differing = case
                .compiled
                .as_ref()
                .zip(screen.as_ref())
                .map(|(expected, screen)| compiled_differences(expected, screen))
                .unwrap_or_default();
            // The messages carry the observed and pinned values, so a known failure can only
            // differ in the way it was reviewed.
            if differing.is_empty() {
                "accepted".to_string()
            } else {
                let messages = differing.iter().map(|(_, message)| message.as_str());
                format!("accepted, compiled differs: {}", messages.collect::<Vec<_>>().join("; "))
            }
        } else {
            diagnostics
                .iter()
                .map(|d| {
                    format!("{}@{}:{}", d.code, d.line.unwrap_or(0), d.column.unwrap_or(0))
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
    }));
    match observed {
        Ok(Ok(signature)) | Ok(Err(signature)) => signature,
        Err(_) => "unobservable: the adapter panicked".to_string(),
    }
}

/// The judgement of an observation: `Ok` when it is what the case pins, else the failure message.
/// `observed` is [`observed_signature`].
fn classify(case: &Case, outcome: Result<(), String>, observed: String) -> Judgement {
    let unread = case
        .logical_inputs
        .names()
        .into_iter()
        .filter(|name| !CONSUMED_LOGICAL_INPUTS.contains(name) || is_unpaired(case, name))
        .collect::<Vec<_>>();
    match outcome {
        Ok(()) if unread.is_empty() || !case.expect_valid => Judgement::Passed,
        Ok(()) => Judgement::NotJudged {
            reason: format!("accepted, but nothing reads its `{}` input", unread.join("`, `")),
            observed,
        },
        Err(message) if unread.is_empty() => Judgement::Failed { message, observed },
        Err(message) => Judgement::NotJudged {
            reason: format!("nothing reads its `{}` input: {message}", unread.join("`, `")),
            observed,
        },
    }
}

fn run_case(case: &Case, manifest: &Manifest) {
    let source = fs::read(&case.source).unwrap_or_else(|error| {
        panic!("{}: source {:?} should read: {error}", case.id, case.source)
    });

    assert_case_observation(case, manifest, &source);
}

fn assert_case_observation(case: &Case, manifest: &Manifest, source: &[u8]) {
    let (screen, diagnostics) = observe(case, source);
    if !case.clock_renderings.is_empty() {
        assert_clock_renderings(case, source, screen.as_ref());
    }
    if case.expect_valid {
        assert!(
            screen.is_some() && diagnostics.is_empty(),
            "{}: this implementation rejected a source the pinned contract accepts: {diagnostics:?}",
            case.id
        );
        if let (Some(expected), Some(screen)) = (&case.compiled, screen.as_ref()) {
            let problems = compiled_differences(expected, screen);
            assert!(
                problems.is_empty(),
                "{}: the compiled screen is not the pinned one (MEDUI-DEC-009):\n  {}",
                case.id,
                problems.iter().map(|(_, message)| message.as_str()).collect::<Vec<_>>().join("\n  ")
            );
        }
    } else {
        assert!(
            !diagnostics.is_empty(),
            "{}: this implementation accepted a source the pinned contract rejects",
            case.id
        );
        assert_diagnostics(case, &diagnostics, manifest);
    }
}

/// Checks the pinned `clockRenderings`: for every parsed `Clock`, the rendering pinned for the
/// name the source spells must be what the runtime's character producers give for the
/// [`ClockFormat`] the parser mapped that name to. Every pinned format must be exercised.
fn assert_clock_renderings(case: &Case, source: &[u8], screen: Option<&ScreenDefinition>) {
    let screen = screen.unwrap_or_else(|| panic!("{}: no screen to observe", case.id));
    let source = std::str::from_utf8(source).expect("an observed source is UTF-8");
    let mut observed = BTreeSet::new();
    for item in &screen.items {
        let ScreenItem::Component(node) = item else {
            continue;
        };
        let NodeKind::Clock { format } = &node.kind else {
            continue;
        };
        let span = node.spans.field("format").expect("a parsed clock").value;
        let line = source
            .lines()
            .nth(span.line as usize - 1)
            .expect("the span names a source line");
        let name = line[span.column as usize - 1..].trim_end_matches(';').trim();
        let (_, pinned) = case
            .clock_renderings
            .iter()
            .find(|(pinned_name, _)| pinned_name == name)
            .unwrap_or_else(|| panic!("{}: no pinned rendering for {name:?}", case.id));
        assert_clock_rendering(case, *format, pinned);
        observed.insert(name);
    }
    assert_eq!(
        observed.len(),
        case.clock_renderings.len(),
        "{}: every pinned clock rendering must be observed, got {observed:?}",
        case.id
    );
}

/// A `DateTimeSeconds` clock is drawn as a date run, one space advance, then a time run.
fn assert_clock_rendering(case: &Case, format: ClockFormat, rendering: &str) {
    let (year, month, day, hours, minutes, seconds) = (2031, 12, 28, 13, 45, 57);
    let time = String::from_iter(
        clock_characters(hours, minutes, seconds).expect("the sample time is valid"),
    );
    let date =
        String::from_iter(date_characters(year, month, day).expect("the sample date is valid"));
    let time_of = |pattern: &str| {
        pattern
            .replace("HH", "13")
            .replace("MM", "45")
            .replace("SS", "57")
    };
    let date_of = |pattern: &str| {
        pattern
            .replace("YYYY", "2031")
            .replace("MM", "12")
            .replace("DD", "28")
    };
    let (expected, produced) = match format {
        ClockFormat::TimeSeconds => (time_of(rendering), time),
        ClockFormat::DateTimeSeconds => {
            let (date_pattern, time_pattern) = rendering
                .split_once(' ')
                .unwrap_or_else(|| panic!("{}: no date and time in {rendering:?}", case.id));
            (
                format!("{} {}", date_of(date_pattern), time_of(time_pattern)),
                format!("{date} {time}"),
            )
        }
    };
    assert_eq!(produced, expected, "{}: {format:?} rendering", case.id);
}

/// What the compiled screen of an accepted case differs in from `expected.compiled`, as
/// `(observable, message)`; empty when it is what the case pins (MEDUI-DEC-009). The compiled screen
/// is the one `resolve_layout` produces from the source's own `surface:`, whatever the phase.
///
/// - `surface` and the node set (id, kind, rectangle) are compared exactly;
/// - the order only between two nodes whose rectangles share a pixel: the case lists a valid
///   order, so every such pair must keep its listed relative order (a background before every node
///   it overlaps, except an earlier `Overlay` child);
/// - goldens as a set keyed by node, each node's checks exactly as listed, which is
///   de-duplicated in the canonical order `Bounds`, `ColorHash`.
fn compiled_differences(
    expected: &ExpectedCompiled,
    screen: &ScreenDefinition,
) -> Vec<(&'static str, String)> {
    let Some(compiled) = resolve_layout(screen, None).screen else {
        return vec![("compiled", "the source resolves to no compiled screen".to_string())];
    };
    let mut problems = Vec::new();
    if let Some(surface) = expected.surface
        && compiled.surface != surface
    {
        problems.push((
            "surface",
            format!("surface {:?}, pinned {surface:?}", compiled.surface),
        ));
    }
    if let Some(nodes) = &expected.nodes {
        let observed = compiled
            .nodes
            .iter()
            .map(|node| {
                let rect = node.bounds;
                (
                    node.id.clone(),
                    compiled_kind_name(&node.kind).to_string(),
                    [i64::from(rect.x), i64::from(rect.y), i64::from(rect.width), i64::from(rect.height)],
                )
            })
            .collect::<Vec<_>>();
        let sorted = |list: &[(String, String, [i64; 4])]| {
            let mut list = list.to_vec();
            list.sort();
            list
        };
        if sorted(&observed) != sorted(nodes) {
            problems.push((
                "nodes",
                format!("nodes {observed:?}, pinned {nodes:?} (compared as sets of id, kind, rect)"),
            ));
        } else {
            for (earlier, (a_id, _, a)) in nodes.iter().enumerate() {
                for (b_id, _, b) in &nodes[earlier + 1..] {
                    if !rectangles_overlap(a, b) {
                        continue;
                    }
                    let position = |id: &str| observed.iter().position(|(other, ..)| other == id);
                    if position(a_id) > position(b_id) {
                        problems.push((
                            "order",
                            format!("`{a_id}` must be before the node `{b_id}` it overlaps"),
                        ));
                    }
                }
            }
        }
    }
    if let Some(goldens) = &expected.goldens {
        let observed = compiled
            .golden_references
            .iter()
            .map(|golden| {
                (
                    golden.node_id.clone(),
                    golden
                        .cv_checks
                        .iter()
                        .map(|check| match check {
                            CvCheckKind::Bounds => "Bounds".to_string(),
                            CvCheckKind::ColorHash => "ColorHash".to_string(),
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        let mut left = observed.clone();
        let mut right = goldens.clone();
        left.sort();
        right.sort();
        if left != right {
            problems.push(("goldens", format!("goldens {observed:?}, pinned {goldens:?}")));
        }
    }
    problems
}

/// Whether two half-open `[x, y, width, height]` rectangles share a pixel.
fn rectangles_overlap(a: &[i64; 4], b: &[i64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
        && a[2] > 0 && a[3] > 0 && b[2] > 0 && b[3] > 0
}

/// The component name a compiled node's kind has in `spec/component-model.md`; `Panel` is the
/// compiled kind of a container's background (MEDUI-DEC-009).
fn compiled_kind_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::CriticalButton { .. } => "CriticalButton",
        NodeKind::VulkanViewport { .. } => "VulkanViewport",
        NodeKind::SignalTrace { .. } => "SignalTrace",
        NodeKind::Label { .. } => "Label",
        NodeKind::Clock { .. } => "Clock",
        NodeKind::NumericDisplay { .. } => "NumericDisplay",
        NodeKind::StatusIndicator { .. } => "StatusIndicator",
        NodeKind::Panel { .. } => "Panel",
        NodeKind::Image { .. } => "Image",
        NodeKind::Button { .. } => "Button",
        NodeKind::TextInput { .. } => "TextInput",
    }
}

/// The compiler cases this implementation does not yet pass, the one reviewed list (#237). Each
/// names the open issue that owns the fix and the report it was reviewed with (see [`Known`]). The
/// test below fails when a listed case passes (delete its line), when any case not listed fails,
/// and when a listed case reports anything else, so the list can only shrink. At the 0.4.0
/// candidate (127 compiler cases) 25 cases are listed here and 11 in [`KNOWN_NOT_JUDGED`]; 7 of
/// those 11 are refusals or mismatches the contract also counts as failing (#238 to #240 list
/// them), 4 are acceptances that prove nothing.
const KNOWN_FAILURES: &[Known] = &[
    ("MEDUI-CASE-LAYOUT-EMPTY-ROW", "#238", "MEDUI-E012@4:5"),
    ("MEDUI-CASE-LAYOUT-EMPTY-SCREEN", "#238", "MEDUI-E012@1:1"),
    ("MEDUI-CASE-LAYOUT-HEADER-ORDER", "#238", "MEDUI-E010@2:5"),
    ("MEDUI-CASE-LAYOUT-POSITIONED-OVER-COLUMN-BACKGROUND", "#238", "MEDUI-E051@8:9"),
    ("MEDUI-CASE-SAFETY-ANNOTATION-WITHOUT-CHECK", "#238", "MEDUI-E010@4:5"),
    ("MEDUI-CASE-SAFETY-BARE-ANNOTATION-PROMOTES-REQUIREMENT", "#238", "MEDUI-E010@3:5"),
    ("MEDUI-CASE-SAFETY-EMPTY-CHECK-LIST-PROMOTES-REQUIREMENT", "#238", "MEDUI-E071@3:33"),
    ("MEDUI-CASE-SEMANTICS-ANNOTATED-ROW", "#239", "MEDUI-E016@4:5"),
    ("MEDUI-CASE-SEMANTICS-ANNOTATED-ROW-REQUIREMENT", "#239", "MEDUI-E016@4:5"),
    ("MEDUI-CASE-SEMANTICS-BUTTON-WITH-ON-PRESS", "#239", "MEDUI-E016@3:5"),
    ("MEDUI-CASE-SEMANTICS-COLUMNS-ABOVE-LIMIT", "#239", "accepted"),
    ("MEDUI-CASE-SEMANTICS-CRITICAL-BUTTON-WITH-SOURCE", "#239", "MEDUI-E013@10:9"),
    ("MEDUI-CASE-SEMANTICS-REPEATED-CODE", "#239", "MEDUI-E013@8:9"),
    ("MEDUI-CASE-SEMANTICS-STATE-COLOR-COUNT", "#239", "TRUSTSC-X004@3:5"),
    ("MEDUI-CASE-SEMANTICS-UNKNOWN-LAYOUT-KIND", "#239", "TRUSTSC-X001@2:13"),
    ("MEDUI-CASE-LAYOUT-COLUMN-CHILD-TOO-WIDE", "#240", "MEDUI-E051@10:20"),
    ("MEDUI-CASE-LAYOUT-GRID-CHILD-LARGER-THAN-CELL", "#240", "MEDUI-E051@11:20"),
    ("MEDUI-CASE-LAYOUT-OVERLAY-CHILD-LARGER-THAN-BOX", "#240", "MEDUI-E051@10:20"),
    ("MEDUI-CASE-SAFETY-CONTAINER-COLORHASH", "#240", "MEDUI-E071@4:41"),
    ("MEDUI-CASE-SAFETY-COVERED-ANNOTATED-NODE", "#240", "accepted"),
    ("MEDUI-CASE-SAFETY-COVERED-CRITICAL-BUTTON", "#240", "accepted"),
    ("MEDUI-CASE-SAFETY-COVERED-POSITIONED-NODE", "#240", "accepted"),
    ("MEDUI-CASE-SEMANTICS-ANNOTATED-CONTAINER-WITHOUT-BACKGROUND", "#240", "accepted"),
    ("MEDUI-CASE-SYNTAX-BACKGROUND-ID-COLLISION", "#240", "MEDUI-E012@4:5"),
    ("MEDUI-CASE-SYNTAX-COLUMN-BACKGROUND-ID-COLLISION", "#240", "accepted"),
];

/// Cases that carry an input no check reads yet ([`CONSUMED_LOGICAL_INPUTS`]) and whose
/// observation cannot be told from an accident: an acceptance proves nothing about a rule that
/// needs the input, and a disagreement may be a missing input rather than a defect. They are
/// reported as not judged, never as passed. The test fails when a listed case is judged after all
/// (its input became consumed: move it to [`KNOWN_FAILURES`] or delete it) and when an unlisted
/// case is not judged.
const KNOWN_NOT_JUDGED: &[Known] = &[
    ("MEDUI-CASE-LAYOUT-IMAGE-FILL-SIZE-MISMATCH", "#239", "accepted"),
    ("MEDUI-CASE-LAYOUT-IMAGE-INTRINSIC-SIZE", "#239", "accepted"),
    ("MEDUI-CASE-LAYOUT-IMAGE-SIZE-MISMATCH", "#239", "accepted"),
    ("MEDUI-CASE-SEMANTICS-UNKNOWN-CHARSET", "#239", "MEDUI-E053@9:18"),
    ("MEDUI-CASE-SEMANTICS-DECLARED-CHARSET", "#238", "MEDUI-E053@9:18"),
];

/// Compares what every claimed case came to with [`KNOWN_FAILURES`] and [`KNOWN_NOT_JUDGED`] and
/// reports it.
fn assert_known_outcomes(judgements: &[(&Case, Judgement)]) {
    let problems = known_outcome_problems(judgements, KNOWN_FAILURES, KNOWN_NOT_JUDGED);
    assert!(
        problems.is_empty(),
        "the pinned corpus disagrees with the known outcomes recorded in shared_conformance.rs:\n  {}",
        problems.join("\n  ")
    );
    let count = |wanted: fn(&Judgement) -> bool| judgements.iter().filter(|(_, j)| wanted(j)).count();
    eprintln!(
        "MedUI conformance: {} passed, {} known failures, {} not judged (of {} claimed cases)",
        count(|j| matches!(j, Judgement::Passed)),
        count(|j| matches!(j, Judgement::Failed { .. })),
        count(|j| matches!(j, Judgement::NotJudged { .. })),
        judgements.len()
    );
    let owner = |list: &[Known], id: &str| {
        list.iter().find(|(case, ..)| *case == id).map_or("?", |(_, issue, _)| *issue)
    };
    for (case, judgement) in judgements {
        match judgement {
            Judgement::Failed { observed, .. } => eprintln!(
                "  known failure {} ({}): {observed}",
                case.id,
                owner(KNOWN_FAILURES, &case.id)
            ),
            Judgement::NotJudged { reason, observed } => eprintln!(
                "  not judged {} ({}): {} [{observed}]",
                case.id,
                owner(KNOWN_NOT_JUDGED, &case.id),
                reason.lines().next().unwrap_or_default()
            ),
            Judgement::Passed => {}
        }
    }
}

/// A known case: its id, the open issue that owns it, and what this implementation reports for it
/// (see [`observed_signature`]).
type Known = (&'static str, &'static str, &'static str);

/// Every way the outcomes differ from the two lists; empty when they agree exactly.
fn known_outcome_problems(
    judgements: &[(&Case, Judgement)],
    failures: &[Known],
    not_judged: &[Known],
) -> Vec<String> {
    let entry = |list: &[Known], id: &str| {
        list.iter().find(|(case, ..)| *case == id).map(|(_, issue, observed)| (*issue, *observed))
    };
    let mut problems = Vec::new();
    for (list, what) in [(failures, "known failures"), (not_judged, "not-judged cases")] {
        let mut seen = BTreeSet::new();
        for (id, issue, _) in list {
            if !seen.insert(*id) {
                problems.push(format!("the {what} list {id} twice"));
            }
            if !(issue.len() > 1
                && issue.starts_with('#')
                && issue[1..].bytes().all(|b| b.is_ascii_digit()))
            {
                problems.push(format!("the {what} name {issue:?} for {id}, not an issue number"));
            }
            if !judgements.iter().any(|(case, _)| case.id == *id) {
                problems.push(format!("the {what} list {id}, which no claimed pinned case has"));
            }
        }
    }
    for (id, ..) in failures {
        if entry(not_judged, id).is_some() {
            problems.push(format!("{id} is listed as failing and as not judged"));
        }
    }
    for (case, judgement) in judgements {
        let failing = entry(failures, &case.id);
        let unjudged = entry(not_judged, &case.id);
        // The reviewed report must be the one given now: another is a new defect.
        let drift = |listed: Option<(&str, &str)>, observed: &str| {
            listed
                .filter(|(_, recorded)| *recorded != observed)
                .map(|(issue, recorded)| {
                    format!(
                        "{} no longer reports what was reviewed ({issue}): recorded `{recorded}`, \
                         now `{observed}`; update the list only after reviewing the change",
                        case.id
                    )
                })
        };
        match judgement {
            Judgement::Passed => {
                if let Some((issue, _)) = failing.or(unjudged) {
                    problems.push(format!(
                        "{} passes now: remove it from the known list ({issue} owned it)",
                        case.id
                    ));
                }
            }
            Judgement::Failed { message, observed } => match (failing, unjudged) {
                (Some(_), None) => problems.extend(drift(failing, observed)),
                (None, Some((issue, _))) => problems.push(format!(
                    "{} is listed as not judged ({issue}) but is judged and fails: {message}",
                    case.id
                )),
                _ => problems.push(format!("{} fails and no issue owns it: {message}", case.id)),
            },
            Judgement::NotJudged { reason, observed } => {
                if unjudged.is_none() {
                    problems.push(format!(
                        "{} is not judged and no issue owns that: {reason}",
                        case.id
                    ));
                }
                if failing.is_some() {
                    problems.push(format!(
                        "{} is listed as failing but is not judged: {reason}",
                        case.id
                    ));
                }
                problems.extend(drift(unjudged, observed));
            }
        }
    }
    problems
}

/// Runs the adapter of the case's phase.
fn observe(case: &Case, source: &[u8]) -> (Option<ScreenDefinition>, Vec<Diagnostic>) {
    let screen = match parse(source) {
        Ok(screen) => screen,
        Err(diagnostics) => return (None, diagnostics),
    };
    let diagnostics = match case.phase.as_str() {
        "syntax" => Vec::new(),
        "semantics" => analyze(&screen, &case.inputs),
        "layout" => {
            let mut diagnostics = analyze(&screen, &names_used_by(&screen));
            let layout = resolve_layout(&screen, None);
            diagnostics.extend(layout.diagnostics);
            // The text budget of MEDUI-DEC-012 on the measurements the case supplies (#247).
            if let (Some(compiled), Some(supplied)) = (&layout.screen, supplied_text(case)) {
                diagnostics.extend(
                    check_supplied_text_budget(&screen, compiled, &supplied)
                        .unwrap_or_else(|problem| panic!("{}: {problem}", case.id)),
                );
            }
            diagnostics
        }
        "safety" => validate_safety(&screen),
        other => panic!("{}: no adapter for phase {other:?}", case.id),
    };
    (Some(screen), diagnostics)
}

/// The line metrics and measurements of the case, when it supplies both.
fn supplied_text(case: &Case) -> Option<SuppliedText> {
    let metrics = case.logical_inputs.line_metrics.as_ref()?;
    let measurements = case.logical_inputs.text_measurements.as_ref()?;
    Some(SuppliedText {
        locales: case.inputs.text_packages.iter().map(|package| package.locale.clone()).collect(),
        line_metrics: trustsc_ui_dsl_authoring::LineMetrics {
            advance: metrics.advance,
            height: metrics.height,
        },
        measurements: measurements
            .iter()
            .map(|measurement| KeyMeasurement {
                locale: measurement.locale.clone(),
                key: measurement.key.clone(),
                width: measurement.width,
                lines: measurement.lines,
            })
            .collect(),
    })
}

/// Every name the source itself uses, offered back as resolvable, in one approved locale.
fn names_used_by(screen: &ScreenDefinition) -> SemanticInputs {
    let mut inputs = SemanticInputs::default();
    let mut keys = BTreeSet::new();
    let mut nodes = Vec::new();
    let mut pending = screen.items.iter().collect::<Vec<_>>();
    while let Some(item) = pending.pop() {
        match item {
            ScreenItem::Component(node) => nodes.push(node),
            ScreenItem::Container(container) => {
                inputs.theme_tokens.extend(container.background.clone());
                pending.extend(&container.children);
            }
        }
    }
    for node in nodes {
        match &node.kind {
            NodeKind::CriticalButton {
                label_text_key,
                color_token,
                ..
            }
            | NodeKind::Button {
                label_text_key,
                color_token,
                ..
            } => {
                keys.insert(label_text_key.clone());
                inputs.theme_tokens.push(color_token.clone());
            }
            NodeKind::Label {
                text_key,
                color_token,
            } => {
                keys.insert(text_key.clone());
                inputs.theme_tokens.push(color_token.clone());
            }
            NodeKind::StatusIndicator {
                state_text_keys,
                color_tokens,
                ..
            } => {
                keys.extend(state_text_keys.iter().cloned());
                inputs.theme_tokens.extend(color_tokens.iter().cloned());
            }
            NodeKind::NumericDisplay {
                template_id,
                color_token,
                ..
            } => {
                if !inputs.templates.contains(template_id) {
                    inputs.templates.push(template_id.clone());
                }
                inputs.theme_tokens.push(color_token.clone());
            }
            NodeKind::Image { image_id } => inputs.image_ids.push(image_id.clone()),
            NodeKind::SignalTrace { color_token, .. }
            | NodeKind::TextInput { color_token, .. }
            | NodeKind::Panel { color_token } => inputs.theme_tokens.push(color_token.clone()),
            NodeKind::Clock { .. } | NodeKind::VulkanViewport { .. } => {}
        }
    }
    inputs.text_packages.push(SemanticTextPackage {
        locale: "source".to_string(),
        keys,
    });
    inputs
}

/// Each expected diagnostic consumes the first unconsumed emitted one with its code; none may be
/// left over.
fn assert_diagnostics(case: &Case, actual: &[Diagnostic], manifest: &Manifest) {
    let mut unconsumed = actual.iter().collect::<Vec<_>>();
    for expected in &case.expected {
        let index = unconsumed
            .iter()
            .position(|diagnostic| diagnostic.code == expected.code)
            .unwrap_or_else(|| {
                panic!(
                    "{}: expected {}, got {actual:?}",
                    case.id, expected.code
                )
            });
        assert_position(case, expected, unconsumed.remove(index), manifest);
    }
    assert!(
        unconsumed.is_empty(),
        "{}: unexpected diagnostic(s) {unconsumed:?}",
        case.id
    );
}

/// `spec/diagnostics.md`, "Positions in conformance cases": a pinned position is matched as far as
/// the declared precision goes, and reporting more than was declared fails. `0` means unknown,
/// which is how `None` maps.
fn assert_position(
    case: &Case,
    expected: &ExpectedDiagnostic,
    actual: &Diagnostic,
    manifest: &Manifest,
) {
    let line = i64::from(actual.line.unwrap_or(0));
    let column = i64::from(actual.column.unwrap_or(0));
    let pinned = match manifest.positions {
        Positions::Full => (expected.line, expected.column),
        Positions::LineOnly => (expected.line, 0),
        Positions::None => (0, 0),
    };
    assert_eq!(
        (line, column),
        pinned,
        "{}: position of {} at the declared precision {:?} (message was {:?})",
        case.id,
        expected.code,
        manifest.positions,
        actual.message
    );
}

// -------------------------------------------------------------------------------------------
// Conformance cases
// -------------------------------------------------------------------------------------------

#[derive(Debug)]
struct Case {
    id: String,
    phase: String,
    source: PathBuf,
    inputs: SemanticInputs,
    /// The `inputs` members that are not [`SemanticInputs`] (MEDUI-DEC-012, 015, 018).
    logical_inputs: LogicalInputs,
    expect_valid: bool,
    expected: Vec<ExpectedDiagnostic>,
    clock_renderings: Vec<(String, String)>,
    /// `expected.compiled` of a valid case (MEDUI-DEC-009).
    compiled: Option<ExpectedCompiled>,
}

/// `expected.compiled`: each member is optional, and a case pins only what it means to pin.
#[derive(Debug, Default)]
struct ExpectedCompiled {
    surface: Option<(u32, u32)>,
    /// `(id, kind, [x, y, width, height])` in the listed order.
    nodes: Option<Vec<(String, String, [i64; 4])>>,
    /// `(node, checks)` in the listed order; compared as a set keyed by node.
    goldens: Option<Vec<(String, Vec<String>)>>,
}

/// The case inputs of the 0.4 contract that [`SemanticInputs`] has no field for. They are read as
/// strictly as the schema states them (`schemas/case.schema.json`) and kept on the case, so that a
/// check can use them without re-reading the file.
#[derive(Debug, Default, PartialEq)]
struct LogicalInputs {
    /// Intrinsic pixel size of each baked image (MEDUI-DEC-015, `MEDUI-E055`).
    image_sizes: Option<Vec<ImageSize>>,
    /// Identifiers of the character sets the product declares (MEDUI-DEC-018).
    charsets: Option<Vec<String>>,
    /// Advance and height of a text line in the text font (MEDUI-DEC-012, `MEDUI-E050`).
    line_metrics: Option<LineMetrics>,
    /// Measured width and line count of each displayed key per locale (MEDUI-DEC-012).
    text_measurements: Option<Vec<TextMeasurement>>,
}

impl LogicalInputs {
    /// The members the case supplies, spelled as in the case file.
    fn names(&self) -> Vec<&'static str> {
        [
            ("imageSizes", self.image_sizes.is_some()),
            ("charsets", self.charsets.is_some()),
            ("lineMetrics", self.line_metrics.is_some()),
            ("textMeasurements", self.text_measurements.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, present)| present.then_some(name))
        .collect()
    }
}

#[derive(Debug, PartialEq)]
struct ImageSize {
    id: String,
    width: u32,
    height: u32,
}

#[derive(Debug, PartialEq)]
struct LineMetrics {
    advance: u32,
    height: u32,
}

#[derive(Debug, PartialEq)]
struct TextMeasurement {
    locale: String,
    key: String,
    width: u32,
    lines: u32,
}

#[derive(Debug)]
struct ExpectedDiagnostic {
    code: String,
    line: i64,
    column: i64,
}

fn load_cases(root: &Path) -> Vec<Case> {
    let mut paths = Vec::new();
    collect_case_files(&root.join("conformance"), &mut paths);
    paths.sort();
    paths.iter().map(|path| Case::read(path)).collect()
}

fn collect_case_files(directory: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("directory entry should read").path();
        if path.is_dir() {
            collect_case_files(&path, out);
        } else if path.file_name().is_some_and(|name| name == "case.json") {
            out.push(path);
        }
    }
}

impl Case {
    fn read(path: &Path) -> Case {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{} should read: {error}", path.display()));
        let json = Json::parse(&text, path);

        let id = json.get(path, "id").string(path).to_string();
        let phase = json.get(path, "phase").string(path).to_string();
        let source = json.get(path, "source").string(path).to_string();
        let expected = json.get(path, "expected");

        assert!(
            !source.contains('/') && source.ends_with(".medui"),
            "{}: source must be a sibling `.medui` file, got {source:?}",
            path.display()
        );
        // `case.schema.json` binds the phase to the directory that contains the case.
        let directory_phase = path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        assert_eq!(
            phase,
            directory_phase,
            "{}: declared phase does not match its directory",
            path.display()
        );

        let (inputs, logical_inputs) = json
            .optional("inputs")
            .map(|inputs| read_inputs(inputs, path))
            .unwrap_or_default();
        let clock_renderings = expected
            .optional("observations")
            .map(|observations| {
                observations
                    .members(path)
                    .iter()
                    .flat_map(|(name, value)| {
                        assert_eq!(
                            name,
                            "clockRenderings",
                            "{}: unknown observation",
                            path.display()
                        );
                        value.members(path)
                    })
                    .map(|(format, rendering)| (format.clone(), rendering.string(path).to_string()))
                    .collect()
            })
            .unwrap_or_default();

        Case {
            id,
            phase,
            inputs,
            logical_inputs,
            clock_renderings,
            compiled: expected.optional("compiled").map(|json| read_compiled(json, path)),
            source: path.parent().expect("case has a parent").join(source),
            expect_valid: expected.get(path, "valid").boolean(path),
            expected: expected
                .get(path, "diagnostics")
                .array(path)
                .iter()
                .map(|entry| ExpectedDiagnostic {
                    code: entry.get(path, "code").string(path).to_string(),
                    line: entry.get(path, "line").integer(path),
                    column: entry.get(path, "column").integer(path),
                })
                .collect(),
        }
    }
}

/// A case's `expected.compiled` object, read as strictly as `case.schema.json` states it.
fn read_compiled(json: &Json, path: &Path) -> ExpectedCompiled {
    let numbers = |value: &Json, count: usize| {
        let numbers = value.array(path).iter().map(|n| n.integer(path)).collect::<Vec<_>>();
        assert_eq!(numbers.len(), count, "{}: expected {count} integers", path.display());
        numbers
    };
    let mut compiled = ExpectedCompiled::default();
    for (key, value) in json.members(path) {
        match key.as_str() {
            "surface" => {
                let size = numbers(value, 2);
                let side = |n: i64| {
                    u32::try_from(n)
                        .ok()
                        .filter(|n| *n >= 1)
                        .unwrap_or_else(|| panic!("{}: surface side {n}", path.display()))
                };
                compiled.surface = Some((side(size[0]), side(size[1])));
            }
            "nodes" => {
                compiled.nodes = Some(
                    value
                        .array(path)
                        .iter()
                        .map(|node| {
                            let rect = numbers(node.get(path, "rect"), 4);
                            (
                                node.get(path, "id").string(path).to_string(),
                                node.get(path, "kind").string(path).to_string(),
                                [rect[0], rect[1], rect[2], rect[3]],
                            )
                        })
                        .collect(),
                );
            }
            "goldens" => {
                compiled.goldens = Some(
                    value
                        .array(path)
                        .iter()
                        .map(|golden| {
                            (
                                golden.get(path, "node").string(path).to_string(),
                                golden
                                    .get(path, "checks")
                                    .array(path)
                                    .iter()
                                    .map(|check| check.string(path).to_string())
                                    .collect(),
                            )
                        })
                        .collect(),
                );
            }
            other => panic!("{}: unknown compiled member {other:?}", path.display()),
        }
    }
    compiled
}

/// A case's `inputs` object. An unknown key, or a member the schema would refuse, fails the case
/// rather than being ignored.
fn read_inputs(json: &Json, path: &Path) -> (SemanticInputs, LogicalInputs) {
    let strings = |value: &Json| {
        value
            .array(path)
            .iter()
            .map(|entry| {
                let text = entry.string(path);
                assert!(!text.is_empty(), "{}: an empty name", path.display());
                text.to_string()
            })
            .collect::<Vec<_>>()
    };
    // A schema `uniqueItems` list of names.
    let unique = |value: &Json| {
        let names = strings(value);
        let distinct = names.iter().collect::<BTreeSet<_>>();
        assert_eq!(
            distinct.len(),
            names.len(),
            "{}: a repeated name in {names:?}",
            path.display()
        );
        names
    };
    // An object with exactly these members (all required, none other).
    let exactly = |value: &Json, keys: &[&str]| {
        let found = value
            .members(path)
            .iter()
            .map(|(key, _)| key.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            found,
            keys.iter().copied().collect::<BTreeSet<_>>(),
            "{}: expected exactly the members {keys:?}",
            path.display()
        );
    };
    let positive = |value: &Json| {
        let number = value.integer(path);
        assert!(number >= 1, "{}: {number} is below the minimum 1", path.display());
        u32::try_from(number).unwrap_or_else(|_| panic!("{}: {number} is too large", path.display()))
    };
    let mut inputs = SemanticInputs::default();
    let mut logical = LogicalInputs::default();
    for (key, value) in json.members(path) {
        match key.as_str() {
            "themeTokens" => inputs.theme_tokens = unique(value),
            "templates" => inputs.templates = unique(value),
            "imageIds" => inputs.image_ids = unique(value),
            "charsets" => logical.charsets = Some(unique(value)),
            "imageSizes" => {
                logical.image_sizes = Some(
                    value
                        .array(path)
                        .iter()
                        .map(|entry| {
                            exactly(entry, &["id", "width", "height"]);
                            let id = entry.get(path, "id").string(path);
                            assert!(!id.is_empty(), "{}: an empty image id", path.display());
                            ImageSize {
                                id: id.to_string(),
                                width: positive(entry.get(path, "width")),
                                height: positive(entry.get(path, "height")),
                            }
                        })
                        .collect(),
                );
            }
            "lineMetrics" => {
                exactly(value, &["advance", "height"]);
                logical.line_metrics = Some(LineMetrics {
                    advance: positive(value.get(path, "advance")),
                    height: positive(value.get(path, "height")),
                });
            }
            "textMeasurements" => {
                logical.text_measurements = Some(
                    value
                        .array(path)
                        .iter()
                        .map(|entry| {
                            exactly(entry, &["locale", "key", "width", "lines"]);
                            let name = |member: &str| {
                                let text = entry.get(path, member).string(path);
                                assert!(!text.is_empty(), "{}: an empty {member}", path.display());
                                text.to_string()
                            };
                            let width = entry.get(path, "width").integer(path);
                            assert!(width >= 0, "{}: width {width} is negative", path.display());
                            TextMeasurement {
                                locale: name("locale"),
                                key: name("key"),
                                width: u32::try_from(width).unwrap_or_else(|_| {
                                    panic!("{}: width {width} is too large", path.display())
                                }),
                                lines: positive(entry.get(path, "lines")),
                            }
                        })
                        .collect(),
                );
            }
            "textPackages" => {
                inputs.text_packages = value
                    .array(path)
                    .iter()
                    .map(|package| {
                        exactly(package, &["locale", "keys"]);
                        SemanticTextPackage {
                            locale: package.get(path, "locale").string(path).to_string(),
                            keys: unique(package.get(path, "keys")).into_iter().collect(),
                        }
                    })
                    .collect();
            }
            other => panic!("{}: unknown inputs key {other:?}", path.display()),
        }
    }
    (inputs, logical)
}

#[test]
#[should_panic(expected = "but this harness can only observe")]
fn a_phase_without_an_adapter_cannot_be_claimed() {
    let mut manifest = Manifest::read(&repo_root().join("medui-conformance.toml"));
    manifest.capabilities.push("rendering".to_string());
    assert_supported_claims(&manifest);
}

#[test]
fn the_gate_rejects_an_adapter_disagreement() {
    let manifest = Manifest::read(&repo_root().join("medui-conformance.toml"));
    let Some(root) = conformance_root() else {
        return;
    };
    assert_checkout_matches(&root, &manifest.commit);
    let mut case = load_cases(&root)
        .into_iter()
        .find(|case| {
            manifest.capabilities.contains(&case.phase)
                && case.expect_valid
                && judge(case, &manifest) == Judgement::Passed
        })
        .expect("the pinned claimed phases must exercise an accepted source");
    // I/O and the positive control are outside the caught assertion: neither a missing fixture
    // nor a parser rejection may masquerade as the expected adapter disagreement.
    let source = fs::read(&case.source).expect("the accepted corpus source should read");
    assert_case_observation(&case, &manifest, &source);
    case.expect_valid = false;
    let panic = std::panic::catch_unwind(|| assert_case_observation(&case, &manifest, &source))
        .expect_err("the inverted expectation must fail");
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .expect("the disagreement assertion must provide its message");
    assert_eq!(
        message,
        format!(
            "{}: this implementation accepted a source the pinned contract rejects",
            case.id
        )
    );
}

/// Tampers with a pinned expectation of `phase` and requires the gate to notice. The untampered
/// case is run first, so neither a missing fixture nor an unrelated failure can pass for it.
fn assert_inversion_is_rejected(phase: &str, tamper: impl FnOnce(&mut Case), expected: &str) {
    let manifest = Manifest::read(&repo_root().join("medui-conformance.toml"));
    let Some(root) = conformance_root() else {
        return;
    };
    assert_checkout_matches(&root, &manifest.commit);
    let mut case = load_cases(&root)
        .into_iter()
        .find(|case| {
            case.phase == phase && !case.expect_valid && judge(case, &manifest) == Judgement::Passed
        })
        .unwrap_or_else(|| panic!("the corpus should reject something in {phase}"));
    let source = fs::read(&case.source).expect("the corpus source should read");
    assert_case_observation(&case, &manifest, &source);
    tamper(&mut case);
    let panic = std::panic::catch_unwind(|| assert_case_observation(&case, &manifest, &source))
        .expect_err("the tampered expectation must fail");
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .expect("the disagreement assertion must provide its message");
    assert!(message.contains(expected), "{message}");
}

#[test]
fn the_gate_rejects_a_semantics_disagreement() {
    assert_inversion_is_rejected(
        "semantics",
        |case| case.expected[0].code = "MEDUI-E999".to_string(),
        "expected MEDUI-E999",
    );
}

#[test]
fn the_gate_rejects_a_layout_disagreement() {
    assert_inversion_is_rejected(
        "layout",
        |case| case.expected[0].column += 1,
        "position of",
    );
}

#[test]
fn the_gate_rejects_a_safety_disagreement() {
    assert_inversion_is_rejected(
        "safety",
        |case| case.expected.clear(),
        "unexpected diagnostic(s)",
    );
}

#[test]
fn the_gate_rejects_a_clock_rendering_disagreement() {
    let manifest = Manifest::read(&repo_root().join("medui-conformance.toml"));
    let Some(root) = conformance_root() else {
        return;
    };
    assert_checkout_matches(&root, &manifest.commit);
    let mut case = load_cases(&root)
        .into_iter()
        .find(|case| !case.clock_renderings.is_empty() && judge(case, &manifest) == Judgement::Passed)
        .expect("the corpus should pin clock renderings");
    let source = fs::read(&case.source).expect("the corpus source should read");
    assert_case_observation(&case, &manifest, &source);
    // Swapping the pinned renderings is what a swapped parser mapping would look like.
    let first = case.clock_renderings[0].1.clone();
    case.clock_renderings[0].1 = case.clock_renderings[1].1.clone();
    case.clock_renderings[1].1 = first;
    std::panic::catch_unwind(|| assert_case_observation(&case, &manifest, &source))
        .expect_err("swapped renderings must fail");
}

// -------------------------------------------------------------------------------------------
// The compiler's tables against the pinned specification's tables
// -------------------------------------------------------------------------------------------
//
// Passing every case does not prove the same language is accepted: a component, field or named
// value no case mentions could differ silently. Both sides are flattened to sets of entries, which
// must be equal once the manifest's labelled local extensions are removed from this side.

/// Registered codes this implementation declares not applicable: it has no TOML screen recipe,
/// screens being compiled from `build.rs`.
const NOT_APPLICABLE_CODES: &[&str] = &["MEDUI-E000", "MEDUI-E001", "MEDUI-E002"];

/// Codes the pinned specification registers that this implementation does not declare yet, each
/// with the open issue that adds it. The comparison fails when a code listed here is implemented
/// (delete its line) and when the specification registers one that is neither implemented nor
/// listed.
const KNOWN_UNREGISTERED_CODES: &[(&str, &str)] = &[
    ("MEDUI-E036", "#239"),
    ("MEDUI-E037", "#239"),
    ("MEDUI-E055", "#239"),
    ("MEDUI-E072", "#240"),
    ("MEDUI-E073", "#240"),
];

#[test]
fn compiler_tables_match_the_pinned_specification() {
    let manifest_path = repo_root().join("medui-conformance.toml");
    let manifest = Manifest::read(&manifest_path);
    let extensions = local_extensions(
        &manifest,
        &fs::read_to_string(&manifest_path).expect("the manifest should read"),
        &fs::read_to_string(repo_root().join("docs/dsl/conformance.md"))
            .expect("docs/dsl/conformance.md should read"),
    );
    let Some(root) = conformance_root() else {
        return;
    };
    assert_checkout_matches(&root, &manifest.commit);
    // MEDUI-DEC-010 item 5: the declared set is reported beside the result. It is no part of any
    // claim; the undeclared ones are those with no MedUI proposal (docs/dsl/conformance.md).
    println!(
        "MedUI conformance: local extensions declared {:?}; set aside, no proposal to declare: {:?}",
        manifest.local_extensions,
        extensions
            .iter()
            .filter(|entry| !manifest.local_extensions.iter().any(|(declared, _)| declared == *entry))
            .collect::<Vec<_>>()
    );
    let read = |name: &str| {
        fs::read_to_string(root.join("spec").join(name))
            .unwrap_or_else(|error| panic!("spec/{name} should read: {error}"))
    };
    let component_model = read("component-model.md");
    let diagnostics = read("diagnostics.md");

    let mut every_code = code::ALL
        .iter()
        .chain(local_code::ALL)
        .map(|code| (*code).to_string())
        .collect::<BTreeSet<_>>();
    assert_no_stale_labels(
        &extensions,
        &[&catalog_entries(), &named_value_entries(), &every_code],
    );

    assert_same_entries(
        "components and fields",
        &catalog_entries(),
        &spec_component_entries(&component_model),
        &extensions,
    );
    assert_same_entries(
        "closed named values",
        &named_value_entries(),
        &spec_named_value_entries(&component_model),
        &extensions,
    );
    for code in NOT_APPLICABLE_CODES {
        assert!(
            every_code.insert((*code).to_string()),
            "{code} is declared both implemented and not applicable"
        );
    }
    let spec_codes = spec_code_entries(&diagnostics);
    for (code, issue) in KNOWN_UNREGISTERED_CODES {
        assert!(
            spec_codes.contains(*code),
            "{code} is listed as unregistered ({issue}) but the pinned contract does not register it"
        );
        assert!(
            !every_code.contains(*code),
            "{code} is declared now: remove it from KNOWN_UNREGISTERED_CODES ({issue} owned it)"
        );
    }
    // The registered codes this implementation has not declared yet are set aside by name, so
    // nothing else can be missing unnoticed.
    let spec_codes = spec_codes
        .into_iter()
        .filter(|code| !KNOWN_UNREGISTERED_CODES.iter().any(|(known, _)| known == code))
        .collect::<BTreeSet<_>>();
    assert_same_entries("diagnostic codes", &every_code, &spec_codes, &extensions);
}

/// An entry is `Component`, `Component.field required|optional` or `Component.field=Member`.
fn catalog_entries() -> BTreeSet<String> {
    let mut entries = BTreeSet::new();
    for schema in std::iter::once(row_schema()).chain(widget_catalog()) {
        entries.insert(schema.kind_name.to_string());
        for property in schema.properties {
            let presence = if property.required {
                "required"
            } else {
                "optional"
            };
            entries.insert(format!("{}.{} {presence}", schema.kind_name, property.key));
        }
    }
    entries
}

fn named_value_entries() -> BTreeSet<String> {
    let clock = CLOCK_FORMATS
        .iter()
        .map(|(member, _)| format!("Clock.format={member}"));
    let events = SYSTEM_EVENTS
        .iter()
        .map(|(member, _)| format!("CriticalButton.on_press={member}"));
    // The container fields (MEDUI-DEC-011). Which container accepts which field is the catalog's
    // business, compared above with the specification's component table.
    let containers = [
        ("Column", "align", ALIGNMENTS.iter().map(|(member, _)| *member).collect::<Vec<_>>()),
        ("Grid", "align", ALIGNMENTS.iter().map(|(member, _)| *member).collect()),
        ("Overlay", "align", ALIGNMENTS.iter().map(|(member, _)| *member).collect()),
        ("Column", "distribute", DISTRIBUTIONS.iter().map(|(member, _)| *member).collect()),
        ("Overlay", "valign", VERTICAL_ALIGNMENTS.iter().map(|(member, _)| *member).collect()),
    ]
    .into_iter()
    .flat_map(|(component, field, members)| {
        members
            .into_iter()
            .map(move |member| format!("{component}.{field}={member}"))
    });
    clock.chain(events).chain(containers).collect()
}

/// The rows of the one table whose header is exactly `header`. Strict on purpose: a renamed or
/// reshaped table fails instead of being read as empty.
fn table_rows(markdown: &str, header: &[&str]) -> Vec<Vec<String>> {
    let cells = |line: &str| {
        line.trim()
            .trim_start_matches('|')
            .trim_end_matches('|')
            .split('|')
            .map(|cell| cell.trim().to_string())
            .collect::<Vec<_>>()
    };
    let mut lines = markdown.lines();
    assert!(
        lines.any(|line| line.starts_with('|') && cells(line) == header),
        "no table with header {header:?}"
    );
    let separator = lines.next().expect("a table has a separator row");
    assert!(
        separator.starts_with('|') && separator.contains("---"),
        "table {header:?} has no separator row"
    );
    let rows = lines
        .take_while(|line| line.starts_with('|'))
        .map(|line| {
            let row = cells(line);
            assert_eq!(row.len(), header.len(), "malformed row {line:?}");
            row
        })
        .collect::<Vec<_>>();
    assert!(!rows.is_empty(), "table {header:?} is empty");
    rows
}

/// The backquoted names of a cell; anything else but separators is a format this cannot read.
fn code_spans(cell: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (index, part) in cell.split('`').enumerate() {
        if index % 2 == 1 {
            names.push(part.to_string());
        } else {
            assert!(
                part.chars().all(|c| c == ',' || c.is_whitespace()),
                "unexpected text in cell {cell:?}"
            );
        }
    }
    names
}

fn single_code_span(cell: &str) -> String {
    let mut names = code_spans(cell);
    assert_eq!(names.len(), 1, "expected one name in cell {cell:?}");
    names.remove(0)
}

fn spec_component_entries(markdown: &str) -> BTreeSet<String> {
    let mut entries = BTreeSet::new();
    for row in table_rows(markdown, &["Construct", "Required fields", "Optional fields"]) {
        let component = single_code_span(&row[0]);
        for (cell, presence) in [(&row[1], "required"), (&row[2], "optional")] {
            for field in code_spans(cell) {
                entries.insert(format!("{component}.{field} {presence}"));
            }
        }
        entries.insert(component);
    }
    entries
}

fn spec_named_value_entries(markdown: &str) -> BTreeSet<String> {
    let mut field = String::new();
    let mut components = Vec::new();
    let mut entries = BTreeSet::new();
    for row in table_rows(markdown, &["Field", "Component", "Members", "Rendering"]) {
        // Blank cells continue the row above. A component cell may name several components
        // (MEDUI-DEC-011: `align` is shared by three containers).
        if !row[0].is_empty() {
            field = single_code_span(&row[0]);
            components = code_spans(&row[1]);
            assert!(!components.is_empty(), "no component in {:?}", row[1]);
        }
        // A member may carry the marker ` (default)` after its code span; nothing else may follow.
        let member = row[2].strip_suffix(" (default)").unwrap_or(&row[2]);
        let member = single_code_span(member);
        for component in &components {
            entries.insert(format!("{component}.{field}={member}"));
        }
    }
    entries
}

fn spec_code_entries(markdown: &str) -> BTreeSet<String> {
    table_rows(markdown, &["Code", "Phase", "Meaning"])
        .iter()
        .map(|row| single_code_span(&row[0]))
        .collect()
}

/// The local extensions to set aside: the entries the manifest declares under `local_extensions`
/// (MEDUI-DEC-010, #245), and those the table of `docs/dsl/conformance.md` lists with the proposal
/// `none`, which no MedUI record proposes and the manifest therefore cannot name. `trustsc-docs-lint`
/// keeps the table, the inventory and the manifest in agreement; this test checks the entries
/// against the pinned dictionary. A leftover `# local-extension:` comment, which no tool reads any
/// more, is an error.
fn local_extensions(manifest: &Manifest, text: &str, conformance: &str) -> BTreeSet<String> {
    assert!(
        !text.contains("local-extension:"),
        "a `# local-extension:` comment label is no declaration; use `local_extensions`"
    );
    let section = conformance
        .split_once("## Local dictionary extensions")
        .expect("docs/dsl/conformance.md has a local dictionary extensions section")
        .1;
    let undeclared = table_rows(section, &["Entry", "Proposal", "Upstream state", "Introduced by"])
        .into_iter()
        .filter(|row| row[1] == "none")
        .map(|row| single_code_span(&row[0]));
    manifest
        .local_extensions
        .iter()
        .map(|(entry, _)| entry.clone())
        .chain(undeclared)
        .collect()
}

/// Whether `entry` is what the label `extension` names, or belongs to the component it names.
fn is_labelled(entry: &str, extension: &str) -> bool {
    let name = entry.split(' ').next().unwrap_or(entry);
    name == extension
        || name
            .strip_prefix(extension)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('='))
}

/// A label naming nothing this implementation accepts has outlived its entry.
fn assert_no_stale_labels(extensions: &BTreeSet<String>, ours: &[&BTreeSet<String>]) {
    for extension in extensions {
        assert!(
            ours.iter()
                .any(|set| set.iter().any(|entry| is_labelled(entry, extension))),
            "`{extension}` is labelled a local extension but this implementation does not accept it"
        );
    }
}

fn assert_same_entries(
    what: &str,
    ours: &BTreeSet<String>,
    spec: &BTreeSet<String>,
    extensions: &BTreeSet<String>,
) {
    for extension in extensions {
        assert!(
            !spec.iter().any(|entry| is_labelled(entry, extension)),
            "{what}: `{extension}` is labelled a local extension but the pinned contract defines it"
        );
    }
    let ours = ours
        .iter()
        .filter(|entry| !extensions.iter().any(|label| is_labelled(entry, label)))
        .cloned()
        .collect::<BTreeSet<_>>();
    let unspecified = ours.difference(spec).collect::<Vec<_>>();
    let unimplemented = spec.difference(&ours).collect::<Vec<_>>();
    assert!(
        unspecified.is_empty() && unimplemented.is_empty(),
        "{what} differ from the pinned contract.\n  only here: {unspecified:?}\n  only in the spec: {unimplemented:?}"
    );
}

#[cfg(test)]
mod table_gate {
    use super::*;

    const TABLE: &str = "| Construct | Required fields | Optional fields |\n|---|---|---|\n| `Label` | `id`, `text` | `position` |\n\ntext";

    fn entries(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    fn label() -> BTreeSet<String> {
        entries(&[
            "Label",
            "Label.id required",
            "Label.text required",
            "Label.position optional",
        ])
    }

    #[test]
    fn reads_the_component_table() {
        assert_eq!(spec_component_entries(TABLE), label());
    }

    #[test]
    #[should_panic(expected = "only here: [\"Label.tooltip optional\"]")]
    fn a_field_without_a_spec_row_fails_by_name() {
        let mut ours = label();
        ours.insert("Label.tooltip optional".to_string());
        assert_same_entries("t", &ours, &spec_component_entries(TABLE), &BTreeSet::new());
    }

    #[test]
    #[should_panic(expected = "only in the spec: [\"Label.position optional\"]")]
    fn a_spec_row_without_a_catalog_entry_fails_by_name() {
        let mut ours = label();
        ours.remove("Label.position optional");
        assert_same_entries("t", &ours, &spec_component_entries(TABLE), &BTreeSet::new());
    }

    #[test]
    fn a_labelled_extension_is_set_aside() {
        let mut ours = label();
        ours.extend(entries(&["Grid", "Grid.id required", "Label.tooltip optional"]));
        assert_same_entries(
            "t",
            &ours,
            &spec_component_entries(TABLE),
            &entries(&["Grid", "Label.tooltip"]),
        );
    }

    #[test]
    fn a_labelled_field_covers_its_members() {
        assert!(is_labelled("Label.style=Compact", "Label.style"));
        assert!(!is_labelled("Label.styles optional", "Label.style"));
    }

    #[test]
    #[should_panic(expected = "does not accept it")]
    fn a_stale_label_fails() {
        assert_no_stale_labels(&entries(&["Grid"]), &[&label()]);
    }

    /// A name neither the pin defines nor TrustSC labels gets the code any unknown name gets,
    /// whatever a newer contract release may say about it (ADR-025).
    #[test]
    fn an_unlabelled_newer_name_is_refused_as_unknown() {
        let clock = |format: &str, extra: &str| {
            format!("Clock {{\nid: a;\nwidth: 90px;\nheight: 20px;\nformat: {format};\n{extra}}}")
        };
        for (component, expected) in [
            ("Gauge {\nid: a;\n}".to_string(), code::UNKNOWN_COMPONENT),
            (clock("TimeSeconds", "style: Wide;\n"), code::UNKNOWN_FIELD),
            (clock("TimeMillis", ""), code::NAMED_VALUE_OUTSIDE_SET),
        ] {
            let source = format!(
                "Screen S {{\nlayout: Vertical {{ spacing: 0px; padding: 0px; }}\n{component}\n}}\n"
            );
            let diagnostics = parse(source.as_bytes()).expect_err(&component);
            assert_eq!(diagnostics[0].code, expected, "{component}: {diagnostics:?}");
        }
    }

    #[test]
    #[should_panic(expected = "but the pinned contract defines it")]
    fn a_label_on_a_pinned_entry_fails() {
        assert_same_entries("t", &label(), &label(), &entries(&["Label.text"]));
    }

    #[test]
    #[should_panic(expected = "no table with header")]
    fn a_reshaped_table_fails_instead_of_reading_as_empty() {
        spec_component_entries("| Component | Fields |\n|---|---|\n");
    }

    #[test]
    fn a_none_row_is_set_aside_and_a_declared_entry_too() {
        let manifest = Manifest::read(&repo_root().join("medui-conformance.toml"));
        let table = "## Local dictionary extensions\n\n| Entry | Proposal | Upstream state | Introduced by |\n|---|---|---|---|\n| `TRUSTSC-X001` | none | x | #1 |\n| `TRUSTSC-X003` | MEDUI-DEC-015 | x | #1 |\n";
        let set = local_extensions(&manifest, "", table);
        assert!(set.contains("TRUSTSC-X001") && set.contains("TRUSTSC-X003"));
        assert!(set.contains("TRUSTSC-X008"), "declared in the manifest");
    }

    #[test]
    #[should_panic(expected = "is no declaration")]
    fn a_comment_label_is_no_declaration() {
        let manifest = Manifest::read(&repo_root().join("medui-conformance.toml"));
        local_extensions(&manifest, "# local-extension: Grid MedUI#32", "");
    }
}

/// The gate of the case inputs and of the known outcomes (#237): they must neither ignore an
/// input nor let a case pass for what it did not show.
#[cfg(test)]
mod known_outcomes_gate {
    use super::*;

    fn case(id: &str, expect_valid: bool, logical_inputs: LogicalInputs) -> Case {
        Case {
            id: id.to_string(),
            phase: "layout".to_string(),
            source: PathBuf::new(),
            inputs: SemanticInputs::default(),
            logical_inputs,
            expect_valid,
            expected: Vec::new(),
            clock_renderings: Vec::new(),
            compiled: None,
        }
    }

    /// An input no check reads yet (`CONSUMED_LOGICAL_INPUTS` lists the ones that are read).
    fn with_unread_input() -> LogicalInputs {
        LogicalInputs {
            charsets: Some(vec!["AsciiText".to_string()]),
            ..LogicalInputs::default()
        }
    }

    fn inputs(text: &str) -> (SemanticInputs, LogicalInputs) {
        let path = Path::new("case.json");
        read_inputs(&Json::parse(text, path), path)
    }

    #[test]
    fn every_new_input_is_read_and_kept() {
        let (semantic, logical) = inputs(
            r#"{
                "imageIds": ["logo"],
                "imageSizes": [{"id": "logo", "width": 32, "height": 16}],
                "charsets": ["PATIENT-ID"],
                "lineMetrics": {"advance": 12, "height": 10},
                "textMeasurements": [{"locale": "en-US", "key": "a", "width": 0, "lines": 2}]
            }"#,
        );
        assert_eq!(semantic.image_ids, ["logo"]);
        assert_eq!(
            logical,
            LogicalInputs {
                image_sizes: Some(vec![ImageSize { id: "logo".into(), width: 32, height: 16 }]),
                charsets: Some(vec!["PATIENT-ID".into()]),
                line_metrics: Some(LineMetrics { advance: 12, height: 10 }),
                text_measurements: Some(vec![TextMeasurement {
                    locale: "en-US".into(),
                    key: "a".into(),
                    width: 0,
                    lines: 2,
                }]),
            }
        );
        assert_eq!(
            logical.names(),
            ["imageSizes", "charsets", "lineMetrics", "textMeasurements"]
        );
    }

    #[test]
    fn a_case_without_them_has_none() {
        let (_, logical) = inputs(r#"{"themeTokens": ["a"]}"#);
        assert_eq!(logical, LogicalInputs::default());
    }

    #[test]
    fn an_empty_list_is_still_a_supplied_input() {
        let (_, logical) = inputs(r#"{"charsets": [], "imageSizes": [], "textMeasurements": []}"#);
        assert_eq!(logical.names(), ["imageSizes", "charsets", "textMeasurements"]);
    }

    #[test]
    fn what_the_schema_refuses_is_refused_here() {
        for broken in [
            r#"{"imageSizes": [{"id": "a", "width": 1}]}"#,
            r#"{"imageSizes": [{"id": "a", "width": 0, "height": 1}]}"#,
            r#"{"imageSizes": [{"id": "a", "width": 1, "height": 1, "depth": 1}]}"#,
            r#"{"imageSizes": [{"id": "", "width": 1, "height": 1}]}"#,
            r#"{"charsets": ["a", "a"]}"#,
            r#"{"charsets": [""]}"#,
            r#"{"lineMetrics": {"advance": 1}}"#,
            r#"{"lineMetrics": {"advance": 0, "height": 1}}"#,
            r#"{"lineMetrics": {"advance": 1, "height": 1, "gap": 0}}"#,
            r#"{"textMeasurements": [{"locale": "en", "key": "a", "width": -1, "lines": 1}]}"#,
            r#"{"textMeasurements": [{"locale": "en", "key": "a", "width": 1, "lines": 0}]}"#,
            r#"{"textMeasurements": [{"locale": "en", "key": "a", "width": 1}]}"#,
            r#"{"textMeasurements": [{"locale": "", "key": "a", "width": 1, "lines": 1}]}"#,
            r#"{"textPackages": [{"locale": "en", "keys": ["a", "a"]}]}"#,
            r#"{"lineHeight": 3}"#,
        ] {
            assert!(
                std::panic::catch_unwind(|| inputs(broken)).is_err(),
                "{broken} must be refused"
            );
        }
    }

    fn seen() -> String {
        "accepted".to_string()
    }

    #[test]
    fn a_budget_input_without_its_partner_is_unread() {
        let alone = case(
            "X",
            true,
            LogicalInputs {
                line_metrics: Some(LineMetrics { advance: 12, height: 10 }),
                ..LogicalInputs::default()
            },
        );
        assert!(matches!(classify(&alone, Ok(()), seen()), Judgement::NotJudged { .. }));
    }

    #[test]
    fn an_acceptance_that_ignores_an_input_is_not_a_pass() {
        let supplied = case("X", true, with_unread_input());
        assert!(matches!(
            classify(&supplied, Ok(()), seen()),
            Judgement::NotJudged { .. }
        ));
        // The same acceptance without the input is a pass.
        assert_eq!(
            classify(&case("X", true, LogicalInputs::default()), Ok(()), seen()),
            Judgement::Passed
        );
    }

    #[test]
    fn a_disagreement_with_an_unread_input_is_not_judged_and_without_one_it_fails() {
        let message = || Err("wrong".to_string());
        assert!(matches!(
            classify(&case("X", false, with_unread_input()), message(), seen()),
            Judgement::NotJudged { .. }
        ));
        assert_eq!(
            classify(&case("X", false, LogicalInputs::default()), message(), seen()),
            Judgement::Failed { message: "wrong".to_string(), observed: seen() }
        );
    }

    #[test]
    fn an_exactly_reproduced_refusal_is_a_pass_even_with_an_unread_input() {
        assert_eq!(
            classify(&case("X", false, with_unread_input()), Ok(()), seen()),
            Judgement::Passed
        );
    }

    fn passes(id: &str) -> Case {
        case(id, true, LogicalInputs::default())
    }

    #[test]
    fn an_unreadable_source_is_not_an_observation() {
        let mut case = case("X", true, LogicalInputs::default());
        // A source that cannot be read is not an observation: it never equals a recorded report.
        case.source = PathBuf::from("/nonexistent/source.medui");
        assert!(observed_signature(&case).starts_with("unobservable: "));
    }

    #[test]
    fn the_known_lists_must_match_the_outcomes_exactly() {
        let (a, b, c) = (passes("A"), passes("B"), passes("C"));
        let failed = |observed: &str| Judgement::Failed {
            message: "m".into(),
            observed: observed.into(),
        };
        let unjudged = |observed: &str| Judgement::NotJudged {
            reason: "m".into(),
            observed: observed.into(),
        };
        let run = |judgements: Vec<(&Case, Judgement)>, f: &[Known], n: &[Known]| {
            known_outcome_problems(&judgements, f, n)
        };
        // Agreement.
        assert_eq!(
            run(
                vec![(&a, failed("E@1:1")), (&b, unjudged("accepted")), (&c, Judgement::Passed)],
                &[("A", "#1", "E@1:1")],
                &[("B", "#2", "accepted")]
            ),
            Vec::<String>::new()
        );
        // An unlisted failure, and an unlisted case that is not judged.
        let problems = run(vec![(&a, failed("x")), (&b, unjudged("x"))], &[], &[]);
        assert!(problems[0].contains("A fails and no issue owns it"), "{problems:?}");
        assert!(problems[1].contains("B is not judged and no issue owns that"), "{problems:?}");
        // A listed case that passes: the list must shrink.
        let problems = run(vec![(&a, Judgement::Passed)], &[("A", "#1", "x")], &[]);
        assert!(problems[0].contains("A passes now"), "{problems:?}");
        // A listed failure that fails differently, in either list: a new defect.
        let problems = run(vec![(&a, failed("E@2:1"))], &[("A", "#1", "E@1:1")], &[]);
        assert!(problems[0].contains("no longer reports what was reviewed"), "{problems:?}");
        let problems = run(vec![(&a, unjudged("accepted"))], &[], &[("A", "#1", "E@1:1")]);
        assert!(problems[0].contains("no longer reports what was reviewed"), "{problems:?}");
        // A listed failure that is no longer a failure of the listed kind.
        let problems = run(vec![(&a, unjudged("x"))], &[("A", "#1", "x")], &[]);
        assert!(problems.iter().any(|p| p.contains("listed as failing but is not judged")));
        let problems = run(vec![(&a, failed("x"))], &[], &[("A", "#1", "x")]);
        assert!(problems[0].contains("listed as not judged"), "{problems:?}");
        // A stale entry, a duplicate, a case in both lists, and an owner that is no issue.
        let problems = run(
            vec![(&a, failed("x"))],
            &[("A", "#1", "x"), ("A", "#1", "x"), ("Z", "#1", "x")],
            &[("A", "soon", "x")],
        );
        for expected in [
            "list A twice",
            "which no claimed pinned case has",
            "listed as failing and as not judged",
            "not an issue number",
        ] {
            assert!(problems.iter().any(|p| p.contains(expected)), "{expected}: {problems:?}");
        }
    }

    #[test]
    fn the_recorded_lists_name_open_issue_numbers_and_no_case_twice() {
        let all = KNOWN_FAILURES.iter().chain(KNOWN_NOT_JUDGED).collect::<Vec<_>>();
        let ids = all.iter().map(|(id, ..)| id).collect::<BTreeSet<_>>();
        assert_eq!(ids.len(), all.len());
        for (id, issue, _) in all {
            assert!(id.starts_with("MEDUI-CASE-"), "{id}");
            assert!(["#238", "#239", "#240", "#247"].contains(issue), "{id}: {issue}");
        }
    }
}

/// The comparison with `expected.compiled` (MEDUI-DEC-009, #243): each observable it pins can fail
/// on its own, and what the contract leaves free does not.
#[cfg(test)]
mod compiled_gate {
    use super::*;

    const SOURCE: &str = "Screen PositionedOverRowBackground {
    layout: Vertical { spacing: 0px; padding: 0px; }
    surface: 300px, 200px;
    Label {
        id: badge;
        width: 60px;
        height: 20px;
        position: 230px, 10px;
        text: t(\"STR-BADGE\");
        color: Theme.Colors.Alert;
    }
    Row {
        id: band;
        height: 40px;
        background: Theme.Colors.TopbarBackground;
        Label {
            id: caption;
            width: 100px;
            height: 40px;
            text: t(\"STR-CAPTION\");
            color: Theme.Colors.Title;
        }
    }
    VulkanViewport {
        id: scene;
        width: Fill;
        height: Fill;
        stream_source: \"SCENE\";
    }
}
";

    fn node(id: &str, kind: &str, rect: [i64; 4]) -> (String, String, [i64; 4]) {
        (id.to_string(), kind.to_string(), rect)
    }

    /// What the contract pins for [`SOURCE`], with the background first.
    fn pinned() -> ExpectedCompiled {
        ExpectedCompiled {
            surface: Some((300, 200)),
            nodes: Some(vec![
                node("band-background", "Panel", [0, 0, 300, 40]),
                node("badge", "Label", [230, 10, 60, 20]),
                node("caption", "Label", [0, 0, 100, 40]),
                node("scene", "VulkanViewport", [0, 40, 300, 160]),
            ]),
            goldens: Some(vec![("badge".to_string(), vec!["Bounds".to_string()])]),
        }
    }

    fn differences(expected: &ExpectedCompiled) -> Vec<&'static str> {
        let screen = parse(SOURCE.as_bytes()).expect("the source parses");
        compiled_differences(expected, &screen).into_iter().map(|(part, _)| part).collect()
    }

    #[test]
    fn the_pinned_screen_is_what_this_source_compiles_to() {
        assert_eq!(differences(&pinned()), Vec::<&str>::new());
    }

    #[test]
    fn a_pin_may_name_only_some_observables() {
        let only_surface = ExpectedCompiled { surface: Some((300, 200)), ..Default::default() };
        assert_eq!(differences(&only_surface), Vec::<&str>::new());
        assert_eq!(differences(&ExpectedCompiled::default()), Vec::<&str>::new());
    }

    #[test]
    fn a_different_surface_is_refused() {
        let expected = ExpectedCompiled { surface: Some((300, 201)), ..pinned() };
        assert_eq!(differences(&expected), ["surface"]);
    }

    #[test]
    fn a_missing_extra_or_moved_node_or_another_kind_is_refused() {
        type Nodes = Vec<(String, String, [i64; 4])>;
        let tampers: [fn(&mut Nodes); 5] = [
            |nodes| {
                nodes.pop();
            },
            |nodes| nodes.push(node("extra", "Label", [0, 0, 1, 1])),
            |nodes| nodes[1].2[0] += 1,
            |nodes| nodes[1].1 = "Button".to_string(),
            |nodes| nodes[0].0 = "band".to_string(),
        ];
        for tamper in tampers {
            let mut expected = pinned();
            tamper(expected.nodes.as_mut().unwrap());
            assert_eq!(differences(&expected), ["nodes"]);
        }
    }

    #[test]
    fn a_listed_order_between_overlapping_nodes_must_hold() {
        // The background overlaps the badge: pinning the badge first is a disagreement ...
        let mut expected = pinned();
        expected.nodes.as_mut().unwrap().swap(0, 1);
        assert_eq!(differences(&expected), ["order"]);
        // ... while the order of nodes sharing no pixel is free (scene and badge do not overlap).
        let mut expected = pinned();
        expected.nodes.as_mut().unwrap().swap(1, 3);
        assert_eq!(differences(&expected), Vec::<&str>::new());
    }

    #[test]
    fn rectangles_touching_along_an_edge_do_not_overlap() {
        assert!(!rectangles_overlap(&[0, 0, 10, 10], &[10, 0, 5, 5]));
        assert!(!rectangles_overlap(&[0, 0, 10, 10], &[0, 10, 5, 5]));
        assert!(!rectangles_overlap(&[0, 0, 0, 10], &[0, 0, 5, 5]));
        assert!(rectangles_overlap(&[0, 0, 10, 10], &[9, 9, 5, 5]));
    }

    #[test]
    fn goldens_are_compared_by_node_and_checks_exactly() {
        let mut expected = pinned();
        expected.goldens = Some(vec![("badge".to_string(), vec!["Bounds".into(), "ColorHash".into()])]);
        assert_eq!(differences(&expected), ["goldens"]);
        expected.goldens = Some(vec![]);
        assert_eq!(differences(&expected), ["goldens"]);
        expected.goldens = Some(vec![("scene".to_string(), vec!["Bounds".into()])]);
        assert_eq!(differences(&expected), ["goldens"]);
    }
}
