//! Syntax of the containers of ADR-029: nesting, fields, diagnostics with their positions, and the
//! canonical form. Their geometry arrives with the solver (#105).

use trustsc_ui_dsl_authoring::{
    Align, ContainerDefinition, ContainerKind, Diagnostic, Distribute, ScreenDefinition,
    ScreenItem, VAlign, code, parse_medui_source, resolve_layout, serialize_screen,
};

const NESTED: &str = include_str!("fixtures/nested-containers.medui");
/// `recipes/screen/container-layout/ContainerLayout.medui` of MduX at
/// `83eab2d9e6e5626419f651c582b08140284b519b`, verbatim.
const REFERENCE: &str = include_str!("fixtures/ContainerLayout.medui");

const LABEL: &str =
    "Label {\nid: leaf;\nwidth: 10px;\nheight: 10px;\ntext: t(\"K\");\ncolor: Theme.Colors.Title;\n}\n";

fn screen(layout: &str, body: &str) -> String {
    format!("Screen Test {{\nlayout: {layout} {{ spacing: 0px; padding: 0px; }}\n{body}}}\n")
}

fn parsed(source: &str) -> ScreenDefinition {
    parse_medui_source(source).unwrap_or_else(|diagnostics| panic!("{diagnostics:?}\n{source}"))
}

fn refusal(body: &str) -> Diagnostic {
    let mut diagnostics =
        parse_medui_source(&screen("Vertical", body)).expect_err("the source should not parse");
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    diagnostics.remove(0)
}

/// `body` starts at line 3 of the screen.
#[track_caller]
fn assert_refused(body: &str, expected: &str, line: u32, column: u32) {
    let diagnostic = refusal(body);
    assert_eq!(
        (diagnostic.code, diagnostic.line, diagnostic.column),
        (expected, Some(line), Some(column)),
        "{}\n{body}",
        diagnostic.message
    );
}

fn container(item: &ScreenItem) -> &ContainerDefinition {
    match item {
        ScreenItem::Container(container) => container,
        ScreenItem::Component(node) => panic!("{} is not a container", node.id),
    }
}

/// `kinds[0]` outermost, each holding the next; every opening brace on its own line.
fn nest(kinds: &[&str]) -> String {
    kinds.iter().enumerate().rev().fold(String::new(), |inner, (index, kind)| {
        let extra = match *kind {
            "Row" => "",
            "Grid" => "width: Fill;\ncolumns: 1;\n",
            _ => "width: Fill;\n",
        };
        let inner = if inner.is_empty() { LABEL.to_string() } else { inner };
        format!("{kind} {{\nid: c{index};\nheight: 10px;\n{extra}{inner}}}\n")
    })
}

fn line_of(source: &str, nth: usize, keyword: &str) -> u32 {
    let (index, _) = source
        .lines()
        .enumerate()
        .filter(|(_, line)| line.trim() == format!("{keyword} {{"))
        .nth(nth)
        .expect("the keyword is there");
    index as u32 + 3
}

#[test]
fn containers_hold_containers_and_leaves_to_depth_four() {
    let screen = parsed(NESTED);
    let outer = container(&screen.items[0]);
    assert_eq!(
        outer.kind,
        ContainerKind::Column {
            width: trustsc_ui_dsl_authoring::Dimension::Fill,
            spacing: 4,
            align: Align::End,
            distribute: Distribute::SpaceBetween,
            requirement_id: Some("REQ-PANEL".to_string()),
        }
    );
    assert!(outer.safety_critical.is_some());
    let stack = container(&container(&outer.children[0]).children[0]);
    assert!(matches!(
        stack.kind,
        ContainerKind::Overlay { align: Align::Center, valign: VAlign::Bottom, .. }
    ));
    assert_eq!(container(&stack.children[0]).kind, ContainerKind::Row { spacing: 1 });
    assert!(container(&outer.children[1]).children.is_empty());
    assert_eq!(stack.spans.keyword.map(|span| (span.line, span.column)), Some((21, 13)));
}

#[test]
fn absent_fields_take_the_defaults() {
    let body = "Column {\nid: a;\nwidth: 1px;\nheight: 1px;\n}\nOverlay {\nid: b;\nwidth: 1px;\nheight: 1px;\n}\n";
    let screen = parsed(&screen("Vertical", body));
    assert!(matches!(
        container(&screen.items[0]).kind,
        ContainerKind::Column { spacing: 0, align: Align::Start, distribute: Distribute::Start, requirement_id: None, .. }
    ));
    assert!(matches!(
        container(&screen.items[1]).kind,
        ContainerKind::Overlay { align: Align::Start, valign: VAlign::Top, .. }
    ));
}

