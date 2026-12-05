//! Safety annotations on containers (ADR-029 §6) and the rule that a node with a golden reference
//! and a `CriticalButton` are not covered (§8, `TRUSTSC-X008`). `medui_container_golden` is the scenario of MduX's
//! `tests/medui/ContainerLayoutTests.cpp` at `83eab2d9e6e5626419f651c582b08140284b519b`.

use trustsc_ui_dsl_authoring::{
    CompiledScreenSpec, ContainerKind, Diagnostic, ScreenDefinition, ScreenItem, code, local_code,
    parse_medui_source, resolve_layout, serialize_screen, validate_safety,
};

const SAFE: &str = "@safety_critical(cv_check: [Bounds])";

fn block(kind: &str, fields: &str, children: &[String]) -> String {
    let fields = fields
        .split(';')
        .map(str::trim)
        .filter(|field| !field.is_empty())
        .map(|field| format!("{field};\n"))
        .collect::<String>();
    format!("{kind} {{\n{fields}{}}}\n", children.concat())
}

fn label(id: &str, extra: &str) -> String {
    let fields = format!(
        "id: {id}; width: 20px; height: 20px; {extra}; text: t(\"STR-A\"); color: Theme.Colors.Title"
    );
    block("Label", &fields, &[])
}

fn halt(extra: &str) -> String {
    let fields = format!(
        "id: halt; requirement: \"REQ-2\"; width: 20px; height: 20px; {extra}; label: t(\"STR-A\"); color: Theme.Colors.Fault; on_press: TriggerHalt"
    );
    block("CriticalButton", &fields, &[])
}

fn image(extra: &str) -> String {
    let fields = format!("id: veil; width: 20px; height: 20px; {extra}; source: img(\"LOGO\")");
    block("Image", &fields, &[])
}

fn annotated(item: String) -> String {
    format!("{SAFE}\n{item}")
}

fn stack(children: &[String]) -> String {
    block("Overlay", "id: ov; width: Fill; height: Fill", children)
}

fn source(body: &[String]) -> String {
    format!(
        "Screen Test {{\nlayout: Vertical {{ spacing: 0px; padding: 0px; }}\n{}}}\n",
        body.concat()
    )
}

fn parsed(body: &[String]) -> ScreenDefinition {
    parse_medui_source(&source(body)).unwrap_or_else(|d| panic!("{d:?}\n{}", source(body)))
}

