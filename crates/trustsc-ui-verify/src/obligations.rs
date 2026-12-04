//! What a verification run owes, derived from the compiled screen and the request alone, and the
//! reconciliation of those obligations with the outcomes the run produced. A check that never ran
//! cannot fail: only an obligation derived without looking at the results can report it.
//!
//! The applicability table is the one of `docs/verification/ui-verification.md`. It is written
//! apart from [`crate::verify_frame`] on purpose, and is the only one: the evidence envelope takes
//! its obligations from it too.

use std::collections::{HashMap, HashSet};
use std::fmt;

use trustsc_ui::{CompiledNodeKind, CompiledScreenPackage, CvCheckKind};

use crate::{CheckKind, CheckOutcome, painted};

/// The locale an obligation is owed in.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Scope<'a> {
    /// A screen that draws no text renders the same frame in every locale.
    LocaleFree,
    Locale(&'a str),
}

impl<'a> Scope<'a> {
    /// The scope of everything checked on a frame of `screen` rendered in `locale`.
    pub fn of(screen: &CompiledScreenPackage, locale: &'a str) -> Self {
        if screen.draws_text() {
            Scope::Locale(locale)
        } else {
            Scope::LocaleFree
        }
    }
}

/// What one outcome is about. Two locales or two captures never share a key.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ObligationKey<'a> {
    pub screen: &'a str,
    pub node: &'a str,
    pub check: CheckKind,
    pub scope: Scope<'a>,
    /// The scenario id, `None` for the base capture.
    pub scenario: Option<&'a str>,
    /// The scenario's capture label, `None` for the base capture and for a binding.
    pub capture: Option<&'a str>,
    /// The scenario step of a binding, `None` for everything else.
    pub step: Option<u32>,
}

impl fmt::Display for ObligationKey<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = match self.scope {
            Scope::LocaleFree => "locale-free",
            Scope::Locale(locale) => locale,
        };
        write!(f, "screen={}", self.screen)?;
        if !self.node.is_empty() {
            write!(f, " node={}", self.node)?;
        }
        write!(f, " check={} scope={scope}", self.check.as_str())?;
        if let Some(scenario) = self.scenario {
            write!(f, " scenario={scenario}")?;
        }
        match self.step {
            Some(step) => write!(f, " step={step}"),
            None => write!(f, " capture={}", self.capture.unwrap_or("base")),
        }
    }
}

/// What an expectation step pins.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpectKind {
    Text,
    Status,
    Number,
}

impl ExpectKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ExpectKind::Text => "text",
            ExpectKind::Status => "status",
            ExpectKind::Number => "number",
        }
    }
}

/// One expectation step of a script: after what precedes `step`, `source` holds `value`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expectation<'a> {
    pub step: u32,
    pub kind: ExpectKind,
    pub source: &'a str,
    pub value: String,
}

/// A scenario the run is asked to replay, as its script declares it: the capture labels in script
/// order and the expectations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestedScenario<'a> {
    pub id: &'a str,
    pub captures: Vec<&'a str>,
    pub expectations: Vec<Expectation<'a>>,
}

/// The checks owed on one captured frame. `in_scenario` says whether a scenario drives its data,
/// which on a [`painted::scene_driven`] node replaces tint and digest checks by `RegionPainted`.
pub(crate) fn capture_checks(
    screen: &CompiledScreenPackage,
    in_scenario: bool,
) -> Vec<(&'static str, CheckKind)> {
    let mut owed = Vec::new();
    for node in screen.nodes {
        // Chrome fill, drawn text.
        let (chrome, text) = match node.kind {
            CompiledNodeKind::Panel(_) => (true, false),
            CompiledNodeKind::Button(_)
            | CompiledNodeKind::CriticalButton(_)
            | CompiledNodeKind::TextInput(_) => (true, true),
            CompiledNodeKind::Label(_)
            | CompiledNodeKind::Clock(_)
            | CompiledNodeKind::NumericDisplay(_)
            | CompiledNodeKind::StatusIndicator(_) => (false, true),
            CompiledNodeKind::Image(_)
            | CompiledNodeKind::VulkanViewport(_)
            | CompiledNodeKind::SignalTrace(_) => (false, false),
        };
        let mut owe = |applies: bool, check| {
            if applies {
                owed.push((node.id, check));
            }
        };
        owe(chrome, CheckKind::ChromeColor);
        owe(!matches!(node.kind, CompiledNodeKind::Panel(_)), CheckKind::InkContainment);
        owe(text, CheckKind::TextContrast);
        owe(node.kind.text_key().is_some(), CheckKind::TextPresence);
        owe(
            in_scenario
                && painted::scene_driven(&node.kind)
                && painted::uniform_ground(screen.nodes, node).is_some(),
            CheckKind::RegionPainted,
        );
    }
    for entry in screen.golden_references {
        let node = screen.find_node(entry.node_id);
        let driven = in_scenario && node.is_some_and(|node| painted::scene_driven(&node.kind));
        let grounded = node.filter(|node| painted::uniform_ground(screen.nodes, node).is_some());
        let bounds = entry.cv_checks.contains(&CvCheckKind::Bounds);
        let hash = !driven && entry.cv_checks.contains(&CvCheckKind::ColorHash);
        let mut owe = |applies: bool, check| {
            if applies {
                owed.push((entry.node_id, check));
            }
        };
        owe(bounds, CheckKind::GoldenBounds);
        owe(hash, CheckKind::ColorHash);
        owe(
            bounds && grounded.is_some_and(|node| painted::extent_equality_applies(&node.kind)),
            CheckKind::ExtentEquality,
        );
        owe(
            hash && grounded.is_some_and(|node| painted::tint_composites(&node.kind).is_some()),
            CheckKind::TintComposition,
        );
    }
    owed
}

