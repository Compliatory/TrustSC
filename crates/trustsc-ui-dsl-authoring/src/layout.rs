//! The layout phase: absolute geometry from the screen and a surface, plus the checks that only
//! geometry can decide. Every violation is collected.

use trustsc_ui::{CvCheckKind, LayoutKind};

use crate::{
    Align, CompiledNodeSpec, CompiledScreenSpec, ContainerDefinition, ContainerKind, Diagnostic,
    Dimension, Distribute, GoldenReferenceSpec, MAX_CONTAINER_DEPTH, NodeDefinition, NodeKind,
    RectSpec, ScreenDefinition, ScreenItem, SourceSpans, Span, VAlign, anchored, code,
    diagnostic::coded_at, local_code, sort_diagnostics,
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
    /// The `Overlay`s the node is under, outermost first.
    branches: Vec<Branch>,
    /// The containers around the node, numbered in document order, outermost first.
    enclosing: Vec<usize>,
    /// For a container's background, the number of that container.
    background_of: Option<usize>,
    /// Where a diagnostic about this node as a cover points.
    anchor: Option<Span>,
}

impl PlacedNode {
    /// Whether a golden reference is compiled for the node (see [`golden_reference`]).
    fn is_verified(&self) -> bool {
        self.node.position.is_some() || self.node.safety_critical.is_some()
    }

    /// Why no later node may cover this one (ADR-029 §8), if it may not be covered: it is an
    /// operator's critical control, annotated or not, or it has a golden reference.
    fn uncoverable(&self) -> Option<String> {
        if matches!(self.node.kind, NodeKind::CriticalButton { .. }) {
            Some(format!("CriticalButton {}", self.node.id))
        } else {
            self.is_verified()
                .then(|| format!("component {}, which has a golden reference", self.node.id))
        }
    }
}

/// One `Overlay` (numbered in document order) and which of its children holds a node.
type Branch = (usize, usize);

pub(crate) struct Placement {
    /// In node order (ADR-029 §7): document order, depth first, a background before its
    /// container's descendants, except that top-level `Row` backgrounds come first.
    pub(crate) nodes: Vec<PlacedNode>,
    pub(crate) errors: Vec<Diagnostic>,
    /// The `Overlay` branches around what is being placed.
    branches: Vec<Branch>,
    overlays: usize,
    /// The containers around what is being placed.
    enclosing: Vec<usize>,
    containers: usize,
    /// How many top-level `Row` backgrounds lead `nodes`.
    row_backgrounds: usize,
}

impl Placement {
    fn new(errors: Vec<Diagnostic>) -> Self {
        Self {
            nodes: Vec::new(),
            errors,
            branches: Vec::new(),
            overlays: 0,
            enclosing: Vec::new(),
            containers: 0,
            row_backgrounds: 0,
        }
    }

    fn placed(&self, node: NodeDefinition, bounds: RectSpec, contained: bool) -> PlacedNode {
        let anchor = if node.position.is_some() {
            node.spans.key("position")
        } else {
            node.spans.keyword
        };
        PlacedNode {
            node,
            bounds,
            contained,
            branches: self.branches.clone(),
            enclosing: self.enclosing.clone(),
            background_of: None,
            anchor,
        }
    }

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
        let placed = self.placed(node, bounds, contained);
        self.nodes.push(placed);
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
    let mut placement = Placement::new(Vec::new());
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
    // (ADR-014) — Fill siblings distribute space as if they did not exist. A container is always
    // in flow; a Row has no width and spans the content width.
    let is_flow = |item: &&ScreenItem| position_of(item).is_none();
    let widths = resolve_axis_sizes(
        screen.items.iter().filter(is_flow).map(width_of),
        if layout.kind == LayoutKind::Horizontal {
            content_width
        } else {
            0
        },
        usize::from(layout.spacing),
    );
    let heights = resolve_axis_sizes(
        screen.items.iter().filter(is_flow).map(height_of),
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
            ScreenItem::Container(container) => {
                let is_row = matches!(container.kind, ContainerKind::Row { .. });
                let width = match width_of(item) {
                    Dimension::Fill => content_width,
                    Dimension::Px(value) => value,
                };
                let height = match container.height {
                    Dimension::Fill => heights[flow_index],
                    Dimension::Px(value) => value,
                };
                let bounds = RectSpec {
                    x: cursor_x,
                    y: cursor_y,
                    width,
                    height,
                };
                let refusal = if width > content_width {
                    Some(("width", code::SURFACE_EXCEEDED, "exceeds the available surface"))
                } else if i64::from(cursor_y) + i64::from(height)
                    > i64::from(padding) + i64::from(content_height)
                {
                    Some(("height", code::SURFACE_EXCEEDED, "exceeds the available surface"))
                } else if !is_row && (width == 0 || height == 0) {
                    Some(("height", code::LAYOUT_OVERFLOW, "has no room"))
                } else {
                    None
                };
                match refusal {
                    Some((field, code, what)) => placement.report(coded_at(
                        container.spans.value(field),
                        code,
                        format!("{} {} {what}", container.kind.name(), container.id),
                    )),
                    None => solve_container(&mut placement, container, bounds, (padding, surface), 0),
                }
                cursor_y = cursor_y.saturating_add_unsigned(height).saturating_add(spacing);
                flow_index += 1;
            }
        }
    }

    validate_unique_node_ids(screen, &mut placement);
    validate_no_overlap(&mut placement);
    placement
}

