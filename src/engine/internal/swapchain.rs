use super::Result;
use super::device::Device;
use ash::{khr, vk};
use std::sync::Arc;

pub struct Swapchain {
    dev: Arc<Device>,
    pub loader: khr::swapchain::Device,
    pub handle: vk::SwapchainKHR,
    pub images: Vec<vk::Image>,
    pub views: Vec<vk::ImageView>,
    /// Képenként egy: a present ezt várja meg.
    pub render_finished: Vec<vk::Semaphore>,
    pub format: vk::Format,
    pub extent: vk::Extent2D,
}

impl Swapchain {
    pub fn new(
        dev: &Arc<Device>,
        size: (u32, u32),
        vsync: bool,
        old: Option<&Swapchain>,
    ) -> Result<Self> {
        let loader = khr::swapchain::Device::new(&dev.instance, &dev.device);
        let sl = &dev.surface_loader;
        let (phys, surface) = (dev.physical, dev.surface);

        let caps = unsafe { sl.get_physical_device_surface_capabilities(phys, surface)? };
        let formats = unsafe { sl.get_physical_device_surface_formats(phys, surface)? };
        let modes = unsafe { sl.get_physical_device_surface_present_modes(phys, surface)? };

        let surface_format = formats
            .iter()
            .copied()
            .find(|f| {
                matches!(f.format, vk::Format::B8G8R8A8_SRGB | vk::Format::R8G8B8A8_SRGB)
                    && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
            })
            .unwrap_or(formats[0]);

        let present_mode = if vsync {
            vk::PresentModeKHR::FIFO
        } else if modes.contains(&vk::PresentModeKHR::MAILBOX) {
            vk::PresentModeKHR::MAILBOX
        } else if modes.contains(&vk::PresentModeKHR::IMMEDIATE) {
            vk::PresentModeKHR::IMMEDIATE
        } else {
            vk::PresentModeKHR::FIFO
        };

        let extent = if caps.current_extent.width != u32::MAX {
            caps.current_extent
        } else {
            vk::Extent2D {
                width: size.0.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                height: size.1.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
            }
        };

        let mut image_count = caps.min_image_count + 1;
        if caps.max_image_count > 0 {
            image_count = image_count.min(caps.max_image_count);
        }
        let composite_alpha = if caps.supported_composite_alpha.contains(vk::CompositeAlphaFlagsKHR::OPAQUE) {
            vk::CompositeAlphaFlagsKHR::OPAQUE
        } else {
            vk::CompositeAlphaFlagsKHR::INHERIT
        };

        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count(image_count)
            .image_format(surface_format.format)
            .image_color_space(surface_format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(caps.current_transform)
            .composite_alpha(composite_alpha)
            .present_mode(present_mode)
            .clipped(true)
            .old_swapchain(old.map_or(vk::SwapchainKHR::null(), |o| o.handle));
        let handle = unsafe { loader.create_swapchain(&info, None)? };

        let images = unsafe { loader.get_swapchain_images(handle)? };
        let views = images
            .iter()
            .map(|&image| {
                let info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(surface_format.format)
                    .subresource_range(color_range());
                unsafe { dev.device.create_image_view(&info, None) }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let render_finished = images
            .iter()
            .map(|_| unsafe { dev.device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) })
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            dev: dev.clone(),
            loader,
            handle,
            images,
            views,
            render_finished,
            format: surface_format.format,
            extent,
        })
    }
}

pub fn color_range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        unsafe {
            for &s in &self.render_finished {
                self.dev.device.destroy_semaphore(s, None);
            }
            for &v in &self.views {
                self.dev.device.destroy_image_view(v, None);
            }
            self.loader.destroy_swapchain(self.handle, None);
        }
    }
}