/// Every obligation of a run over `locales` and `scenarios`: per locale, the base capture, and per
/// scenario one binding per expectation, each declared capture marker and the checks on its frame. A screen that draws no text owes one locale-free set. Obligations
/// follow the request; [`unrequested_locales`] says what it left out.
pub fn enumerate_obligations<'a>(
    screen: &'a CompiledScreenPackage,
    locales: &[&'a str],
    scenarios: &[RequestedScenario<'a>],
) -> impl Iterator<Item = ObligationKey<'a>> {
    let mut scopes: Vec<Scope<'a>> = Vec::new();
    for locale in locales {
        let scope = Scope::of(screen, locale);
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    let mut captures = vec![(None, None)];
    // The obligations that are not checks of a frame: bindings, then capture markers.
    let mut scripted = Vec::new();
    for scenario in scenarios {
        captures.extend(scenario.captures.iter().map(|label| (Some(scenario.id), Some(*label))));
        let key = |node, check, capture, step| ObligationKey {
            screen: screen.screen_id,
            node,
            check,
            scope: Scope::LocaleFree,
            scenario: Some(scenario.id),
            capture,
            step,
        };
        scripted.extend(scenario.expectations.iter().map(|expectation| {
            key(expectation.source, CheckKind::ScenarioBinding, None, Some(expectation.step))
        }));
        scripted.extend(
            scenario
                .captures
                .iter()
                .map(|label| key("", CheckKind::ScenarioCapture, Some(*label), None)),
        );
    }
    let base = capture_checks(screen, false);
    let driven = capture_checks(screen, true);
    scopes.into_iter().flat_map(move |scope| {
        let mut keys: Vec<_> = scripted.iter().map(|key| ObligationKey { scope, ..*key }).collect();
        for &(scenario, capture) in &captures {
            let owed = if scenario.is_some() { &driven } else { &base };
            keys.extend(owed.iter().map(|&(node, check)| ObligationKey {
                screen: screen.screen_id,
                node,
                check,
                scope,
                scenario,
                capture,
                step: None,
            }));
        }
        keys
    })
}

/// The locales `screen` is approved for that `requested` leaves out.
pub fn unrequested_locales<'a>(
    screen: &'a CompiledScreenPackage,
    requested: &[&str],
) -> Vec<&'a str> {
    screen
        .approved_text_packages
        .iter()
        .map(|approval| approval.locale)
        .filter(|locale| !requested.contains(locale))
        .collect()
}

/// The pairing of obligations with outcomes by key. The first four lists fail a run; the last two
/// are informational, listed so that nothing is dropped silently.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Reconciliation<'a> {
    /// Distinct obligations.
    pub obligations: usize,
    /// Obligations with no outcome.
    pub missing: Vec<ObligationKey<'a>>,
    /// Keys with more than one outcome.
    pub duplicate: Vec<ObligationKey<'a>>,
    /// Outcomes with no obligation.
    pub surplus: Vec<ObligationKey<'a>>,
    /// `NoBaseline` from a check that is a required gate: every check but `ColorHash`.
    pub required_without_baseline: Vec<ObligationKey<'a>>,
    /// `ColorHash` with no committed baseline.
    pub informational_no_baseline: Vec<ObligationKey<'a>>,
    /// `TextContrast` of a `TextInput` with no outcome: an empty field has nothing to measure.
    pub unmeasured: Vec<ObligationKey<'a>>,
}

impl Reconciliation<'_> {
    /// One message per reason the run must fail, each naming its key. A run that owes nothing
    /// verified nothing, and fails too.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.obligations == 0 {
            problems.push("the run has no obligation".to_string());
        }
        for (what, keys) in [
            ("missing outcome", &self.missing),
            ("duplicate outcome", &self.duplicate),
            ("surplus outcome", &self.surplus),
            ("no baseline for a required check", &self.required_without_baseline),
        ] {
            problems.extend(keys.iter().map(|key| format!("{what}: {key}")));
        }
        problems
    }
}

/// Pairs `obligations` with `outcomes` by key, whatever their order. A failed check is paired like
/// any other: its verdict is the caller's.
pub fn reconcile<'a>(
    screen: &CompiledScreenPackage,
    obligations: impl IntoIterator<Item = ObligationKey<'a>>,
    outcomes: &[(ObligationKey<'a>, CheckOutcome)],
) -> Reconciliation<'a> {
    let mut counts: HashMap<ObligationKey<'a>, usize> = HashMap::new();
    for (key, _) in outcomes {
        *counts.entry(*key).or_insert(0) += 1;
    }
    let mut report = Reconciliation::default();
    let mut owed = HashSet::new();
    for key in obligations {
        if !owed.insert(key) {
            continue;
        }
        if counts.contains_key(&key) {
            continue;
        }
        let empty_field_allowed = key.check == CheckKind::TextContrast
            && screen
                .find_node(key.node)
                .is_some_and(|node| matches!(node.kind, CompiledNodeKind::TextInput(_)));
        if empty_field_allowed {
            report.unmeasured.push(key);
        } else {
            report.missing.push(key);
        }
    }
    report.obligations = owed.len();

    let mut seen = HashSet::new();
    for (key, outcome) in outcomes {
        if seen.insert(*key) {
            if !owed.contains(key) {
                report.surplus.push(*key);
            }
            if counts[key] > 1 {
                report.duplicate.push(*key);
            }
        }
        if *outcome == CheckOutcome::NoBaseline {
            if key.check == CheckKind::ColorHash {
                report.informational_no_baseline.push(*key);
            } else {
                report.required_without_baseline.push(*key);
            }
        }
    }
    report
}

#[cfg(test)]
mod tests;
