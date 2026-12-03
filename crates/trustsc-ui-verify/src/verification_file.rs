//! The committed `verification.json` of a screen (ADR-016, amendment for #92): its inputs, render
//! scopes and one finding per obligation of the base capture, and nothing a backend can change. No
//! pixel, measured value, device name or timestamp enters it, so a conforming backend produces the
//! same bytes.

use std::collections::HashSet;

use trustsc_ui::{CompiledScreenPackage, PackageApproval};

use crate::report::{int_value, str_value};
use crate::{
    CheckKind, CheckOutcome, ObligationKey, ObservationProfile, Scope, canonical_rendered_check_for,
    enumerate_obligations, reconcile, sha256,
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

/// Renders the file. `screen_digest` is the compiled screen's package digest, `shaders` the
/// `(id, sha256)` of every shader module the renderer embeds, and `outcomes` what a run covering
/// every scope of [`render_scopes`] reported; scenario captures among them are ignored.
///
/// A `finding` is `held`, `failed`, `missing`, `unmeasured`, or `backend_scoped` for `color_hash`,
/// whose verdict depends on the backend's own baseline.
pub fn emit_screen_verification(
    screen: &CompiledScreenPackage,
    screen_digest: &str,
    shaders: &[(&str, String)],
    outcomes: &[(ObligationKey<'_>, CheckOutcome)],
) -> String {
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

    let scopes = render_scopes(screen);
    // A textless screen ignores the locale it is asked in.
    let locales: Vec<&str> = scopes.iter().map(|scope| scope_name(*scope)).collect();
    let mut obligations: Vec<ObligationKey> = enumerate_obligations(screen, &locales, &[]).collect();
    obligations.sort_by_key(|key| (key.node, key.check.as_str(), scope_name(key.scope)));
    obligations.dedup();

    let base: Vec<(ObligationKey, CheckOutcome)> =
        outcomes.iter().filter(|(key, _)| key.scenario.is_none()).copied().collect();
    let reconciliation = reconcile(screen, obligations.iter().copied(), &base);
    let unmeasured: HashSet<ObligationKey> = reconciliation.unmeasured.into_iter().collect();

    let rows: Vec<String> = obligations
        .iter()
        .map(|key| {
            let reported: Vec<CheckOutcome> = base
                .iter()
                .filter(|(other, _)| other == key)
                .map(|(_, outcome)| *outcome)
                .collect();
            let required_without_baseline =
                key.check != CheckKind::ColorHash && reported.contains(&CheckOutcome::NoBaseline);
            let finding = if reported.contains(&CheckOutcome::Fail) || required_without_baseline {
                "failed"
            } else if unmeasured.contains(key) {
                "unmeasured"
            } else if reported.is_empty() {
                "missing"
            } else if key.check == CheckKind::ColorHash {
                "backend_scoped"
            } else {
                "held"
            };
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
            fields.push(("finding", str_value(finding)));
            inline(&fields)
        })
        .collect();

    let scope_names: Vec<String> =
        scopes.iter().map(|scope| str_value(scope_name(*scope))).collect();
    format!(
        "{{\n  \"schemaVersion\": 1,\n  \"id\": {},\n  \"kind\": \"screen\",\n  \"inputs\": {},\n  \"renderScopes\": {},\n  \"outcomes\": {}\n}}\n",
        str_value(screen.screen_id),
        lines(&inputs),
        lines(&scope_names),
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
                let kind = if line.starts_with("{\"nodeId\"") { "obligation" } else { "entry" };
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
