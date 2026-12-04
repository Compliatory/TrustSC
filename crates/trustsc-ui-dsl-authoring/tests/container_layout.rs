//! Geometry of the containers of ADR-029. The scenarios are those of MduX's
//! `tests/medui/ContainerLayoutTests.cpp` at `83eab2d9e6e5626419f651c582b08140284b519b`, with the
//! same inputs and the same hand-derived rectangles.

use trustsc_ui_dsl_authoring::{
    CompiledScreenSpec, Diagnostic, LayoutOutcome, code, parse_medui_source, resolve_layout,
};

type Rect = (i32, i32, u32, u32);

/// A leaf or container written one field per line: `fields` is `;`-separated.
fn block(kind: &str, fields: &str, children: &[String]) -> String {
    let fields = fields
        .split(';')
        .map(str::trim)
        .filter(|field| !field.is_empty())
        .map(|field| format!("{field};\n"))
        .collect::<String>();
    format!("{kind} {{\n{fields}{}}}\n", children.concat())
}

fn label(id: &str, width: &str, height: &str) -> String {
    let fields = format!(
        "id: {id}; width: {width}; height: {height}; text: t(\"STR-{id}\"); color: Theme.Colors.Title"
    );
    block("Label", &fields, &[])
}

fn pinned(id: &str, position: &str) -> String {
    let fields = format!(
        "id: {id}; width: 20px; height: 20px; position: {position}; text: t(\"STR-PIN\"); color: Theme.Colors.Title"
    );
    block("Label", &fields, &[])
}

/// A 100x100 Vertical screen without padding or spacing around `body`.
fn layout(body: &[String]) -> LayoutOutcome {
    let source = format!(
        "Screen Test {{\nlayout: Vertical {{ spacing: 0px; padding: 0px; }}\n{}}}\n",
        body.concat()
    );
    let screen = parse_medui_source(&source)
        .unwrap_or_else(|diagnostics| panic!("{diagnostics:?}\n{source}"));
    resolve_layout(&screen, Some((100, 100)))
}

fn resolved(body: &[String]) -> CompiledScreenSpec {
    let outcome = layout(body);
    outcome
        .screen
        .unwrap_or_else(|| panic!("{:?}", outcome.diagnostics))
}

fn rectangles(screen: &CompiledScreenSpec) -> Vec<(&str, Rect)> {
    screen
        .nodes
        .iter()
        .map(|node| {
            let b = node.bounds;
            (node.id.as_str(), (b.x, b.y, b.width, b.height))
        })
        .collect()
}

#[track_caller]
fn refused(body: &[String], expected: &str) -> Vec<Diagnostic> {
    let outcome = layout(body);
    assert!(outcome.screen.is_none(), "{body:?}");
    assert!(
        outcome
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == expected),
        "{:?}",
        outcome.diagnostics
    );
    outcome.diagnostics
}

#[test]
fn medui_container_nested_column() {
    let inner = block(
        "Column",
        "id: inner; width: 60px; height: Fill",
        &[label("c", "Fill", "Fill")],
    );
    let screen = resolved(&[block(
        "Column",
        "id: outer; width: Fill; height: Fill; spacing: 10px",
        &[label("a", "Fill", "20px"), inner],
    )]);
    // A container without a background contributes no node.
    assert_eq!(
        rectangles(&screen),
        [("a", (0, 0, 100, 20)), ("c", (0, 30, 60, 70))]
    );
}

#[test]
fn medui_container_align() {
    for (align, x) in [("Start", 0), ("Center", 30), ("End", 60)] {
        let screen = resolved(&[block(
            "Column",
            &format!("id: col; width: Fill; height: Fill; align: {align}"),
            &[label("a", "40px", "20px")],
        )]);
        assert_eq!(rectangles(&screen), [("a", (x, 0, 40, 20))], "{align}");
    }
}

#[test]
fn medui_container_distribute() {
    let cases = [
        ("Start", 0, 20),
        ("Center", 30, 50),
        ("End", 60, 80),
        ("SpaceBetween", 0, 80),
    ];
    for (distribute, first, second) in cases {
        let screen = resolved(&[block(
            "Column",
            &format!("id: col; width: Fill; height: Fill; distribute: {distribute}"),
            &[label("a", "Fill", "20px"), label("b", "Fill", "20px")],
        )]);
        assert_eq!(
            rectangles(&screen),
            [("a", (0, first, 100, 20)), ("b", (0, second, 100, 20))],
            "{distribute}"
        );
    }
}

