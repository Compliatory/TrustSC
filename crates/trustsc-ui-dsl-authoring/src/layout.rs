//! The layout phase: absolute geometry from the screen and a surface, plus the checks that only
//! geometry can decide. Every violation is collected.

use trustsc_ui::{CvCheckKind, LayoutKind};

use crate::{
    CompiledNodeSpec, CompiledScreenSpec, ContainerDefinition, ContainerKind, Diagnostic,
    Dimension, GoldenReferenceSpec, MAX_CONTAINER_DEPTH, NodeDefinition, NodeKind, RectSpec, ScreenDefinition, ScreenItem, SourceSpans, Span, anchored,
    code, diagnostic::coded_at, local_code, sort_diagnostics,
};
use trustsc_core::{TrustScResult, ValidationError};

/// What [`resolve_layout`] found.
#[derive(Clone, Debug)]
pub struct LayoutOutcome {
    /// The resolved screen; `None` without a surface or when any diagnostic was reported.
    pub screen: Option<CompiledScreenSpec>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Resolves geometry on the screen's declared `surface:`, or on `surface` when it declares none.
/// With neither, only the checks that do not depend on a surface are made; no default is invented.
pub fn resolve_layout(screen: &ScreenDefinition, surface: Option<(u32, u32)>) -> LayoutOutcome {
    let Some(surface) = screen.declared_surface.or(surface) else {
        return LayoutOutcome {
            screen: None,
            diagnostics: sort_diagnostics(surface_independent_checks(screen)),
        };
    };
    if surface.0 == 0 || surface.1 == 0 {
        let error = coded_at(
            screen.spans.value("surface"),
            local_code::SURFACE_CONFIGURATION,
            "surface dimensions must be greater than zero",
        );
        return LayoutOutcome {
            screen: None,
            diagnostics: vec![Diagnostic::from_validation_error(&error)],
        };
    }
    let placement = place(screen, surface);
    let diagnostics = sort_diagnostics(placement.errors);
    LayoutOutcome {
        screen: diagnostics
            .is_empty()
            .then(|| compiled(screen, surface, &placement.nodes)),
        diagnostics,
    }
}

/// A node with its resolved rectangle, still carrying its source positions.
pub(crate) struct PlacedNode {
    pub(crate) node: NodeDefinition,
    pub(crate) bounds: RectSpec,
    /// Whether the rectangle stayed inside the padded surface; content is only measured if so.
    pub(crate) contained: bool,
}

pub(crate) struct Placement {
    pub(crate) nodes: Vec<PlacedNode>,
    pub(crate) errors: Vec<Diagnostic>,
}

impl Placement {
    pub(crate) fn report(&mut self, error: ValidationError) {
        self.errors.push(Diagnostic::from_validation_error(&error));
    }

    fn add(&mut self, node: NodeDefinition, bounds: RectSpec, padding: i32, surface: (u32, u32)) {
        let right = surface.0 as i32 - padding;
        let bottom = surface.1 as i32 - padding;
        let contained = bounds.x >= padding
            && bounds.y >= padding
            && bounds.x + bounds.width as i32 <= right
            && bounds.y + bounds.height as i32 <= bottom;
        if !contained {
            let (span, code, message) = if node.position.is_some() {
                (
                    node.spans.key("position"),
                    code::LAYOUT_OVERFLOW,
                    format!("positioned component {} escapes the padded surface", node.id),
                )
            } else if bounds.x < padding || bounds.y < padding {
                (
                    node.spans.keyword,
                    code::SURFACE_EXCEEDED,
                    format!("component {} resolved outside the padded surface", node.id),
                )
            } else {
                let dimension = if bounds.x + bounds.width as i32 > right {
                    "width"
                } else {
                    "height"
                };
                (
                    node.spans.value(dimension),
                    code::SURFACE_EXCEEDED,
                    format!("component {} exceeds the available surface", node.id),
                )
            };
            self.report(coded_at(span, code, message));
        }
        self.nodes.push(PlacedNode {
            node,
            bounds,
            contained,
        });
    }

