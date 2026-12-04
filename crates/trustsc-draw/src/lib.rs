//! The governed draw list (ADR-028): what a frame draws, before any graphics API sees it.
//!
//! The caller owns the storage, whose slice lengths are the capacity, so the list never allocates.
//! Every `add_*` appends a whole primitive or fails with a typed [`DrawError`] and writes nothing.
//! The renderer does not consume the list yet. Curved shapes are triangles in the solid mode,
//! computed with the crate's own arithmetic so that their vertices are the same on every target.
//!
//! A primitive extends the last command when mode, texture, clip and colour of the run are the
//! same; otherwise it is charged a new one. Commands are never reordered, so paint order is
//! insertion order. This crate sets no clip and no opacity yet: every command's clip is `None`.

#![no_std]
#![forbid(unsafe_code)]

mod shapes;
mod sqrt;
mod trig;

use core::fmt;
use core::ops::Add;

pub use shapes::{
    ARC_COST, ARC_SEGMENTS_PER_TURN, BORDER_COST, CORNER_SEGMENTS, LINE_COST, ROUNDED_RECT_COST,
};

/// A rectangle in pixels of the authored surface, origin top-left.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// One vertex, 20 bytes: position in authored pixels, normalised texture coordinates (zero in
/// [`DrawMode::Solid`]) and a colour in memory order R, G, B, A.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub rgba: [u8; 4],
}

// The layout an adapter uploads as it is.
const _: () = {
    assert!(core::mem::size_of::<Vertex>() == 20);
    assert!(core::mem::offset_of!(Vertex, u) == 8);
    assert!(core::mem::offset_of!(Vertex, rgba) == 16);
};

/// Which of the three existing pipelines draws a command.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DrawMode {
    /// The vertex colour, untextured.
    #[default]
    Solid,
    /// The command's colour masked by a coverage atlas.
    Coverage,
    /// An image, with no colour or tint.
    Sampled,
}

/// One draw: a run of indices under one pipeline state.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DrawCommand {
    pub mode: DrawMode,
    pub first_index: u32,
    pub index_count: u32,
    /// `None` is the whole surface.
    pub clip: Option<RectI>,
    /// The atlas or image number; zero in [`DrawMode::Solid`].
    pub texture: u16,
    /// The colour of the run: `Some` for [`DrawMode::Coverage`] only, whose shader takes it per
    /// draw.
    pub color: Option<[u8; 4]>,
}

/// What primitives take from a list's storage. Sums saturate, so an impossibly large total never
/// wraps into one that fits.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PrimitiveCost {
    pub vertices: u32,
    pub indices: u32,
    pub commands: u32,
}

impl Add for PrimitiveCost {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            vertices: self.vertices.saturating_add(other.vertices),
            indices: self.indices.saturating_add(other.indices),
            commands: self.commands.saturating_add(other.commands),
        }
    }
}

/// The worst case of every quad: solid, coverage or sampled. The command is charged only when the
/// quad cannot extend the previous one.
pub const QUAD_COST: PrimitiveCost = PrimitiveCost {
    vertices: 4,
    indices: 6,
    commands: 1,
};

/// Why a list refused. A refusal leaves the list and its storage unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DrawError {
    VertexBudgetExceeded,
    IndexBudgetExceeded,
    CommandBudgetExceeded,
    /// Parameters, or the `f32` vertices made from them, that describe no area.
    DegenerateShape,
    /// A clip that leaves nothing visible. Not returned yet: the list has no clip operation.
    EmptyClip,
    /// A sampled quad under an opacity below 255. Not returned yet: the list has no opacity.
    UnsupportedOpacity,
}

impl fmt::Display for DrawError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::VertexBudgetExceeded => "vertex budget exceeded",
            Self::IndexBudgetExceeded => "index budget exceeded",
            Self::CommandBudgetExceeded => "command budget exceeded",
            Self::DegenerateShape => "shape describes no area",
            Self::EmptyClip => "clip leaves nothing visible",
            Self::UnsupportedOpacity => "sampled quad cannot be faded",
        })
    }
}

impl core::error::Error for DrawError {}

/// The two triangles of a quad over its corners in ring order.
const QUAD_INDICES: [u32; 6] = [0, 1, 2, 0, 2, 3];

/// A bounded, non-allocating description of one frame over caller-owned storage.
#[derive(Debug)]
pub struct DrawList<'a> {
    vertices: &'a mut [Vertex],
    indices: &'a mut [u32],
    commands: &'a mut [DrawCommand],
    vertex_count: usize,
    index_count: usize,
    command_count: usize,
}

/// The part of `storage` a `u32` can count.
fn addressable<T>(storage: &mut [T]) -> &mut [T] {
    let length = storage.len().min(u32::MAX as usize);
    storage.split_at_mut(length).0
}

impl<'a> DrawList<'a> {
    /// An empty list whose capacity is the length of each slice (at most `u32::MAX`).
    pub fn new(
        vertices: &'a mut [Vertex],
        indices: &'a mut [u32],
        commands: &'a mut [DrawCommand],
    ) -> Self {
        Self {
            vertices: addressable(vertices),
            indices: addressable(indices),
            commands: addressable(commands),
            vertex_count: 0,
            index_count: 0,
            command_count: 0,
        }
    }

    /// Empties the list without touching the storage.
    pub fn clear(&mut self) {
        self.vertex_count = 0;
        self.index_count = 0;
        self.command_count = 0;
    }

