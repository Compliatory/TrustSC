//! The adapter's side of the governed draw list (ADR-028): buffers allocated once at bind time,
//! the conversion applied at upload, and the scissor of a command's clip. Nothing here decides
//! what is drawn.

use std::ptr::NonNull;

use ash::{vk, Instance};
use trustsc::{DrawBudgetError, SolidList};
use trustsc_draw::{DrawCommand, DrawList, DrawMode, PrimitiveCost, RectI, Vertex};

use crate::renderer::{box_error, create_buffer, BoxError};

/// What each solid list may need at most; a screen that needs more is refused at bind. The
/// buffers themselves are sized from the screen's own cost. 1024 quads' worth.
pub(crate) const SOLID_LIST_CAPACITY: PrimitiveCost = PrimitiveCost {
    vertices: 4096,
    indices: 6144,
    commands: 1024,
};

/// The vertex the three list pipelines read: position in NDC at offset 0, texture coordinates at
/// 8 (coverage and sampled) and the colour, read as `R8G8B8A8_UNORM`, at 16 (solid).
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct ListVertex {
    pub(crate) position: [f32; 2],
    uv: [f32; 2],
    rgba: [u8; 4],
}

/// A theme colour as bytes: `floor(c * 255 + 0.5)`.
pub(crate) fn quantise(rgba: [f32; 4]) -> [u8; 4] {
    // The cast saturates, so a component outside [0, 1] clamps as a UNORM attachment would.
    rgba.map(|component| (f64::from(component) * 255.0 + 0.5).floor() as u8)
}

/// Authored pixels to NDC, against the authored surface size.
pub(crate) fn list_vertex(vertex: &Vertex, surface_width: f32, surface_height: f32) -> ListVertex {
    ListVertex {
        position: [
            (2.0 * vertex.x / surface_width) - 1.0,
            -1.0 + (2.0 * vertex.y / surface_height),
        ],
        uv: [vertex.u, vertex.v],
        rgba: vertex.rgba,
    }
}

/// The scissor of a command: its clip scaled outward from the authored surface to `extent` and
/// kept inside it. No clip is the whole framebuffer; a clip wholly outside it, or with no area, is
/// an empty scissor, never the whole framebuffer.
pub(crate) fn command_scissor(
    clip: Option<RectI>,
    authored: vk::Extent2D,
    extent: vk::Extent2D,
) -> vk::Rect2D {
    let Some(clip) = clip else {
        return vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent,
        };
    };
    let axis = |start: i32, length: i32, authored: u32, target: u32| {
        // `i128`: an `i64` edge times a `u32` extent does not fit `i64` in every case.
        let authored = i128::from(authored.max(1));
        let limit = i128::from(target.min(i32::MAX as u32));
        let low = (i128::from(start) * i128::from(target)).div_euclid(authored);
        let end = i128::from(start) + i128::from(length.max(0));
        let high = (end * i128::from(target) + authored - 1).div_euclid(authored);
        let low = low.clamp(0, limit);
        let high = if length > 0 {
            high.clamp(low, limit)
        } else {
            low
        };
        // Both fit: they lie within [0, limit].
        (low as i32, (high - low) as u32)
    };
    let (x, width) = axis(clip.x, clip.w, authored.width, extent.width);
    let (y, height) = axis(clip.y, clip.h, authored.height, extent.height);
    vk::Rect2D {
        offset: vk::Offset2D { x, y },
        extent: vk::Extent2D { width, height },
    }
}

/// The CPU storage a [`DrawList`] borrows, allocated once.
#[derive(Default)]
pub(crate) struct ListStorage {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    commands: Vec<DrawCommand>,
}

impl ListStorage {
    pub(crate) fn new(capacity: PrimitiveCost) -> Self {
        Self {
            vertices: vec![Vertex::default(); capacity.vertices as usize],
            indices: vec![0; capacity.indices as usize],
            commands: vec![DrawCommand::default(); capacity.commands as usize],
        }
    }

    pub(crate) fn list(&mut self) -> DrawList<'_> {
        DrawList::new(&mut self.vertices, &mut self.indices, &mut self.commands)
    }
}