#[test]
fn the_reference_fixture_parses() {
    let screen = parsed(REFERENCE);
    let panel = container(&screen.items[0]);
    assert_eq!(panel.id, "panel");
    assert!(matches!(
        container(&panel.children[0]).kind,
        ContainerKind::Grid { columns: 2, align: Align::Center, .. }
    ));
    assert_eq!(container(&panel.children[1]).children.len(), 2);
}

#[test]
fn a_fifth_container_is_e010_at_its_keyword() {
    for kinds in [
        ["Column", "Column", "Column", "Column", "Column"],
        ["Overlay", "Grid", "Column", "Overlay", "Row"],
    ] {
        parsed(&screen("Vertical", &nest(&kinds[..4])));
        let body = nest(&kinds);
        let nth = kinds[..4].iter().filter(|kind| **kind == kinds[4]).count();
        assert_refused(&body, code::UNEXPECTED_TOKEN, line_of(&body, nth, kinds[4]), 1);
    }
    // The parser does not descend, so a hostile source cannot recurse past the bound.
    let hostile = "Column {\n".repeat(100_000);
    assert_refused(&hostile, code::UNEXPECTED_TOKEN, 7, 1);
}

#[test]
fn a_row_anywhere_under_a_row_is_e015() {
    for kinds in [vec!["Row", "Row"], vec!["Row", "Column", "Overlay", "Row"]] {
        let body = nest(&kinds);
        assert_refused(&body, code::NESTED_ROW, line_of(&body, 1, "Row"), 1);
    }
    parsed(&screen("Vertical", &nest(&["Column", "Row"])));
}

#[test]
fn field_rules_report_their_code_and_position() {
    let grid = |field: &str| format!("Grid {{\nid: g;\nwidth: 1px;\nheight: 1px;\ncolumns: 1;\n{field}\n}}\n");
    // `field` is on line 8; its value starts after the key.
    for (field, expected, column) in [
        ("position: 0px, 0px;", code::UNKNOWN_FIELD, 1),
        ("valign: Top;", code::UNKNOWN_FIELD, 1),
        ("distribute: Start;", code::UNKNOWN_FIELD, 1),
        ("align: Middle;", code::NAMED_VALUE_OUTSIDE_SET, 8),
        ("align: 3px;", code::FIELD_VALUE_KIND, 8),
        ("align: \"Start\";", code::FIELD_VALUE_KIND, 8),
    ] {
        assert_refused(&grid(field), expected, 8, column);
    }
    for columns in ["0", "-1", "+2", "2px", "9223372036854775808"] {
        assert_refused(&grid(&format!("columns: {columns};")), code::FIELD_VALUE_KIND, 8, 10);
    }
    parsed(&screen("Vertical", &grid("columns: 9223372036854775807;")));
    for (kind, field) in [
        ("Row", "width: 1px;"),
        ("Row", "position: 0px, 0px;"),
        ("Row", "requirement: \"R\";"),
        ("Column", "position: 0px, 0px;"),
        ("Column", "columns: 1;"),
        ("Overlay", "position: 0px, 0px;"),
        ("Overlay", "spacing: 0px;"),
    ] {
        assert_refused(&format!("{kind} {{\n{field}\n}}\n"), code::UNKNOWN_FIELD, 4, 1);
    }
    for (kind, field) in [("Column", "distribute: Spread;"), ("Overlay", "valign: Middle;")] {
        let column = field.find(' ').unwrap() as u32 + 2;
        assert_refused(&format!("{kind} {{\n{field}\n}}\n"), code::NAMED_VALUE_OUTSIDE_SET, 4, column);
    }
}

#[test]
fn a_missing_required_field_is_e012_at_the_keyword() {
    for (kind, fields) in [
        ("Column", &["id: a;", "width: 1px;", "height: 1px;"][..]),
        ("Overlay", &["id: a;", "width: 1px;", "height: 1px;"]),
        ("Grid", &["id: a;", "width: 1px;", "height: 1px;", "columns: 1;"]),
    ] {
        for omitted in fields {
            let present = fields
                .iter()
                .filter(|field| *field != omitted)
                .map(|field| format!("{field}\n"))
                .collect::<String>();
            assert_refused(&format!("{kind} {{\n{present}}}\n"), code::MISSING_FIELD, 3, 1);
        }
    }
}

