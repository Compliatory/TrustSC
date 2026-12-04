//! Tessellated rounded rectangle and border (ADR-028 §4), with the vertex arithmetic of the
//! reference (MduX `mdux.draw`): positions in `f64`, converted to `f32` only when stored.

use crate::trig::unit_vector;
use crate::{DrawCommand, DrawError, DrawList, PrimitiveCost, RectI, Vertex};

/// Chords each rounded corner is made of, whatever its radius.
pub const CORNER_SEGMENTS: u32 = 8;

/// Points on one rounded outline: four corners, each with both its ends.
const OUTLINE_POINTS: usize = 4 * (CORNER_SEGMENTS as usize + 1);
const FAN_VERTICES: usize = OUTLINE_POINTS + 1;
const FAN_INDICES: usize = 3 * OUTLINE_POINTS;
const STRIP_VERTICES: usize = 2 * OUTLINE_POINTS;
const STRIP_INDICES: usize = 6 * OUTLINE_POINTS;

/// The worst case of a rounded rectangle: a fan from its centre. A radius of zero takes only
/// [`crate::QUAD_COST`].
pub const ROUNDED_RECT_COST: PrimitiveCost = PrimitiveCost {
    vertices: FAN_VERTICES as u32,
    indices: FAN_INDICES as u32,
    commands: 1,
};

/// The cost of a border: a strip between two rounded outlines.
pub const BORDER_COST: PrimitiveCost = PrimitiveCost {
    vertices: STRIP_VERTICES as u32,
    indices: STRIP_INDICES as u32,
    commands: 1,
};

/// One triangle per outline edge, from the centre (vertex 0).
const FAN: [u32; FAN_INDICES] = {
    let mut indices = [0; FAN_INDICES];
    let mut i = 0;
    while i < OUTLINE_POINTS {
        indices[3 * i + 1] = 1 + i as u32;
        indices[3 * i + 2] = 1 + ((i + 1) % OUTLINE_POINTS) as u32;
        i += 1;
    }
    indices
};

/// Two triangles per outline edge, between the outer points and the inner ones that follow them.
const STRIP: [u32; STRIP_INDICES] = {
    let mut indices = [0; STRIP_INDICES];
    let mut i = 0;
    while i < OUTLINE_POINTS {
        let outer_i = i as u32;
        let outer_j = ((i + 1) % OUTLINE_POINTS) as u32;
        let inner_i = outer_i + OUTLINE_POINTS as u32;
        let inner_j = outer_j + OUTLINE_POINTS as u32;
        let quad = [outer_i, outer_j, inner_j, outer_i, inner_j, inner_i];
        let mut k = 0;
        while k < 6 {
            indices[6 * i + k] = quad[k];
            k += 1;
        }
        i += 1;
    }
    indices
};