/// One list's persistently mapped vertex and index buffers, and the commands last uploaded.
pub(crate) struct GpuList {
    list: SolidList,
    capacity: PrimitiveCost,
    pub(crate) vertex_buffer: vk::Buffer,
    vertex_memory: vk::DeviceMemory,
    vertex_ptr: Option<NonNull<ListVertex>>,
    pub(crate) index_buffer: vk::Buffer,
    index_memory: vk::DeviceMemory,
    index_ptr: Option<NonNull<u32>>,
    commands: Vec<DrawCommand>,
}

impl GpuList {
    /// A list that holds nothing and owns no Vulkan object.
    pub(crate) fn empty(list: SolidList) -> Self {
        Self {
            list,
            capacity: PrimitiveCost::default(),
            vertex_buffer: vk::Buffer::null(),
            vertex_memory: vk::DeviceMemory::null(),
            vertex_ptr: None,
            index_buffer: vk::Buffer::null(),
            index_memory: vk::DeviceMemory::null(),
            index_ptr: None,
            commands: Vec::new(),
        }
    }

    /// Allocates and maps the buffers for `capacity` into `self`, which must be empty. On failure
    /// whatever was created stays in `self` for [`Self::destroy`].
    pub(crate) fn allocate(
        &mut self,
        instance: &Instance,
        device: &ash::Device,
        physical_device: vk::PhysicalDevice,
        capacity: PrimitiveCost,
    ) -> Result<(), BoxError> {
        if capacity.vertices == 0 || capacity.indices == 0 {
            return Ok(());
        }
        let buffer = |size: usize, usage| -> Result<_, BoxError> {
            create_buffer(
                instance,
                device,
                physical_device,
                vk::DeviceSize::try_from(size)?,
                usage,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )
        };
        let map = |memory| unsafe {
            device.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
        };

        (self.vertex_buffer, self.vertex_memory) = buffer(
            capacity.vertices as usize * size_of::<ListVertex>(),
            vk::BufferUsageFlags::VERTEX_BUFFER,
        )?;
        self.vertex_ptr = NonNull::new(map(self.vertex_memory)?.cast());
        (self.index_buffer, self.index_memory) = buffer(
            capacity.indices as usize * size_of::<u32>(),
            vk::BufferUsageFlags::INDEX_BUFFER,
        )?;
        self.index_ptr = NonNull::new(map(self.index_memory)?.cast());
        self.commands = Vec::with_capacity(capacity.commands as usize);
        self.capacity = capacity;
        Ok(())
    }

    /// The commands of the last successful upload; empty after a refused one.
    pub(crate) fn commands(&self) -> &[DrawCommand] {
        &self.commands
    }

    /// Writes `list` into the buffers. A list larger than them, or a command naming a texture the
    /// renderer does not have (`atlases`, `images`), is refused and nothing of it is drawn.
    ///
    /// The caller must have waited for the GPU to finish reading the buffers.
    pub(crate) fn upload(
        &mut self,
        list: &DrawList<'_>,
        (surface_width, surface_height): (f32, f32),
        atlases: usize,
        images: usize,
    ) -> Result<(), BoxError> {
        self.commands.clear();
        let used = list.used();
        if used.vertices > self.capacity.vertices
            || used.indices > self.capacity.indices
            || used.commands > self.capacity.commands
        {
            return Err(Box::new(DrawBudgetError {
                list: self.list,
                cost: used,
                capacity: self.capacity,
            }));
        }
        for command in list.commands() {
            let texture = usize::from(command.texture);
            let drawable = match command.mode {
                DrawMode::Solid => true,
                DrawMode::Coverage => texture < atlases && command.color.is_some(),
                DrawMode::Sampled => texture < images,
            };
            if !drawable {
                return Err(box_error(format!(
                    "draw command names no available texture: {:?} {texture}",
                    command.mode
                )));
            }
        }
        let (Some(vertices), Some(indices)) = (self.vertex_ptr, self.index_ptr) else {
            // No buffers: only an empty list passed the capacity check.
            return Ok(());
        };
        // SAFETY: both mappings hold `capacity` elements and the counts were just checked.
        unsafe {
            for (offset, vertex) in list.vertices().iter().enumerate() {
                vertices
                    .as_ptr()
                    .add(offset)
                    .write(list_vertex(vertex, surface_width, surface_height));
            }
            std::ptr::copy_nonoverlapping(
                list.indices().as_ptr(),
                indices.as_ptr(),
                list.indices().len(),
            );
        }
        self.commands.extend_from_slice(list.commands());
        Ok(())
    }

