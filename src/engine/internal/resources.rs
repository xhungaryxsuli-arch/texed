use super::Result;
use super::device::{Dead, Device};
use super::vertex::{Vertex, VertexLayout, VertexRate};
use ash::vk;
use bevy_math::UVec2;
use bytemuck::Pod;
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme};
use std::sync::Arc;

// ======================================================================================
// Buffer
// ======================================================================================

/// Mire használható a buffer. Kombinálható: `BufferUsage::VERTEX | BufferUsage::STORAGE`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BufferUsage(u32);

impl BufferUsage {
    pub const VERTEX: Self = Self(1);
    pub const INDEX: Self = Self(2);
    pub const UNIFORM: Self = Self(4);
    pub const STORAGE: Self = Self(8);
    /// Indirect draw parancsok (`DrawIndirectCommand`, `DrawIndexedIndirectCommand`).
    pub const INDIRECT: Self = Self(16);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    fn vk(self) -> vk::BufferUsageFlags {
        let mut flags = vk::BufferUsageFlags::TRANSFER_DST;
        for (flag, vk_flag) in [
            (Self::VERTEX, vk::BufferUsageFlags::VERTEX_BUFFER),
            (Self::INDEX, vk::BufferUsageFlags::INDEX_BUFFER),
            (Self::UNIFORM, vk::BufferUsageFlags::UNIFORM_BUFFER),
            (Self::STORAGE, vk::BufferUsageFlags::STORAGE_BUFFER),
            (Self::INDIRECT, vk::BufferUsageFlags::INDIRECT_BUFFER),
        ] {
            if self.contains(flag) {
                flags |= vk_flag;
            }
        }
        flags
    }
}

impl Default for BufferUsage {
    fn default() -> Self {
        Self::VERTEX
    }
}

impl std::ops::BitOr for BufferUsage {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum IndexType {
    U16,
    #[default]
    U32,
}

/// Buffer beállítások. Tipikus használat: `BufferDesc::vertex::<V>()`, `BufferDesc::index()`.
#[derive(Clone, Debug, Default)]
pub struct BufferDesc {
    pub usage: BufferUsage,
    /// Vertex bufferhez: a vertexek felépítése. Vertex pullinghoz (storage) `None`.
    pub vertex_layout: Option<VertexLayout>,
    pub index_type: IndexType,
}

impl BufferDesc {
    pub fn vertex<V: Vertex>() -> Self {
        Self { usage: BufferUsage::VERTEX, vertex_layout: Some(V::layout()), ..Default::default() }
    }
    /// Példányonként olvasott vertex buffer (instancing).
    pub fn instance<V: Vertex>() -> Self {
        let mut layout = V::layout();
        layout.rate = VertexRate::Instance;
        Self { usage: BufferUsage::VERTEX, vertex_layout: Some(layout), ..Default::default() }
    }
    pub fn index() -> Self {
        Self { usage: BufferUsage::INDEX, index_type: IndexType::U32, ..Default::default() }
    }
    pub fn index_u16() -> Self {
        Self { usage: BufferUsage::INDEX, index_type: IndexType::U16, ..Default::default() }
    }
    /// Shaderből olvasható/írható buffer (`var<storage>`), vertex pullinghoz is jó.
    pub fn storage() -> Self {
        Self { usage: BufferUsage::STORAGE | BufferUsage::VERTEX, ..Default::default() }
    }
    pub fn uniform() -> Self {
        Self { usage: BufferUsage::UNIFORM, ..Default::default() }
    }
    /// Indirect draw parancsokat tartalmazó buffer.
    pub fn indirect() -> Self {
        Self { usage: BufferUsage::INDIRECT, ..Default::default() }
    }
}

pub(super) struct BufferInner {
    dev: Arc<Device>,
    pub buffer: vk::Buffer,
    allocation: Option<Allocation>,
    pub size: u64,
    pub layout: Option<VertexLayout>,
    pub index_type: vk::IndexType,
}

/// GPU buffer. Olcsón klónozható, az utolsó klón eldobásakor (késleltetve) felszabadul.
#[derive(Clone)]
pub struct Buffer(pub(super) Arc<BufferInner>);

impl Buffer {
    pub(super) fn create<T: Pod>(dev: &Arc<Device>, data: &[T], desc: BufferDesc) -> Result<Self> {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let size = bytes.len().max(4) as u64;
        let usage = desc.usage.vk();

        let (buffer, allocation) = dev.create_buffer(size, usage, MemoryLocation::GpuOnly, "buffer")?;

        if !bytes.is_empty() {
            let (staging, mut staging_alloc) = dev.create_buffer(
                size,
                vk::BufferUsageFlags::TRANSFER_SRC,
                MemoryLocation::CpuToGpu,
                "buffer staging",
            )?;
            staging_alloc.mapped_slice_mut().ok_or("staging buffer nem mappelhető")?[..bytes.len()]
                .copy_from_slice(bytes);
            dev.one_time_submit(|cmd| unsafe {
                dev.device.cmd_copy_buffer(
                    cmd,
                    staging,
                    buffer,
                    &[vk::BufferCopy { src_offset: 0, dst_offset: 0, size: bytes.len() as u64 }],
                );
            })?;
            dev.destroy_buffer_now(staging, staging_alloc);
        }

        Ok(Self(Arc::new(BufferInner {
            dev: dev.clone(),
            buffer,
            allocation: Some(allocation),
            size,
            layout: desc.vertex_layout,
            index_type: match desc.index_type {
                IndexType::U16 => vk::IndexType::UINT16,
                IndexType::U32 => vk::IndexType::UINT32,
            },
        })))
    }

