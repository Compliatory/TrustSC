//! The parts of the surface syntax that are published in `docs/dsl/grammar.json`.
//!
//! The parser is line-oriented and has no lexer, so tokens and productions are described here
//! rather than read off it. What keeps the productions honest is that every example is run
//! through [`crate::parse`] by the tests below. Everything else in the grammar file (components,
//! fields, closed sets, diagnostics) is the very table the compiler consults.

use crate::{
    ALIGNMENTS, CHARSETS, CLOCK_FORMATS, CV_CHECKS, DISTRIBUTIONS, LAYOUTS, SYSTEM_EVENTS,
    VERTICAL_ALIGNMENTS,
};

pub const LANGUAGE_NAME: &str = "medui";
pub const FILE_EXTENSION: &str = ".medui";

/// The lexical elements, as `(name, description)`.
pub const TOKENS: &[(&str, &str)] = &[
    ("Identifier", "ASCII letters, digits, '_' and '-'"),
    ("Number", "decimal digits"),
    ("String", "text between double quotes"),
    ("Newline", "ends a construct: the language is line-oriented"),
    ("Comment", "'//' at the start of a line, to its end"),
    ("At", "'@'"),
    ("LBrace", "'{'"),
    ("RBrace", "'}'"),
    ("LParen", "'('"),
    ("RParen", "')'"),
    ("LBracket", "'['"),
    ("RBracket", "']'"),
    ("Colon", "':'"),
    ("Semicolon", "';'"),
    ("Comma", "','"),
    ("Dot", "'.'"),
];

/// The written form of every field domain, as `(name, form)`.
pub const FIELD_DOMAINS: &[(&str, &str)] = &[
    (
        "Identifier",
        "an unquoted name of ASCII letters, digits, '_' and '-'",
    ),
    ("Size", "Npx with N from 1 to 65535, or Fill"),
    ("Pixels", "Npx with N from 0 to 65535"),
    ("Point", "Xpx, Ypx with X and Y from 0 to 65535"),
    ("Number", "an integer from 1 to 9223372036854775807"),
    ("CharacterCount", "an integer from 1 to 65535"),
    ("String", "a non-empty quoted string"),
    ("TextKey", "t(\"STR-KEY\")"),
    ("TextKeyList", "a non-empty list [t(\"STR-KEY\"), ...]"),
    ("ColorToken", "a member of themeTokens"),
    (
        "ColorTokenList",
        "a non-empty list [Theme.Colors.<Token>, ...]",
    ),
    ("ImageRef", "img(\"IMAGE-ID\")"),
    ("SystemEventName", "a member of namedValues.on_press"),
    ("ClockFormatName", "a member of namedValues.format"),
    ("CharsetName", "a member of namedValues.charset"),
    ("AlignName", "a member of namedValues.align"),
    ("DistributeName", "a member of namedValues.distribute"),
    ("VerticalAlignName", "a member of namedValues.valign"),
];

