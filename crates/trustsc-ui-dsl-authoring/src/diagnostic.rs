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
        .with_fix_hint()
    }

    /// Sets `fix_hint` from the registry entry of `code`.
    pub fn with_fix_hint(mut self) -> Diagnostic {
        self.fix_hint = diagnostic_info(self.code)
            .map(|info| info.fix_hint.to_string())
            .unwrap_or_default();
        self
    }
}

/// What a code means and what the author changes to clear it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiagnosticInfo {
    pub code: &'static str,
    pub severity: Severity,
    pub summary: &'static str,
    /// One sentence.
    pub fix_hint: &'static str,
}

/// Codes no longer raised, each with why. A retired number is never reused.
pub const RETIRED_DIAGNOSTICS: &[(&str, &str)] = &[];

/// Every diagnostic this compiler can raise: the contract's codes, then the local ones.
pub fn diagnostics() -> impl Iterator<Item = &'static DiagnosticInfo> {
    code::TABLE.iter().chain(local_code::TABLE)
}

pub fn diagnostic_info(code: &str) -> Option<&'static DiagnosticInfo> {
    diagnostics().find(|info| info.code == code)
}

/// Declares the constants, their list and their table together, so that none can fall behind.
macro_rules! codes {
    ($($(#[$doc:meta])* $name:ident = $value:literal, $summary:literal, $hint:literal;)*) => {
        $($(#[$doc])* pub const $name: &str = $value;)*
        /// Every code of this registry, for comparison with the contract's or the local labels.
        pub const ALL: &[&str] = &[$($name),*];
        /// Summary and fix hint of every code of this registry.
        pub const TABLE: &[super::DiagnosticInfo] = &[$(super::DiagnosticInfo {
            code: $name,
            severity: super::Severity::Error,
            summary: $summary,
            fix_hint: $hint,
        }),*];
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
        SOURCE_UNREADABLE = "MEDUI-E003",
            "The .medui source cannot be read.",
            "Check that the path given to the compiler exists and is a readable file.";
        /// `MEDUI-E004` — the source bytes are not valid UTF-8.
        SOURCE_NOT_UTF8 = "MEDUI-E004",
            "The source is not valid UTF-8.",
            "Save the file again with UTF-8 encoding.";
        /// `MEDUI-E010` — the source does not parse.
        UNEXPECTED_TOKEN = "MEDUI-E010",
            "The source does not follow the line-oriented syntax.",
            "Rewrite the construct at the reported position as one of the grammar's productions, with every block closed and at most four containers enclosing each other.";
        /// `MEDUI-E011` — the component name is not in the closed dictionary.
        UNKNOWN_COMPONENT = "MEDUI-E011",
            "A block names a component that the dictionary does not contain.",
            "Use one of the component names listed in the grammar.";
        /// `MEDUI-E012` — a construct omits a field its schema requires.
        MISSING_FIELD = "MEDUI-E012",
            "A construct omits something it must declare.",
            "Add the field, CV check, background or child that the message names.";
        /// `MEDUI-E013` — a construct declares a field its schema does not define.
        UNKNOWN_FIELD = "MEDUI-E013",
            "A construct declares a field that its dictionary entry does not define.",
            "Remove the field or correct its spelling to one listed for that component.";
        /// `MEDUI-E014` — two nodes resolve to the same id.
        DUPLICATE_NODE_ID = "MEDUI-E014",
            "Two compiled nodes have the same id.",
            "Rename one of the nodes, remembering that a container background takes the id <container>-background.";
        /// `MEDUI-E015` — a `Row` nests inside another `Row`, at any depth.
        NESTED_ROW = "MEDUI-E015",
            "A Row is nested inside another Row.",
            "Move the inner Row's children into the outer Row, or move the inner Row out so that no Row encloses it.";
        /// `MEDUI-E016` — a construct the language forbids in this position.
        FORBIDDEN_CONSTRUCT = "MEDUI-E016",
            "A construct is used where the language forbids it.",
            "Remove on_press from a Button or TextInput, remove the annotation from a Row, or use a Vertical screen layout for containers.";
        /// `MEDUI-E017` — a hardcoded string where a text key is required.
        HARDCODED_STRING = "MEDUI-E017",
            "A literal string stands where a text key is required.",
            "Replace the string with t(\"KEY\") naming an approved text key.";
        /// `MEDUI-E030` — the theme colour token is not approved.
        UNKNOWN_COLOR_TOKEN = "MEDUI-E030",
            "A colour token is not in the theme table.",
            "Use one of the theme tokens listed in the grammar.";
        /// `MEDUI-E031` — the text key does not exist in the approved package.
        UNKNOWN_TEXT_KEY = "MEDUI-E031",
            "A text key is not in the approved text package.",
            "Correct the key or add the string to the font recipe and bake the package again.";
        /// `MEDUI-E032` — the text key exists but an approved locale has no run for it.
        TEXT_KEY_MISSING_LOCALE = "MEDUI-E032",
            "A text key lacks an approved string or run in a locale of the package.",
            "Add the missing locale's string to the font recipe and bake the package again.";
        /// `MEDUI-E033` — a field value has the wrong semantic kind.
        FIELD_VALUE_KIND = "MEDUI-E033",
            "A field value is of the wrong kind.",
            "Write the value in the form of the field's domain as listed in the grammar.";
        /// `MEDUI-E034` — a well-formed named value is outside its field's closed set.
        NAMED_VALUE_OUTSIDE_SET = "MEDUI-E034",
            "A named value is outside the closed set of its field.",
            "Use one of the members the grammar lists for that field.";
        /// `MEDUI-E035` — an image or template identifier does not resolve to a baked resource.
        UNKNOWN_RESOURCE_ID = "MEDUI-E035",
            "An image or template reference does not resolve to a usable baked package.",
            "Name an image or numeric template that the build provides, and supply the package that defines it.";
        /// `MEDUI-E050` — rendered text does not fit its box in the worst approved case.
        TEXT_BUDGET_EXCEEDED = "MEDUI-E050",
            "Content does not fit its box in the worst approved case.",
            "Enlarge the node, or shorten the longest translation or the maximum length.";
        /// `MEDUI-E051` — a node escapes its container or collides with another.
        LAYOUT_OVERFLOW = "MEDUI-E051",
            "A node does not fit its container or overlaps another node.",
            "Shrink or move the node so it stays inside its parent without overlapping, or place the two in different children of an Overlay.";
        /// `MEDUI-E052` — resolved geometry leaves the screen surface.
        SURFACE_EXCEEDED = "MEDUI-E052",
            "Resolved geometry leaves the screen surface.",
            "Reduce the sizes, spacing, padding or position so the node stays inside the surface.";
        /// `MEDUI-E053` — dynamic text could escape its charset.
        CHARSET_ESCAPE = "MEDUI-E053",
            "Dynamic text could contain a character outside its approved charset.",
            "Use an approved charset or format whose characters are all in the baked glyph set.";
        /// `MEDUI-E054` — a positioned node has `Fill` width or height.
        POSITION_REQUIRES_FIXED_SIZE = "MEDUI-E054",
            "A positioned node has Fill for a dimension.",
            "Give the node pixel width and height, or remove position.";
        /// `MEDUI-E070` — an annotated node carries no `requirement`: an optional one is absent or
        /// blank, or the component takes none.
        SAFETY_CRITICAL_WITHOUT_REQUIREMENT = "MEDUI-E070",
            "A safety-critical node has no requirement.",
            "Add a requirement field, or remove @safety_critical, which a component without that field cannot carry.";
        /// `MEDUI-E071` — a CV check is not one the contract defines for this node.
        UNKNOWN_CV_CHECK = "MEDUI-E071",
            "A CV check is unknown or not available for the node.",
            "Use Bounds, or ColorHash only on a node that supports it.";
    }
}

/// TrustSC-local conditions the pinned contract does not register. Each is a local extension: it
/// is part of no conformance claim and never borrows or shadows a `MEDUI-E` number. The shared
/// diagnostic envelope prints it unchanged, although the pinned `diagnostic.schema.json` only
/// admits `MEDUI-E` codes. Every code here is labelled as `docs/dsl/conformance.md` describes.
pub mod local_code {
    codes! {
        /// The screen `layout` kind is not supported (the contract leaves this unassigned).
        UNSUPPORTED_LAYOUT = "TRUSTSC-X001",
            "The screen layout kind is not supported.",
            "Declare the layout as Vertical or Horizontal.";
        /// A numeric template identifier is defined by more than one display package.
        AMBIGUOUS_TEMPLATE = "TRUSTSC-X002",
            "A numeric template is defined by more than one display package.",
            "Remove the duplicate definition so exactly one display package provides the template.";
        /// An `Image` node's size differs from the image's intrinsic size.
        IMAGE_SIZE_MISMATCH = "TRUSTSC-X003",
            "An Image node differs in size from its baked image.",
            "Set width and height to the intrinsic size of the image.";
        /// `states` and `colors` of a `StatusIndicator` differ in length.
        STATE_COLOR_COUNT_MISMATCH = "TRUSTSC-X004",
            "A StatusIndicator has a different number of states and colors.",
            "Give one colour per state or omit colors.";
        /// The build's surface is empty or disagrees with the screen's `surface:` declaration.
        SURFACE_CONFIGURATION = "TRUSTSC-X005",
            "The build surface is empty or differs from the screen's declaration.",
            "Make the surface configured in build.rs equal the screen's surface declaration, both non-zero.";
        /// A baked package the compiler needs cannot be loaded, is incomplete or is inconsistent.
        UNUSABLE_PACKAGE = "TRUSTSC-X006",
            "A baked package the compiler needs is missing, incomplete or inconsistent.",
            "Bake the named package again from its recipe and pass it to the compiler.";
        /// The generated module cannot be written.
        OUTPUT_UNWRITABLE = "TRUSTSC-X007",
            "The generated module cannot be written.",
            "Check that the output directory exists or can be created and is writable.";
        /// A later node covers, even partially, a node that has a golden reference or a
        /// `CriticalButton`.
        VERIFIED_NODE_COVERED = "TRUSTSC-X008",
            "A later node covers a CriticalButton or a node that has a golden reference.",
            "Move or resize the later node so that it does not touch the protected one.";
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
    fn every_code_has_a_summary_and_a_one_sentence_fix_hint() {
        assert_eq!(diagnostics().count(), code::ALL.len() + local_code::ALL.len());
        for info in diagnostics() {
            assert!(info.summary.ends_with('.'), "{}", info.code);
            assert!(info.fix_hint.ends_with('.'), "{}", info.code);
            assert!(!info.fix_hint.trim_end_matches('.').contains(". "), "{}", info.code);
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