    /// CPU-ról közvetlenül írt buffer (host-visible memória): nincs staging és nincs várakozás a
    /// GPU-ra, ezért frame-enként változó adathoz való (pl. animált csontok). Minden frame-ben újat
    /// kérj; a régi a GPU-munka végén szabadul.
    pub(super) fn create_dynamic<T: Pod>(dev: &Arc<Device>, data: &[T], desc: BufferDesc) -> Result<Self> {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let size = bytes.len().max(4) as u64;
        let (buffer, mut allocation) = dev.create_buffer(size, desc.usage.vk(), MemoryLocation::CpuToGpu, "dynamic buffer")?;
        allocation.mapped_slice_mut().ok_or("a dinamikus buffer nem mappelhető")?[..bytes.len()].copy_from_slice(bytes);
        Ok(Self(Arc::new(BufferInner {
            dev: dev.clone(),
            buffer,
            allocation: Some(allocation),
            size,
            layout: desc.vertex_layout,
            index_type: match desc.index_type {
                IndexType::U16 => vk::IndexType::UINT16,
                IndexType::U32 => vk::IndexType::UINT32,
            },
        })))
    }

    /// A buffer mérete bájtban.
    pub fn size(&self) -> u64 {
        self.0.size
    }
}

impl Drop for BufferInner {
    fn drop(&mut self) {
        if let Some(allocation) = self.allocation.take() {
            self.dev.defer(Dead::Buffer(self.buffer, allocation));
        }
    }
}

// ======================================================================================
// Texture
// ======================================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Format {
    /// 8 bites RGBA, sRGB színtér (színképekhez).
    #[default]
    Rgba8Srgb,
    /// 8 bites RGBA, lineáris (normal map, adat).
    Rgba8Unorm,
    /// Egy 32 bites float csatorna (pl. shadow map mélysége). `Filter::Nearest`-tel és
    /// `textureLoad`-dal olvasd: a lineáris szűrése nem minden GPU-n támogatott.
    R32Float,
}

