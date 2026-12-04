//! Structured parse/compile diagnostics for tools (MedUI Studio, ADR-022) that need a line
//! number and a severity instead of a bare error string.

use trustsc_core::ValidationError;

use crate::Span;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    /// Stable implementation-neutral identity from `Compliatory/MedUI`.
    pub code: &'static str,
    /// Source path supplied by the caller; empty for in-memory input.
    pub file: String,
    pub message: String,
    pub line: Option<u32>,
    /// 1-based UTF-8 byte column, or `None` when the condition has no source anchor.
    pub column: Option<u32>,
    pub severity: Severity,
    pub fix_hint: String,
}

impl Diagnostic {
    /// Builds the shared diagnostic envelope from an error raised inside this crate.
    ///
    /// The code is read from the error itself — assigned at the point the condition was
    /// detected — never re-derived from the message. `spec/diagnostics.md` states that a message
    /// "may be reworded" while a code's meaning is stable, so inferring one from the other would
    /// make a stable identity depend on prose.
    ///
    /// Source positions are carried independently of the human-readable message. Failures with no
    /// source anchor leave both line and column absent.
    pub fn from_validation_error(error: &ValidationError) -> Diagnostic {
        let message = error.to_string();
        Diagnostic {
            // An untagged error means a raise site in this crate forgot its code, or an error
            // crossed in from another crate. `assigns_a_code_to_every_raise_site` covers the
            // first; the fallback keeps the envelope well-formed for the second.
            code: error.code().unwrap_or(code::UNEXPECTED_TOKEN),
            file: String::new(),
            message,
            line: error.line(),
            column: error.column(),
            severity: Severity::Error,
            fix_hint: String::new(),
        }
    }
}

