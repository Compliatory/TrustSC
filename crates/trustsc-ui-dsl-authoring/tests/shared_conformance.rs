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
    path::{Path, PathBuf},
    process::Command,
};

use trustsc_text_static::layout::{clock_characters, date_characters};
use trustsc_ui::ClockFormat;
use trustsc_ui_dsl_authoring::{
    CLOCK_FORMATS, SYSTEM_EVENTS,
    Diagnostic, NodeKind, ScreenDefinition, ScreenItem, SemanticInputs, SemanticTextPackage,
    analyze, code, local_code, parse, resolve_layout, row_schema, validate_safety, widget_catalog,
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
    for case in &cases {
        if manifest.capabilities.contains(&case.phase) {
            run_case(case, &manifest);
            executed.insert(case.phase.clone());
        } else {
            skipped.push(format!("{} ({})", case.id, case.phase));
        }
    }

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
        "MedUI conformance: {} executed / {} compiler case(s) at {}; claimed {:?}; unclaimed and not asserted: {}",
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
            diagnostics.extend(resolve_layout(&screen, None).diagnostics);
            diagnostics
        }
        "safety" => validate_safety(&screen),
        other => panic!("{}: no adapter for phase {other:?}", case.id),
    };
    (Some(screen), diagnostics)
}

/// Every name the source itself uses, offered back as resolvable, in one approved locale.
fn names_used_by(screen: &ScreenDefinition) -> SemanticInputs {
    let mut inputs = SemanticInputs::default();
    let mut keys = BTreeSet::new();
    let mut nodes = Vec::new();
    for item in &screen.items {
        match item {
            ScreenItem::Component(node) => nodes.push(node),
            ScreenItem::Row(row) => {
                inputs.theme_tokens.extend(row.background.clone());
                nodes.extend(&row.children);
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

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The pinned checkout, or `None` when a developer is running without one. Absent in CI this is a
/// hard failure: a claimed phase is never silently skipped where the evidence is produced.
fn conformance_root() -> Option<PathBuf> {
    match std::env::var_os("MEDUI_CONFORMANCE_DIR") {
        Some(value) => Some(PathBuf::from(value)),
        None if std::env::var_os("CI").is_some() => panic!(
            "MEDUI_CONFORMANCE_DIR is unset in CI. The pinned Compliatory/MedUI checkout is \
             required to substantiate the capabilities claimed in medui-conformance.toml."
        ),
        None => {
            eprintln!(
                "MedUI conformance: SKIPPED — set MEDUI_CONFORMANCE_DIR to a checkout of the \
                 commit pinned in medui-conformance.toml to run the shared cases locally."
            );
            None
        }
    }
}

/// Verifies that the cases came from the commit named in the conformance report. Using Git to
/// resolve `HEAD` also handles worktrees, symbolic refs, and packed refs without duplicating
/// Git's repository-layout rules here.
fn assert_checkout_matches(root: &Path, commit: &str) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap_or_else(|error| {
            panic!(
                "cannot run git to verify the MedUI checkout at {}: {error}",
                root.display()
            )
        });
    assert!(
        output.status.success(),
        "cannot resolve HEAD for the MedUI checkout at {}: {}",
        root.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let resolved =
        String::from_utf8(output.stdout).expect("the MedUI checkout's commit id should be UTF-8");
    let resolved = resolved.trim();
    assert!(
        resolved.eq_ignore_ascii_case(commit),
        "MEDUI_CONFORMANCE_DIR is at {resolved}, but medui-conformance.toml pins {commit}"
    );
}

// -------------------------------------------------------------------------------------------
// medui-conformance.toml
// -------------------------------------------------------------------------------------------

/// The declared diagnostic position precision from `spec/diagnostics.md`.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Positions {
    /// Line and exact 1-based UTF-8 byte column; both pinned positions are checked.
    Full,
    /// Line only; the pinned line is checked and every column is required to be absent.
    LineOnly,
    /// Neither; both are required to be absent.
    None,
}

#[derive(Debug)]
struct Manifest {
    commit: String,
    capabilities: Vec<String>,
    positions: Positions,
}

impl Manifest {
    /// A deliberately strict reader for this repository's own six-key manifest rather than a
    /// general TOML parser: `crates/` takes no third-party dependencies, and anything this does
    /// not recognise is an error instead of a silently ignored line.
    fn read(path: &Path) -> Manifest {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{} should read: {error}", path.display()));

        let mut commit = None;
        let mut capabilities = None;
        let mut positions = None;

        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once(" = ").unwrap_or_else(|| {
                panic!(
                    "{}:{}: expected `key = value`, got {line:?}",
                    path.display(),
                    index + 1
                )
            });
            match key {
                "commit" => commit = Some(unquote(path, index, value).to_string()),
                "capabilities" => capabilities = Some(string_array(path, index, value)),
                "positions" => {
                    positions = Some(match unquote(path, index, value) {
                        "full" => Positions::Full,
                        "line-only" => Positions::LineOnly,
                        "none" => Positions::None,
                        other => panic!(
                            "{}:{}: positions must be \"full\", \"line-only\" or \"none\", got \
                             {other:?}",
                            path.display(),
                            index + 1
                        ),
                    })
                }
                "repository" | "version" => {}
                other => panic!(
                    "{}:{}: unknown key {other:?}; update this harness when the manifest grows a key",
                    path.display(),
                    index + 1
                ),
            }
        }

        let commit = commit.unwrap_or_else(|| panic!("{} must pin a `commit`", path.display()));
        assert!(
            commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "{} must pin a 40-character commit SHA, got {commit:?}",
            path.display()
        );
        let capabilities = capabilities
            .unwrap_or_else(|| panic!("{} must declare `capabilities`", path.display()));
        assert!(
            !capabilities.is_empty(),
            "{} declares no capabilities, so this suite would assert nothing. Remove the pin or \
             claim a phase.",
            path.display()
        );

        Manifest {
            commit,
            capabilities,
            positions: positions
                .unwrap_or_else(|| panic!("{} must declare `positions`", path.display())),
        }
    }
}

fn unquote<'a>(path: &Path, index: usize, value: &'a str) -> &'a str {
    value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_else(|| {
            panic!(
                "{}:{}: expected a quoted string, got {value:?}",
                path.display(),
                index + 1
            )
        })
}