fn compiled(body: &[String]) -> CompiledScreenSpec {
    let screen = parsed(body);
    assert_eq!(validate_safety(&screen), []);
    let outcome = resolve_layout(&screen, Some((100, 100)));
    outcome.screen.unwrap_or_else(|| panic!("{:?}", outcome.diagnostics))
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<&str> {
    diagnostics.iter().map(|d| d.code).collect()
}

#[track_caller]
fn covered(body: &[String]) -> Vec<Diagnostic> {
    let outcome = resolve_layout(&parsed(body), Some((100, 100)));
    assert!(outcome.screen.is_none(), "{}", source(body));
    assert!(
        codes(&outcome.diagnostics).iter().all(|c| *c == local_code::VERIFIED_NODE_COVERED),
        "{:?}",
        outcome.diagnostics
    );
    outcome.diagnostics
}

fn bar(fields: &str, children: &[String]) -> String {
    let fields = format!("id: bar; width: 60px; height: 30px; {fields}");
    block("Column", &fields, children)
}

const FIELDS: &str = "requirement: \"REQ-1\"; background: Theme.Colors.Title";

#[test]
fn medui_container_golden() {
    let screen = compiled(&[annotated(bar(FIELDS, &[label("a", "")]))]);
    let [golden] = screen.golden_references.as_slice() else {
        panic!("{:?}", screen.golden_references);
    };
    assert_eq!(golden.node_id, "bar-background");
    assert_eq!(
        (golden.bounds.x, golden.bounds.y, golden.bounds.width, golden.bounds.height),
        (0, 0, 60, 30)
    );
    assert_eq!((golden.text_key.as_deref(), golden.color_token.as_deref()), (None, None));

    let hashed = bar(FIELDS, &[]);
    let hashed = format!("@safety_critical(cv_check: [Bounds, ColorHash])\n{hashed}");
    assert_eq!(codes(&validate_safety(&parsed(&[hashed]))), [code::UNKNOWN_CV_CHECK]);

    let bare = parsed(&[annotated(bar("requirement: \"REQ-1\"", &[]))]);
    assert_eq!(codes(&validate_safety(&bare)), [code::MISSING_FIELD]);
    // Layout alone must not drop the annotation either.
    let outcome = resolve_layout(&bare, Some((100, 100)));
    assert!(outcome.screen.is_none());
    assert_eq!(codes(&outcome.diagnostics), [code::MISSING_FIELD]);
}

#[test]
fn every_annotated_container_needs_a_requirement_at_any_depth() {
    for (kind, extra) in [("Column", ""), ("Grid", "columns: 1;"), ("Overlay", "")] {
        let fields = format!(
            "id: c; width: Fill; height: Fill; {extra} background: Theme.Colors.Title"
        );
        let mut screen = parsed(&[stack(&[annotated(block(kind, &fields, &[]))])]);
        let expected = [code::SAFETY_CRITICAL_WITHOUT_REQUIREMENT];
        assert_eq!(codes(&validate_safety(&screen)), expected, "{kind}");
        // The parser refuses a blank string; a tool-built AST is held to the same rule.
        let ScreenItem::Container(outer) = &mut screen.items[0] else {
            panic!("an Overlay");
        };
        let ScreenItem::Container(inner) = &mut outer.children[0] else {
            panic!("a container");
        };
        match &mut inner.kind {
            ContainerKind::Column { requirement_id, .. }
            | ContainerKind::Grid { requirement_id, .. }
            | ContainerKind::Overlay { requirement_id, .. } => *requirement_id = Some(" ".into()),
            ContainerKind::Row { .. } => panic!("not a Row"),
        }
        assert_eq!(codes(&validate_safety(&screen)), expected, "{kind}");
    }
    // Without the annotation, nothing is demanded.
    assert_eq!(validate_safety(&parsed(&[bar("", &[])])), []);
}

#[test]
fn a_cover_over_a_verified_node_is_x008() {
    let safe = annotated(block(
        "Button",
        "id: safe; requirement: \"REQ-3\"; width: 20px; height: 20px; label: t(\"STR-A\"); color: Theme.Colors.Title; source: \"SAFE\"",
        &[],
    ));
    let pinned = label("pin", "position: 0px, 0px");
    let plain = label("plain", "");
    // A later Overlay branch over an annotated or a positioned node, even partially.
    covered(&[stack(&[safe.clone(), plain.clone()])]);
    covered(&[stack(&[pinned.clone(), plain.clone()])]);
    let diagnostics = covered(&[stack(&[safe.clone(), label("edge", "position: 19px, 19px")])]);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.contains("edge is painted over component safe"));
    assert!(diagnostics[0].line.is_some());
    // A background is a cover too.
    covered(&[stack(&[
        safe.clone(),
        block("Column", "id: veil; width: Fill; height: Fill; background: Theme.Colors.Title", &[]),
    ])]);
    // Nested inside the branches.
    covered(&[stack(&[
        block("Column", "id: low; width: Fill; height: Fill", &[safe.clone()]),
        block("Column", "id: high; width: Fill; height: Fill", &[plain.clone()]),
    ])]);
    // Adjacency and content underneath are legal.
    compiled(&[stack(&[safe.clone(), label("beside", "position: 20px, 0px")])]);
    compiled(&[stack(&[plain.clone(), safe])]);
    compiled(&[stack(&[plain, pinned])]);
}

#[test]
fn an_annotated_background_is_covered_by_its_own_content_only() {
    let inner = block(
        "Column",
        "id: inner; width: Fill; height: Fill; background: Theme.Colors.Neutral",
        &[label("deep", "")],
    );
    compiled(&[annotated(bar(FIELDS, &[stack(&[inner, label("top", "")])]))]);
    // A positioned child is its own content.
    compiled(&[annotated(bar(FIELDS, &[label("pin", "position: 1px, 1px")]))]);

    // A node outside the container, positioned over its background.
    covered(&[
        annotated(bar(FIELDS, &[])),
        label("outside", "position: 50px, 20px"),
    ]);
    // A sibling branch of an Overlay, empty container or not.
    covered(&[stack(&[annotated(bar(FIELDS, &[label("a", "")])), label("badge", "")])]);
    // An annotated container nested in another protects itself against the outer one's content.
    let nested = annotated(block(
        "Column",
        "id: nested; width: 40px; height: 20px; requirement: \"REQ-3\"; background: Theme.Colors.Title",
        &[],
    ));
    // Inside a Column such a cover is already an ordinary overlap; an Overlay makes it one.
    let diagnostics = covered(&[annotated(bar(FIELDS, &[stack(&[nested, label("over", "")])]))]);
    assert!(
        diagnostics.iter().all(|d| d.message.contains("nested-background")),
        "{diagnostics:?}"
    );
}

