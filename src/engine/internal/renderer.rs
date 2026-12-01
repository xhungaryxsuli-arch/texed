use super::Result;
use super::depth::{DEPTH_FORMAT, DepthBuffer};
use super::device::{Dead, Device, FRAMES_IN_FLIGHT};
use super::pipeline::{State, create_pipeline};
use super::resources::{Buffer, Mips, Texture, TextureDesc};
use super::shader::{BindingKind, Shader};
use super::swapchain::{Swapchain, color_range};
use super::target::RenderTarget;
use super::vertex::VertexLayout;
use ash::vk;
use bevy_math::UVec2;
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::Allocation;
use std::collections::HashMap;
use std::sync::Arc;

const RING_SIZE: u64 = 4 * 1024 * 1024;
const MAX_SETS: u32 = 4096;

/// Frame-enként újrahasznosított, host-látható bump allokátor a uniform adatoknak.
struct Ring {
    buffer: vk::Buffer,
    allocation: Option<Allocation>,
    offset: u64,
}

struct FrameData {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    image_available: vk::Semaphore,
    descriptor_pool: vk::DescriptorPool,
    ring: Ring,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct PipelineKey {
    shader: u64,
    layout: Option<VertexLayout>,
    state: State,
    color_format: vk::Format,
    /// `UNDEFINED`, ha a pass-nak nincs mélységi csatolmánya.
    depth_format: vk::Format,
}

/// Egy rajzolás paraméterei. A ritkán változó mezőket a `..default()` tölti ki.
#[derive(Clone, Copy)]
pub struct DrawDesc<'a> {
    pub vertex_buffer: Option<&'a Buffer>,
    /// Ha meg van adva, indexelt rajzolás történik.
    pub index_buffer: Option<&'a Buffer>,
    /// Vertexek (vagy indexek) száma.
    pub count: u32,
    pub first: u32,
    pub base_vertex: i32,
    pub instances: u32,
    pub first_instance: u32,
}

impl Default for DrawDesc<'_> {
    fn default() -> Self {
        Self {
            vertex_buffer: None,
            index_buffer: None,
            count: 0,
            first: 0,
            base_vertex: 0,
            instances: 1,
            first_instance: 0,
        }
    }
}

/// Épp nyitott rendering.
enum Open {
    Swapchain,
    Target(RenderTarget),
}

/// A frame-ben épp rögzített állapot.
struct Current {
    image_index: u32,
    /// Rajzoltunk-e már a swapchain képre ebben a frame-ben (az első nyitás törli, a további tölti).
    swap_started: bool,
    open: Option<Open>,
}

/// Swapchain + frame-ek + command buffer rögzítés. A `Graphics` Mutex mögött tartja.
pub struct Renderer {
    dev: Arc<Device>,
    swapchain: Swapchain,
    frames: Vec<FrameData>,
    frame_index: usize,
    current: Option<Current>,
    vsync: bool,
    size: (u32, u32),
    needs_recreate: bool,
    clear_color: [f32; 4],
    clear_depth: f32,
    depth: DepthBuffer,
    /// A rajzolás célpontja: `None` a swapchain.
    active: Option<RenderTarget>,
    pipelines: HashMap<PipelineKey, vk::Pipeline>,
    state: State,
    /// Alapértelmezett textúra, ha a shader egyik textúrája nincs beállítva.
    white: Texture,
}