/// The surface a flow or positioned node must stay inside: its padding and size.
type Surface = (i32, (u32, u32));

fn position_of(item: &ScreenItem) -> Option<(u32, u32)> {
    item.component().and_then(|node| node.position)
}

/// The declared width. A `Row` has none: it takes the width its parent offers.
fn width_of(item: &ScreenItem) -> Dimension {
    match item {
        ScreenItem::Component(node) => node.width,
        ScreenItem::Container(container) => match container.kind {
            ContainerKind::Row { .. } => Dimension::Fill,
            ContainerKind::Column { width, .. }
            | ContainerKind::Grid { width, .. }
            | ContainerKind::Overlay { width, .. } => width,
        },
    }
}

fn height_of(item: &ScreenItem) -> Dimension {
    match item {
        ScreenItem::Component(node) => node.height,
        ScreenItem::Container(container) => container.height,
    }
}

fn item_id(item: &ScreenItem) -> &str {
    match item {
        ScreenItem::Component(node) => &node.id,
        ScreenItem::Container(container) => &container.id,
    }
}

fn item_spans(item: &ScreenItem) -> &SourceSpans {
    match item {
        ScreenItem::Component(node) => &node.spans,
        ScreenItem::Container(container) => &container.spans,
    }
}

/// Emits the container's background, then resolves its children inside `bounds`. `depth` counts
/// the containers around this one; `container_refusal` has bounded it.
fn solve_container(
    placement: &mut Placement,
    container: &ContainerDefinition,
    bounds: RectSpec,
    surface: Surface,
    depth: usize,
) {
    let number = placement.containers;
    placement.containers += 1;
    // The background: a synthetic Panel spanning the container, before its descendants. It carries
    // the container's annotation, so that it gets the golden reference (ADR-029 §6).
    if let Some(color_token) = &container.background {
        let mut background = placement.placed(
            NodeDefinition {
                id: format!("{}-background", container.id),
                width: Dimension::Px(bounds.width),
                height: Dimension::Px(bounds.height),
                position: None,
                kind: NodeKind::Panel {
                    color_token: color_token.clone(),
                },
                safety_critical: container.safety_critical.clone(),
                spans: SourceSpans::default(),
            },
            bounds,
            true,
        );
        background.background_of = Some(number);
        background.anchor = container.spans.keyword;
        // A top-level Row's background goes first (ADR-029 §7), so that a node positioned
        // before the row stays visible and pressable over it.
        if depth == 0 && matches!(container.kind, ContainerKind::Row { .. }) {
            let front = placement.row_backgrounds;
            placement.nodes.insert(front, background);
            placement.row_backgrounds += 1;
        } else {
            placement.nodes.push(background);
        }
    }
    let solver = Solver {
        container,
        bounds,
        surface,
        depth,
    };
    placement.enclosing.push(number);
    match container.kind {
        ContainerKind::Row { spacing } => solver.row(placement, i64::from(spacing)),
        ContainerKind::Column {
            spacing,
            align,
            distribute,
            ..
        } => solver.column(placement, i64::from(spacing), align, distribute),
        ContainerKind::Grid {
            columns,
            spacing,
            align,
            ..
        } => solver.grid(placement, columns, i64::from(spacing), align),
        ContainerKind::Overlay { align, valign, .. } => solver.overlay(placement, align, valign),
    }
    placement.enclosing.pop();
}