#[test]
fn medui_container_grid() {
    let screen = resolved(&[block(
        "Grid",
        "id: tiles; width: Fill; height: Fill; columns: 2; spacing: 10px",
        &["a", "b", "c"].map(|id| label(id, "Fill", "Fill")),
    )]);
    assert_eq!(
        rectangles(&screen),
        [
            ("a", (0, 0, 45, 45)),
            ("b", (55, 0, 45, 45)),
            ("c", (0, 55, 45, 45))
        ]
    );
}

#[test]
fn medui_container_overlay() {
    let screen = resolved(&[block(
        "Overlay",
        "id: dialog; width: Fill; height: Fill; background: Theme.Colors.Title; align: End; valign: Bottom",
        &[
            label("back", "Fill", "Fill"),
            label("front", "40px", "20px"),
        ],
    )]);
    assert_eq!(
        rectangles(&screen),
        [
            ("dialog-background", (0, 0, 100, 100)),
            ("back", (0, 0, 100, 100)),
            ("front", (60, 80, 40, 20)),
        ]
    );
}

#[test]
fn medui_container_overlap() {
    let children = [label("a", "Fill", "50px"), pinned("pinned", "5px, 5px")];
    refused(
        &[block(
            "Column",
            "id: col; width: Fill; height: Fill",
            &children,
        )],
        code::LAYOUT_OVERFLOW,
    );
    resolved(&[block(
        "Overlay",
        "id: ov; width: Fill; height: Fill",
        &children,
    )]);
}

#[test]
fn overlap_inside_one_overlay_branch_is_still_refused() {
    let branch = block(
        "Column",
        "id: col; width: Fill; height: Fill",
        &[label("a", "Fill", "50px"), pinned("pinned", "5px, 5px")],
    );
    refused(
        &[block(
            "Overlay",
            "id: ov; width: Fill; height: Fill",
            &[branch],
        )],
        code::LAYOUT_OVERFLOW,
    );
}

#[test]
fn medui_container_overflow() {
    for body in [
        block(
            "Column",
            "id: col; width: Fill; height: Fill",
            &[label("a", "Fill", "60px"), label("b", "Fill", "60px")],
        ),
        block(
            "Grid",
            "id: g; width: Fill; height: Fill; columns: 200",
            &[label("a", "Fill", "Fill")],
        ),
        block(
            "Overlay",
            "id: ov; width: Fill; height: Fill",
            &[label("a", "120px", "10px")],
        ),
        // The row count is rounded up without adding `columns` to the child count.
        block(
            "Grid",
            "id: g; width: Fill; height: Fill; columns: 9223372036854775807",
            &[label("a", "Fill", "Fill"), label("b", "Fill", "Fill")],
        ),
        block(
            "Column",
            "id: col; width: Fill; height: Fill; spacing: 101px",
            &[label("a", "Fill", "Fill"), label("b", "Fill", "Fill")],
        ),
        block(
            "Column",
            "id: col; width: Fill; height: 10px",
            &[label("a", "Fill", "10px"), label("b", "Fill", "Fill")],
        ),
        block(
            "Row",
            "id: row; height: 10px",
            &[label("a", "60px", "10px"), label("b", "60px", "10px")],
        ),
        block(
            "Column",
            "id: col; width: Fill; height: Fill",
            &[pinned("p", "90px, 0px")],
        ),
    ] {
        refused(&[body], code::LAYOUT_OVERFLOW);
    }
}

#[test]
fn a_top_level_container_larger_than_the_surface_is_refused() {
    refused(
        &[block("Column", "id: col; width: 101px; height: Fill", &[])],
        code::SURFACE_EXCEEDED,
    );
    refused(
        &[block("Column", "id: col; width: Fill; height: 101px", &[])],
        code::SURFACE_EXCEEDED,
    );
}

#[test]
fn medui_container_deterministic() {
    let grid = block(
        "Grid",
        "id: g; width: Fill; height: 30px; columns: 3; spacing: 1px",
        &["a", "b", "c"].map(|id| label(id, "Fill", "Fill")),
    );
    let column = block(
        "Column",
        "id: col; width: 70px; height: 60px; spacing: 3px; distribute: Center",
        &[grid],
    );
    let body = [block(
        "Overlay",
        "id: ov; width: Fill; height: Fill; background: Theme.Colors.Title; align: Center; valign: Center",
        &[column],
    )];
    let screen = resolved(&body);
    assert_eq!(screen, resolved(&body));
    assert_eq!(
        rectangles(&screen),
        [
            ("ov-background", (0, 0, 100, 100)),
            ("a", (15, 35, 22, 30)),
            ("b", (38, 35, 22, 30)),
            ("c", (61, 35, 22, 30)),
        ]
    );
}