impl Renderer {
    pub fn new(dev: &Arc<Device>, size: (u32, u32), vsync: bool) -> Result<Self> {
        let swapchain = Swapchain::new(dev, size, vsync, None)?;
        let depth = DepthBuffer::new(dev, swapchain.extent)?;
        let d = &dev.device;
        let mut frames = Vec::new();
        for _ in 0..FRAMES_IN_FLIGHT {
            let pool = unsafe {
                d.create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .queue_family_index(dev.queue_family)
                        .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                    None,
                )?
            };
            let cmd = unsafe {
                d.allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )?[0]
            };
            let fence = unsafe {
                d.create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )?
            };
            let image_available =
                unsafe { d.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)? };
            let sizes = [
                vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER, descriptor_count: MAX_SETS },
                vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: MAX_SETS },
                vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLER, descriptor_count: MAX_SETS },
            ];
            let descriptor_pool = unsafe {
                d.create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default().max_sets(MAX_SETS).pool_sizes(&sizes),
                    None,
                )?
            };
            let (ring_buffer, ring_alloc) = dev.create_buffer(
                RING_SIZE,
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                MemoryLocation::CpuToGpu,
                "uniform ring",
            )?;
            frames.push(FrameData {
                pool,
                cmd,
                fence,
                image_available,
                descriptor_pool,
                ring: Ring { buffer: ring_buffer, allocation: Some(ring_alloc), offset: 0 },
            });
        }
        let white = Texture::create(
            dev,
            TextureDesc { size: UVec2::ONE, data: Some(&[255; 4]), mips: Mips::None, ..Default::default() },
        )?;
        Ok(Self {
            dev: dev.clone(),
            swapchain,
            frames,
            frame_index: 0,
            current: None,
            vsync,
            size,
            needs_recreate: false,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            clear_depth: 1.0,
            depth,
            active: None,
            pipelines: HashMap::new(),
            state: State::default(),
            white,
        })
    }

    pub fn extent(&self) -> (u32, u32) {
        (self.swapchain.extent.width, self.swapchain.extent.height)
    }

    fn recreate(&mut self, size: (u32, u32)) -> Result<()> {
        unsafe { self.dev.device.device_wait_idle()? };
        let new = Swapchain::new(&self.dev, size, self.vsync, Some(&self.swapchain))?;
        self.depth = DepthBuffer::new(&self.dev, new.extent)?;
        self.swapchain = new; // a régi itt szabadul fel
        self.size = size;
        self.needs_recreate = false;
        Ok(())
    }

    /// Frame kezdete: várakozás az előző használatra, kép lekérése, command buffer nyitása.
    /// `false`, ha most nem lehet rajzolni (pl. minimalizált ablak).
    pub fn begin_frame(&mut self, size: (u32, u32)) -> bool {
        if size.0 == 0 || size.1 == 0 {
            return false;
        }
        if (self.needs_recreate || size != self.size) && self.recreate(size).is_err() {
            return false;
        }

        let d = &self.dev.device;
        let frame = &self.frames[self.frame_index];
        unsafe {
            d.wait_for_fences(&[frame.fence], true, u64::MAX).expect("fence wait");
        }
        // A frame slot GPU-munkája kész: törölhető, ami már senkié, és újrahasznosíthatók az allokátorok.
        self.dev.collect_garbage();
        // Eldobott shader-változatok pipeline-jai (a GPU még használhatja őket: késleltetett törlés).
        let retired = std::mem::take(&mut *self.dev.retired_shaders.lock().unwrap());
        if !retired.is_empty() {
            let dev = &self.dev;
            self.pipelines.retain(|key, pipeline| {
                let dead = retired.contains(&key.shader);
                if dead {
                    dev.defer(Dead::Pipeline(*pipeline));
                }
                !dead
            });
        }
        unsafe {
            d.reset_descriptor_pool(frame.descriptor_pool, vk::DescriptorPoolResetFlags::empty())
                .expect("descriptor pool reset");
        }
        self.frames[self.frame_index].ring.offset = 0;
        let frame = &self.frames[self.frame_index];

        let acquired = unsafe {
            self.swapchain.loader.acquire_next_image(
                self.swapchain.handle,
                u64::MAX,
                frame.image_available,
                vk::Fence::null(),
            )
        };
        let image_index = match acquired {
            Ok((index, suboptimal)) => {
                self.needs_recreate |= suboptimal;
                index
            }
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.needs_recreate = true;
                return false;
            }
            Err(e) => panic!("vkAcquireNextImageKHR: {e}"),
        };

        unsafe {
            d.reset_fences(&[frame.fence]).expect("fence reset");
            d.reset_command_pool(frame.pool, vk::CommandPoolResetFlags::empty())
                .expect("pool reset");
            d.begin_command_buffer(
                frame.cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .expect("begin command buffer");
        }
        self.active = None;
        self.current = Some(Current { image_index, swap_started: false, open: None });
        true
    }

    /// Frame vége: lezárja a renderelést, submit, present.
    pub fn end_frame(&mut self) {
        if self.current.is_none() {
            return;
        }
        // Mindig a swapchainen fejezzük be, még ha egy target aktív maradt is.
        self.set_target(None);
        if !self.current.as_ref().unwrap().swap_started {
            self.ensure_rendering(None, None);
        }
        self.end_pass();
        let current = self.current.take().unwrap();
        let d = &self.dev.device;
        let frame = &self.frames[self.frame_index];
        let image = self.swapchain.images[current.image_index as usize];

        unsafe {
            image_barrier(
                d,
                frame.cmd,
                image,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::ImageLayout::PRESENT_SRC_KHR,
                vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
                vk::PipelineStageFlags2::NONE,
                vk::AccessFlags2::NONE,
            );
            d.end_command_buffer(frame.cmd).expect("end command buffer");

            let render_finished = self.swapchain.render_finished[current.image_index as usize];
            let wait = [vk::SemaphoreSubmitInfo::default()
                .semaphore(frame.image_available)
                .stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)];
            let signal = [vk::SemaphoreSubmitInfo::default()
                .semaphore(render_finished)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
            let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(frame.cmd)];
            let submit = vk::SubmitInfo2::default()
                .wait_semaphore_infos(&wait)
                .command_buffer_infos(&cmds)
                .signal_semaphore_infos(&signal);
            let _queue = self.dev.queue_lock.lock().unwrap();
            d.queue_submit2(self.dev.queue, &[submit], frame.fence).expect("queue submit");

            let swapchains = [self.swapchain.handle];
            let indices = [current.image_index];
            let waits = [render_finished];
            let present = vk::PresentInfoKHR::default()
                .wait_semaphores(&waits)
                .swapchains(&swapchains)
                .image_indices(&indices);
            match self.swapchain.loader.queue_present(self.dev.queue, &present) {
                Ok(suboptimal) => self.needs_recreate |= suboptimal,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => self.needs_recreate = true,
                Err(e) => panic!("vkQueuePresentKHR: {e}"),
            }
        }
        self.frame_index = (self.frame_index + 1) % FRAMES_IN_FLIGHT;
    }

    /// Törlés. Ha még nem kezdődött a rendering, ez nyitja meg a megadott értékekkel,
    /// különben a már rajzolt tartalmat törli. A mélység törlése a következő mélységi tesztek előtt kell.
    pub fn clear(&mut self, color: Option<[f32; 4]>, depth: Option<f32>) {
        let Some(current) = &self.current else { return };
        if current.open.is_none() {
            self.ensure_rendering(color, depth);
            return;
        }

        let mut attachments = Vec::new();
        if let Some(c) = color {
            attachments.push(vk::ClearAttachment {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                color_attachment: 0,
                clear_value: vk::ClearValue { color: vk::ClearColorValue { float32: c } },
            });
        }
        if let Some(d) = depth.filter(|_| self.pass_depth_format() != vk::Format::UNDEFINED) {
            attachments.push(vk::ClearAttachment {
                aspect_mask: vk::ImageAspectFlags::DEPTH,
                color_attachment: 0,
                clear_value: vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue { depth: d, stencil: 0 },
                },
            });
        }
        if attachments.is_empty() {
            return;
        }
        let rect = vk::ClearRect {
            rect: vk::Rect2D { offset: vk::Offset2D::default(), extent: self.pass_extent() },
            base_array_layer: 0,
            layer_count: 1,
        };
        unsafe {
            self.dev.device.cmd_clear_attachments(self.frames[self.frame_index].cmd, &attachments, &[rect]);
        }
    }

    /// A rajzolás célpontjának váltása. `None`: a swapchain. A nyitott rendering lezárul.
    pub fn set_target(&mut self, target: Option<RenderTarget>) {
        self.end_pass();
        self.active = target;
    }

    fn pass_extent(&self) -> vk::Extent2D {
        match &self.active {
            Some(rt) => vk::Extent2D { width: rt.size().x, height: rt.size().y },
            None => self.swapchain.extent,
        }
    }

    fn pass_color_format(&self) -> vk::Format {
        match &self.active {
            Some(rt) => rt.0.color.0.format,
            None => self.swapchain.format,
        }
    }

    fn pass_depth_format(&self) -> vk::Format {
        match &self.active {
            Some(rt) if rt.0.depth.is_none() => vk::Format::UNDEFINED,
            _ => DEPTH_FORMAT,
        }
    }

    pub fn set_state(&mut self, state: State) {
        self.state = state;
    }

    pub fn format(&self) -> vk::Format {
        self.swapchain.format
    }

    /// Egy rajzolás rögzítése: pipeline keresés, uniformok feltöltése, descriptor set, bind, draw.
    pub fn draw(&mut self, shader: &Shader, desc: &DrawDesc) {
        if self.current.is_none() {
            return;
        }
        self.ensure_rendering(None, None);

        // Egyetlen zárral: a változat és az értékei konzisztensek (újratöltés közben is).
        let sstate = shader.0.state.lock().unwrap();
        let sh = &sstate.inner.clone();
        let layout = desc.vertex_buffer.and_then(|b| b.0.layout.as_ref());
        let color_format = self.pass_color_format();
        let depth_format = self.pass_depth_format();
        // Mélységi csatolmány nélkül a mélységi állapot értelmetlen: ne képezzen külön pipeline-t.
        let mut state = self.state;
        if depth_format == vk::Format::UNDEFINED {
            state.depth = None;
        }
        let key = PipelineKey { shader: sh.id, layout: layout.cloned(), state, color_format, depth_format };
        if !self.pipelines.contains_key(&key) {
            let pipeline = create_pipeline(&self.dev, sh, layout, &state, color_format, depth_format)
                .unwrap_or_else(|e| panic!("pipeline létrehozása: {e}"));
            self.pipelines.insert(key.clone(), pipeline);
        }
        let pipeline = self.pipelines[&key];

        let d = &self.dev.device;
        let frame = &mut self.frames[self.frame_index];
        let set = unsafe {
            let layouts = [sh.set_layout];
            d.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(frame.descriptor_pool)
                    .set_layouts(&layouts),
            )
            .expect("descriptor pool betelt (túl sok draw egy frame-ben)")[0]
        };

        // Az infók előbb gyűlnek, hogy a write-ok stabil címekre mutassanak.
        enum Info {
            Buffer(usize),
            Image(usize),
            Sampler(usize),
        }
        let align = self.dev.limits.min_uniform_buffer_offset_alignment.max(1);
        let mut buffer_infos = Vec::new();
        let mut image_infos = Vec::new();
        let mut plan = Vec::new();

        for b in &sh.bindings {
            match &b.kind {
                BindingKind::Uniform { block, size } => {
                    let size = *size as u64;
                    let offset = frame.ring.offset.div_ceil(align) * align;
                    assert!(offset + size <= RING_SIZE, "a uniform ring buffer betelt");
                    let slice = frame.ring.allocation.as_mut().unwrap().mapped_slice_mut().unwrap();
                    slice[offset as usize..(offset + size) as usize].copy_from_slice(&sstate.blocks[*block]);
                    frame.ring.offset = offset + size;
                    plan.push((b.binding, Info::Buffer(buffer_infos.len())));
                    buffer_infos.push(vk::DescriptorBufferInfo { buffer: frame.ring.buffer, offset, range: size });
                }
                BindingKind::Texture => {
                    let tex = sstate.textures.get(&b.name).unwrap_or(&self.white);
                    debug_assert!(
                        !self.active.as_ref().is_some_and(|rt| Arc::ptr_eq(&rt.0.color.0, &tex.0)),
                        "a(z) `{}` textúra a render target színe, amibe épp rajzolsz (feedback loop)",
                        b.name
                    );
                    plan.push((b.binding, Info::Image(image_infos.len())));
                    image_infos.push(vk::DescriptorImageInfo {
                        sampler: vk::Sampler::null(),
                        image_view: tex.0.view,
                        image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    });
                }
                BindingKind::Sampler => {
                    // A shader létrehozásakor ellenőrzött: a név `<textúra>_sampler`.
                    let tex_name = b.name.strip_suffix("_sampler").unwrap();
                    let tex_binding = sh
                        .bindings
                        .iter()
                        .find(|t| matches!(t.kind, BindingKind::Texture) && t.name == tex_name)
                        .unwrap()
                        .binding;
                    let tex = sstate.textures.get(tex_name).unwrap_or(&self.white);
                    plan.push((b.binding, Info::Sampler(image_infos.len())));
                    image_infos.push(vk::DescriptorImageInfo {
                        sampler: tex.0.sampler,
                        image_view: vk::ImageView::null(),
                        image_layout: vk::ImageLayout::UNDEFINED,
                    });
                }
            }
        }
        drop(sstate);

        let writes: Vec<_> = plan
            .iter()
            .map(|(binding, info)| {
                let write = vk::WriteDescriptorSet::default().dst_set(set).dst_binding(*binding);
                match info {
                    Info::Buffer(i) => write
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .buffer_info(std::slice::from_ref(&buffer_infos[*i])),
                    Info::Image(i) => write
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(std::slice::from_ref(&image_infos[*i])),
                    Info::Sampler(i) => write
                        .descriptor_type(vk::DescriptorType::SAMPLER)
                        .image_info(std::slice::from_ref(&image_infos[*i])),
                }
            })
            .collect();

        let cmd = frame.cmd;
        unsafe {
            d.update_descriptor_sets(&writes, &[]);
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            d.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                sh.pipeline_layout,
                0,
                &[set],
                &[],
            );
            if let Some(vb) = desc.vertex_buffer {
                d.cmd_bind_vertex_buffers(cmd, 0, &[vb.0.buffer], &[0]);
            }
            if let Some(ib) = desc.index_buffer {
                d.cmd_bind_index_buffer(cmd, ib.0.buffer, 0, ib.0.index_type);
                d.cmd_draw_indexed(
                    cmd,
                    desc.count,
                    desc.instances,
                    desc.first,
                    desc.base_vertex,
                    desc.first_instance,
                );
            } else {
                d.cmd_draw(cmd, desc.count, desc.instances, desc.first, desc.first_instance);
            }
        }
    }

    /// Lezárja a nyitott renderinget; target esetén a színét visszaviszi `SHADER_READ_ONLY` layoutba,
    /// hogy textúraként mintavételezhető legyen.
    fn end_pass(&mut self) {
        let Some(current) = &mut self.current else { return };
        let Some(open) = current.open.take() else { return };
        let d = &self.dev.device;
        let cmd = self.frames[self.frame_index].cmd;
        unsafe {
            d.cmd_end_rendering(cmd);
            if let Open::Target(rt) = open {
                image_barrier(
                    d,
                    cmd,
                    rt.0.color.0.image,
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                    vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
                    vk::PipelineStageFlags2::VERTEX_SHADER | vk::PipelineStageFlags2::FRAGMENT_SHADER,
                    vk::AccessFlags2::SHADER_SAMPLED_READ,
                );
            }
        }
    }

    /// Megnyitja a dynamic renderinget az aktív célpontra, ha még nem fut. A megadott törlési
    /// értékek felülírják az alapviselkedést (az első swapchain-nyitás mindig töröl, a többi tölt).
    fn ensure_rendering(&mut self, clear_color: Option<[f32; 4]>, clear_depth: Option<f32>) {
        let extent = self.pass_extent();
        let Some(current) = &mut self.current else { return };
        if current.open.is_some() {
            return;
        }

        let d = &self.dev.device;
        let cmd = self.frames[self.frame_index].cmd;

        let color_view;
        let color_op;
        let color_value;
        let mut depth_attachment = None; // (view, load op, clear value)

        unsafe {
            match self.active.clone() {
                None => {
                    let first = !current.swap_started;
                    current.swap_started = true;
                    current.open = Some(Open::Swapchain);
                    let image = self.swapchain.images[current.image_index as usize];
                    color_view = self.swapchain.views[current.image_index as usize];

                    // Új frame-ben a kép tartalma eldobható, újranyitáskor megmarad.
                    image_barrier(
                        d,
                        cmd,
                        image,
                        if first { vk::ImageLayout::UNDEFINED } else { vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL },
                        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                        vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                        if first { vk::AccessFlags2::NONE } else { vk::AccessFlags2::COLOR_ATTACHMENT_WRITE },
                        vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                        vk::AccessFlags2::COLOR_ATTACHMENT_READ | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
                    );
                    depth_barrier(d, cmd, self.depth.image, first);

                    if first {
                        color_op = vk::AttachmentLoadOp::CLEAR;
                        color_value = clear_color.unwrap_or(self.clear_color);
                        depth_attachment = Some((
                            self.depth.view,
                            vk::AttachmentLoadOp::CLEAR,
                            clear_depth.unwrap_or(self.clear_depth),
                        ));
                    } else {
                        color_op = if clear_color.is_some() { vk::AttachmentLoadOp::CLEAR } else { vk::AttachmentLoadOp::LOAD };
                        color_value = clear_color.unwrap_or(self.clear_color);
                        depth_attachment = Some((
                            self.depth.view,
                            if clear_depth.is_some() { vk::AttachmentLoadOp::CLEAR } else { vk::AttachmentLoadOp::LOAD },
                            clear_depth.unwrap_or(self.clear_depth),
                        ));
                    }
                }
                Some(rt) => {
                    color_view = rt.0.color.0.view;
                    // A target színe nyugalmi állapotban SHADER_READ_ONLY; a tartalma megmarad.
                    image_barrier(
                        d,
                        cmd,
                        rt.0.color.0.image,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                        vk::PipelineStageFlags2::VERTEX_SHADER | vk::PipelineStageFlags2::FRAGMENT_SHADER,
                        vk::AccessFlags2::NONE,
                        vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                        vk::AccessFlags2::COLOR_ATTACHMENT_READ | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
                    );
                    color_op = if clear_color.is_some() { vk::AttachmentLoadOp::CLEAR } else { vk::AttachmentLoadOp::LOAD };
                    color_value = clear_color.unwrap_or([0.0; 4]);

                    if let Some(depth) = &rt.0.depth {
                        let first = !rt.0.depth_used.swap(true, std::sync::atomic::Ordering::Relaxed);
                        depth_barrier(d, cmd, depth.image, first);
                        let op = if first || clear_depth.is_some() {
                            vk::AttachmentLoadOp::CLEAR
                        } else {
                            vk::AttachmentLoadOp::LOAD
                        };
                        depth_attachment = Some((depth.view, op, clear_depth.unwrap_or(1.0)));
                    }
                    current.open = Some(Open::Target(rt));
                }
            }

            let color = [vk::RenderingAttachmentInfo::default()
                .image_view(color_view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(color_op)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue { color: vk::ClearColorValue { float32: color_value } })];
            let depth_info = depth_attachment.map(|(view, op, value)| {
                vk::RenderingAttachmentInfo::default()
                    .image_view(view)
                    .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                    .load_op(op)
                    .store_op(vk::AttachmentStoreOp::STORE)
                    .clear_value(vk::ClearValue {
                        depth_stencil: vk::ClearDepthStencilValue { depth: value, stencil: 0 },
                    })
            });
            let mut info = vk::RenderingInfo::default()
                .render_area(vk::Rect2D { offset: vk::Offset2D::default(), extent })
                .layer_count(1)
                .color_attachments(&color);
            if let Some(depth_info) = &depth_info {
                info = info.depth_attachment(depth_info);
            }
            d.cmd_begin_rendering(cmd, &info);

            // Negatív magasságú viewport: a Vulkan Y-lefelé clip-terét a GL-szerű (Y felfelé)
            // mátrixokhoz igazítja.
            let viewport = vk::Viewport {
                x: 0.0,
                y: extent.height as f32,
                width: extent.width as f32,
                height: -(extent.height as f32),
                min_depth: 0.0,
                max_depth: 1.0,
            };
            d.cmd_set_viewport(cmd, 0, &[viewport]);
            d.cmd_set_scissor(cmd, 0, &[vk::Rect2D { offset: vk::Offset2D::default(), extent }]);
        }
    }
}