impl Format {
    fn vk(self) -> vk::Format {
        match self {
            Self::Rgba8Srgb => vk::Format::R8G8B8A8_SRGB,
            Self::Rgba8Unorm => vk::Format::R8G8B8A8_UNORM,
            Self::R32Float => vk::Format::R32_SFLOAT,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mips {
    None,
    #[default]
    Auto,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    Linear,
    Nearest,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Wrap {
    #[default]
    Repeat,
    Clamp,
    Mirror,
}

#[derive(Clone, Copy, Debug)]
pub struct TextureDesc<'a> {
    pub size: UVec2,
    pub format: Format,
    /// Nyers RGBA8 pixelek (sor-folytonos, bal felső sarokkal kezdve). `None`: tartalom nélkül.
    pub data: Option<&'a [u8]>,
    pub mips: Mips,
    pub filter: Filter,
    pub wrap: Wrap,
}

impl Default for TextureDesc<'_> {
    fn default() -> Self {
        Self {
            size: UVec2::ONE,
            format: Format::default(),
            data: None,
            mips: Mips::default(),
            filter: Filter::default(),
            wrap: Wrap::default(),
        }
    }
}

pub(super) struct TextureInner {
    dev: Arc<Device>,
    pub image: vk::Image,
    pub view: vk::ImageView,
    pub sampler: vk::Sampler,
    allocation: Option<Allocation>,
    pub size: UVec2,
    pub format: vk::Format,
}

/// 2D textúra a hozzá tartozó sampler-rel. Mindig `SHADER_READ_ONLY` layoutban van.
#[derive(Clone)]
pub struct Texture(pub(super) Arc<TextureInner>);

impl Texture {
    pub(super) fn create(dev: &Arc<Device>, desc: TextureDesc) -> Result<Self> {
        Self::create_with(dev, desc, vk::ImageUsageFlags::empty())
    }

    /// Render targethez: a textúra színcsatolmány is lehet.
    pub(super) fn create_target(dev: &Arc<Device>, desc: TextureDesc) -> Result<Self> {
        Self::create_with(dev, desc, vk::ImageUsageFlags::COLOR_ATTACHMENT)
    }

    fn create_with(dev: &Arc<Device>, desc: TextureDesc, extra_usage: vk::ImageUsageFlags) -> Result<Self> {
        let (w, h) = (desc.size.x.max(1), desc.size.y.max(1));
        let format = desc.format.vk();
        let levels = match desc.mips {
            Mips::None => 1,
            Mips::Auto => 32 - w.max(h).leading_zeros(),
        };
        if let Some(data) = desc.data {
            let expected = (w * h * 4) as usize;
            if data.len() != expected {
                return Err(format!("A textúra adata {} bájt, {expected} kellene ({w}x{h} RGBA8)", data.len()).into());
            }
        }

        let d = &dev.device;
        let image = unsafe {
            d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: w, height: h, depth: 1 })
                    .mip_levels(levels)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(
                        vk::ImageUsageFlags::SAMPLED
                            | vk::ImageUsageFlags::TRANSFER_DST
                            | vk::ImageUsageFlags::TRANSFER_SRC
                            | extra_usage,
                    )
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?
        };
        let requirements = unsafe { d.get_image_memory_requirements(image) };
        let allocation = dev.allocator.lock().unwrap().as_mut().unwrap().allocate(&AllocationCreateDesc {
            name: "texture",
            requirements,
            location: MemoryLocation::GpuOnly,
            linear: false,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })?;
        unsafe { d.bind_image_memory(image, allocation.memory(), allocation.offset())? };

        let view = unsafe {
            d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(range(0, levels)),
                None,
            )?
        };

