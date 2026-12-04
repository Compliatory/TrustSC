//! The committed `verification.json` of a screen and `scenario-verification.json` of a scenario
//! (ADR-016, amendments for #92 and #93): inputs, render scopes and one finding per obligation of
//! the base capture, respectively of the scenario, and nothing a backend can change. No
//! pixel, measured value, device name or timestamp enters it, so a conforming backend produces the
//! same bytes.

use std::collections::HashSet;

use trustsc_ui::{CompiledScreenPackage, PackageApproval};

use crate::report::{int_value, str_value};
use crate::{
    CheckKind, CheckOutcome, ObligationKey, ObservationProfile, RequestedScenario, Scope,
    canonical_rendered_check_for, enumerate_obligations, reconcile, sha256, uniform_ground,
};

/// The locales a committed file covers: those the screen is approved for, sorted. A screen that
/// draws no text has the one `locale-free` scope.
pub fn render_scopes<'a>(screen: &'a CompiledScreenPackage) -> Vec<Scope<'a>> {
    if !screen.draws_text() {
        return vec![Scope::LocaleFree];
    }
    let mut locales: Vec<&'a str> =
        screen.approved_text_packages.iter().map(|approval| approval.locale).collect();
    locales.sort_unstable();
    locales.dedup();
    locales.into_iter().map(Scope::Locale).collect()
}

fn scope_name(scope: Scope<'_>) -> &str {
    match scope {
        Scope::LocaleFree => "locale-free",
        Scope::Locale(locale) => locale,
    }
}

/// `{"key": value, ...}` on one line, so that a difference between two files names whole entries.
fn inline(fields: &[(&str, String)]) -> String {
    let fields: Vec<String> =
        fields.iter().map(|(key, value)| format!("{}: {value}", str_value(key))).collect();
    format!("{{{}}}", fields.join(", "))
}

fn input(id: &str, role: &str, digest: &str, locale: &str) -> String {
    let mut fields =
        vec![("id", str_value(id)), ("role", str_value(role)), ("sha256", str_value(digest))];
    if !locale.is_empty() {
        fields.push(("locale", str_value(locale)));
    }
    inline(&fields)
}

fn versioned(profile: ObservationProfile) -> String {
    inline(&[("id", str_value(profile.id)), ("version", int_value(profile.version))])
}

fn lines(items: &[String]) -> String {
    if items.is_empty() {
        return "[]".to_string();
    }
    format!("[\n    {}\n  ]", items.join(",\n    "))
}

/// The packages and shader modules a run of `screen` rendered with, the screen package first.
fn inputs(
    screen: &CompiledScreenPackage,
    screen_digest: &str,
    shaders: &[(&str, String)],
) -> Vec<String> {
    let package_inputs = |approvals: &[PackageApproval], role: &str| -> Vec<String> {
        let mut sorted: Vec<&PackageApproval> = approvals.iter().collect();
        sorted.sort_by_key(|approval| (approval.package_id, approval.locale));
        sorted
            .into_iter()
            .map(|approval| {
                let digest = sha256::to_hex(approval.sha256);
                input(approval.package_id, role, &digest, approval.locale)
            })
            .collect()
    };
    let mut inputs = vec![input(screen.screen_id, "screenPackage", screen_digest, "")];
    inputs.extend(package_inputs(screen.approved_font_packages, "fontPackage"));
    inputs.extend(package_inputs(screen.approved_text_packages, "textPackage"));
    inputs.extend(package_inputs(screen.approved_image_packages, "imagePackage"));
    let mut shaders: Vec<&(&str, String)> = shaders.iter().collect();
    shaders.sort();
    inputs.extend(shaders.iter().map(|(id, digest)| input(id, "shaderPackage", digest, "")));
    inputs
}

/// The checks, beside the ground-based ones that are not owed at all, whose verdict rests on
/// telling a node's pixels from its ground.
fn assumes_ground(check: CheckKind) -> bool {
    matches!(
        check,
        CheckKind::GoldenBounds
            | CheckKind::InkContainment
            | CheckKind::TextPresence
            | CheckKind::TextContrast
    )
}

fn lacks_ground(screen: &CompiledScreenPackage, node_id: &str) -> bool {
    screen
        .find_node(node_id)
        .is_some_and(|node| uniform_ground(screen.nodes, node).is_none())
}

