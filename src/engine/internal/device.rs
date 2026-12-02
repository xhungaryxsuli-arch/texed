use super::Result;
use ash::vk::Handle;
use ash::{Entry, ext, khr, vk};
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme, Allocator, AllocatorCreateDesc};
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Hány frame-ig élhet még egy eldobott erőforrás (= frames in flight).
pub const FRAMES_IN_FLIGHT: usize = 2;

/// Eldobott GPU-erőforrás, amit csak akkor szabad felszabadítani, ha a GPU már nem használja.
pub enum Dead {
    Buffer(vk::Buffer, Allocation),
    Image { image: vk::Image, view: vk::ImageView, sampler: vk::Sampler, allocation: Allocation },
    Pipeline(vk::Pipeline),
    Shader {
        vert: vk::ShaderModule,
        frag: vk::ShaderModule,
        set_layouts: Vec<vk::DescriptorSetLayout>,
        pipeline_layout: vk::PipelineLayout,
    },
}

/// Instance + physical device + logical device + queue + surface + allokátor.
/// Minden más Vulkan-objektum `Arc<Device>`-ot tart, így a device garantáltan utoljára szabadul fel.
pub struct Device {
    pub entry: Entry,
    pub instance: ash::Instance,
    pub surface_loader: khr::surface::Instance,
    pub surface: vk::SurfaceKHR,
    pub physical: vk::PhysicalDevice,
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub queue_family: u32,
    /// A queue külső szinkront igényel: submit/present/feltöltés előtt ezt kell zárolni.
    pub queue_lock: Mutex<()>,
    pub limits: vk::PhysicalDeviceLimits,
    /// A bekapcsolt alap-feature-ök (pl. `multi_draw_indirect`).
    pub features: vk::PhysicalDeviceFeatures,
    frame: AtomicU64,
    graveyard: Mutex<Vec<(u64, Dead)>>,
    /// Eldobott shader-változatok azonosítói: a renderer törli a hozzájuk tartozó pipeline-okat.
    pub retired_shaders: Mutex<Vec<u64>>,
    /// `Option`, hogy a device előtt eldobható legyen.
    pub allocator: Mutex<Option<Allocator>>,
    pub gpu_name: String,
    debug: Option<(ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
}

unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _ty: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user: *mut std::ffi::c_void,
) -> vk::Bool32 {
    let msg = unsafe { CStr::from_ptr((*data).p_message) }.to_string_lossy();
    eprintln!("[vulkan {severity:?}] {msg}");
    vk::FALSE
}

