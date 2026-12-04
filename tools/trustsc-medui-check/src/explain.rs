//! `--explain`: one entry of the diagnostic table with its example pair.

use trustsc_ui_dsl_authoring::{diagnostic_example, diagnostic_info, diagnostics};

use crate::{Format, grammar};

/// The text to print, or the usage message for a code the table does not hold.
pub fn explain(code: &str, format: Format) -> Result<String, String> {
    let Some((info, example)) = diagnostic_info(code).zip(diagnostic_example(code)) else {
        let known = diagnostics()
            .map(|info| info.code)
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "unknown diagnostic code {code}; known codes: {known}"
        ));
    };
    let severity = grammar::severity_name(info.severity);
    let condition = example.setup.condition();
    Ok(match format {
        Format::Json => serde_json::json!({
            "code": info.code,
            "severity": severity,
            "summary": info.summary,
            "fixHint": info.fix_hint,
            "example": {
                "condition": condition,
                "failing": example.failing,
                "corrected": example.corrected,
            },
        })
        .to_string(),
        Format::Text => {
            let condition =
                condition.map_or_else(String::new, |text| format!("Condition: {text}\n\n"));
            format!(
                "{} ({severity})\n{}\nFix: {}\n\n{condition}Failing:\n{}\nCorrected:\n{}",
                info.code,
                info.summary,
                info.fix_hint,
                example.failing,
                example.corrected.trim_end(),
            )
        }
    })
}
