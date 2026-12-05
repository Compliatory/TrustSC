/// `resolve_press` searches declaration order while the renderer draws by pass (ADR-027 §4). They
/// agree on a screen where only an earlier-declared `Panel` is ever overlapped and every control is
/// reached at its corners.
fn assert_presses_agree_with_paint(screen: &'static trustsc::CompiledScreenPackage) {
    use trustsc::{CompiledNodeKind, PressTarget};

    for (index, below) in screen.nodes.iter().enumerate() {
        for above in &screen.nodes[index + 1..] {
            let (a, b) = (below.bounds, above.bounds);
            let overlap = i64::from(a.x) < i64::from(b.x) + i64::from(b.width)
                && i64::from(b.x) < i64::from(a.x) + i64::from(a.width)
                && i64::from(a.y) < i64::from(b.y) + i64::from(b.height)
                && i64::from(b.y) < i64::from(a.y) + i64::from(a.height);
            assert!(
                !overlap || matches!(below.kind, CompiledNodeKind::Panel(_)),
                "{} overlaps {}",
                above.id,
                below.id
            );
        }
    }
    for node in screen.nodes {
        if !matches!(
            node.kind,
            CompiledNodeKind::Button(_)
                | CompiledNodeKind::CriticalButton(_)
                | CompiledNodeKind::TextInput(_)
        ) {
            continue;
        }
        let bounds = node.bounds;
        let right = bounds.x + bounds.width as i32 - 1;
        let bottom = bounds.y + bounds.height as i32 - 1;
        for (x, y) in [(bounds.x, bounds.y), (right, bounds.y), (bounds.x, bottom), (right, bottom)] {
            let target = trustsc::resolve_press(screen, x, y).expect("no refusal");
            assert!(
                matches!(
                    target,
                    Some(PressTarget::Button { node_id, .. }
                        | PressTarget::Critical { node_id, .. }
                        | PressTarget::TextInput { node_id }) if node_id == node.id
                ),
                "{} is not reached at ({x}, {y})",
                node.id
            );
        }
    }

    // The keyboard reaches the same controls, in node order.
    let controls = screen.nodes.iter().filter(|node| {
        matches!(
            node.kind,
            CompiledNodeKind::Button(_)
                | CompiledNodeKind::CriticalButton(_)
                | CompiledNodeKind::TextInput(_)
        )
    });
    assert!(trustsc::InputResolver::new(screen)
        .focus_order()
        .eq(controls.map(|node| node.id)));
}
