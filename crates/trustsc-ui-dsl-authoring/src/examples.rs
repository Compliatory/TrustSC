//! One failing and one corrected `.medui` source for every registered diagnostic, kept beside
//! the table of `diagnostic.rs` for `trustsc-medui-check --explain`. A test of that tool compiles
//! each pair under its [`ExampleSetup`].

use crate::{code, local_code};

/// What a pair needs besides the source. Some conditions are not in any source: the failing
/// compile then has the fault and the corrected one does not.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExampleSetup {
    /// The source alone, against an 800x480 surface and the standard packages.
    Source,
    UnreadableSource,
    /// The `?` of the failing source stands for the byte `0xE9`.
    InvalidByte,
    MissingLocale,
    DuplicateDisplayPackage,
    BuildSurface,
    MissingGlyphSet,
    UnwritableOutput,
}

impl ExampleSetup {
    /// The fault of the failing compile, when the failing source does not show it.
    pub const fn condition(self) -> Option<&'static str> {
        match self {
            Self::Source => None,
            Self::UnreadableSource => {
                Some("The failing compile is given a source path that does not exist.")
            }
            Self::InvalidByte => {
                Some("In the failing file the `?` of the comment is the single byte 0xE9.")
            }
            Self::MissingLocale => Some(
                "The failing compile's text package declares a locale that has no string for the key.",
            ),
            Self::DuplicateDisplayPackage => {
                Some("The failing compile is given two display packages that define the template.")
            }
            Self::BuildSurface => Some(
                "The build configures an 800x480 surface; the checker itself takes the declared surface.",
            ),
            Self::MissingGlyphSet => {
                Some("The failing compile's text package lacks the glyph set the Clock draws from.")
            }
            Self::UnwritableOutput => {
                Some("The failing build writes its generated module below a path that is a file.")
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiagnosticExample {
    pub code: &'static str,
    pub setup: ExampleSetup,
    pub failing: &'static str,
    pub corrected: &'static str,
}

pub fn diagnostic_example(code: &str) -> Option<&'static DiagnosticExample> {
    EXAMPLES.iter().find(|example| example.code == code)
}

const EXAMPLES: &[DiagnosticExample] = &[
    DiagnosticExample {
        code: code::SOURCE_UNREADABLE,
        setup: ExampleSetup::UnreadableSource,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::SOURCE_NOT_UTF8,
        setup: ExampleSetup::InvalidByte,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    // CAF?
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    // CAF?
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::UNEXPECTED_TOKEN,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: main title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::UNKNOWN_COMPONENT,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Caption {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::MISSING_FIELD,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::UNKNOWN_FIELD,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
        font: Large;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::DUPLICATE_NODE_ID,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
    Label {
        id: subtitle;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::NESTED_ROW,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Row {
        id: outer;
        height: 48px;
        Row {
            id: inner;
            height: 48px;
            Label {
                id: title;
                width: 340px;
                height: 48px;
                text: t("STR-HELLO-WORLD");
                color: Theme.Colors.Title;
            }
        }
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Row {
        id: outer;
        height: 48px;
        Label {
            id: title;
            width: 340px;
            height: 48px;
            text: t("STR-HELLO-WORLD");
            color: Theme.Colors.Title;
        }
    }
}
"#,
    },
    DiagnosticExample {
        code: code::FORBIDDEN_CONSTRUCT,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Button {
        id: ack;
        requirement: "REQ-1";
        width: 340px;
        height: 48px;
        label: t("STR-HELLO-WORLD");
        color: Theme.Colors.PrimaryAction;
        source: "ACK";
        on_press: NoOp;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Button {
        id: ack;
        requirement: "REQ-1";
        width: 340px;
        height: 48px;
        label: t("STR-HELLO-WORLD");
        color: Theme.Colors.PrimaryAction;
        source: "ACK";
    }
}
"#,
    },
    DiagnosticExample {
        code: code::HARDCODED_STRING,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: "Hello";
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::UNKNOWN_COLOR_TOKEN,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Heading;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::UNKNOWN_TEXT_KEY,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-UNKNOWN");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::TEXT_KEY_MISSING_LOCALE,
        setup: ExampleSetup::MissingLocale,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::FIELD_VALUE_KIND,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: "340px";
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::NAMED_VALUE_OUTSIDE_SET,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Clock {
        id: clock;
        width: 340px;
        height: 48px;
        format: HH_MM;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Clock {
        id: clock;
        width: 340px;
        height: 48px;
        format: TimeSeconds;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::UNKNOWN_RESOURCE_ID,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Image {
        id: logo;
        width: 144px;
        height: 48px;
        source: img("LOGO-MISSING");
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Image {
        id: logo;
        width: 144px;
        height: 48px;
        source: img("LOGO-ACME");
    }
}
"#,
    },
    DiagnosticExample {
        code: code::TEXT_BUDGET_EXCEEDED,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 40px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::LAYOUT_OVERFLOW,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
        position: 0px, 0px;
    }
    Label {
        id: subtitle;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
        position: 0px, 24px;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
        position: 0px, 0px;
    }
    Label {
        id: subtitle;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
        position: 0px, 48px;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::SURFACE_EXCEEDED,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 900px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::CHARSET_ESCAPE,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    TextInput {
        id: patient;
        width: 512px;
        height: 48px;
        source: "PATIENT";
        max_length: 16;
        charset: Klingon;
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    TextInput {
        id: patient;
        width: 512px;
        height: 48px;
        source: "PATIENT";
        max_length: 16;
        charset: AsciiText;
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::POSITION_REQUIRES_FIXED_SIZE,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: Fill;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
        position: 0px, 0px;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
        position: 0px, 0px;
    }
}
"#,
    },
    DiagnosticExample {
        code: code::SAFETY_CRITICAL_WITHOUT_REQUIREMENT,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    @safety_critical(cv_check: [Bounds])
    Button {
        id: ack;
        width: 340px;
        height: 48px;
        label: t("STR-HELLO-WORLD");
        color: Theme.Colors.PrimaryAction;
        source: "ACK";
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    @safety_critical(cv_check: [Bounds])
    Button {
        id: ack;
        requirement: "REQ-1";
        width: 340px;
        height: 48px;
        label: t("STR-HELLO-WORLD");
        color: Theme.Colors.PrimaryAction;
        source: "ACK";
    }
}
"#,
    },
    DiagnosticExample {
        code: code::UNKNOWN_CV_CHECK,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    @safety_critical(cv_check: [Sparkle])
    Button {
        id: ack;
        requirement: "REQ-1";
        width: 340px;
        height: 48px;
        label: t("STR-HELLO-WORLD");
        color: Theme.Colors.PrimaryAction;
        source: "ACK";
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    @safety_critical(cv_check: [Bounds])
    Button {
        id: ack;
        requirement: "REQ-1";
        width: 340px;
        height: 48px;
        label: t("STR-HELLO-WORLD");
        color: Theme.Colors.PrimaryAction;
        source: "ACK";
    }
}
"#,
    },
    DiagnosticExample {
        code: local_code::UNSUPPORTED_LAYOUT,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Grid { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: local_code::AMBIGUOUS_TEMPLATE,
        setup: ExampleSetup::DuplicateDisplayPackage,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    NumericDisplay {
        id: index;
        width: 512px;
        height: 256px;
        requirement: "REQ-1";
        template: "TPL-SEDATION-INDEX-160";
        source: "INDEX";
        color: Theme.Colors.ScoreDigits;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    NumericDisplay {
        id: index;
        width: 512px;
        height: 256px;
        requirement: "REQ-1";
        template: "TPL-SEDATION-INDEX-160";
        source: "INDEX";
        color: Theme.Colors.ScoreDigits;
    }
}
"#,
    },
    DiagnosticExample {
        code: local_code::IMAGE_SIZE_MISMATCH,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Image {
        id: logo;
        width: 200px;
        height: 48px;
        source: img("LOGO-ACME");
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Image {
        id: logo;
        width: 144px;
        height: 48px;
        source: img("LOGO-ACME");
    }
}
"#,
    },
    DiagnosticExample {
        code: local_code::STATE_COLOR_COUNT_MISMATCH,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    StatusIndicator {
        id: status;
        width: 340px;
        height: 48px;
        requirement: "REQ-1";
        source: "STATUS";
        states: [t("STR-NS-NOMINAL"), t("STR-NS-ALERT")];
        colors: [Theme.Colors.Nominal];
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    StatusIndicator {
        id: status;
        width: 340px;
        height: 48px;
        requirement: "REQ-1";
        source: "STATUS";
        states: [t("STR-NS-NOMINAL"), t("STR-NS-ALERT")];
        colors: [Theme.Colors.Nominal, Theme.Colors.Alert];
    }
}
"#,
    },
    DiagnosticExample {
        code: local_code::SURFACE_CONFIGURATION,
        setup: ExampleSetup::BuildSurface,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    surface: 640px, 480px;
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    surface: 800px, 480px;
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: local_code::UNUSABLE_PACKAGE,
        setup: ExampleSetup::MissingGlyphSet,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Clock {
        id: clock;
        width: 340px;
        height: 48px;
        format: TimeSeconds;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Clock {
        id: clock;
        width: 340px;
        height: 48px;
        format: TimeSeconds;
    }
}
"#,
    },
    DiagnosticExample {
        code: local_code::OUTPUT_UNWRITABLE,
        setup: ExampleSetup::UnwritableOutput,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Label {
        id: title;
        width: 340px;
        height: 48px;
        text: t("STR-HELLO-WORLD");
        color: Theme.Colors.Title;
    }
}
"#,
    },
    DiagnosticExample {
        code: local_code::VERIFIED_NODE_COVERED,
        setup: ExampleSetup::Source,
        failing: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Overlay {
        id: stack;
        width: Fill;
        height: 120px;
        @safety_critical(cv_check: [Bounds])
        Label {
            id: title;
            width: 340px;
            height: 48px;
            text: t("STR-HELLO-WORLD");
            color: Theme.Colors.Title;
            position: 0px, 0px;
        }
        Label {
            id: caption;
            width: 340px;
            height: 48px;
            text: t("STR-HELLO-WORLD");
            color: Theme.Colors.Title;
            position: 0px, 24px;
        }
    }
}
"#,
        corrected: r#"Screen Example {
    layout: Vertical { spacing: 0px; padding: 0px; }
    Overlay {
        id: stack;
        width: Fill;
        height: 120px;
        @safety_critical(cv_check: [Bounds])
        Label {
            id: title;
            width: 340px;
            height: 48px;
            text: t("STR-HELLO-WORLD");
            color: Theme.Colors.Title;
            position: 0px, 0px;
        }
        Label {
            id: caption;
            width: 340px;
            height: 48px;
            text: t("STR-HELLO-WORLD");
            color: Theme.Colors.Title;
            position: 0px, 48px;
        }
    }
}
"#,
    },
];