        let address = match desc.wrap {
            Wrap::Repeat => vk::SamplerAddressMode::REPEAT,
            Wrap::Clamp => vk::SamplerAddressMode::CLAMP_TO_EDGE,
            Wrap::Mirror => vk::SamplerAddressMode::MIRRORED_REPEAT,
        };
        let filter = match desc.filter {
            Filter::Linear => vk::Filter::LINEAR,
            Filter::Nearest => vk::Filter::NEAREST,
        };
        let sampler = unsafe {
            d.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(filter)
                    .min_filter(filter)
                    .mipmap_mode(match desc.filter {
                        Filter::Linear => vk::SamplerMipmapMode::LINEAR,
                        Filter::Nearest => vk::SamplerMipmapMode::NEAREST,
                    })
                    .address_mode_u(address)
                    .address_mode_v(address)
                    .address_mode_w(address)
                    .min_lod(0.0)
                    .max_lod(levels as f32),
                None,
            )?
        };

        // Feltöltés + mip-generálás + átmenet SHADER_READ_ONLY-ba.
        let staging = match desc.data {
            Some(data) => {
                let (buf, mut alloc) = dev.create_buffer(
                    data.len() as u64,
                    vk::BufferUsageFlags::TRANSFER_SRC,
                    MemoryLocation::CpuToGpu,
                    "texture staging",
                )?;
                alloc.mapped_slice_mut().ok_or("staging buffer nem mappelhető")?[..data.len()]
                    .copy_from_slice(data);
                Some((buf, alloc))
            }
            None => None,
        };

        dev.one_time_submit(|cmd| unsafe {
            barrier(
                d, cmd, image, 0, levels,
                vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::PipelineStageFlags2::NONE, vk::AccessFlags2::NONE,
                vk::PipelineStageFlags2::TRANSFER, vk::AccessFlags2::TRANSFER_WRITE,
            );

            if staging.is_none() {
                // Tartalom nélküli textúra: determinisztikus, átlátszó fekete kezdőérték.
                d.cmd_clear_color_image(
                    cmd,
                    image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &vk::ClearColorValue { float32: [0.0; 4] },
                    &[range(0, levels)],
                );
            }

            if let Some((staging_buf, _)) = &staging {
                d.cmd_copy_buffer_to_image(
                    cmd,
                    *staging_buf,
                    image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[vk::BufferImageCopy {
                        buffer_offset: 0,
                        buffer_row_length: 0,
                        buffer_image_height: 0,
                        image_subresource: layers(0),
                        image_offset: vk::Offset3D::default(),
                        image_extent: vk::Extent3D { width: w, height: h, depth: 1 },
                    }],
                );
            }

            // Minden mip szintet egyesével blitelünk az előzőből.
            let (mut mw, mut mh) = (w as i32, h as i32);
            for level in 1..levels {
                barrier(
                    d, cmd, image, level - 1, 1,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    vk::PipelineStageFlags2::TRANSFER, vk::AccessFlags2::TRANSFER_WRITE,
                    vk::PipelineStageFlags2::TRANSFER, vk::AccessFlags2::TRANSFER_READ,
                );
                let (nw, nh) = ((mw / 2).max(1), (mh / 2).max(1));
                let blit = vk::ImageBlit {
                    src_subresource: layers(level - 1),
                    src_offsets: [vk::Offset3D::default(), vk::Offset3D { x: mw, y: mh, z: 1 }],
                    dst_subresource: layers(level),
                    dst_offsets: [vk::Offset3D::default(), vk::Offset3D { x: nw, y: nh, z: 1 }],
                };
                d.cmd_blit_image(
                    cmd,
                    image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    image, vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[blit],
                    vk::Filter::LINEAR,
                );
                barrier(
                    d, cmd, image, level - 1, 1,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::PipelineStageFlags2::TRANSFER, vk::AccessFlags2::TRANSFER_READ,
                    vk::PipelineStageFlags2::FRAGMENT_SHADER, vk::AccessFlags2::SHADER_SAMPLED_READ,
                );
                (mw, mh) = (nw, nh);
            }

            // Az utolsó szint még TRANSFER_DST-ben van.
            barrier(
                d, cmd, image, levels - 1, 1,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                vk::PipelineStageFlags2::TRANSFER, vk::AccessFlags2::TRANSFER_WRITE,
                vk::PipelineStageFlags2::FRAGMENT_SHADER, vk::AccessFlags2::SHADER_SAMPLED_READ,
            );
        })?;
        if let Some((buf, alloc)) = staging {
            dev.destroy_buffer_now(buf, alloc);
        }

        Ok(Self(Arc::new(TextureInner {
            dev: dev.clone(),
            image,
            view,
            sampler,
            allocation: Some(allocation),
            size: desc.size,
            format,
        })))
    }

    /// Mintavételezhető mélységi kép (D32_SFLOAT) render targethez. Nyugalmi állapotban
    /// `SHADER_READ_ONLY`; a shaderben `texture_2d<f32>`-ként, `textureLoad(.., 0).r`-rel olvasható.
    pub(super) fn create_depth(dev: &Arc<Device>, size: UVec2) -> Result<Self> {
        let (w, h) = (size.x.max(1), size.y.max(1));
        let format = crate::engine::internal::attachment::DEPTH_FORMAT;
        let props = unsafe { dev.instance.get_physical_device_format_properties(dev.physical, format) };
        if !props.optimal_tiling_features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE | vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT) {
            return Err("A GPU nem tud D32_SFLOAT mélységet mintavételezni".into());
        }
        let d = &dev.device;
        let image = unsafe {
            d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: w, height: h, depth: 1 })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?
        };
        let requirements = unsafe { d.get_image_memory_requirements(image) };
        let allocation = dev.allocator.lock().unwrap().as_mut().unwrap().allocate(&AllocationCreateDesc {
            name: "sampled depth",
            requirements,
            location: MemoryLocation::GpuOnly,
            linear: false,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })?;
        unsafe { d.bind_image_memory(image, allocation.memory(), allocation.offset())? };
        let depth_range = vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::DEPTH,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        };
        let view = unsafe {
            d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(depth_range),
                None,
            )?
        };
        let sampler = unsafe {
            d.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::NEAREST)
                    .min_filter(vk::Filter::NEAREST)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )?
        };
        dev.one_time_submit(|cmd| unsafe {
            let barriers = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .image(image)
                .subresource_range(depth_range)];
            d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&barriers));
        })?;
        Ok(Self(Arc::new(TextureInner {
            dev: dev.clone(),
            image,
            view,
            sampler,
            allocation: Some(allocation),
            size: UVec2::new(w, h),
            format,
        })))
    }

    pub fn size(&self) -> UVec2 {
        self.0.size
    }
}