/// One container being resolved. The rules are those of MduX's `Layout.cpp` at `83eab2d`
/// (ADR-029 §5): integer, truncating, and a remainder stays unused at the end.
struct Solver<'a> {
    container: &'a ContainerDefinition,
    bounds: RectSpec,
    surface: Surface,
    depth: usize,
}

impl Solver<'_> {
    fn width(&self) -> i64 {
        i64::from(self.bounds.width)
    }

    fn height(&self) -> i64 {
        i64::from(self.bounds.height)
    }

    fn flow(&self) -> impl Iterator<Item = &ScreenItem> {
        self.container
            .children
            .iter()
            .filter(|child| position_of(child).is_none())
    }

    fn refuse(&self, placement: &mut Placement, what: &str) {
        placement.report(coded_at(
            self.container.spans.keyword,
            code::LAYOUT_OVERFLOW,
            format!("{} {}: {what}", self.container.kind.name(), self.container.id),
        ));
    }

    /// Fixed and `Fill` sizes along the main axis of a `Row` or `Column`.
    fn axis(
        &self,
        placement: &mut Placement,
        dimensions: Vec<Dimension>,
        available: i64,
        spacing: i64,
    ) -> Option<Vec<i64>> {
        let gaps = dimensions.len().saturating_sub(1) as i64;
        if spacing > 0 && gaps > available / spacing {
            self.refuse(placement, "spacing exceeds its available space");
            return None;
        }
        let mut remaining = available - spacing * gaps;
        let mut fills = 0i64;
        for dimension in &dimensions {
            match *dimension {
                Dimension::Fill => fills += 1,
                Dimension::Px(value) => {
                    let value = i64::from(value);
                    if value == 0 || value > remaining {
                        self.refuse(placement, "its children exceed its available space");
                        return None;
                    }
                    remaining -= value;
                }
            }
        }
        let fill = if fills == 0 { 0 } else { remaining / fills };
        if fills > 0 && fill <= 0 {
            self.refuse(placement, "Fill children have no remaining space");
            return None;
        }
        Some(
            dimensions
                .into_iter()
                .map(|dimension| match dimension {
                    Dimension::Fill => fill,
                    Dimension::Px(value) => i64::from(value),
                })
                .collect(),
        )
    }

    /// A child's size across `room`; `Fill` takes all of it. Reports and returns `None` when the
    /// child does not fit.
    fn extent(
        &self,
        placement: &mut Placement,
        child: &ScreenItem,
        field: &str,
        room: i64,
        what: &str,
    ) -> Option<i64> {
        let dimension = if field == "width" {
            width_of(child)
        } else {
            height_of(child)
        };
        let size = match dimension {
            Dimension::Fill => room,
            Dimension::Px(value) => i64::from(value),
        };
        if size > 0 && size <= room {
            return Some(size);
        }
        placement.report(coded_at(
            item_spans(child).value(field),
            code::LAYOUT_OVERFLOW,
            format!(
                "component {} is {what} {} {}",
                item_id(child),
                self.container.kind.name(),
                self.container.id
            ),
        ));
        None
    }

    /// Places a flow child at an offset from the container's origin. Every caller has proven that
    /// the rectangle lies inside the container.
    fn child(
        &self,
        placement: &mut Placement,
        child: &ScreenItem,
        (dx, dy): (i64, i64),
        (width, height): (i64, i64),
    ) {
        let converted = (
            i32::try_from(i64::from(self.bounds.x) + dx),
            i32::try_from(i64::from(self.bounds.y) + dy),
            u32::try_from(width),
            u32::try_from(height),
        );
        let (Ok(x), Ok(y), Ok(width), Ok(height)) = converted else {
            self.refuse(placement, "a child rectangle is out of range");
            return;
        };
        let bounds = RectSpec {
            x,
            y,
            width,
            height,
        };
        match child {
            ScreenItem::Component(node) => {
                placement.add(node.clone(), bounds, self.surface.0, self.surface.1)
            }
            ScreenItem::Container(container) => {
                solve_container(placement, container, bounds, self.surface, self.depth + 1)
            }
        }
    }

    /// A positioned child keeps absolute surface coordinates and must lie inside the container.
    fn positioned(&self, placement: &mut Placement, node: &NodeDefinition, (x, y): (u32, u32)) {
        let Some(bounds) = placement.positioned_bounds(node, x, y) else {
            return;
        };
        let inside = |start: u32, length: u32, outer: i32, extent: u32| {
            i64::from(start) >= i64::from(outer)
                && i64::from(start) + i64::from(length) <= i64::from(outer) + i64::from(extent)
        };
        let outer = self.bounds;
        if inside(x, bounds.width, outer.x, outer.width)
            && inside(y, bounds.height, outer.y, outer.height)
        {
            placement.add(node.clone(), bounds, self.surface.0, self.surface.1);
        } else {
            placement.report(coded_at(node.spans.key("position"), code::LAYOUT_OVERFLOW, format!(
                "component {} (position {x},{y}, size {}x{}) escapes its {} {} (bounds {},{} {}x{})",
                node.id, bounds.width, bounds.height, self.container.kind.name(),
                self.container.id, outer.x, outer.y, outer.width, outer.height
            )));
        }
    }

    /// Calls `flow` for each flow child in source order, placing the positioned ones.
    fn each(
        &self,
        placement: &mut Placement,
        mut flow: impl FnMut(&mut Placement, usize, &ScreenItem),
    ) {
        let mut index = 0;
        for child in &self.container.children {
            match child {
                ScreenItem::Component(node) if node.position.is_some() => {
                    if let Some(position) = node.position {
                        self.positioned(placement, node, position);
                    }
                }
                _ => {
                    flow(placement, index, child);
                    index += 1;
                }
            }
        }
    }

    /// Children start to end along x, top-aligned.
    fn row(&self, placement: &mut Placement, spacing: i64) {
        let widths = self.flow().map(width_of).collect();
        let Some(widths) = self.axis(placement, widths, self.width(), spacing) else {
            return;
        };
        let mut x = 0;
        self.each(placement, |placement, index, child| {
            let width = widths[index];
            if let Some(height) =
                self.extent(placement, child, "height", self.height(), "taller than its")
            {
                self.child(placement, child, (x, 0), (width, height));
            }
            x += width + spacing;
        });
    }

    /// Children top to bottom; `distribute` places the free main-axis space and `align` each
    /// child across.
    fn column(
        &self,
        placement: &mut Placement,
        spacing: i64,
        align: Align,
        distribute: Distribute,
    ) {
        let declared = self.flow().map(height_of).collect::<Vec<_>>();
        let has_fill = declared.contains(&Dimension::Fill);
        let Some(heights) = self.axis(placement, declared, self.height(), spacing) else {
            return;
        };
        let count = heights.len() as i64;
        // A Fill child takes all the free space.
        let free = if has_fill {
            0
        } else {
            self.height() - heights.iter().sum::<i64>() - spacing * (count - 1).max(0)
        };
        let (mut y, extra) = match distribute {
            Distribute::Start => (0, 0),
            Distribute::Center => (free / 2, 0),
            Distribute::End => (free, 0),
            Distribute::SpaceBetween if count > 1 => (0, free / (count - 1)),
            Distribute::SpaceBetween => (0, 0),
        };
        self.each(placement, |placement, index, child| {
            let height = heights[index];
            if let Some(width) =
                self.extent(placement, child, "width", self.width(), "wider than its")
            {
                let x = aligned(align, self.width(), width);
                self.child(placement, child, (x, y), (width, height));
            }
            y += height + spacing + extra;
        });
    }

    /// `columns` equal cells per row, filled row by row. A grid has no `valign`.
    fn grid(&self, placement: &mut Placement, columns: u64, spacing: i64, align: Align) {
        // Beyond `i64`, no surface has a pixel per column either way.
        let columns = i64::try_from(columns).unwrap_or(i64::MAX).max(1);
        let count = self.flow().count() as i64;
        let rows = if count == 0 {
            1
        } else {
            count / columns + i64::from(count % columns != 0)
        };
        // `spacing * gaps` is checked by division, so it cannot overflow before it is compared.
        let fits = |gaps: i64, room: i64| spacing == 0 || gaps <= room / spacing;
        if !fits(columns - 1, self.width()) || !fits(rows - 1, self.height()) {
            self.refuse(placement, "spacing exceeds its available space");
            return;
        }
        let cell_width = (self.width() - spacing * (columns - 1)) / columns;
        let cell_height = (self.height() - spacing * (rows - 1)) / rows;
        if cell_width <= 0 || cell_height <= 0 {
            self.refuse(placement, "its cells have no room");
            return;
        }
        self.each(placement, |placement, index, child| {
            let width = self.extent(placement, child, "width", cell_width, "wider than a cell of");
            let height =
                self.extent(placement, child, "height", cell_height, "taller than a cell of");
            let (Some(width), Some(height)) = (width, height) else {
                return;
            };
            let index = index as i64;
            let x = (index % columns) * (cell_width + spacing) + aligned(align, cell_width, width);
            let y = (index / columns) * (cell_height + spacing);
            self.child(placement, child, (x, y), (width, height));
        });
    }

    /// Every flow child is placed in the full box; later children are painted over earlier ones.
    fn overlay(&self, placement: &mut Placement, align: Align, valign: VAlign) {
        let overlay = placement.overlays;
        placement.overlays += 1;
        for (branch, child) in self.container.children.iter().enumerate() {
            placement.branches.push((overlay, branch));
            match child {
                ScreenItem::Component(node) if node.position.is_some() => {
                    if let Some(position) = node.position {
                        self.positioned(placement, node, position);
                    }
                }
                _ => {
                    let width =
                        self.extent(placement, child, "width", self.width(), "wider than its");
                    let height =
                        self.extent(placement, child, "height", self.height(), "taller than its");
                    if let (Some(width), Some(height)) = (width, height) {
                        let x = aligned(align, self.width(), width);
                        let y = match valign {
                            VAlign::Top => 0,
                            VAlign::Center => (self.height() - height) / 2,
                            VAlign::Bottom => self.height() - height,
                        };
                        self.child(placement, child, (x, y), (width, height));
                    }
                }
            }
            placement.branches.pop();
        }
    }
}