/// The finding of each obligation, from the outcomes that carry its key.
///
/// A finding is `held`, `failed`, `missing`, `unmeasured`, `backend_scoped` for `color_hash`,
/// whose verdict depends on the backend's own baseline, or `not_claimed`: a check that classifies
/// pixels against a ground did not fail on a node without a uniform one, which proves nothing.
fn findings<'a>(
    screen: &CompiledScreenPackage,
    obligations: &[ObligationKey<'a>],
    outcomes: &[(ObligationKey<'a>, CheckOutcome)],
) -> Vec<&'static str> {
    let reconciliation = reconcile(screen, obligations.iter().copied(), outcomes);
    let unmeasured: HashSet<ObligationKey> = reconciliation.unmeasured.into_iter().collect();
    obligations
        .iter()
        .map(|key| {
            let reported: Vec<CheckOutcome> = outcomes
                .iter()
                .filter(|(other, _)| other == key)
                .map(|(_, outcome)| *outcome)
                .collect();
            let required_without_baseline =
                key.check != CheckKind::ColorHash && reported.contains(&CheckOutcome::NoBaseline);
            if reported.contains(&CheckOutcome::Fail) || required_without_baseline {
                "failed"
            } else if unmeasured.contains(key) {
                "unmeasured"
            } else if reported.is_empty() {
                "missing"
            } else if key.check == CheckKind::ColorHash {
                "backend_scoped"
            } else if assumes_ground(key.check) && lacks_ground(screen, key.node) {
                "not_claimed"
            } else {
                "held"
            }
        })
        .collect()
}

/// The fields of a check of a frame, without its finding.
fn check_fields(key: &ObligationKey<'_>) -> Vec<(&'static str, String)> {
    let profile = key.check.observation_profile();
    let mut fields = vec![
        ("nodeId", str_value(key.node)),
        ("check", str_value(key.check.as_str())),
        ("scope", str_value(scope_name(key.scope))),
        ("observationProfile", versioned(profile)),
    ];
    if let Some(candidate) = canonical_rendered_check_for(profile) {
        fields.push((
            "candidateProfile",
            inline(&[
                ("profile", versioned(candidate.profile)),
                ("check", versioned(candidate.check)),
            ]),
        ));
    }
    fields
}

fn scope_names(screen: &CompiledScreenPackage) -> Vec<String> {
    render_scopes(screen).into_iter().map(|scope| str_value(scope_name(scope))).collect()
}

/// Renders the file. `screen_digest` is the compiled screen's package digest, `shaders` the
/// `(id, sha256)` of every shader module the renderer embeds, and `outcomes` what a run covering
/// every scope of [`render_scopes`] reported; scenario outcomes among them are ignored.
pub fn emit_screen_verification(
    screen: &CompiledScreenPackage,
    screen_digest: &str,
    shaders: &[(&str, String)],
    outcomes: &[(ObligationKey<'_>, CheckOutcome)],
) -> String {
    // A textless screen ignores the locale it is asked in.
    let scopes = render_scopes(screen);
    let locales: Vec<&str> = scopes.iter().map(|scope| scope_name(*scope)).collect();
    let mut obligations: Vec<ObligationKey> = enumerate_obligations(screen, &locales, &[]).collect();
    obligations.sort_by_key(|key| (key.node, key.check.as_str(), scope_name(key.scope)));
    obligations.dedup();

    let base: Vec<(ObligationKey, CheckOutcome)> =
        outcomes.iter().filter(|(key, _)| key.scenario.is_none()).copied().collect();
    let rows: Vec<String> = obligations
        .iter()
        .zip(findings(screen, &obligations, &base))
        .map(|(key, finding)| {
            let mut fields = check_fields(key);
            fields.push(("finding", str_value(finding)));
            inline(&fields)
        })
        .collect();

    format!(
        "{{\n  \"schemaVersion\": 1,\n  \"id\": {},\n  \"kind\": \"screen\",\n  \"inputs\": {},\n  \"renderScopes\": {},\n  \"outcomes\": {}\n}}\n",
        str_value(screen.screen_id),
        lines(&inputs(screen, screen_digest, shaders)),
        lines(&scope_names(screen)),
        lines(&rows)
    )
}

/// Renders the `scenario-verification.json` of `scenario`, replayed on `screen`. `script_digest`
/// identifies the compiled script; the rest is as for [`emit_screen_verification`], and outcomes of
/// other scenarios and of the base capture are ignored. Bindings come first (by step), then capture
/// markers (in script order), then the checks of the captured frames.
pub fn emit_scenario_verification<'a>(
    screen: &'a CompiledScreenPackage,
    screen_digest: &str,
    shaders: &[(&str, String)],
    scenario: &RequestedScenario<'a>,
    script_digest: &str,
    outcomes: &[(ObligationKey<'a>, CheckOutcome)],
) -> String {
    let scopes = render_scopes(screen);
    let locales: Vec<&str> = scopes.iter().map(|scope| scope_name(*scope)).collect();
    let marker = |key: &ObligationKey| {
        scenario.captures.iter().position(|label| key.capture == Some(*label))
    };
    let mut obligations: Vec<ObligationKey> =
        enumerate_obligations(screen, &locales, std::slice::from_ref(scenario))
            .filter(|key| key.scenario == Some(scenario.id))
            .collect();
    obligations.sort_by_key(|key| {
        let group = match key.check {
            CheckKind::ScenarioBinding => 0,
            CheckKind::ScenarioCapture => 1,
            _ => 2,
        };
        (group, key.step, marker(key), key.node, key.check.as_str(), scope_name(key.scope))
    });
    obligations.dedup();

    let own: Vec<(ObligationKey, CheckOutcome)> = outcomes
        .iter()
        .filter(|(key, _)| key.scenario == Some(scenario.id))
        .copied()
        .collect();
    let rows: Vec<String> = obligations
        .iter()
        .zip(findings(screen, &obligations, &own))
        .map(|(key, finding)| {
            let scope = str_value(scope_name(key.scope));
            let capture = str_value(key.capture.unwrap_or_default());
            let mut fields = match key.check {
                CheckKind::ScenarioBinding => {
                    let mut fields = vec![("kind", str_value("binding"))];
                    // Every binding obligation comes from one of these expectations.
                    if let Some(expectation) = scenario
                        .expectations
                        .iter()
                        .find(|expectation| Some(expectation.step) == key.step)
                    {
                        fields.extend([
                            ("step", int_value(expectation.step)),
                            ("expectKind", str_value(expectation.kind.as_str())),
                            ("source", str_value(expectation.source)),
                            ("value", str_value(&expectation.value)),
                        ]);
                    }
                    fields.push(("scope", scope));
                    fields
                }
                CheckKind::ScenarioCapture => vec![
                    ("kind", str_value("capture")),
                    ("capture", capture),
                    ("scope", scope),
                ],
                _ => {
                    let mut fields = vec![("kind", str_value("rendered")), ("capture", capture)];
                    fields.extend(check_fields(key));
                    fields
                }
            };
            fields.push(("finding", str_value(finding)));
            inline(&fields)
        })
        .collect();

    let mut all_inputs = vec![input(scenario.id, "scenarioPackage", script_digest, "")];
    all_inputs.extend(inputs(screen, screen_digest, shaders));
    let captures: Vec<String> = scenario.captures.iter().map(|label| str_value(label)).collect();
    format!(
        "{{\n  \"schemaVersion\": 1,\n  \"id\": {},\n  \"kind\": \"scenario\",\n  \"inputs\": {},\n  \"renderScopes\": {},\n  \"captures\": {},\n  \"outcomes\": {}\n}}\n",
        str_value(scenario.id),
        lines(&all_inputs),
        lines(&scope_names(screen)),
        lines(&captures),
        lines(&rows)
    )
}

/// What `current` says that `committed` does not, and the reverse, one message per entry. Empty
/// exactly when the two are byte-identical.
pub fn verification_differences(committed: &str, current: &str) -> Vec<String> {
    if committed == current {
        return Vec::new();
    }
    let entries = |text: &str| -> Vec<String> {
        text.lines().map(|line| line.trim().trim_end_matches(',').to_string()).collect()
    };
    let (before, after) = (entries(committed), entries(current));
    let only = |these: &[String], those: &[String], what: &str| -> Vec<String> {
        let those: HashSet<&String> = those.iter().collect();
        these
            .iter()
            .filter(|line| !those.contains(line))
            .map(|line| {
                let obligation =
                    line.starts_with("{\"nodeId\"") || line.starts_with("{\"kind\"");
                let kind = if obligation { "obligation" } else { "entry" };
                format!("{what} {kind}: {line}")
            })
            .collect()
    };
    let mut differences = only(&after, &before, "new");
    differences.extend(only(&before, &after, "no longer produced"));
    if differences.is_empty() {
        differences.push("same entries, different bytes (order or layout)".to_string());
    }
    differences
}

#[cfg(test)]
mod tests;