    /// A positioned node's rectangle, or `None` after reporting `Fill` dimensions.
    fn positioned_bounds(&mut self, node: &NodeDefinition, x: u32, y: u32) -> Option<RectSpec> {
        match (fixed_dimension(node, node.width), fixed_dimension(node, node.height)) {
            (Ok(width), Ok(height)) => Some(RectSpec {
                x: x as i32,
                y: y as i32,
                width,
                height,
            }),
            (Err(error), _) | (_, Err(error)) => {
                self.report(error);
                None
            }
        }
    }
}

pub(crate) fn place(screen: &ScreenDefinition, surface: (u32, u32)) -> Placement {
    let mut placement = Placement {
        nodes: Vec::new(),
        errors: Vec::new(),
    };
    let layout = &screen.layout;
    let padding = i32::from(layout.padding);
    let spacing = i32::from(layout.spacing);
    let layout_span = screen.spans.value("layout");
    let doubled = u32::from(layout.padding) * 2;
    let (Some(content_width), Some(content_height)) =
        (surface.0.checked_sub(doubled), surface.1.checked_sub(doubled))
    else {
        return abandoned(
            screen,
            coded_at(
                layout_span,
                code::SURFACE_EXCEEDED,
                "layout padding exceeds the surface",
            ),
        );
    };

    if let Some(error) = container_refusal(screen) {
        return abandoned(screen, error);
    }

    // Axis resolution over top-level FLOW items only: positioned nodes are out of flow
    // (ADR-014) — Fill siblings distribute space as if they did not exist. A Row (the only
    // container `container_refusal` lets through) contributes
    // its own height and spans the content width; a leaf component its declared dimensions.
    let is_flow = |item: &&ScreenItem| match item {
        ScreenItem::Component(node) => node.position.is_none(),
        ScreenItem::Container(_) => true,
    };
    let widths = resolve_axis_sizes(
        screen.items.iter().filter(is_flow).map(|item| match item {
            ScreenItem::Component(node) => node.width,
            ScreenItem::Container(_) => Dimension::Fill,
        }),
        if layout.kind == LayoutKind::Horizontal {
            content_width
        } else {
            0
        },
        usize::from(layout.spacing),
    );
    let heights = resolve_axis_sizes(
        screen.items.iter().filter(is_flow).map(|item| match item {
            ScreenItem::Component(node) => node.height,
            ScreenItem::Container(row) => row.height,
        }),
        if layout.kind == LayoutKind::Vertical {
            content_height
        } else {
            0
        },
        usize::from(layout.spacing),
    );
    let (widths, heights) = match (anchored(widths, layout_span), anchored(heights, layout_span)) {
        (Ok(widths), Ok(heights)) => (widths, heights),
        (Err(error), _) | (_, Err(error)) => return abandoned(screen, error),
    };

    let mut cursor_x = padding;
    let mut cursor_y = padding;
    let mut flow_index = 0usize;
    for item in &screen.items {
        match item {
            ScreenItem::Component(node) => {
                if let Some((x, y)) = node.position {
                    // Positioned top-level node: out of flow, contained by the padded content box.
                    if let Some(bounds) = placement.positioned_bounds(node, x, y) {
                        placement.add(node.clone(), bounds, padding, surface);
                    }
                    continue;
                }
                let width = match node.width {
                    Dimension::Fill if layout.kind == LayoutKind::Vertical => content_width,
                    Dimension::Fill => widths[flow_index],
                    Dimension::Px(value) => value,
                };
                let height = match node.height {
                    Dimension::Fill if layout.kind == LayoutKind::Horizontal => content_height,
                    Dimension::Fill => heights[flow_index],
                    Dimension::Px(value) => value,
                };
                let bounds = RectSpec {
                    x: cursor_x,
                    y: cursor_y,
                    width,
                    height,
                };
                placement.add(node.clone(), bounds, padding, surface);
                match layout.kind {
                    LayoutKind::Vertical => cursor_y += height as i32 + spacing,
                    LayoutKind::Horizontal => cursor_x += width as i32 + spacing,
                }
                flow_index += 1;
            }
            ScreenItem::Container(row) => {
                let row_spacing = row_spacing(row);
                let row_height = match row.height {
                    Dimension::Fill => heights[flow_index],
                    Dimension::Px(value) => value,
                };
                let row_bounds = RectSpec {
                    x: padding,
                    y: cursor_y,
                    width: content_width,
                    height: row_height,
                };
                // Row background: a synthetic Panel underlay spanning the whole row, pushed
                // before the row's children (ADR-014). Panels are overlap-exempt.
                if let Some(color_token) = &row.background {
                    placement.nodes.push(PlacedNode {
                        node: NodeDefinition {
                            id: format!("{}-background", row.id),
                            width: Dimension::Px(content_width),
                            height: Dimension::Px(row_height),
                            position: None,
                            kind: NodeKind::Panel {
                                color_token: color_token.clone(),
                            },
                            safety_critical: None,
                            spans: SourceSpans::default(),
                        },
                        bounds: row_bounds,
                        contained: true,
                    });
                }

                // Horizontal resolution of the row's FLOW children across the content width;
                // positioned children are out of flow.
                let child_widths = resolve_axis_sizes(
                    leaves(row)
                        .filter(|child| child.position.is_none())
                        .map(|child| child.width),
                    content_width,
                    usize::from(row_spacing),
                );
                match anchored(child_widths, row.spans.keyword) {
                    Err(error) => placement.report(error),
                    Ok(child_widths) => {
                        let mut child_x = padding;
                        let mut child_flow_index = 0usize;
                        for child in leaves(row) {
                            if let Some((x, y)) = child.position {
                                // Positioned row child: must lie entirely inside its Row.
                                let Some(bounds) = placement.positioned_bounds(child, x, y) else {
                                    continue;
                                };
                                if rect_contains(row_bounds, bounds) {
                                    placement.add(child.clone(), bounds, padding, surface);
                                } else {
                                    placement.report(coded_at(child.spans.key("position"), code::LAYOUT_OVERFLOW, format!(
                                        "component {} (position {},{}, size {}x{}) escapes its Row {} (bounds {},{} {}x{})",
                                        child.id, bounds.x, bounds.y, bounds.width, bounds.height,
                                        row.id, row_bounds.x, row_bounds.y, row_bounds.width,
                                        row_bounds.height
                                    )));
                                }
                                continue;
                            }
                            let width = child_widths[child_flow_index];
                            let height = match child.height {
                                Dimension::Fill => row_height,
                                Dimension::Px(value) => value,
                            };
                            let bounds = RectSpec {
                                x: child_x,
                                y: cursor_y,
                                width,
                                height,
                            };
                            if height > row_height {
                                placement.report(taller_than_row(child, &row.id));
                            } else {
                                placement.add(child.clone(), bounds, padding, surface);
                            }
                            child_x += width as i32 + i32::from(row_spacing);
                            child_flow_index += 1;
                        }
                    }
                }
                cursor_y += row_height as i32 + spacing;
                flow_index += 1;
            }
        }
    }

    validate_unique_node_ids(screen, &mut placement);
    validate_no_overlap(&mut placement);
    // The renderer draws every Panel first, and a press is resolved in reverse declaration order
    // (ADR-027 §4): list the underlays first, so that one never covers, for a press, a control
    // declared before its row and drawn over it. The sort is stable.
    placement
        .nodes
        .sort_by_key(|placed| !matches!(placed.node.kind, NodeKind::Panel { .. }));
    placement
}

/// A placement that cannot go on: `cause`, plus everything that needs no placement.
fn abandoned(screen: &ScreenDefinition, cause: ValidationError) -> Placement {
    let mut placement = Placement {
        nodes: Vec::new(),
        errors: surface_independent_checks(screen),
    };
    let cause = Diagnostic::from_validation_error(&cause);
    if !placement.errors.contains(&cause) {
        placement.errors.push(cause);
    }
    placement
}

pub(crate) fn compiled(
    screen: &ScreenDefinition,
    surface: (u32, u32),
    placed: &[PlacedNode],
) -> CompiledScreenSpec {
    CompiledScreenSpec {
        id: screen.id.clone(),
        layout: screen.layout.clone(),
        surface,
        nodes: placed
            .iter()
            .map(|placed| CompiledNodeSpec {
                id: placed.node.id.clone(),
                bounds: placed.bounds,
                kind: placed.node.kind.clone(),
            })
            .collect(),
        golden_references: placed.iter().filter_map(golden_reference).collect(),
        approved_text_packages: Vec::new(),
        approved_font_packages: Vec::new(),
        approved_image_packages: Vec::new(),
    }
}

/// ADR-014 rule 4: a positioned node's declared placement is golden evidence — it gets an
/// automatic Bounds reference even without `@safety_critical`. When both apply, ONE merged entry
/// is emitted (deduplicated cv_check union), never two per node id.
fn golden_reference(placed: &PlacedNode) -> Option<GoldenReferenceSpec> {
    let node = &placed.node;
    let is_positioned = node.position.is_some();
    if !is_positioned && node.safety_critical.is_none() {
        return None;
    }
    let mut cv_checks = node
        .safety_critical
        .as_ref()
        .map(|safety| safety.cv_checks.clone())
        .unwrap_or_default();
    if is_positioned && !cv_checks.contains(&CvCheckKind::Bounds) {
        cv_checks.insert(0, CvCheckKind::Bounds);
    }
    let (text_key, color_token) = match &node.kind {
        NodeKind::CriticalButton {
            label_text_key,
            color_token,
            ..
        }
        | NodeKind::Button {
            label_text_key,
            color_token,
            ..
        } => (Some(label_text_key.clone()), Some(color_token.clone())),
        NodeKind::Label {
            text_key,
            color_token,
        } => (Some(text_key.clone()), Some(color_token.clone())),
        // Dynamic content: the golden reference pins bounds (and color for the numeric
        // display and text input); the rendered text varies at runtime by design.
        NodeKind::NumericDisplay { color_token, .. } | NodeKind::TextInput { color_token, .. } => {
            (None, Some(color_token.clone()))
        }
        NodeKind::StatusIndicator { .. }
        | NodeKind::Clock { .. }
        | NodeKind::VulkanViewport { .. }
        | NodeKind::SignalTrace { .. }
        | NodeKind::Panel { .. }
        | NodeKind::Image { .. } => (None, None),
    };
    Some(GoldenReferenceSpec {
        node_id: node.id.clone(),
        bounds: placed.bounds,
        text_key,
        color_token,
        cv_checks,
    })
}

/// What can be decided from the source alone, when there is no surface to lay out on.
fn surface_independent_checks(screen: &ScreenDefinition) -> Vec<Diagnostic> {
    let mut placement = Placement {
        nodes: Vec::new(),
        errors: Vec::new(),
    };
    let positioned = |placement: &mut Placement, node: &NodeDefinition| {
        if let Some((x, y)) = node.position {
            if let Some(bounds) = placement.positioned_bounds(node, x, y) {
                placement.nodes.push(PlacedNode {
                    node: node.clone(),
                    bounds,
                    contained: true,
                });
            }
        }
    };
    for item in &screen.items {
        match item {
            ScreenItem::Component(node) => positioned(&mut placement, node),
            // Only a Row's children are judged here: the other containers have no solver yet.
            ScreenItem::Container(row) if matches!(row.kind, ContainerKind::Row { .. }) => {
                for child in leaves(row) {
                    positioned(&mut placement, child);
                    if let (None, Dimension::Px(height), Dimension::Px(row_height)) =
                        (child.position, child.height, row.height)
                    {
                        if height > row_height {
                            placement.report(taller_than_row(child, &row.id));
                        }
                    }
                }
            }
            ScreenItem::Container(_) => {}
        }
    }
    if let Some(error) = container_refusal(screen) {
        placement.report(error);
    }
    validate_unique_node_ids(screen, &mut placement);
    validate_no_overlap(&mut placement);
    placement.errors
}

/// The leaf children of a container, in source order.
fn leaves(container: &ContainerDefinition) -> impl Iterator<Item = &NodeDefinition> {
    container.children.iter().filter_map(ScreenItem::component)
}

fn row_spacing(container: &ContainerDefinition) -> u16 {
    match container.kind {
        ContainerKind::Row { spacing } => spacing,
        _ => 0,
    }
}

/// Why the containers of a screen cannot be laid out: first what the language refuses (the parser
/// has already refused it in source text; an AST built by a tool has not been through it), then
/// what has no solver yet.
fn container_refusal(screen: &ScreenDefinition) -> Option<ValidationError> {
    let containers = || {
        screen.items.iter().filter_map(|item| match item {
            ScreenItem::Container(container) => Some(container),
            ScreenItem::Component(_) => None,
        })
    };
    if screen.layout.kind != LayoutKind::Vertical {
        if let Some(container) = containers().next() {
            return Some(coded_at(
                container.spans.keyword,
                code::FORBIDDEN_CONSTRUCT,
                format!("{} containers require a Vertical screen layout", container.kind.name()),
            ));
        }
    }
    containers()
        .find_map(|container| structure_error(container, 1, false))
        .or_else(|| containers().find_map(unimplemented_layout))
}

fn structure_error(
    container: &ContainerDefinition,
    depth: usize,
    inside_row: bool,
) -> Option<ValidationError> {
    let is_row = matches!(container.kind, ContainerKind::Row { .. });
    let refuse = |code, message: &str| {
        Some(coded_at(
            container.spans.keyword,
            code,
            format!("{} {}: {message}", container.kind.name(), container.id),
        ))
    };
    if is_row && inside_row {
        return refuse(code::NESTED_ROW, "a Row cannot contain another Row");
    }
    if depth > MAX_CONTAINER_DEPTH {
        return refuse(code::UNEXPECTED_TOKEN, "containers are nested too deeply");
    }
    if is_row && container.safety_critical.is_some() {
        return refuse(code::FORBIDDEN_CONSTRUCT, "@safety_critical cannot annotate a Row");
    }
    if matches!(container.kind, ContainerKind::Grid { columns: 0, .. }) {
        return refuse(code::FIELD_VALUE_KIND, "columns must be a positive integer");
    }
    container.children.iter().find_map(|child| match child {
        ScreenItem::Container(child) => structure_error(child, depth + 1, inside_row || is_row),
        ScreenItem::Component(_) => None,
    })
}

/// Until #105 only a top-level `Row` of components has a solver. Nothing else is compiled, so
/// that no child is silently dropped.
fn unimplemented_layout(container: &ContainerDefinition) -> Option<ValidationError> {
    let unsolved = if matches!(container.kind, ContainerKind::Row { .. }) {
        container.children.iter().find_map(|child| match child {
            ScreenItem::Container(child) => Some(child),
            ScreenItem::Component(_) => None,
        })?
    } else {
        container
    };
    Some(coded_at(
        unsolved.spans.keyword,
        code::FORBIDDEN_CONSTRUCT,
        format!(
            "{} {}: layout of Column, Grid, Overlay and nested containers is not implemented yet",
            unsolved.kind.name(),
            unsolved.id
        ),
    ))
}

fn taller_than_row(child: &NodeDefinition, row_id: &str) -> ValidationError {
    coded_at(
        child.spans.value("height"),
        code::LAYOUT_OVERFLOW,
        format!("component {} is taller than its Row {row_id}", child.id),
    )
}

/// A positioned component must declare both dimensions in pixels.
fn fixed_dimension(node: &NodeDefinition, dimension: Dimension) -> TrustScResult<u32> {
    match dimension {
        Dimension::Px(value) => Ok(value),
        Dimension::Fill => Err(coded_at(node.spans.key("position"), code::POSITION_REQUIRES_FIXED_SIZE, format!(
            "component {}: `position` requires fixed `width`/`height` — Fill is flow-only",
            node.id
        ))),
    }
}

/// `inner` lies entirely within `outer` (shared edges allowed).
fn rect_contains(outer: RectSpec, inner: RectSpec) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width as i32 <= outer.x + outer.width as i32
        && inner.y + inner.height as i32 <= outer.y + outer.height as i32
}