fn string_array(path: &Path, index: usize, value: &str) -> Vec<String> {
    let inner = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or_else(|| {
            panic!(
                "{}:{}: expected an array, got {value:?}",
                path.display(),
                index + 1
            )
        });
    inner
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| unquote(path, index, entry).to_string())
        .collect()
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
    expect_valid: bool,
    expected: Vec<ExpectedDiagnostic>,
    clock_renderings: Vec<(String, String)>,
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

        let inputs = json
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
            clock_renderings,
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

/// A case's `inputs` object. An unknown key fails the case rather than being ignored.
fn read_inputs(json: &Json, path: &Path) -> SemanticInputs {
    let strings = |value: &Json| {
        value
            .array(path)
            .iter()
            .map(|entry| entry.string(path).to_string())
            .collect::<Vec<_>>()
    };
    let mut inputs = SemanticInputs::default();
    for (key, value) in json.members(path) {
        match key.as_str() {
            "themeTokens" => inputs.theme_tokens = strings(value),
            "templates" => inputs.templates = strings(value),
            "imageIds" => inputs.image_ids = strings(value),
            "textPackages" => {
                inputs.text_packages = value
                    .array(path)
                    .iter()
                    .map(|package| {
                        assert_eq!(
                            package.members(path).len(),
                            2,
                            "{}: a text package has `locale` and `keys` only",
                            path.display()
                        );
                        SemanticTextPackage {
                            locale: package.get(path, "locale").string(path).to_string(),
                            keys: strings(package.get(path, "keys")).into_iter().collect(),
                        }
                    })
                    .collect();
            }
            other => panic!("{}: unknown inputs key {other:?}", path.display()),
        }
    }
    inputs
}