/// The offset of a `size`-wide child inside `extent`; division truncates toward the start edge.
fn aligned(align: Align, extent: i64, size: i64) -> i64 {
    match align {
        Align::Start => 0,
        Align::Center => (extent - size) / 2,
        Align::End => extent - size,
    }
}

/// A placement that cannot go on: `cause`, plus everything that needs no placement.
fn abandoned(screen: &ScreenDefinition, cause: ValidationError) -> Placement {
    let mut placement = Placement::new(surface_independent_checks(screen));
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
/// is emitted (deduplicated cv_check union in the order Bounds, ColorHash), never two per node id.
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
    if is_positioned {
        cv_checks.push(CvCheckKind::Bounds);
    }
    // MEDUI-DEC-009: a node's goldens are a set, emitted once each in the canonical order
    // `Bounds`, `ColorHash`, whatever order or repetition the source used.
    cv_checks = [CvCheckKind::Bounds, CvCheckKind::ColorHash]
        .into_iter()
        .filter(|check| cv_checks.contains(check))
        .collect();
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
    let mut placement = Placement::new(Vec::new());
    for item in &screen.items {
        independent_item(&mut placement, item, None, 0);
    }
    if let Some(error) = container_refusal(screen) {
        placement.report(error);
    }
    validate_unique_node_ids(screen, &mut placement);
    validate_no_overlap(&mut placement);
    placement.errors
}

