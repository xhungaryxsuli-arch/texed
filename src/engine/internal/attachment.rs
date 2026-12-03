use super::Result;
use super::device::{Dead, Device};
use ash::vk;
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme};
use std::sync::Arc;

pub const DEPTH_FORMAT: vk::Format = vk::Format::D32_SFLOAT;

/// Csak rajzolási csatolmányként használt kép (nem mintavételezhető): mélységi buffer, vagy a
/// multisample színkép, amelyből a swapchainre resolve-olunk. Eldobáskor késleltetve szabadul fel.
pub struct Attachment {
    dev: Arc<Device>,
    pub image: vk::Image,
    pub view: vk::ImageView,
    allocation: Option<Allocation>,
}

impl Attachment {
    /// Mélységi buffer (swapchain-méretű vagy render targeté).
    pub fn depth(dev: &Arc<Device>, extent: vk::Extent2D, samples: vk::SampleCountFlags) -> Result<Self> {
        let props = unsafe { dev.instance.get_physical_device_format_properties(dev.physical, DEPTH_FORMAT) };
        if !props.optimal_tiling_features.contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT) {
            return Err("A GPU nem támogatja a D32_SFLOAT mélységi formátumot".into());
        }
        Self::new(
            dev,
            extent,
            DEPTH_FORMAT,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
            vk::ImageAspectFlags::DEPTH,
            samples,
            "depth buffer",
        )
    }

    /// Multisample színkép (MSAA), a végén resolve-olva.
    pub fn color(dev: &Arc<Device>, extent: vk::Extent2D, format: vk::Format, samples: vk::SampleCountFlags) -> Result<Self> {
        Self::new(
            dev,
            extent,
            format,
            vk::ImageUsageFlags::COLOR_ATTACHMENT,
            vk::ImageAspectFlags::COLOR,
            samples,
            "msaa color",
        )
    }

    fn new(
        dev: &Arc<Device>,
        extent: vk::Extent2D,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
        samples: vk::SampleCountFlags,
        name: &str,
    ) -> Result<Self> {
        let d = &dev.device;
        let image = unsafe {
            d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(samples)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?
        };
        let requirements = unsafe { d.get_image_memory_requirements(image) };
        let allocation = dev.allocator.lock().unwrap().as_mut().unwrap().allocate(&AllocationCreateDesc {
            name,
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
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: aspect,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    }),
                None,
            )?
        };
        Ok(Self { dev: dev.clone(), image, view, allocation: Some(allocation) })
    }
}

/// A kért MSAA mintaszám a GPU által támogatott legnagyobbra szorítva (szín és mélység együtt).
pub fn supported_samples(dev: &Device, requested: u32) -> vk::SampleCountFlags {
    let supported = dev.limits.framebuffer_color_sample_counts & dev.limits.framebuffer_depth_sample_counts;
    [64, 32, 16, 8, 4, 2]
        .into_iter()
        .filter(|&n| n <= requested)
        .map(vk::SampleCountFlags::from_raw)
        .find(|&s| supported.contains(s))
        .unwrap_or(vk::SampleCountFlags::TYPE_1)
}

impl Drop for Attachment {
    fn drop(&mut self) {
        if let Some(allocation) = self.allocation.take() {
            self.dev.defer(Dead::Image { image: self.image, view: self.view, sampler: vk::Sampler::null(), allocation });
        }
    }
}