/// A rectangle's edges in `f64`, which holds every `i32` edge and far edge exactly.
#[derive(Clone, Copy)]
struct Edges {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Edges {
    fn inset(self, by: f64) -> Self {
        Self {
            left: self.left + by,
            top: self.top + by,
            right: self.right - by,
            bottom: self.bottom - by,
        }
    }
}

/// The edges of `rect`, refused when it has no area or cannot hold `radius`. Never clamps.
fn rounded_edges(rect: RectI, radius: i32) -> Result<Edges, DrawError> {
    // In `i64`, so doubling cannot overflow.
    if rect.w <= 0 || rect.h <= 0 || radius < 0 || 2 * i64::from(radius) > shorter_side(rect) {
        return Err(DrawError::DegenerateShape);
    }
    let left = f64::from(rect.x);
    let top = f64::from(rect.y);
    Ok(Edges {
        left,
        top,
        right: left + f64::from(rect.w),
        bottom: top + f64::from(rect.h),
    })
}

fn shorter_side(rect: RectI) -> i64 {
    i64::from(rect.w.min(rect.h))
}

fn solid_vertex(x: f64, y: f64, rgba: [u8; 4]) -> Vertex {
    Vertex {
        x: x as f32,
        y: y as f32,
        u: 0.0,
        v: 0.0,
        rgba,
    }
}

/// Writes the [`OUTLINE_POINTS`] points of a rounded outline, clockwise on screen from the left end
/// of the top-left corner. The ends of each corner are cardinal angles, which are exact, so the
/// straight edges lie on the rectangle's own edges.
fn rounded_outline(edges: Edges, radius: f64, rgba: [u8; 4], out: &mut [Vertex]) {
    let corners = [
        (edges.left + radius, edges.top + radius, 180.0),
        (edges.right - radius, edges.top + radius, 270.0),
        (edges.right - radius, edges.bottom - radius, 0.0),
        (edges.left + radius, edges.bottom - radius, 90.0),
    ];
    let step = 90.0 / f64::from(CORNER_SEGMENTS);
    let points = corners.into_iter().flat_map(|(cx, cy, start)| {
        (0..=CORNER_SEGMENTS).map(move |k| {
            let (cos, sin) = unit_vector(start + step * f64::from(k));
            solid_vertex(cx + radius * cos, cy + radius * sin, rgba)
        })
    });
    for (slot, point) in out.iter_mut().zip(points) {
        *slot = point;
    }
}

/// Whether a mesh still covers any area once its vertices are `f32`: far from the origin distinct
/// edges can merge. Measured relative to the first vertex, in `f64`, as the sum of every
/// triangle's absolute doubled area.
fn covers_area(vertices: &[Vertex], indices: &[u32]) -> bool {
    let Some(origin) = vertices.first() else {
        return false;
    };
    let relative = |index: u32| {
        vertices.get(index as usize).map(|vertex| {
            (
                f64::from(vertex.x) - f64::from(origin.x),
                f64::from(vertex.y) - f64::from(origin.y),
            )
        })
    };
    let mut doubled_area = 0.0;
    for triangle in indices.chunks_exact(3) {
        if let &[a, b, c] = triangle
            && let (Some(a), Some(b), Some(c)) = (relative(a), relative(b), relative(c))
        {
            doubled_area += ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs();
        }
    }
    doubled_area > 0.0
}

impl DrawList<'_> {
    /// Records a filled rectangle whose corners are quarter circles of `radius` pixels, at a cost
    /// of [`ROUNDED_RECT_COST`]. A radius of zero records the quad of [`Self::add_solid_rect`].
    ///
    /// [`DrawError::DegenerateShape`] for a rectangle with no area, a negative radius, or one
    /// above half the shorter side.
    pub fn add_rounded_rect(
        &mut self,
        rect: RectI,
        radius: i32,
        color: [u8; 4],
    ) -> Result<(), DrawError> {
        let edges = rounded_edges(rect, radius)?;
        if radius == 0 {
            // The same refusals and the same vertex bits as any other solid rectangle.
            return self.add_solid_rect(rect, color);
        }
        let mut vertices = [Vertex::default(); FAN_VERTICES];
        if let Some((centre, outline)) = vertices.split_first_mut() {
            *centre = solid_vertex(
                (edges.left + edges.right) / 2.0,
                (edges.top + edges.bottom) / 2.0,
                color,
            );
            rounded_outline(edges, f64::from(radius), color, outline);
        }
        self.append_mesh(&vertices, &FAN)
    }

    /// Records a band `thickness` pixels wide lying inside `rect`, whose outer corners have
    /// `radius`, at a cost of [`BORDER_COST`]. The inner corners have `radius - thickness`, or are
    /// sharp.
    ///
    /// [`DrawError::DegenerateShape`] on the terms of [`Self::add_rounded_rect`], and for a
    /// thickness of zero or less or above half the shorter side.
    pub fn add_border(
        &mut self,
        rect: RectI,
        radius: i32,
        thickness: i32,
        color: [u8; 4],
    ) -> Result<(), DrawError> {
        let edges = rounded_edges(rect, radius)?;
        if thickness <= 0 || 2 * i64::from(thickness) > shorter_side(rect) {
            return Err(DrawError::DegenerateShape);
        }
        let inner_radius = f64::from(radius.saturating_sub(thickness).max(0));
        let mut vertices = [Vertex::default(); STRIP_VERTICES];
        let (outer, inner) = vertices.split_at_mut(OUTLINE_POINTS);
        rounded_outline(edges, f64::from(radius), color, outer);
        rounded_outline(
            edges.inset(f64::from(thickness)),
            inner_radius,
            color,
            inner,
        );
        self.append_mesh(&vertices, &STRIP)
    }

    /// Appends a solid mesh, refusing one that covers no area.
    fn append_mesh(&mut self, vertices: &[Vertex], indices: &[u32]) -> Result<(), DrawError> {
        if !covers_area(vertices, indices) {
            return Err(DrawError::DegenerateShape);
        }
        self.append(vertices, indices, DrawCommand::default())
    }
}