/// Declares the constants and their list together, so that the list cannot fall behind.
macro_rules! codes {
    ($($(#[$doc:meta])* $name:ident = $value:literal;)*) => {
        $($(#[$doc])* pub const $name: &str = $value;)*
        /// Every code of this registry, for comparison with the contract's or the local labels.
        pub const ALL: &[&str] = &[$($name),*];
    };
}

/// The `MEDUI-E###` identities from the pinned contract's `spec/diagnostics.md`, named by meaning
/// so a raise site reads as the condition it detects.
///
/// A code's meaning never changes and a retired number is never reused (`MEDUI-DEC-005`), so
/// these constants are append-only. E000/E001/E002 concern a recipe reader, which this crate does
/// not have, and are not applicable. Conditions the contract does not
/// register carry a [`local_code`](super::local_code) identity, never a `MEDUI-E` number.
///
/// See `docs/dsl/conformance.md` for the coverage limits at the pinned contract.
pub mod code {
    codes! {
        /// `MEDUI-E003` — the `.medui` source could not be read.
        SOURCE_UNREADABLE = "MEDUI-E003";
        /// `MEDUI-E004` — the source bytes are not valid UTF-8.
        SOURCE_NOT_UTF8 = "MEDUI-E004";
        /// `MEDUI-E010` — the source does not parse.
        UNEXPECTED_TOKEN = "MEDUI-E010";
        /// `MEDUI-E011` — the component name is not in the closed dictionary.
        UNKNOWN_COMPONENT = "MEDUI-E011";
        /// `MEDUI-E012` — a construct omits a field its schema requires.
        MISSING_FIELD = "MEDUI-E012";
        /// `MEDUI-E013` — a construct declares a field its schema does not define.
        UNKNOWN_FIELD = "MEDUI-E013";
        /// `MEDUI-E014` — two nodes resolve to the same id.
        DUPLICATE_NODE_ID = "MEDUI-E014";
        /// `MEDUI-E015` — a `Row` nests inside another `Row`.
        NESTED_ROW = "MEDUI-E015";
        /// `MEDUI-E016` — a construct the language forbids in this position.
        FORBIDDEN_CONSTRUCT = "MEDUI-E016";
        /// `MEDUI-E017` — a hardcoded string where a text key is required.
        HARDCODED_STRING = "MEDUI-E017";
        /// `MEDUI-E030` — the theme colour token is not approved.
        UNKNOWN_COLOR_TOKEN = "MEDUI-E030";
        /// `MEDUI-E031` — the text key does not exist in the approved package.
        UNKNOWN_TEXT_KEY = "MEDUI-E031";
        /// `MEDUI-E032` — the text key exists but an approved locale has no run for it.
        TEXT_KEY_MISSING_LOCALE = "MEDUI-E032";
        /// `MEDUI-E033` — a field value has the wrong semantic kind.
        FIELD_VALUE_KIND = "MEDUI-E033";
        /// `MEDUI-E034` — a well-formed named value is outside its field's closed set.
        NAMED_VALUE_OUTSIDE_SET = "MEDUI-E034";
        /// `MEDUI-E035` — an image or template identifier does not resolve to a baked resource.
        UNKNOWN_RESOURCE_ID = "MEDUI-E035";
        /// `MEDUI-E050` — rendered text does not fit its box in the worst approved case.
        TEXT_BUDGET_EXCEEDED = "MEDUI-E050";
        /// `MEDUI-E051` — a node escapes its container or collides with another.
        LAYOUT_OVERFLOW = "MEDUI-E051";
        /// `MEDUI-E052` — resolved geometry leaves the screen surface.
        SURFACE_EXCEEDED = "MEDUI-E052";
        /// `MEDUI-E053` — dynamic text could escape its charset.
        CHARSET_ESCAPE = "MEDUI-E053";
        /// `MEDUI-E054` — a positioned node has `Fill` width or height.
        POSITION_REQUIRES_FIXED_SIZE = "MEDUI-E054";
        /// `MEDUI-E070` — a safety-critical node whose `requirement` is optional carries none.
        SAFETY_CRITICAL_WITHOUT_REQUIREMENT = "MEDUI-E070";
        /// `MEDUI-E071` — a CV check is not one the contract defines for this node.
        UNKNOWN_CV_CHECK = "MEDUI-E071";
    }
}

/// TrustSC-local conditions the pinned contract does not register. Each is a local extension: it
/// is part of no conformance claim and never borrows or shadows a `MEDUI-E` number. The shared
/// diagnostic envelope prints it unchanged, although the pinned `diagnostic.schema.json` only
/// admits `MEDUI-E` codes. Every code here is labelled as `docs/dsl/conformance.md` describes.
pub mod local_code {
    codes! {
        /// The screen `layout` kind is not supported (the contract leaves this unassigned).
        UNSUPPORTED_LAYOUT = "TRUSTSC-X001";
        /// A numeric template identifier is defined by more than one display package.
        AMBIGUOUS_TEMPLATE = "TRUSTSC-X002";
        /// An `Image` node's size differs from the image's intrinsic size.
        IMAGE_SIZE_MISMATCH = "TRUSTSC-X003";
        /// `states` and `colors` of a `StatusIndicator` differ in length.
        STATE_COLOR_COUNT_MISMATCH = "TRUSTSC-X004";
        /// The build's surface is empty or disagrees with the screen's `surface:` declaration.
        SURFACE_CONFIGURATION = "TRUSTSC-X005";
        /// A baked package the compiler needs cannot be loaded, is incomplete or is inconsistent.
        UNUSABLE_PACKAGE = "TRUSTSC-X006";
        /// The generated module cannot be written.
        OUTPUT_UNWRITABLE = "TRUSTSC-X007";
        /// A later node covers, even partially, a node that has a golden reference.
        VERIFIED_NODE_COVERED = "TRUSTSC-X008";
    }
}

/// Raises an error carrying the stable identity of the condition that produced it.
pub(crate) fn coded(code: &'static str, message: impl Into<String>) -> ValidationError {
    ValidationError::with_code(code, message)
}

/// Raises an error positioned at the token that produced it. `None` is for conditions with no
/// source anchor, including every check on an AST that was built rather than parsed.
pub(crate) fn coded_at(
    span: impl Into<Option<Span>>,
    code: &'static str,
    message: impl Into<String>,
) -> ValidationError {
    let span = span.into();
    coded(code, message).with_position(span.map(|span| span.line), span.map(|span| span.column))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_codes_never_shadow_the_contract_registry() {
        for (index, local) in local_code::ALL.iter().enumerate() {
            let number = local.strip_prefix("TRUSTSC-X").expect("the local namespace");
            assert!(number.len() == 3 && number.bytes().all(|b| b.is_ascii_digit()));
            assert!(!local_code::ALL[..index].contains(local), "{local} is declared twice");
        }
    }

    #[test]
    fn diagnostic_uses_structured_position_instead_of_message_text() {
        let positioned = ValidationError::with_code(code::UNEXPECTED_TOKEN, "no line in prose")
            .with_position(Some(12), None);
        let unpositioned =
            ValidationError::with_code(code::UNKNOWN_COLOR_TOKEN, "untrusted token says line 99");

        assert_eq!(
            Diagnostic::from_validation_error(&positioned).line,
            Some(12)
        );
        assert_eq!(Diagnostic::from_validation_error(&unpositioned).line, None);
    }
}