fn independent_item(
    placement: &mut Placement,
    item: &ScreenItem,
    parent: Option<&ContainerDefinition>,
    depth: usize,
) {
    match item {
        ScreenItem::Component(node) => {
            if let Some((x, y)) = node.position {
                if let Some(bounds) = placement.positioned_bounds(node, x, y) {
                    let placed = placement.placed(node.clone(), bounds, true);
                    placement.nodes.push(placed);
                }
            } else if let Some(row) = parent {
                if let (ContainerKind::Row { .. }, Dimension::Px(height), Dimension::Px(limit)) =
                    (&row.kind, node.height, row.height)
                {
                    if height > limit {
                        placement.report(taller_than_row(node, &row.id));
                    }
                }
            }
        }
        // Bounded: a tool-built tree may be deeper than the language allows.
        ScreenItem::Container(container) if depth < MAX_CONTAINER_DEPTH => {
            let overlay = matches!(container.kind, ContainerKind::Overlay { .. })
                .then(|| placement.overlays);
            placement.overlays += usize::from(overlay.is_some());
            for (branch, child) in container.children.iter().enumerate() {
                if let Some(overlay) = overlay {
                    placement.branches.push((overlay, branch));
                }
                independent_item(placement, child, Some(container), depth + 1);
                if overlay.is_some() {
                    placement.branches.pop();
                }
            }
        }
        ScreenItem::Container(_) => {}
    }
}