// -------------------------------------------------------------------------------------------
// A strict reader for the JSON subset `schemas/case.schema.json` permits
// -------------------------------------------------------------------------------------------
//
// `crates/` takes no third-party dependencies (AGENTS.md trust zones), so rather than pull
// `serde_json` into a governed crate this reads the small, schema-constrained shape the pinned
// cases use. It is strict on purpose: escapes, floats, and `null` are rejected outright, so a
// case this cannot represent fails loudly instead of being silently misread into a vacuous pass.

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn parse(text: &str, path: &Path) -> Json {
        let bytes = text.as_bytes();
        let mut at = 0usize;
        let value = parse_value(bytes, &mut at, path);
        skip_whitespace(bytes, &mut at);
        assert_eq!(
            at,
            bytes.len(),
            "{}: trailing content after the top-level JSON value",
            path.display()
        );
        value
    }

    fn get(&self, path: &Path, key: &str) -> &Json {
        match self {
            Json::Obj(members) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
                .unwrap_or_else(|| panic!("{}: missing required member {key:?}", path.display())),
            other => panic!("{}: expected an object, got {other:?}", path.display()),
        }
    }

    fn optional(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(members) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    fn members(&self, path: &Path) -> &[(String, Json)] {
        match self {
            Json::Obj(members) => members,
            other => panic!("{}: expected an object, got {other:?}", path.display()),
        }
    }

    fn string(&self, path: &Path) -> &str {
        match self {
            Json::Str(value) => value,
            other => panic!("{}: expected a string, got {other:?}", path.display()),
        }
    }

    fn integer(&self, path: &Path) -> i64 {
        match self {
            Json::Int(value) => *value,
            other => panic!("{}: expected an integer, got {other:?}", path.display()),
        }
    }

    fn boolean(&self, path: &Path) -> bool {
        match self {
            Json::Bool(value) => *value,
            other => panic!("{}: expected a boolean, got {other:?}", path.display()),
        }
    }

    fn array(&self, path: &Path) -> &[Json] {
        match self {
            Json::Arr(values) => values,
            other => panic!("{}: expected an array, got {other:?}", path.display()),
        }
    }
}

fn skip_whitespace(bytes: &[u8], at: &mut usize) {
    while *at < bytes.len() && bytes[*at].is_ascii_whitespace() {
        *at += 1;
    }
}

fn expect_byte(bytes: &[u8], at: &mut usize, byte: u8, path: &Path) {
    skip_whitespace(bytes, at);
    assert!(
        *at < bytes.len() && bytes[*at] == byte,
        "{}: expected {:?} at byte {at}",
        path.display(),
        byte as char
    );
    *at += 1;
}

fn parse_value(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    skip_whitespace(bytes, at);
    assert!(
        *at < bytes.len(),
        "{}: unexpected end of input",
        path.display()
    );
    match bytes[*at] {
        b'{' => parse_object(bytes, at, path),
        b'[' => parse_array(bytes, at, path),
        b'"' => Json::Str(parse_string(bytes, at, path)),
        b't' | b'f' => parse_bool(bytes, at, path),
        b'-' | b'0'..=b'9' => parse_integer(bytes, at, path),
        other => panic!(
            "{}: unsupported JSON value starting with {:?} at byte {at}",
            path.display(),
            other as char
        ),
    }
}

fn parse_object(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    expect_byte(bytes, at, b'{', path);
    let mut members = Vec::new();
    skip_whitespace(bytes, at);
    if *at < bytes.len() && bytes[*at] == b'}' {
        *at += 1;
        return Json::Obj(members);
    }
    loop {
        skip_whitespace(bytes, at);
        let key = parse_string(bytes, at, path);
        expect_byte(bytes, at, b':', path);
        let value = parse_value(bytes, at, path);
        assert!(
            !members
                .iter()
                .any(|(name, _): &(String, Json)| name == &key),
            "{}: duplicate member {key:?}",
            path.display()
        );
        members.push((key, value));
        skip_whitespace(bytes, at);
        match bytes.get(*at) {
            Some(b',') => *at += 1,
            Some(b'}') => {
                *at += 1;
                return Json::Obj(members);
            }
            other => panic!(
                "{}: expected ',' or '}}' in object, got {other:?} at byte {at}",
                path.display()
            ),
        }
    }
}

fn parse_array(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    expect_byte(bytes, at, b'[', path);
    let mut values = Vec::new();
    skip_whitespace(bytes, at);
    if *at < bytes.len() && bytes[*at] == b']' {
        *at += 1;
        return Json::Arr(values);
    }
    loop {
        values.push(parse_value(bytes, at, path));
        skip_whitespace(bytes, at);
        match bytes.get(*at) {
            Some(b',') => *at += 1,
            Some(b']') => {
                *at += 1;
                return Json::Arr(values);
            }
            other => panic!(
                "{}: expected ',' or ']' in array, got {other:?} at byte {at}",
                path.display()
            ),
        }
    }
}