#[test]
fn no_later_node_covers_a_critical_button() {
    let full = "id: veil; width: Fill; height: Fill; background: Theme.Colors.Title";
    // Neither annotated nor positioned: the screen of #196, covered completely.
    let diagnostics = covered(&[stack(&[halt(""), image("")])]);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].message, "component veil is painted over CriticalButton halt");
    assert!(diagnostics[0].line.is_some());
    // Partially, down to one pixel.
    covered(&[stack(&[halt(""), image("position: 19px, 19px")])]);
    // By content of any kind, another critical button included, and by a background.
    covered(&[stack(&[halt(""), label("text", "")])]);
    covered(&[stack(&[halt(""), halt("").replace("id: halt", "id: other")])]);
    covered(&[stack(&[halt(""), block("Column", full, &[])])]);
    // From containers nested at other depths, and with the button itself nested.
    covered(&[stack(&[
        block("Column", "id: low; width: Fill; height: Fill", &[halt("")]),
        block("Column", "id: high; width: Fill; height: Fill", &[image("")]),
    ])]);
    covered(&[stack(&[
        block("Row", "id: low; height: 30px", &[halt("")]),
        image(""),
    ])]);
    covered(&[stack(&[
        block("Grid", "id: low; width: Fill; height: Fill; columns: 2", &[halt("")]),
        block("Column", "id: high; width: Fill; height: Fill", &[stack(&[image("")])
            .replace("id: ov", "id: deeper")]),
    ])]);
    // The annotated background exempts its own content, not what covers a button inside it.
    covered(&[annotated(bar(FIELDS, &[stack(&[halt(""), image("")])]))]);
    // An annotated button is refused as before, once.
    assert_eq!(covered(&[stack(&[annotated(halt("")), image("")])]).len(), 1);
    // A positioned node over a button, outside any Overlay, is already an overlap.
    for body in [
        vec![halt(""), image("position: 10px, 10px")],
        vec![image("position: 10px, 10px"), halt("")],
    ] {
        let outcome = resolve_layout(&parsed(&body), Some((100, 100)));
        assert!(outcome.screen.is_none());
        assert_eq!(codes(&outcome.diagnostics), [code::LAYOUT_OVERFLOW]);
    }
    // Legal: abutting, content under the button, and the button over its panels.
    compiled(&[stack(&[halt(""), image("position: 20px, 0px")])]);
    compiled(&[stack(&[halt(""), image("position: 0px, 20px")])]);
    compiled(&[stack(&[image(""), halt("")])]);
    compiled(&[stack(&[block("Column", full, &[]), halt("")])]);
    compiled(&[annotated(bar(FIELDS, &[halt("")]))]);
    // A top-level Row's background is listed first, so it lies under a button declared before it.
    let row = block("Row", "id: row; height: 30px; background: Theme.Colors.Title", &[])
        .replace("}\n", &format!("{}}}\n", label("in-row", "")));
    let screen = compiled(&[halt("position: 30px, 0px"), row]);
    assert_eq!(screen.nodes[0].id, "row-background");
}

#[test]
fn an_annotation_is_never_dropped() {
    let at_screen_end = source(&[label("a", ""), SAFE.to_string() + "\n"]);
    let at_container_end = source(&[bar("", &[label("a", ""), format!("{SAFE}\n")])]);
    let before_a_field = source(&[block("Column", "id: c", &[])
        .replace("id: c;\n", &format!("id: c;\n{SAFE}\nwidth: 1px;\nheight: 1px;\n"))]);
    for text in [at_screen_end, at_container_end, before_a_field] {
        let diagnostics = parse_medui_source(&text).expect_err(&text);
        assert_eq!(codes(&diagnostics), [code::UNEXPECTED_TOKEN], "{text}");
    }

    // Two annotations on one component ask for both checks.
    let twice = format!(
        "{SAFE}\n@safety_critical(cv_check: [ColorHash, Bounds])\n{}",
        label("a", "")
    );
    for body in [twice.clone(), bar("", &[twice])] {
        let screen = parsed(&[body]);
        let node = match &screen.items[0] {
            ScreenItem::Component(node) => node,
            ScreenItem::Container(container) => container.children[0].component().unwrap(),
        };
        assert_eq!(node.safety_critical.as_ref().unwrap().cv_checks.len(), 2);
        assert_eq!(parse_medui_source(&serialize_screen(&screen)).unwrap(), screen);
    }
}

#[test]
fn a_component_that_takes_no_requirement_cannot_be_annotated() {
    let sized = "id: x; width: 20px; height: 20px";
    for (kind, fields) in [
        ("Label", "text: t(\"STR-A\"); color: Theme.Colors.Title"),
        ("Clock", "format: DateTimeSeconds"),
        ("Image", "source: img(\"LOGO\")"),
        ("SignalTrace", "stream_source: \"S\"; color: Theme.Colors.Title"),
        ("VulkanViewport", "stream_source: \"V\""),
    ] {
        let item = block(kind, &format!("{sized}; {fields}"), &[]);
        assert_eq!(validate_safety(&parsed(std::slice::from_ref(&item))), [], "{kind}");
        // Nested too, and reported at the annotation.
        for body in [annotated(item.clone()), stack(&[annotated(item)])] {
            let diagnostics = validate_safety(&parsed(&[body]));
            assert_eq!(codes(&diagnostics), [code::SAFETY_CRITICAL_WITHOUT_REQUIREMENT], "{kind}");
            assert!(diagnostics[0].message.contains("takes no requirement"), "{kind}");
            assert_eq!(diagnostics[0].column, Some(1), "{kind}");
        }
    }
}