/// Strict AABB intersection: shared edges are legal adjacency, not overlap.
fn rects_strictly_overlap(a: RectSpec, b: RectSpec) -> bool {
    a.x < b.x + b.width as i32
        && b.x < a.x + a.width as i32
        && a.y < b.y + b.height as i32
        && b.y < a.y + a.height as i32
}

/// Every compiled node id must be unique — including the synthesized `{row_id}-background`
/// Panel ids, so a user id colliding with one is a compile error rather than silent. Ids come
/// from the screen, not from the placed nodes: they need no geometry.
fn validate_unique_node_ids(screen: &ScreenDefinition, placement: &mut Placement) {
    let authored = |node: &NodeDefinition| {
        let span = node.spans.field("id").map(|field| field.value);
        (node.id.clone(), span)
    };
    let mut ids: Vec<(String, Option<Span>)> = Vec::new();
    // Compiled ids in node order. An explicit stack: the AST may come from a tool, at any depth.
    let mut pending = screen.items.iter().rev().collect::<Vec<_>>();
    while let Some(item) = pending.pop() {
        match item {
            ScreenItem::Component(node) => ids.push(authored(node)),
            ScreenItem::Container(container) => {
                if container.background.is_some() {
                    ids.push((format!("{}-background", container.id), None));
                }
                pending.extend(container.children.iter().rev());
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for (id, span) in &ids {
        if !seen.insert(id.as_str()) {
            // A collision with a synthetic Panel has only one authored side to point at.
            let span = span.or_else(|| {
                ids.iter()
                    .filter(|(other, _)| other == id)
                    .find_map(|(_, span)| *span)
            });
            placement.report(coded_at(
                span,
                code::DUPLICATE_NODE_ID,
                format!("duplicate node id {id} in compiled screen"),
            ));
        }
    }
}

/// ADR-014 verification rule 2: a positioned node must not overlap ANY other node, flow or
/// positioned. Panels are exempt on both sides (backgrounds are underlays by definition).
fn validate_no_overlap(placement: &mut Placement) {
    let is_panel = |placed: &PlacedNode| matches!(placed.node.kind, NodeKind::Panel { .. });
    let mut errors = Vec::new();
    for (positioned, a) in placement.nodes.iter().enumerate() {
        if a.node.position.is_none() || is_panel(a) {
            continue;
        }
        for (index, b) in placement.nodes.iter().enumerate() {
            // A pair of positioned nodes is reported once, on the first of the two.
            let reported = b.node.position.is_some() && index < positioned;
            if index == positioned || reported || is_panel(b) {
                continue;
            }
            if rects_strictly_overlap(a.bounds, b.bounds) {
                errors.push(coded_at(a.node.spans.key("position"), code::LAYOUT_OVERFLOW, format!(
                    "component {} (position {},{}, size {}x{}) overlaps component {} (bounds {},{} {}x{}); positioned components must not overlap any other component",
                    a.node.id, a.bounds.x, a.bounds.y, a.bounds.width, a.bounds.height,
                    b.node.id, b.bounds.x, b.bounds.y, b.bounds.width, b.bounds.height
                )));
            }
        }
    }
    errors.into_iter().for_each(|error| placement.report(error));
}

fn resolve_axis_sizes(
    dimensions: impl Iterator<Item = Dimension>,
    total_fill_space: u32,
    spacing: usize,
) -> TrustScResult<Vec<u32>> {
    let dimensions = dimensions.collect::<Vec<_>>();
    if total_fill_space == 0 {
        return Ok(dimensions
            .into_iter()
            .map(|dimension| match dimension {
                Dimension::Px(value) => value,
                Dimension::Fill => 0,
            })
            .collect());
    }

    let fixed_total = dimensions
        .iter()
        .map(|dimension| match dimension {
            Dimension::Px(value) => *value,
            Dimension::Fill => 0,
        })
        .sum::<u32>();
    let fill_count = dimensions
        .iter()
        .filter(|dimension| matches!(dimension, Dimension::Fill))
        .count() as u32;
    let total_spacing = spacing as u32 * dimensions.len().saturating_sub(1) as u32;
    let available = total_fill_space
        .checked_sub(fixed_total + total_spacing)
        .ok_or_else(|| {
            crate::diagnostic::coded(code::SURFACE_EXCEEDED, "layout exceeds available surface")
        })?;

    let fill_size = if fill_count == 0 { 0 } else { available / fill_count };
    if fill_count > 0 && fill_size == 0 {
        return Err(crate::diagnostic::coded(
            code::LAYOUT_OVERFLOW,
            "Fill layout items do not have enough remaining space",
        ));
    }

    Ok(dimensions
        .into_iter()
        .map(|dimension| match dimension {
            Dimension::Px(value) => value,
            Dimension::Fill => fill_size,
        })
        .collect())
}