impl Device {
    pub fn new(glfw: &glfw::Glfw, window: &glfw::PWindow) -> Result<Arc<Self>> {
        let entry = unsafe { Entry::load()? };

        // --- Instance -------------------------------------------------------------------
        let mut extensions: Vec<CString> = glfw
            .get_required_instance_extensions()
            .ok_or("A GLFW szerint nincs Vulkan támogatás")?
            .into_iter()
            .map(|s| CString::new(s).unwrap())
            .collect();

        let validation_layer = c"VK_LAYER_KHRONOS_validation";
        let use_validation = cfg!(debug_assertions)
            && unsafe { entry.enumerate_instance_layer_properties()? }
                .iter()
                .any(|l| l.layer_name_as_c_str().is_ok_and(|n| n == validation_layer));
        if use_validation {
            extensions.push(ext::debug_utils::NAME.to_owned());
        }
        let extension_ptrs: Vec<_> = extensions.iter().map(|e| e.as_ptr()).collect();
        let layer_ptrs = [validation_layer.as_ptr()];

        let app_info = vk::ApplicationInfo::default()
            .application_name(c"f")
            .api_version(vk::API_VERSION_1_3);
        let mut instance_info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_extension_names(&extension_ptrs);
        if use_validation {
            instance_info = instance_info.enabled_layer_names(&layer_ptrs);
        }
        let instance = unsafe { entry.create_instance(&instance_info, None)? };

        let debug = if use_validation {
            let loader = ext::debug_utils::Instance::new(&entry, &instance);
            let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
                .message_severity(
                    vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                        | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
                )
                .message_type(
                    vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                        | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                        | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
                )
                .pfn_user_callback(Some(debug_callback));
            let messenger = unsafe { loader.create_debug_utils_messenger(&info, None)? };
            Some((loader, messenger))
        } else {
            None
        };

        // --- Surface --------------------------------------------------------------------
        let instance_ptr = instance.handle().as_raw() as usize as glfw::ffi::VkInstance;
        let mut raw_surface: glfw::ffi::VkSurfaceKHR = std::ptr::null_mut();
        let result =
            unsafe { window.create_window_surface(instance_ptr, std::ptr::null(), &mut raw_surface) };
        if result != 0 {
            return Err(format!("vkCreateWindowSurface hiba: {result}").into());
        }
        let surface = vk::SurfaceKHR::from_raw(raw_surface as usize as u64);
        let surface_loader = khr::surface::Instance::new(&entry, &instance);

        // --- Physical device választás --------------------------------------------------
        let mut best: Option<(u32, vk::PhysicalDevice, u32)> = None;
        for physical in unsafe { instance.enumerate_physical_devices()? } {
            let props = unsafe { instance.get_physical_device_properties(physical) };
            if props.api_version < vk::API_VERSION_1_3 {
                continue;
            }

            let mut f13 = vk::PhysicalDeviceVulkan13Features::default();
            {
                let mut f2 = vk::PhysicalDeviceFeatures2::default().push_next(&mut f13);
                unsafe { instance.get_physical_device_features2(physical, &mut f2) };
            }
            if f13.dynamic_rendering == vk::FALSE || f13.synchronization2 == vk::FALSE {
                continue;
            }

            let has_swapchain = unsafe { instance.enumerate_device_extension_properties(physical)? }
                .iter()
                .any(|e| e.extension_name_as_c_str().is_ok_and(|n| n == khr::swapchain::NAME));
            if !has_swapchain {
                continue;
            }

            let families = unsafe { instance.get_physical_device_queue_family_properties(physical) };
            let physical_ptr = physical.as_raw() as usize as glfw::ffi::VkPhysicalDevice;
            let family = families.iter().enumerate().find_map(|(i, f)| {
                let ok = f.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                    && glfw.get_physical_device_presentation_support_raw(
                        instance_ptr,
                        physical_ptr,
                        i as u32,
                    );
                ok.then_some(i as u32)
            });
            let Some(family) = family else { continue };

            let score = match props.device_type {
                vk::PhysicalDeviceType::DISCRETE_GPU => 1000,
                vk::PhysicalDeviceType::INTEGRATED_GPU => 100,
                _ => 1,
            };
            if best.is_none_or(|(s, ..)| score > s) {
                best = Some((score, physical, family));
            }
        }
        let (_, physical, queue_family) =
            best.ok_or("Nincs Vulkan 1.3 (dynamic rendering + synchronization2) képes GPU")?;
        let gpu_name = unsafe { instance.get_physical_device_properties(physical) }
            .device_name_as_c_str()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        // --- Logical device -------------------------------------------------------------
        let priorities = [1.0f32];
        let queue_infos = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priorities)];
        let mut f13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);

        // Az alap-feature-ök közül azt kapcsoljuk be, amit a GPU tud és az API-nk használ.
        let supported = unsafe { instance.get_physical_device_features(physical) };
        let on = |flag: vk::Bool32| if flag == vk::TRUE { vk::TRUE } else { vk::FALSE };
        let features = vk::PhysicalDeviceFeatures {
            sampler_anisotropy: on(supported.sampler_anisotropy),
            fill_mode_non_solid: on(supported.fill_mode_non_solid),
            depth_clamp: on(supported.depth_clamp),
            depth_bias_clamp: on(supported.depth_bias_clamp),
            independent_blend: on(supported.independent_blend),
            multi_draw_indirect: on(supported.multi_draw_indirect),
            draw_indirect_first_instance: on(supported.draw_indirect_first_instance),
            // Shaderből írható storage buffer vertex és fragment szinten.
            vertex_pipeline_stores_and_atomics: on(supported.vertex_pipeline_stores_and_atomics),
            fragment_stores_and_atomics: on(supported.fragment_stores_and_atomics),
            ..Default::default()
        };
        let mut features2 = vk::PhysicalDeviceFeatures2::default().features(features).push_next(&mut f13);

        let device_extensions = [khr::swapchain::NAME.as_ptr()];
        let device_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_infos)
            .enabled_extension_names(&device_extensions)
            .push_next(&mut features2);
        let device = unsafe { instance.create_device(physical, &device_info, None)? };
        let queue = unsafe { device.get_device_queue(queue_family, 0) };

        let allocator = Allocator::new(&AllocatorCreateDesc {
            instance: instance.clone(),
            device: device.clone(),
            physical_device: physical,
            debug_settings: Default::default(),
            buffer_device_address: false,
            allocation_sizes: Default::default(),
        })?;

        let limits = unsafe { instance.get_physical_device_properties(physical) }.limits;

        Ok(Arc::new(Self {
            entry,
            instance,
            surface_loader,
            surface,
            physical,
            device,
            queue,
            queue_family,
            queue_lock: Mutex::new(()),
            limits,
            features,
            frame: AtomicU64::new(0),
            graveyard: Mutex::new(Vec::new()),
            retired_shaders: Mutex::new(Vec::new()),
            allocator: Mutex::new(Some(allocator)),
            gpu_name,
            debug,
        }))
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            for (_, dead) in std::mem::take(self.graveyard.get_mut().unwrap()) {
                self.destroy(dead);
            }
            drop(self.allocator.get_mut().unwrap().take());
            self.device.destroy_device(None);
            self.surface_loader.destroy_surface(self.surface, None);
            if let Some((loader, messenger)) = self.debug.take() {
                loader.destroy_debug_utils_messenger(messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

impl Device {
    /// Buffer létrehozása és memóriához kötése.
    pub fn create_buffer(
        &self,
        size: u64,
        usage: vk::BufferUsageFlags,
        location: MemoryLocation,
        name: &str,
    ) -> Result<(vk::Buffer, Allocation)> {
        let info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buffer = unsafe { self.device.create_buffer(&info, None)? };
        let requirements = unsafe { self.device.get_buffer_memory_requirements(buffer) };
        let allocation = self.allocator.lock().unwrap().as_mut().unwrap().allocate(
            &AllocationCreateDesc {
                name,
                requirements,
                location,
                linear: true,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            },
        )?;
        unsafe { self.device.bind_buffer_memory(buffer, allocation.memory(), allocation.offset())? };
        Ok((buffer, allocation))
    }

    /// Azonnali törlés: csak akkor, ha biztos, hogy a GPU nem használja (pl. staging buffer a várakozás után).
    pub fn destroy_buffer_now(&self, buffer: vk::Buffer, allocation: Allocation) {
        unsafe { self.device.destroy_buffer(buffer, None) };
        let _ = self.allocator.lock().unwrap().as_mut().unwrap().free(allocation);
    }

    /// Késleltetett törlés: a frame-ek lefutása után szabadul fel.
    pub fn defer(&self, dead: Dead) {
        let tag = self.frame.load(Ordering::Relaxed);
        self.graveyard.lock().unwrap().push((tag, dead));
    }

    /// Frame elején hívandó, a frame fence-ének megvárása után.
    pub fn collect_garbage(&self) {
        let now = self.frame.fetch_add(1, Ordering::Relaxed) + 1;
        let mut dead_now = Vec::new();
        {
            let mut yard = self.graveyard.lock().unwrap();
            let mut i = 0;
            while i < yard.len() {
                if yard[i].0 + FRAMES_IN_FLIGHT as u64 <= now {
                    dead_now.push(yard.swap_remove(i).1);
                } else {
                    i += 1;
                }
            }
        }
        for dead in dead_now {
            unsafe { self.destroy(dead) };
        }
    }

    unsafe fn destroy(&self, dead: Dead) {
        let d = &self.device;
        match dead {
            Dead::Buffer(buffer, allocation) => {
                unsafe { d.destroy_buffer(buffer, None) };
                let _ = self.allocator.lock().unwrap().as_mut().unwrap().free(allocation);
            }
            Dead::Image { image, view, sampler, allocation } => {
                unsafe {
                    d.destroy_sampler(sampler, None);
                    d.destroy_image_view(view, None);
                    d.destroy_image(image, None);
                }
                let _ = self.allocator.lock().unwrap().as_mut().unwrap().free(allocation);
            }
            Dead::Pipeline(pipeline) => unsafe { d.destroy_pipeline(pipeline, None) },
            Dead::Shader { vert, frag, set_layouts, pipeline_layout } => unsafe {
                d.destroy_pipeline_layout(pipeline_layout, None);
                for layout in set_layouts {
                    d.destroy_descriptor_set_layout(layout, None);
                }
                d.destroy_shader_module(vert, None);
                d.destroy_shader_module(frag, None);
            },
        }
    }

    /// Egyszeri command buffer rögzítése és lefuttatása, megvárva a végét (feltöltésekhez).
    pub fn one_time_submit(&self, record: impl FnOnce(vk::CommandBuffer)) -> Result<()> {
        let d = &self.device;
        unsafe {
            let pool = d.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(self.queue_family)
                    .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                None,
            )?;
            let cmd = d.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            record(cmd);
            d.end_command_buffer(cmd)?;

            let fence = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
            {
                let _guard = self.queue_lock.lock().unwrap();
                let cmds = [cmd];
                d.queue_submit(self.queue, &[vk::SubmitInfo::default().command_buffers(&cmds)], fence)?;
            }
            d.wait_for_fences(&[fence], true, u64::MAX)?;
            d.destroy_fence(fence, None);
            d.destroy_command_pool(pool, None);
        }
        Ok(())
    }
}