fn parse_string(bytes: &[u8], at: &mut usize, path: &Path) -> String {
    expect_byte(bytes, at, b'"', path);
    let start = *at;
    while *at < bytes.len() && bytes[*at] != b'"' {
        assert_ne!(
            bytes[*at],
            b'\\',
            "{}: escape sequences are not supported by this reader",
            path.display()
        );
        *at += 1;
    }
    assert!(*at < bytes.len(), "{}: unterminated string", path.display());
    let value = std::str::from_utf8(&bytes[start..*at])
        .unwrap_or_else(|error| panic!("{}: string is not UTF-8: {error}", path.display()))
        .to_string();
    *at += 1;
    value
}

fn parse_bool(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    if bytes[*at..].starts_with(b"true") {
        *at += 4;
        Json::Bool(true)
    } else if bytes[*at..].starts_with(b"false") {
        *at += 5;
        Json::Bool(false)
    } else {
        panic!("{}: invalid literal at byte {at}", path.display())
    }
}

fn parse_integer(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    let start = *at;
    if bytes[*at] == b'-' {
        *at += 1;
    }
    while *at < bytes.len() && bytes[*at].is_ascii_digit() {
        *at += 1;
    }
    // `case.schema.json` uses integers only; a float here means the case says something this
    // reader would otherwise round away.
    assert!(
        !matches!(bytes.get(*at), Some(b'.') | Some(b'e') | Some(b'E')),
        "{}: non-integer numbers are not supported by this reader",
        path.display()
    );
    let text = std::str::from_utf8(&bytes[start..*at]).expect("digits are ASCII");
    Json::Int(
        text.parse().unwrap_or_else(|error| {
            panic!("{}: invalid integer {text:?}: {error}", path.display())
        }),
    )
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
        .find(|case| manifest.capabilities.contains(&case.phase) && case.expect_valid)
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
        .find(|case| case.phase == phase && !case.expect_valid)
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
        .find(|case| !case.clock_renderings.is_empty())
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

#[test]
fn compiler_tables_match_the_pinned_specification() {
    let manifest_path = repo_root().join("medui-conformance.toml");
    let manifest = Manifest::read(&manifest_path);
    let extensions = local_extensions(
        &fs::read_to_string(&manifest_path).expect("the manifest should read"),
    );
    let Some(root) = conformance_root() else {
        return;
    };
    assert_checkout_matches(&root, &manifest.commit);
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
    assert_same_entries(
        "diagnostic codes",
        &every_code,
        &spec_code_entries(&diagnostics),
        &extensions,
    );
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
    clock.chain(events).collect()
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
    let mut component = String::new();
    table_rows(markdown, &["Field", "Component", "Members", "Rendering"])
        .iter()
        .map(|row| {
            // Blank cells continue the row above.
            if !row[0].is_empty() {
                field = single_code_span(&row[0]);
                component = single_code_span(&row[1]);
            }
            format!("{component}.{field}={}", single_code_span(&row[2]))
        })
        .collect()
}

fn spec_code_entries(markdown: &str) -> BTreeSet<String> {
    table_rows(markdown, &["Code", "Phase", "Meaning"])
        .iter()
        .map(|row| single_code_span(&row[0]))
        .collect()
}

/// Entries labelled `# local-extension: <Entry> <proposal-ref>` in the manifest (#114). A line that
/// mentions a label but is not exactly one is an error.
fn local_extensions(manifest: &str) -> BTreeSet<String> {
    manifest
        .lines()
        .filter(|line| {
            let comment = line.trim_start().trim_start_matches('#').trim_start();
            line.contains("local-extension:")
                || (line.trim_start().starts_with('#') && comment.starts_with("local-extension"))
        })
        .map(|line| {
            let label = line
                .strip_prefix("# local-extension: ")
                .map(|rest| rest.split(' ').collect::<Vec<_>>());
            match label.as_deref() {
                Some([entry, proposal]) if !entry.is_empty() && !proposal.is_empty() => {
                    (*entry).to_string()
                }
                _ => panic!("malformed local-extension label: {line:?}"),
            }
        })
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
            &local_extensions(
                "# local-extension: Grid MedUI#32\n# local-extension: Label.tooltip MedUI#32",
            ),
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
            ("Column {\nid: a;\n}".to_string(), code::UNKNOWN_COMPONENT),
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
    #[should_panic(expected = "malformed local-extension label")]
    fn a_malformed_label_fails() {
        local_extensions("# local-extension: Grid");
    }
}
