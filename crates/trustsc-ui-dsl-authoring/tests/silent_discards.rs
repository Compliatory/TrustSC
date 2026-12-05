//! Input the parser used to accept and drop (#172): each case is refused with a registered code at
//! the position of what it would have ignored.

use trustsc_ui_dsl_authoring::parse_medui_source;

const LAYOUT: &str = "layout: Vertical { spacing: 0px; padding: 0px; }";

const LABEL: &str = "    Label {
        id: title;
        width: 120px;
        height: 20px;
        text: t(\"STR-A\");
        color: Theme.Colors.Title;
    }
";

/// `Screen S {`, the layout on line 2, `body` from line 3, `}`.
fn screen(layout: &str, body: &str) -> String {
    format!("Screen S {{\n    {layout}\n{body}}}\n")
}

#[track_caller]
fn refused(source: &str, code: &str, line: u32, column: u32) {
    let errors = parse_medui_source(source).expect_err(source);
    assert_eq!(
        (errors[0].code, errors[0].line, errors[0].column),
        (code, Some(line), Some(column)),
        "{errors:?}\n{source}"
    );
}

#[track_caller]
fn accepted(source: &str) {
    parse_medui_source(source).unwrap_or_else(|errors| panic!("{errors:?}\n{source}"));
}

/// The column of the first `needle` on line `line` of `source`.
fn column(source: &str, line: usize, needle: &str) -> u32 {
    let text = source.lines().nth(line - 1).expect("the line exists");
    u32::try_from(text.find(needle).unwrap_or_else(|| panic!("`{needle}` in `{text}`")) + 1)
        .expect("a short line")
}

#[track_caller]
fn layout_refused(layout: &str, code: &str, at: &str) {
    let source = screen(layout, LABEL);
    refused(&source, code, 2, column(&source, 2, at));
}

#[test]
fn an_unknown_layout_entry_is_refused() {
    layout_refused(
        "layout: Vertical { spacing: 0px; margin: 4px; padding: 0px; }",
        "MEDUI-E013",
        "margin",
    );
    layout_refused(
        "layout: Vertical { spacing: 0px; padding: 0px; spacings: 4px; }",
        "MEDUI-E013",
        "spacings",
    );
    layout_refused(
        "layout: Vertical { spacing: 0px; padding: 0px; junk; }",
        "MEDUI-E010",
        "junk",
    );
}

#[test]
fn a_repeated_layout_entry_is_refused() {
    layout_refused(
        "layout: Vertical { spacing: 0px; padding: 0px; spacing:9px; }",
        "MEDUI-E010",
        "spacing:9px",
    );
}

#[test]
fn content_around_the_layout_block_is_refused() {
    layout_refused(
        "layout: Vertical { spacing: 0px; padding: 0px; } gap: 4px;",
        "MEDUI-E010",
        "gap",
    );
    // The second `}`.
    let braces = screen("layout: Vertical { spacing: 0px; padding: 0px; }}", LABEL);
    refused(&braces, "MEDUI-E010", 2, column(&braces, 2, "}}") + 1);
    let unclosed = "layout: Vertical { spacing: 0px; padding: 0px;";
    let source = screen(unclosed, LABEL);
    let end = u32::try_from(source.lines().nth(1).expect("line 2").len() + 1).expect("short");
    refused(&source, "MEDUI-E010", 2, end);
}

#[test]
fn a_layout_entry_ends_with_exactly_one_semicolon() {
    layout_refused(
        "layout: Vertical { spacing: 0px; padding: 0px }",
        "MEDUI-E010",
        "}",
    );
    layout_refused(
        "layout: Vertical { spacing: 0px;; padding: 0px; }",
        "MEDUI-E010",
        "; padding",
    );
    layout_refused(
        "layout: Vertical { spacing: 0px padding: 0px; }",
        "MEDUI-E010",
        "padding",
    );
    // One `;` may follow the block, as in the reference.
    accepted(&screen("layout: Vertical { padding: 0px; spacing: 0px; };", LABEL));
    let doubled = screen("layout: Vertical { spacing: 0px; padding: 0px; };;", LABEL);
    let line = doubled.lines().nth(1).expect("line 2");
    let second = u32::try_from(line.rfind(';').expect("a `;`") + 1).expect("short");
    refused(&doubled, "MEDUI-E010", 2, second);
}