#[test]
fn odd_free_space_is_truncated_towards_the_start() {
    let screen = resolved(&[block(
        "Column",
        "id: col; width: Fill; height: Fill; align: Center; distribute: Center",
        &[label("a", "41px", "21px")],
    )]);
    assert_eq!(rectangles(&screen), [("a", (29, 39, 41, 21))]);
}

#[test]
fn space_between_leaves_the_remainder_at_the_end() {
    // 100 - 3 * 11 = 67 free, 33 after each of the first two: one pixel stays unused.
    let screen = resolved(&[block(
        "Column",
        "id: col; width: Fill; height: Fill; distribute: SpaceBetween",
        &["a", "b", "c"].map(|id| label(id, "Fill", "11px")),
    )]);
    assert_eq!(
        rectangles(&screen),
        [
            ("a", (0, 0, 100, 11)),
            ("b", (0, 44, 100, 11)),
            ("c", (0, 88, 100, 11))
        ]
    );
}

#[test]
fn a_grid_that_does_not_divide_leaves_the_remainder_unused() {
    let screen = resolved(&[block(
        "Grid",
        "id: g; width: Fill; height: Fill; columns: 3; align: End",
        &[
            label("a", "Fill", "Fill"),
            label("b", "10px", "10px"),
            label("c", "Fill", "Fill"),
        ],
    )]);
    assert_eq!(
        rectangles(&screen),
        [
            ("a", (0, 0, 33, 100)),
            ("b", (56, 0, 10, 10)),
            ("c", (66, 0, 33, 100))
        ]
    );
}

#[test]
fn only_top_level_row_backgrounds_are_listed_first() {
    let background = "background: Theme.Colors.Neutral";
    let row = |id: &str, height: u32| {
        block(
            "Row",
            &format!("id: {id}; height: {height}px; {background}"),
            &[label(&format!("{id}-child"), "10px", "10px")],
        )
    };
    let screen = resolved(&[
        pinned("early", "0px, 60px"),
        block(
            "Column",
            &format!("id: col; width: Fill; height: 50px; {background}"),
            &[label("a", "Fill", "10px"), row("nested", 10)],
        ),
        row("top", 50),
    ]);
    let ids = rectangles(&screen)
        .iter()
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            "top-background",
            "early",
            "col-background",
            "a",
            "nested-background",
            "nested-child",
            "top-child"
        ]
    );
}

#[test]
fn a_later_background_over_an_earlier_node_is_refused() {
    // The node is positioned before the column whose background would be painted over it.
    let diagnostics = refused(
        &[
            pinned("early", "0px, 0px"),
            block(
                "Column",
                "id: col; width: Fill; height: Fill; background: Theme.Colors.Neutral",
                &[],
            ),
        ],
        code::LAYOUT_OVERFLOW,
    );
    assert!(
        diagnostics[0]
            .message
            .contains("painted over component early"),
        "{diagnostics:?}"
    );
}

#[test]
fn annotated_containers_are_still_refused() {
    let annotated = format!(
        "@safety_critical(cv_check: [Bounds])\n{}",
        block(
            "Column",
            "id: bar; width: 60px; height: 30px; requirement: \"REQ-1\"; background: Theme.Colors.Title",
            &[],
        )
    );
    for body in [
        annotated.clone(),
        block("Overlay", "id: ov; width: Fill; height: Fill", &[annotated]),
    ] {
        let diagnostics = refused(&[body], code::FORBIDDEN_CONSTRUCT);
        assert!(
            diagnostics[0].message.contains("not implemented"),
            "{diagnostics:?}"
        );
    }
}

/// `generated/screen/container-layout/package.json` of MduX at
/// `83eab2d9e6e5626419f651c582b08140284b519b`: every node's id and bounds, in order.
#[test]
fn the_reference_fixture_gives_the_reference_rectangles() {
    let screen = parse_medui_source(include_str!("fixtures/ContainerLayout.medui")).unwrap();
    let outcome = resolve_layout(&screen, Some((528, 400)));
    let screen = outcome
        .screen
        .unwrap_or_else(|| panic!("{:?}", outcome.diagnostics));
    assert_eq!(
        rectangles(&screen),
        [
            ("panel-background", (8, 8, 512, 384)),
            ("tiles-background", (8, 8, 512, 168)),
            ("tile-a", (14, 8, 240, 72)),
            ("tile-b", (274, 8, 240, 72)),
            ("tile-c", (14, 96, 240, 72)),
            ("badge-background", (114, 184, 300, 100)),
            ("badge-back", (174, 212, 240, 72)),
            ("badge-mark", (130, 190, 240, 72)),
        ]
    );
}
