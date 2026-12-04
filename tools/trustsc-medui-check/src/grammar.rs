//! `--grammar`: the `.medui` language as canonical JSON, built from the compiler's own tables.
//!
//! Canonical means: object keys sorted (`serde_json`'s map), two-space indentation, one trailing
//! newline. Arrays keep the compiler's table order. The committed copy is `docs/dsl/grammar.json`.

use serde_json::{Map, Value, json};
use trustsc_ui_dsl_authoring::{
    FIELD_DOMAINS, FILE_EXTENSION, LANGUAGE_NAME, LINE_COMMENT, PRODUCTIONS, RETIRED_DIAGNOSTICS,
    Severity, TOKENS, WidgetSchema, diagnostics, named_values, row_schema, widget_catalog,
};

pub fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    }
}

fn component(schema: &WidgetSchema) -> Value {
    json!({
        "name": schema.kind_name,
        "summary": schema.description,
        "contract": schema.contract.name(),
        "fields": schema
            .properties
            .iter()
            .map(|property| json!({
                "name": property.key,
                "required": property.required,
                "domain": property.domain.name(),
                "summary": property.summary,
            }))
            .collect::<Vec<_>>(),
    })
}

pub fn grammar_json() -> String {
    let named: Map<String, Value> = named_values()
        .into_iter()
        .map(|(key, members)| (key.to_string(), json!(members)))
        .collect();
    let document = json!({
        "schemaVersion": 1,
        "language": {
            "name": LANGUAGE_NAME,
            "fileExtension": FILE_EXTENSION,
            "comment": { "line": LINE_COMMENT, "placement": "at the start of a line only" },
        },
        "tokens": TOKENS
            .iter()
            .map(|(name, description)| json!({ "name": name, "description": description }))
            .collect::<Vec<_>>(),
        "productions": PRODUCTIONS
            .iter()
            .map(|production| json!({
                "name": production.name,
                "rule": production.rule,
                "note": production.note,
                "accepts": production.accepts,
                "rejects": production
                    .rejects
                    .iter()
                    .map(|(code, source)| json!({ "code": code, "source": source }))
                    .collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>(),
        "components": std::iter::once(row_schema())
            .chain(widget_catalog())
            .map(component)
            .collect::<Vec<_>>(),
        "fieldDomains": FIELD_DOMAINS
            .iter()
            .map(|(name, form)| json!({ "name": name, "form": form }))
            .collect::<Vec<_>>(),
        "namedValues": named,
        "themeTokens": trustsc::THEME_COLORS.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        "diagnostics": diagnostics()
            .map(|info| json!({
                "code": info.code,
                "severity": severity_name(info.severity),
                "summary": info.summary,
                "fixHint": info.fix_hint,
            }))
            .collect::<Vec<_>>(),
        "retiredDiagnostics": RETIRED_DIAGNOSTICS
            .iter()
            .map(|(code, reason)| json!({ "code": code, "reason": reason }))
            .collect::<Vec<_>>(),
    });
    format!("{document:#}\n")
}