/// Mélységi kép barrier: `first` esetén a tartalom eldobható (UNDEFINED), különben a layout megmarad.
unsafe fn depth_barrier(d: &ash::Device, cmd: vk::CommandBuffer, image: vk::Image, first: bool) {
    let stages = vk::PipelineStageFlags2::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS;
    let barriers = [vk::ImageMemoryBarrier2::default()
        .old_layout(if first { vk::ImageLayout::UNDEFINED } else { vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL })
        .new_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
        .src_stage_mask(stages)
        .src_access_mask(vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE)
        .dst_stage_mask(stages)
        .dst_access_mask(
            vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_READ | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE,
        )
        .image(image)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::DEPTH,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        })];
    unsafe { d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&barriers)) };
}

#[allow(clippy::too_many_arguments)]
unsafe fn image_barrier(
    d: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    old: vk::ImageLayout,
    new: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags2,
    src_access: vk::AccessFlags2,
    dst_stage: vk::PipelineStageFlags2,
    dst_access: vk::AccessFlags2,
) {
    let barrier = vk::ImageMemoryBarrier2::default()
        .old_layout(old)
        .new_layout(new)
        .src_stage_mask(src_stage)
        .src_access_mask(src_access)
        .dst_stage_mask(dst_stage)
        .dst_access_mask(dst_access)
        .image(image)
        .subresource_range(color_range());
    let barriers = [barrier];
    let dep = vk::DependencyInfo::default().image_memory_barriers(&barriers);
    unsafe { d.cmd_pipeline_barrier2(cmd, &dep) };
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let d = &self.dev.device;
        unsafe {
            let _ = d.device_wait_idle();
            for (_, pipeline) in self.pipelines.drain() {
                d.destroy_pipeline(pipeline, None);
            }
            for f in &mut self.frames {
                if let Some(allocation) = f.ring.allocation.take() {
                    self.dev.destroy_buffer_now(f.ring.buffer, allocation);
                }
                d.destroy_descriptor_pool(f.descriptor_pool, None);
                d.destroy_semaphore(f.image_available, None);
                d.destroy_fence(f.fence, None);
                d.destroy_command_pool(f.pool, None);
            }
        }
    }
}