#[test]
fn an_annotation_takes_only_its_cv_check_list() {
    let case = |annotation: &str, code: &str, at: &str| {
        let source = screen(LAYOUT, &format!("    {annotation}\n{LABEL}"));
        refused(&source, code, 3, column(&source, 3, at));
    };
    case("@safety_critical(cv_checks: [Bounds])", "MEDUI-E013", "cv_checks");
    case("@safety_critical(checks: [Bounds])", "MEDUI-E013", "checks");
    case("@safety_critical([Bounds])", "MEDUI-E010", "[");
    case("@safety_critical(cv_check [Bounds])", "MEDUI-E010", "[");
    case("@safety_critical(cv_check: Bounds)", "MEDUI-E010", "Bounds");
    case("@safety_critical(cv_check: [Bounds], level: 2)", "MEDUI-E013", "level");
    case("@safety_critical(cv_check: [Bounds], cv_check: [ColorHash])", "MEDUI-E010", "cv_check: [C");
    case("@safety_critical(cv_check: [Bounds] extra)", "MEDUI-E010", "extra");
    case("@safety_critical(cv_check: [Bounds]) extra", "MEDUI-E010", "extra");
    case("@safety_critical(cv_check: [Bounds]) Label {", "MEDUI-E010", "Label");
    // The second `)`.
    let source = screen(LAYOUT, &format!("    @safety_critical(cv_check: [Bounds]))\n{LABEL}"));
    refused(&source, "MEDUI-E010", 3, column(&source, 3, "))") + 1);
    let source = screen(LAYOUT, &format!("    @safety_critical(cv_check: [Bounds]\n{LABEL}"));
    let end = u32::try_from(source.lines().nth(2).expect("line 3").len() + 1).expect("short");
    refused(&source, "MEDUI-E010", 3, end);
    accepted(&screen(
        LAYOUT,
        &format!("    @safety_critical( cv_check : [Bounds], )\n{LABEL}"),
    ));
}

#[test]
fn a_field_without_its_semicolon_is_reported_at_the_next_token() {
    // The next field.
    let source = screen(LAYOUT, &LABEL.replace("width: 120px;", "width: 120px"));
    refused(&source, "MEDUI-E010", 6, 9);
    // The closing brace.
    let source = screen(LAYOUT, &LABEL.replace("Title;", "Title"));
    refused(&source, "MEDUI-E010", 9, 5);
    // The surface pin and a container field.
    let source = screen(LAYOUT, &format!("    surface: 800px, 480px\n{LABEL}"));
    refused(&source, "MEDUI-E010", 4, 5);
    let row = format!("    Row {{\n        id: bar\n        height: 40px;\n{LABEL}    }}\n");
    refused(&screen(LAYOUT, &row), "MEDUI-E010", 5, 9);
}

#[test]
fn a_repeated_semicolon_or_anything_after_it_is_refused() {
    for tail in [";;", "; ;"] {
        let source = screen(LAYOUT, &LABEL.replace("width: 120px;", &format!("width: 120px{tail}")));
        let line = source.lines().nth(4).expect("line 5");
        let second = u32::try_from(line.rfind(';').expect("a `;`") + 1).expect("short");
        refused(&source, "MEDUI-E010", 5, second);
    }
    // A `;` inside a quoted value ends nothing.
    accepted(&screen(
        LAYOUT,
        "    Image {\n        id: logo;\n        width: 10px;\n        height: 10px;\n        source: img(\"A;B\");\n    }\n",
    ));
}

#[test]
fn an_empty_list_element_is_refused() {
    let status = |states: &str| {
        screen(
            LAYOUT,
            &format!(
                "    StatusIndicator {{\n        id: state;\n        width: 200px;\n        height: 20px;\n        requirement: \"R\";\n        source: \"S\";\n        states: {states};\n    }}\n"
            ),
        )
    };
    for (states, at) in [
        ("[t(\"A\"),, t(\"B\")]", ", t(\"B\")"),
        ("[, t(\"A\")]", ", t"),
        ("[t(\"A\"), , t(\"B\")]", ", t(\"B\")"),
        ("[t(\"A\"),,]", ",]"),
    ] {
        let source = status(states);
        refused(&source, "MEDUI-E010", 9, column(&source, 9, at));
    }
    accepted(&status("[t(\"A\"), t(\"B\"),]"));
}

#[test]
fn a_screen_without_its_closing_brace_is_refused() {
    let source = format!("Screen S {{\n    {LAYOUT}\n{LABEL}");
    refused(&source, "MEDUI-E010", 10, 1);
    // A component's missing brace takes the screen's, so the screen is the one left open.
    let source = screen(LAYOUT, LABEL.trim_end_matches("    }\n"));
    let end = u32::try_from(source.matches('\n').count() + 1).expect("short");
    refused(&source, "MEDUI-E010", end, 1);
}

#[test]
fn a_repeated_field_with_another_value_is_refused() {
    let component = screen(LAYOUT, &LABEL.replace("id: title;", "id: title;\n        id: other;"));
    refused(&component, "MEDUI-E010", 5, 9);
    let container = screen(
        LAYOUT,
        &format!("    Column {{\n        id: panel;\n        width: Fill;\n        height: Fill;\n{LABEL}        width: 10px;\n    }}\n"),
    );
    // A container field written after its children is still a repetition.
    refused(&container, "MEDUI-E010", 14, 9);
}

/// The constructs written once outside any block.
#[test]
fn a_repeated_screen_declaration_is_refused() {
    let surface = screen(
        LAYOUT,
        &format!("    surface: 800px, 480px;\n    surface: 640px, 480px;\n{LABEL}"),
    );
    refused(&surface, "MEDUI-E010", 4, 5);
    let layout = screen(LAYOUT, &format!("    {LAYOUT}\n{LABEL}"));
    refused(&layout, "MEDUI-E010", 3, 5);
}