    /// What the recorded primitives have taken.
    pub fn used(&self) -> PrimitiveCost {
        // Lossless: `new` bounds every capacity by `u32::MAX`.
        PrimitiveCost {
            vertices: self.vertex_count as u32,
            indices: self.index_count as u32,
            commands: self.command_count as u32,
        }
    }

    pub fn vertices(&self) -> &[Vertex] {
        self.vertices.get(..self.vertex_count).unwrap_or_default()
    }

    /// Indices are absolute within [`Self::vertices`].
    pub fn indices(&self) -> &[u32] {
        self.indices.get(..self.index_count).unwrap_or_default()
    }

    pub fn commands(&self) -> &[DrawCommand] {
        self.commands.get(..self.command_count).unwrap_or_default()
    }

    /// Records an untextured rectangle.
    pub fn add_solid_rect(&mut self, rect: RectI, color: [u8; 4]) -> Result<(), DrawError> {
        let state = DrawCommand::default();
        self.add_quad(rect, [0.0; 4], color, state)
    }

    /// Records a rectangle whose `uv` (`u0, v0, u1, v1`, normalised) masks `color` from `atlas`.
    pub fn add_coverage_quad(
        &mut self,
        rect: RectI,
        uv: [f32; 4],
        color: [u8; 4],
        atlas: u16,
    ) -> Result<(), DrawError> {
        let state = DrawCommand {
            mode: DrawMode::Coverage,
            texture: atlas,
            color: Some(color),
            ..DrawCommand::default()
        };
        self.add_quad(rect, uv, color, state)
    }

    /// Records a rectangle showing the `uv` part of `image`. Its vertices are opaque white: the
    /// image pipeline reads no colour.
    pub fn add_sampled_quad(
        &mut self,
        rect: RectI,
        uv: [f32; 4],
        image: u16,
    ) -> Result<(), DrawError> {
        let state = DrawCommand {
            mode: DrawMode::Sampled,
            texture: image,
            ..DrawCommand::default()
        };
        self.add_quad(rect, uv, [u8::MAX; 4], state)
    }

    fn add_quad(
        &mut self,
        rect: RectI,
        uv: [f32; 4],
        rgba: [u8; 4],
        state: DrawCommand,
    ) -> Result<(), DrawError> {
        // The far edges are summed in `i64`, which cannot overflow, then converted once.
        let left = rect.x as f32;
        let top = rect.y as f32;
        let right = (i64::from(rect.x) + i64::from(rect.w)) as f32;
        let bottom = (i64::from(rect.y) + i64::from(rect.h)) as f32;
        // The comparisons are on the converted values: far from the origin `f32` can merge two
        // edges that the integers keep apart.
        if rect.w <= 0
            || rect.h <= 0
            || right <= left
            || bottom <= top
            || !uv.iter().all(|value| value.is_finite())
        {
            return Err(DrawError::DegenerateShape);
        }
        let [u0, v0, u1, v1] = uv;
        let corner = |x, y, u, v| Vertex { x, y, u, v, rgba };
        // Fixed order: top-left, top-right, bottom-right, bottom-left.
        let corners = [
            corner(left, top, u0, v0),
            corner(right, top, u1, v0),
            corner(right, bottom, u1, v1),
            corner(left, bottom, u0, v1),
        ];
        self.append(&corners, &QUAD_INDICES, state)
    }

    /// Appends a whole mesh, whose `indices` are relative to its first vertex, under the pipeline
    /// state of `state` (its index run is ignored). Everything is checked before anything is
    /// written.
    fn append(
        &mut self,
        vertices: &[Vertex],
        indices: &[u32],
        state: DrawCommand,
    ) -> Result<(), DrawError> {
        // Remaining capacity is subtracted; a count is never added to before it is known to fit.
        if vertices.len() > self.vertices.len().saturating_sub(self.vertex_count) {
            return Err(DrawError::VertexBudgetExceeded);
        }
        if indices.len() > self.indices.len().saturating_sub(self.index_count) {
            return Err(DrawError::IndexBudgetExceeded);
        }
        let extended = self.commands().last().copied().filter(|last| {
            (last.mode, last.texture, last.clip, last.color)
                == (state.mode, state.texture, state.clip, state.color)
        });
        let (slot, command) = match extended {
            Some(last) => (self.command_count.checked_sub(1), last),
            None => (
                Some(self.command_count),
                DrawCommand {
                    first_index: self.index_count as u32,
                    index_count: 0,
                    ..state
                },
            ),
        };
        let command_slot = slot
            .and_then(|slot| self.commands.get_mut(slot))
            .ok_or(DrawError::CommandBudgetExceeded)?;

        let vertex_end = self.vertex_count + vertices.len();
        let index_end = self.index_count + indices.len();
        let vertex_slots = self
            .vertices
            .get_mut(self.vertex_count..vertex_end)
            .ok_or(DrawError::VertexBudgetExceeded)?;
        let index_slots = self
            .indices
            .get_mut(self.index_count..index_end)
            .ok_or(DrawError::IndexBudgetExceeded)?;

        // Nothing below can fail.
        vertex_slots.copy_from_slice(vertices);
        let base = self.vertex_count as u32;
        for (slot, index) in index_slots.iter_mut().zip(indices) {
            *slot = base + index;
        }
        *command_slot = DrawCommand {
            index_count: command.index_count + indices.len() as u32,
            ..command
        };
        if extended.is_none() {
            self.command_count += 1;
        }
        self.vertex_count = vertex_end;
        self.index_count = index_end;
        Ok(())
    }
}