/// Every closed set of names, keyed by the field (or construct) that takes it.
pub fn named_values() -> Vec<(&'static str, Vec<&'static str>)> {
    fn names<T>(table: &[(&'static str, T)]) -> Vec<&'static str> {
        table.iter().map(|(name, _)| *name).collect()
    }
    vec![
        ("align", names(ALIGNMENTS)),
        ("charset", names(CHARSETS)),
        ("cv_check", names(CV_CHECKS)),
        ("distribute", names(DISTRIBUTIONS)),
        ("format", names(CLOCK_FORMATS)),
        ("layout", names(LAYOUTS)),
        ("on_press", names(SYSTEM_EVENTS)),
        ("valign", names(VERTICAL_ALIGNMENTS)),
    ]
}

/// One named rule of the surface syntax, with sources that the syntax phase accepts and refuses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Production {
    pub name: &'static str,
    pub rule: &'static str,
    pub note: &'static str,
    pub accepts: &'static [&'static str],
    /// `(code, source)`.
    pub rejects: &'static [(&'static str, &'static str)],
}

macro_rules! screen {
    ($body:literal) => {
        concat!(
            "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n",
            $body,
            "}\n"
        )
    };
}

macro_rules! label {
    () => {
        "    Label {\n        id: title;\n        width: 120px;\n        height: 20px;\n        text: t(\"STR-HELLO-WORLD\");\n        color: Theme.Colors.Title;\n    }\n"
    };
}

pub const PRODUCTIONS: &[Production] = &[
    Production {
        name: "screen",
        rule: "screen = \"Screen\" identifier \"{\" newline layout [ surface ] node { node } \"}\" ;",
        note: "A file is one screen with at least one node. There are no loops, conditionals, recursion or scripts.",
        accepts: &[screen!(
            "    Label {\n        id: title;\n        width: 120px;\n        height: 20px;\n        text: t(\"STR-HELLO-WORLD\");\n        color: Theme.Colors.Title;\n    }\n"
        )],
        rejects: &[("MEDUI-E012", screen!(""))],
    },
    Production {
        name: "layout",
        rule: "layout = \"layout\" \":\" layout-name \"{\" ( spacing padding | padding spacing ) \"}\" [ \";\" ] newline ; spacing = \"spacing\" \":\" pixels \";\" ; padding = \"padding\" \":\" pixels \";\" ;",
        note: "The second line of the screen, written on one line. layout-name is a member of namedValues.layout. spacing and padding appear once each, in either order, and no other entry is accepted.",
        accepts: &[concat!(
            "Screen Example {\n    layout: Horizontal { spacing: 8px; padding: 4px; }\n",
            label!(),
            "}\n"
        )],
        rejects: &[
            (
                "MEDUI-E013",
                concat!(
                    "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; margin: 0px; }\n",
                    label!(),
                    "}\n"
                ),
            ),
            (
                "MEDUI-E010",
                concat!(
                    "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px }\n",
                    label!(),
                    "}\n"
                ),
            ),
            (
            "TRUSTSC-X001",
            concat!(
                "Screen Example {\n    layout: Diagonal { spacing: 0px; padding: 0px; }\n",
                label!(),
                "}\n"
            ),
            ),
        ],
    },
    Production {
        name: "surface",
        rule: "surface = \"surface\" \":\" pixels \",\" pixels \";\" newline ;",
        note: "Optional, immediately after the layout line. Pins the surface the screen is compiled for. Width and height are from 1 to 65535.",
        accepts: &[concat!(
            "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    surface: 800px, 480px;\n",
            label!(),
            "}\n"
        )],
        rejects: &[(
            "MEDUI-E033",
            concat!(
                "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    surface: 800pt, 480px;\n",
                label!(),
                "}\n"
            ),
        )],
    },
    Production {
        name: "node",
        rule: "node = { annotation newline } ( component | container ) ;",
        note: "Annotations apply to the next node only; several add up.",
        accepts: &[concat!(
            "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    @safety_critical(cv_check: [Bounds])\n",
            label!(),
            "}\n"
        )],
        rejects: &[(
            "MEDUI-E010",
            concat!(
                "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n",
                label!(),
                "    @safety_critical(cv_check: [Bounds])\n}\n"
            ),
        )],
    },
    Production {
        name: "annotation",
        rule: "annotation = \"@safety_critical\" \"(\" \"cv_check\" \":\" \"[\" cv-check { \",\" cv-check } \"]\" [ \",\" ] \")\" ;",
        note: "cv-check is a member of namedValues.cv_check. The annotation takes no other argument and nothing follows it on its line. A Row cannot be annotated.",
        accepts: &[concat!(
            "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    @safety_critical(cv_check: [Bounds, ColorHash])\n",
            label!(),
            "}\n"
        )],
        rejects: &[
            (
                "MEDUI-E013",
                concat!(
                    "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    @safety_critical(cv_checks: [Bounds])\n",
                    label!(),
                    "}\n"
                ),
            ),
            (
                "MEDUI-E010",
                concat!(
                    "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    @safety_critical(cv_check: [Bounds]) extra\n",
                    label!(),
                    "}\n"
                ),
            ),
            (
            "MEDUI-E071",
            concat!(
                "Screen Example {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    @safety_critical(cv_check: [Pixels])\n",
                label!(),
                "}\n"
            ),
            ),
        ],
    },
    Production {
        name: "component",
        rule: "component = component-name \"{\" newline { field newline } \"}\" newline ;",
        note: "A leaf: it takes no children. component-name and its fields are listed in components.",
        accepts: &[screen!(
            "    Clock {\n        id: now;\n        width: 200px;\n        height: 20px;\n        format: TimeSeconds;\n    }\n"
        )],
        rejects: &[
            (
                "MEDUI-E011",
                screen!("    Gauge {\n        id: dial;\n    }\n"),
            ),
            (
                "MEDUI-E012",
                screen!(
                    "    Clock {\n        id: now;\n        width: 200px;\n        height: 20px;\n    }\n"
                ),
            ),
        ],
    },
    Production {
        name: "container",
        rule: "container = container-name \"{\" newline { field newline | node } \"}\" newline ;",
        note: "Row, Column, Grid and Overlay. At most four enclose each other, and a Row never encloses a Row at any depth. A Row must hold at least one node.",
        accepts: &[screen!(
            "    Column {\n        id: panel;\n        width: Fill;\n        height: Fill;\n    }\n"
        )],
        rejects: &[
            (
                "MEDUI-E012",
                screen!("    Row {\n        id: bar;\n        height: 20px;\n    }\n"),
            ),
            (
                "MEDUI-E015",
                screen!(
                    "    Row {\n        id: outer;\n        height: 20px;\n        Row {\n            id: inner;\n            height: 20px;\n        }\n    }\n"
                ),
            ),
        ],
    },
    Production {
        name: "field",
        rule: "field = identifier \":\" value \";\" ;",
        note: "One per line, ended by exactly one ';', and written at most once in its component or container. The value form is the field's domain in fieldDomains.",
        accepts: &[screen!(
            "    // a comment line\n    Clock {\n        id: now;\n        width: Fill;\n        height: 20px;\n        format: DateTimeSeconds;\n    }\n"
        )],
        rejects: &[
            (
                "MEDUI-E010",
                screen!("    Clock {\n        id: now; width: 200px;\n    }\n"),
            ),
            (
                "MEDUI-E010",
                screen!("    Clock {\n        id: now\n    }\n"),
            ),
            (
                "MEDUI-E010",
                screen!("    Clock {\n        id: now;;\n    }\n"),
            ),
            (
                "MEDUI-E010",
                screen!("    Clock {\n        id: now;\n        id: later;\n    }\n"),
            ),
            (
                "MEDUI-E013",
                screen!("    Clock {\n        colour: Theme.Colors.Title;\n    }\n"),
            ),
        ],
    },
    Production {
        name: "value",
        rule: "value = identifier | pixels | \"Fill\" | number | string | text-key | image-ref | color-token | point | list ;",
        note: "pixels = number \"px\"; point = pixels \",\" pixels; list = \"[\" value { \",\" value } [ \",\" ] \"]\"; text-key = \"t\" \"(\" string \")\"; image-ref = \"img\" \"(\" string \")\"; color-token = \"Theme\" \".\" \"Colors\" \".\" identifier.",
        accepts: &[screen!(
            "    StatusIndicator {\n        id: state;\n        width: 200px;\n        height: 20px;\n        position: 0px, 0px;\n        requirement: \"REQ-1\";\n        source: \"STATE\";\n        states: [t(\"STR-A\"), t(\"STR-B\")];\n    }\n"
        )],
        rejects: &[(
            "MEDUI-E017",
            screen!("    Label {\n        text: \"Hello\";\n    }\n"),
        )],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FIELD_DOMAINS, PropDomain, parse_medui_source, row_schema, widget_catalog};

    #[test]
    fn every_production_example_behaves_as_stated() {
        for production in PRODUCTIONS {
            assert!(!production.accepts.is_empty() && !production.rejects.is_empty());
            for source in production.accepts {
                parse_medui_source(source)
                    .unwrap_or_else(|errors| panic!("{}: {errors:?}\n{source}", production.name));
            }
            for (code, source) in production.rejects {
                let errors = parse_medui_source(source).expect_err(production.name);
                assert_eq!(
                    errors[0].code, *code,
                    "{}: {errors:?}\n{source}",
                    production.name
                );
            }
        }
    }

    fn schemas() -> impl Iterator<Item = &'static crate::WidgetSchema> {
        std::iter::once(row_schema()).chain(widget_catalog())
    }

    fn sample(domain: PropDomain) -> String {
        match domain.name() {
            "Identifier" => "sample".into(),
            "Size" | "Pixels" => "10px".into(),
            "Point" => "0px, 0px".into(),
            "Number" | "CharacterCount" => "2".into(),
            "String" => "\"SAMPLE\"".into(),
            "TextKey" => "t(\"STR-A\")".into(),
            "TextKeyList" => "[t(\"STR-A\")]".into(),
            "ColorToken" => "Theme.Colors.Title".into(),
            "ColorTokenList" => "[Theme.Colors.Title]".into(),
            "ImageRef" => "img(\"IMG\")".into(),
            name => {
                let (_, form) = FIELD_DOMAINS
                    .iter()
                    .find(|(domain, _)| *domain == name)
                    .unwrap();
                let set = form.rsplit('.').next().unwrap();
                named_values()
                    .iter()
                    .find(|(key, _)| *key == set)
                    .unwrap()
                    .1[0]
                    .into()
            }
        }
    }

    /// The source of one `schema` block with every field `keep` selects.
    fn source(schema: &crate::WidgetSchema, keep: impl Fn(&crate::PropSchema) -> bool) -> String {
        let mut body: String = schema
            .properties
            .iter()
            .filter(|property| keep(property))
            .map(|property| format!("        {}: {};\n", property.key, sample(property.domain)))
            .collect();
        // A Row must hold something.
        if schema.kind_name == "Row" {
            body.push_str(label!());
        }
        format!(
            "Screen Sample {{\n    layout: Vertical {{ spacing: 0px; padding: 0px; }}\n    {} {{\n{body}    }}\n}}\n",
            schema.kind_name
        )
    }

    /// `required` in the published table is what the parser does, field by field.
    #[test]
    fn required_flags_are_the_parser_behaviour() {
        for schema in schemas() {
            for omitted in schema.properties {
                let text = source(schema, |property| property.key != omitted.key);
                let outcome = parse_medui_source(&text);
                if omitted.required {
                    let errors = outcome.expect_err(omitted.key);
                    assert_eq!(errors[0].code, "MEDUI-E012", "{errors:?}\n{text}");
                } else {
                    outcome.unwrap_or_else(|errors| panic!("{errors:?}\n{text}"));
                }
            }
            parse_medui_source(&source(schema, |_| true))
                .unwrap_or_else(|errors| panic!("{}: {errors:?}", schema.kind_name));
        }
    }

    /// The limits `FIELD_DOMAINS` states are the parser's.
    #[test]
    fn numeric_bounds_are_the_parser_behaviour() {
        let accepts = |kind: &str, key: &str, value: &str| {
            let schema = schemas().find(|schema| schema.kind_name == kind).unwrap();
            let text = source(schema, |_| true);
            let domain = schema
                .properties
                .iter()
                .find(|property| property.key == key)
                .unwrap()
                .domain;
            let line = format!("{key}: {};", sample(domain));
            assert!(text.contains(&line), "{text}");
            parse_medui_source(&text.replacen(&line, &format!("{key}: {value};"), 1)).is_ok()
        };
        for (kind, key, within, beyond) in [
            ("Clock", "width", ["1px", "65535px"], ["0px", "65536px"]),
            ("Row", "spacing", ["0px", "65535px"], ["-1px", "65536px"]),
            (
                "Clock",
                "position",
                ["0px, 0px", "65535px, 65535px"],
                ["65536px, 0px", "0px, 65536px"],
            ),
            ("TextInput", "max_length", ["1", "65535"], ["0", "65536"]),
            (
                "Grid",
                "columns",
                ["1", "9223372036854775807"],
                ["0", "9223372036854775808"],
            ),
        ] {
            assert!(
                within.iter().all(|value| accepts(kind, key, value)),
                "{kind}.{key}"
            );
            assert!(
                !beyond.iter().any(|value| accepts(kind, key, value)),
                "{kind}.{key}"
            );
        }
    }

    #[test]
    fn every_field_domain_is_described() {
        for property in schemas().flat_map(|schema| schema.properties) {
            let name = property.domain.name();
            assert!(
                FIELD_DOMAINS.iter().any(|(domain, _)| *domain == name),
                "{name}"
            );
            assert!(!property.summary.is_empty());
        }
    }
}