    pub(crate) fn destroy(&mut self, device: &ash::Device) {
        // SAFETY: the owner waits for the device to be idle before destroying.
        unsafe {
            if self.vertex_ptr.take().is_some() {
                device.unmap_memory(self.vertex_memory);
            }
            if self.index_ptr.take().is_some() {
                device.unmap_memory(self.index_memory);
            }
            for buffer in [&mut self.vertex_buffer, &mut self.index_buffer] {
                if *buffer != vk::Buffer::null() {
                    device.destroy_buffer(std::mem::take(buffer), None);
                }
            }
            for memory in [&mut self.vertex_memory, &mut self.index_memory] {
                if *memory != vk::DeviceMemory::null() {
                    device.free_memory(std::mem::take(memory), None);
                }
            }
        }
        self.commands.clear();
        self.capacity = PrimitiveCost::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTHORED: vk::Extent2D = vk::Extent2D {
        width: 100,
        height: 50,
    };

    fn scissor(clip: Option<RectI>, width: u32, height: u32) -> (i32, i32, u32, u32) {
        let scissor = command_scissor(clip, AUTHORED, vk::Extent2D { width, height });
        (
            scissor.offset.x,
            scissor.offset.y,
            scissor.extent.width,
            scissor.extent.height,
        )
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Option<RectI> {
        Some(RectI { x, y, w, h })
    }

    #[test]
    fn no_clip_is_the_whole_framebuffer() {
        assert_eq!(scissor(None, 80, 40), (0, 0, 80, 40));
    }

    #[test]
    fn a_clip_scales_outward_with_the_extent() {
        assert_eq!(scissor(rect(10, 5, 20, 10), 100, 50), (10, 5, 20, 10));
        assert_eq!(scissor(rect(10, 5, 20, 10), 200, 100), (20, 10, 40, 20));
        // 3 * 1.5 = 4.5 down to 4, 4 * 1.5 = 6 exactly; 1 * 1.5 down to 1, 2 * 1.5 = 3.
        assert_eq!(scissor(rect(3, 1, 1, 1), 150, 75), (4, 1, 2, 2));
    }

    #[test]
    fn a_clip_stays_inside_the_framebuffer() {
        assert_eq!(scissor(rect(90, 40, 30, 30), 100, 50), (90, 40, 10, 10));
        assert_eq!(scissor(rect(-5, -5, 10, 10), 100, 50), (0, 0, 5, 5));
    }

    #[test]
    fn a_clip_wholly_outside_or_without_area_never_opens_the_framebuffer() {
        for clip in [
            rect(100, 0, 10, 10),
            rect(0, 50, 10, 10),
            rect(-20, 0, 10, 10),
            rect(10, 10, 0, 10),
            rect(10, 10, 10, -4),
            rect(i32::MAX, i32::MAX, i32::MAX, i32::MAX),
        ] {
            let (_, _, width, height) = scissor(clip, 100, 50);
            assert!(width == 0 || height == 0, "{clip:?} gave {width}x{height}");
        }
    }

    #[test]
    fn theme_colours_round_to_the_nearest_byte() {
        assert_eq!(quantise([0.0, 1.0, 0.5, 0.2]), [0, 255, 128, 51]);
        assert_eq!(quantise([-1.0, 2.0, f32::NAN, 0.998_1]), [0, 255, 0, 255]);
    }

    #[test]
    fn positions_use_the_authored_surface() {
        let vertex = Vertex {
            x: 50.0,
            y: 50.0,
            u: 0.25,
            v: 0.75,
            rgba: [1, 2, 3, 4],
        };
        let converted = list_vertex(&vertex, 100.0, 50.0);
        assert_eq!(converted.position, [0.0, 1.0]);
        assert_eq!(converted.uv, [0.25, 0.75]);
        assert_eq!(converted.rgba, [1, 2, 3, 4]);
        assert_eq!(size_of::<ListVertex>(), 20);
        assert_eq!(std::mem::offset_of!(ListVertex, uv), 8);
        assert_eq!(std::mem::offset_of!(ListVertex, rgba), 16);
    }
}
