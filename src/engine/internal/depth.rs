use super::Result;
use super::device::{Dead, Device};
use ash::vk;
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme};
use std::sync::Arc;

pub const DEPTH_FORMAT: vk::Format = vk::Format::D32_SFLOAT;

/// Mélységi kép (swapchain-méretű vagy render targeté). Eldobáskor késleltetve szabadul fel.
pub struct DepthBuffer {
    dev: Arc<Device>,
    pub image: vk::Image,
    pub view: vk::ImageView,
    allocation: Option<Allocation>,
}

impl DepthBuffer {
    pub fn new(dev: &Arc<Device>, extent: vk::Extent2D) -> Result<Self> {
        let props = unsafe {
            dev.instance.get_physical_device_format_properties(dev.physical, DEPTH_FORMAT)
        };
        if !props.optimal_tiling_features.contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT) {
            return Err("A GPU nem támogatja a D32_SFLOAT mélységi formátumot".into());
        }

        let d = &dev.device;
        let image = unsafe {
            d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(DEPTH_FORMAT)
                    .extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?
        };
        let requirements = unsafe { d.get_image_memory_requirements(image) };
        let allocation = dev.allocator.lock().unwrap().as_mut().unwrap().allocate(&AllocationCreateDesc {
            name: "depth buffer",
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
                    .format(DEPTH_FORMAT)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::DEPTH,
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

impl Drop for DepthBuffer {
    fn drop(&mut self) {
        if let Some(allocation) = self.allocation.take() {
            self.dev.defer(Dead::Image {
                image: self.image,
                view: self.view,
                sampler: vk::Sampler::null(),
                allocation,
            });
        }
    }
}
