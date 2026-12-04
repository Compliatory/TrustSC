//! Tessellated rounded rectangle, border, line, arc and ring (ADR-028 §4), with the vertex
//! arithmetic of the reference (MduX `mdux.draw`): positions in `f64`, converted to `f32` only
//! when stored.

use crate::sqrt::sqrt;
use crate::trig::unit_vector;
use crate::{DrawCommand, DrawError, DrawList, PrimitiveCost, QUAD_INDICES, RectI, Vertex};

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

/// Chords a full turn of an arc is made of, whatever its radius.
pub const ARC_SEGMENTS_PER_TURN: u32 = 64;

const ARC_VERTICES: usize = 2 * (ARC_SEGMENTS_PER_TURN as usize + 1);
const ARC_INDICES: usize = 6 * ARC_SEGMENTS_PER_TURN as usize;

/// The cost of a line: one quad.
pub const LINE_COST: PrimitiveCost = PrimitiveCost {
    vertices: 4,
    indices: 6,
    commands: 1,
};

/// The worst case of an arc or ring: an open arc of [`ARC_SEGMENTS_PER_TURN`] segments. A shorter
/// arc takes two vertices and six indices less per segment, and a ring two vertices less.
pub const ARC_COST: PrimitiveCost = PrimitiveCost {
    vertices: ARC_VERTICES as u32,
    indices: ARC_INDICES as u32,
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

/// Whether `value` converts to a finite `f32`.
fn fits_f32(value: f64) -> bool {
    value.abs() <= f64::from(f32::MAX)
}

/// The chords of a sweep of `magnitude` degrees, in (0, 360].
fn arc_segments(magnitude: f64) -> u32 {
    let exact = magnitude * f64::from(ARC_SEGMENTS_PER_TURN) / 360.0;
    // `core` has no `ceil`: the value is in (0, 64], where truncating and stepping up is it.
    let whole = exact as u32;
    let up = whole + u32::from(f64::from(whole) < exact);
    up.clamp(1, ARC_SEGMENTS_PER_TURN)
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

    /// Records a straight band `width` pixels wide centred on the segment from `from` to `to`,
    /// with square-cut ends at those two points, at a cost of [`LINE_COST`].
    ///
    /// [`DrawError::DegenerateShape`] for a segment with no length, a width of zero or less, a
    /// value that is not finite, or corners that `f32` cannot hold or merges into no area.
    pub fn add_line(
        &mut self,
        from: [f32; 2],
        to: [f32; 2],
        width: f32,
        color: [u8; 4],
    ) -> Result<(), DrawError> {
        let finite = from.iter().chain(&to).all(|value| value.is_finite()) && width.is_finite();
        if !finite || width <= 0.0 {
            return Err(DrawError::DegenerateShape);
        }
        let [from_x, from_y] = from.map(f64::from);
        let [to_x, to_y] = to.map(f64::from);
        let (dx, dy) = (to_x - from_x, to_y - from_y);
        let length = sqrt(dx * dx + dy * dy);
        if length <= 0.0 {
            return Err(DrawError::DegenerateShape);
        }
        // The unit normal scaled to half the width.
        let half = f64::from(width) / 2.0;
        let nx = (-dy / length) * half;
        let ny = (dx / length) * half;
        let corners = [
            (from_x + nx, from_y + ny),
            (to_x + nx, to_y + ny),
            (to_x - nx, to_y - ny),
            (from_x - nx, from_y - ny),
        ];
        if !corners.iter().all(|&(x, y)| fits_f32(x) && fits_f32(y)) {
            return Err(DrawError::DegenerateShape);
        }
        let vertices = corners.map(|(x, y)| solid_vertex(x, y, color));
        self.append_mesh(&vertices, &QUAD_INDICES)
    }

    /// Records the part of a circular band between `outer_radius - thickness` and `outer_radius`
    /// that starts at `start_degrees` and turns by `sweep_degrees`. Angles are in degrees, 0 along
    /// +x, positive clockwise on screen. It takes `ceil(|sweep| * 64 / 360)` segments, between 1
    /// and [`ARC_SEGMENTS_PER_TURN`], and costs at most [`ARC_COST`]; both ends lie on the
    /// requested angles. A sweep of exactly 360 degrees, either way, closes on its first pair of
    /// vertices.
    ///
    /// [`DrawError::DegenerateShape`] for a radius or thickness of zero or less, a thickness above
    /// the radius, a zero sweep or one above a turn, a value that is not finite, or vertices that
    /// `f32` cannot hold or merges into no area.
    pub fn add_arc(
        &mut self,
        center: [f32; 2],
        outer_radius: f32,
        thickness: f32,
        start_degrees: f32,
        sweep_degrees: f32,
        color: [u8; 4],
    ) -> Result<(), DrawError> {
        let [cx, cy] = center;
        let values = [
            cx,
            cy,
            outer_radius,
            thickness,
            start_degrees,
            sweep_degrees,
        ];
        if !values.iter().all(|value| value.is_finite()) {
            return Err(DrawError::DegenerateShape);
        }
        let sweep = f64::from(sweep_degrees);
        let magnitude = sweep.abs();
        if outer_radius <= 0.0
            || thickness <= 0.0
            || thickness > outer_radius
            || magnitude <= 0.0
            || magnitude > 360.0
        {
            return Err(DrawError::DegenerateShape);
        }

        // A full turn reuses its first pair: a pair computed at start + 360 would equal it only up
        // to rounding, and the seam could leave a pixel uncovered or cover one twice.
        let closed = magnitude == 360.0;
        let segments = arc_segments(magnitude);
        let pairs = if closed { segments } else { segments + 1 };

        let (cx, cy) = (f64::from(cx), f64::from(cy));
        let outer = f64::from(outer_radius);
        let inner = outer - f64::from(thickness);
        // Reduced before the offsets are added: far from zero an offset is below the spacing of
        // the numbers there, and the band would collapse. The remainder is exact.
        let start = f64::from(start_degrees) % 360.0;

        let mut vertices = [Vertex::default(); ARC_VERTICES];
        let (used_vertices, _) = vertices.split_at_mut(2 * pairs as usize);
        for (i, pair) in (0..pairs).zip(used_vertices.chunks_exact_mut(2)) {
            let degrees = start + (sweep * f64::from(i)) / f64::from(segments);
            let (cos, sin) = unit_vector(degrees);
            let points = [outer, inner].map(|radius| (cx + radius * cos, cy + radius * sin));
            if !points.iter().all(|&(x, y)| fits_f32(x) && fits_f32(y)) {
                return Err(DrawError::DegenerateShape);
            }
            for (slot, (x, y)) in pair.iter_mut().zip(points) {
                *slot = solid_vertex(x, y, color);
            }
        }

        let mut indices = [0; ARC_INDICES];
        let (used_indices, _) = indices.split_at_mut(6 * segments as usize);
        for (i, quad) in (0..segments).zip(used_indices.chunks_exact_mut(6)) {
            let j = (i + 1) % pairs;
            let (outer_i, inner_i) = (2 * i, 2 * i + 1);
            let (outer_j, inner_j) = (2 * j, 2 * j + 1);
            quad.copy_from_slice(&[outer_i, outer_j, inner_j, outer_i, inner_j, inner_i]);
        }
        self.append_mesh(used_vertices, used_indices)
    }

    /// Records a whole circular band: [`Self::add_arc`] from 0 through 360 degrees. A thickness
    /// equal to the radius is a disc.
    pub fn add_ring(
        &mut self,
        center: [f32; 2],
        outer_radius: f32,
        thickness: f32,
        color: [u8; 4],
    ) -> Result<(), DrawError> {
        self.add_arc(center, outer_radius, thickness, 0.0, 360.0, color)
    }

    /// Appends a solid mesh, refusing one that covers no area.
    fn append_mesh(&mut self, vertices: &[Vertex], indices: &[u32]) -> Result<(), DrawError> {
        if !covers_area(vertices, indices) {
            return Err(DrawError::DegenerateShape);
        }
        self.append(vertices, indices, DrawCommand::default())
    }
}