/// The wording of [`Solver::extent`] for a child of a `Row`.
fn taller_than_row(child: &NodeDefinition, row_id: &str) -> ValidationError {
    coded_at(
        child.spans.value("height"),
        code::LAYOUT_OVERFLOW,
        format!("component {} is taller than its Row {row_id}", child.id),
    )
}

/// Why the containers of a screen cannot be laid out: what the language refuses. The parser and
/// the safety phase have already refused it in source text; an AST built by a tool may not have been
/// through them.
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
        .or_else(|| containers().find_map(unnameable_annotation))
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

/// An annotated container with no background would select no node, and its annotation would be
/// dropped without a trace. Called after [`structure_error`] has bounded the tree.
fn unnameable_annotation(container: &ContainerDefinition) -> Option<ValidationError> {
    if container.safety_critical.is_some() && container.background.is_none() {
        return Some(coded_at(
            container.spans.annotation,
            code::MISSING_FIELD,
            crate::safety::no_background(container),
        ));
    }
    container.children.iter().find_map(|child| match child {
        ScreenItem::Container(child) => unnameable_annotation(child),
        ScreenItem::Component(_) => None,
    })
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

/// What may overlap (ADR-029 §7): nodes in different child branches of one `Overlay`, and a panel
/// under (earlier than) what it covers. A later synthetic background would hide the node, and a
/// positioned node otherwise overlaps nothing (ADR-014). Over that, a node with a golden reference
/// and every `CriticalButton` is covered, even partially, by no later node (§8, `TRUSTSC-X008`),
/// except an annotated background by what its own container holds.
fn validate_no_overlap(placement: &mut Placement) {
    let separated = |a: &PlacedNode, b: &PlacedNode| {
        a.branches.iter().any(|(overlay, branch)| {
            b.branches
                .iter()
                .any(|(other, its)| other == overlay && its != branch)
        })
    };
    let mut errors = Vec::new();
    for (index, a) in placement.nodes.iter().enumerate() {
        for b in &placement.nodes[index + 1..] {
            if !rects_strictly_overlap(a.bounds, b.bounds) {
                continue;
            }
            if !separated(a, b) {
                if let Some(error) = overlap_error(a, b) {
                    errors.push(error);
                    continue;
                }
            }
            let own_content = a
                .background_of
                .is_some_and(|container| b.enclosing.contains(&container));
            if let Some(covered) = a.uncoverable().filter(|_| !own_content) {
                errors.push(coded_at(
                    b.anchor,
                    local_code::VERIFIED_NODE_COVERED,
                    format!("component {} is painted over {covered}", b.node.id),
                ));
            }
        }
    }
    errors.into_iter().for_each(|error| placement.report(error));
}

/// Why `a` and the later `b`, not separated by an `Overlay`, may not overlap.
fn overlap_error(a: &PlacedNode, b: &PlacedNode) -> Option<ValidationError> {
    let is_panel = |placed: &PlacedNode| matches!(placed.node.kind, NodeKind::Panel { .. });
    if is_panel(a) {
        return None;
    }
    if is_panel(b) {
        return Some(coded_at(
            a.node.spans.key("position"),
            code::LAYOUT_OVERFLOW,
            format!(
                "background {} is painted over component {}, declared before it",
                b.node.id, a.node.id
            ),
        ));
    }
    let (positioned, other) = if a.node.position.is_some() {
        (a, b)
    } else if b.node.position.is_some() {
        (b, a)
    } else {
        return None;
    };
    Some(coded_at(positioned.node.spans.key("position"), code::LAYOUT_OVERFLOW, format!(
        "component {} (position {},{}, size {}x{}) overlaps component {} (bounds {},{} {}x{}); positioned components must not overlap any other component",
        positioned.node.id, positioned.bounds.x, positioned.bounds.y,
        positioned.bounds.width, positioned.bounds.height, other.node.id,
        other.bounds.x, other.bounds.y, other.bounds.width, other.bounds.height
    )))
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