impl Drop for TextureInner {
    fn drop(&mut self) {
        if let Some(allocation) = self.allocation.take() {
            self.dev.defer(Dead::Image {
                image: self.image,
                view: self.view,
                sampler: self.sampler,
                allocation,
            });
        }
    }
}

fn range(base_mip: u32, levels: u32) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: base_mip,
        level_count: levels,
        base_array_layer: 0,
        layer_count: 1,
    }
}

fn layers(mip: u32) -> vk::ImageSubresourceLayers {
    vk::ImageSubresourceLayers {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        mip_level: mip,
        base_array_layer: 0,
        layer_count: 1,
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn barrier(
    d: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    base_mip: u32,
    levels: u32,
    old: vk::ImageLayout,
    new: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags2,
    src_access: vk::AccessFlags2,
    dst_stage: vk::PipelineStageFlags2,
    dst_access: vk::AccessFlags2,
) {
    let barriers = [vk::ImageMemoryBarrier2::default()
        .old_layout(old)
        .new_layout(new)
        .src_stage_mask(src_stage)
        .src_access_mask(src_access)
        .dst_stage_mask(dst_stage)
        .dst_access_mask(dst_access)
        .image(image)
        .subresource_range(range(base_mip, levels))];
    unsafe {
        d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&barriers));
    }
}