#[test]
fn only_a_row_must_hold_something_and_only_a_row_refuses_annotation() {
    assert_refused("Row {\nid: r;\nheight: 1px;\n}\n", code::MISSING_FIELD, 3, 1);
    let nested = "Column {\nid: c;\nwidth: 1px;\nheight: 1px;\n@safety_critical(cv_check: [Bounds])\nRow {\n}\n}\n";
    assert_refused(nested, code::FORBIDDEN_CONSTRUCT, 8, 1);
}

#[test]
fn ids_are_unique_across_the_whole_tree() {
    let body = nest(&["Column", "Grid", "Overlay"]).replace("id: leaf;", "id: c0;");
    // The leaf's id is declared after c0's own: line of the later one, at the value.
    let line = body.lines().position(|line| line == "id: leaf;" || line == "id: c0;").unwrap();
    let later = body.lines().skip(line + 1).position(|line| line == "id: c0;").unwrap() + line + 1;
    assert_refused(&body, code::DUPLICATE_NODE_ID, later as u32 + 3, 5);
}

#[test]
fn parse_serialize_parse_is_stable() {
    for source in [NESTED, REFERENCE] {
        let screen = parsed(source);
        let canonical = serialize_screen(&screen);
        assert_eq!(parsed(&canonical), screen);
        assert_eq!(serialize_screen(&parsed(&canonical)), canonical);
    }
    // The fixture is written in canonical form, blank lines and comments aside.
    assert_eq!(serialize_screen(&parsed(NESTED)), NESTED);
}

#[test]
fn compiling_a_container_without_a_solver_is_refused_at_its_keyword() {
    for (body, line) in [
        (nest(&["Column"]), 3),
        (nest(&["Overlay"]), 3),
        (nest(&["Grid"]), 3),
        // A Row holding a container: refused at the child, not silently dropped.
        (nest(&["Row", "Column"]), 6),
    ] {
        let outcome = resolve_layout(&parsed(&screen("Vertical", &body)), Some((100, 100)));
        assert!(outcome.screen.is_none());
        let refused = &outcome.diagnostics[0];
        assert_eq!((refused.code, refused.line), (code::FORBIDDEN_CONSTRUCT, Some(line)), "{body}");
        assert!(refused.message.contains("not implemented"), "{}", refused.message);
    }
}

#[test]
fn containers_require_a_vertical_screen() {
    for kind in ["Row", "Column", "Grid", "Overlay"] {
        let outcome = resolve_layout(&parsed(&screen("Horizontal", &nest(&[kind]))), Some((100, 100)));
        let refused = &outcome.diagnostics[0];
        assert_eq!((refused.code, refused.line), (code::FORBIDDEN_CONSTRUCT, Some(3)));
        assert!(refused.message.contains("require a Vertical"), "{}", refused.message);
    }
}

#[test]
fn a_tool_built_tree_is_held_to_the_nesting_rules() {
    let mut screen = parsed(&screen("Vertical", &nest(&["Row"])));
    let inner = screen.items[0].clone();
    match &mut screen.items[0] {
        ScreenItem::Container(row) => row.children.push(inner),
        ScreenItem::Component(_) => unreachable!(),
    }
    let outcome = resolve_layout(&screen, Some((100, 100)));
    assert!(outcome.diagnostics.iter().any(|diagnostic| diagnostic.code == code::NESTED_ROW));
}

/// ADR-029 §3: a root `Column` filling the screen gives the rectangles of the top-level list.
#[test]
#[ignore = "needs the container solver (#105)"]
fn a_root_column_gives_the_rectangles_of_the_top_level_list() {
    let leaves = [("a", "Fill", "20px"), ("b", "40px", "Fill"), ("c", "Fill", "Fill")]
        .map(|(id, width, height)| {
            LABEL
                .replace("id: leaf;", &format!("id: {id};"))
                .replace("width: 10px;", &format!("width: {width};"))
                .replace("height: 10px;", &format!("height: {height};"))
        })
        .concat();
    let rectangles = |body: &str| {
        let source = format!(
            "Screen Test {{\nlayout: Vertical {{ spacing: 7px; padding: 5px; }}\n{body}}}\n"
        );
        let outcome = resolve_layout(&parsed(&source), Some((100, 100)));
        let screen = outcome.screen.unwrap_or_else(|| panic!("{:?}", outcome.diagnostics));
        screen.nodes.into_iter().map(|node| (node.id, node.bounds)).collect::<Vec<_>>()
    };
    let wrapped =
        format!("Column {{\nid: root;\nwidth: Fill;\nheight: Fill;\nspacing: 7px;\n{leaves}}}\n");
    assert_eq!(rectangles(&wrapped), rectangles(&leaves));
}
