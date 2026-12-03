use super::Result;
use super::device::Device;
use super::input::{Cursor, TextInput, WindowFocused, WindowResized};
use super::pipeline::State;
use super::renderer::{DrawDesc, Indirect, Renderer};
use super::resources::{Buffer, BufferDesc, Texture, TextureDesc};
use super::shader::{Shader, ShaderShared, ShaderSource};
use super::target::{RenderTarget, RenderTargetDesc};
use super::window::{Window, WindowDesc};
use bevy_app::{App, AppExit, Plugin, PluginsState};
use bevy_ecs::prelude::*;
use bevy_input::InputPlugin;
use bevy_math::{UVec2, Vec4, uvec2};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// Mit töröljön a `Graphics::clear`. `None` mező: azt nem érinti.
#[derive(Clone, Copy, Debug)]
pub struct Clear {
    pub color: Option<Vec4>,
    pub depth: Option<f32>,
}

impl Default for Clear {
    fn default() -> Self {
        Self { color: Some(Vec4::new(0.0, 0.0, 0.0, 1.0)), depth: Some(1.0) }
    }
}

/// A grafika belépési pontja: ablak + Vulkan context egyben. Olcsón klónozható és `Send + Sync`,
/// ezért Bevy-resource, a rendszerek `Res<Graphics>`-ként érik el.
#[derive(Resource, Clone)]
pub struct Graphics(Arc<Inner>);

struct Inner {
    // A mezők sorrendje számít: a renderer előbb szabadul fel, mint a device.
    renderer: Mutex<Renderer>,
    dev: Arc<Device>,
    /// A létrehozott shaderek (gyenge hivatkozás), az újratöltéshez.
    shaders: Mutex<Vec<Weak<ShaderShared>>>,
    last_reload_poll: Mutex<Instant>,
}

/// Milyen gyakran nézi meg a fájlok módosítási idejét a debug build automatikus újratöltése.
const RELOAD_POLL_INTERVAL: Duration = Duration::from_millis(250);

impl Graphics {
    fn new(window: &Window, desc: &WindowDesc) -> Result<Self> {
        let dev = Device::new(&window.glfw, &window.window)?;
        eprintln!("[gfx] GPU: {}", dev.gpu_name);
        let renderer = Renderer::new(&dev, window.framebuffer_size(), desc.vsync, desc.msaa)?;
        Ok(Self(Arc::new(Inner {
            renderer: Mutex::new(renderer),
            dev,
            shaders: Mutex::new(Vec::new()),
            last_reload_poll: Mutex::new(Instant::now()),
        })))
    }

    /// A swapchain aktuális mérete pixelben.
    pub fn size(&self) -> UVec2 {
        let (w, h) = self.0.renderer.lock().unwrap().extent();
        uvec2(w, h)
    }

    /// A GPU neve (diagnosztikához).
    pub fn gpu_name(&self) -> &str {
        &self.0.dev.gpu_name
    }

    /// `glClear`: törli a színt és/vagy a mélységet. A `..default()` mindkettőt törli (fekete, 1.0).
    pub fn clear(&self, clear: Clear) {
        self.0.renderer.lock().unwrap().clear(clear.color.map(|c| c.to_array()), clear.depth);
    }

    /// Buffer létrehozása és feltöltése. Hibánál panic, a `try_buffer` Result-ot ad.
    pub fn buffer<T: bytemuck::Pod>(&self, data: &[T], desc: BufferDesc) -> Buffer {
        self.try_buffer(data, desc).unwrap_or_else(|e| panic!("buffer létrehozása: {e}"))
    }

    pub fn try_buffer<T: bytemuck::Pod>(&self, data: &[T], desc: BufferDesc) -> Result<Buffer> {
        Buffer::create(&self.0.dev, data, desc)
    }

    /// Frame-enként újraírt adathoz: a CPU közvetlenül a GPU által olvasott memóriába ír (nincs
    /// staging, nincs várakozás). Minden frame-ben újat kérj; a régi a GPU-munka végén szabadul.
    pub fn dynamic_buffer<T: bytemuck::Pod>(&self, data: &[T], desc: BufferDesc) -> Buffer {
        Buffer::create_dynamic(&self.0.dev, data, desc).unwrap_or_else(|e| panic!("dinamikus buffer létrehozása: {e}"))
    }

    /// Textúra létrehozása (és feltöltése, mip-generálással).
    pub fn texture(&self, desc: TextureDesc) -> Texture {
        self.try_texture(desc).unwrap_or_else(|e| panic!("textúra létrehozása: {e}"))
    }

    pub fn try_texture(&self, desc: TextureDesc) -> Result<Texture> {
        Texture::create(&self.0.dev, desc)
    }

    /// WGSL shader lefordítása. Hibánál panic a szép WGSL-hibaüzenettel.
    pub fn shader(&self, source: ShaderSource) -> Shader {
        self.try_shader(source).unwrap_or_else(|e| panic!("{e}"))
    }

    pub fn try_shader(&self, source: ShaderSource) -> Result<Shader> {
        let shader = Shader::create(&self.0.dev, source)?;
        self.0.shaders.lock().unwrap().push(shader.downgrade());
        Ok(shader)
    }

    /// Újrafordítja azokat a fájlból betöltött shadereket, amelyek forrása (vagy include-ja) változott.
    /// Hiba esetén az előző változat marad érvényben, a hibaüzenet a stderr-re kerül.
    /// Debug buildben ezt a renderer magától hívja kb. negyedmásodpercenként; release-ben csak kézzel.
    /// A sikeresen újratöltött shaderek számát adja vissza.
    pub fn reload_shaders(&self) -> usize {
        let live: Vec<Arc<ShaderShared>> = {
            let mut registry = self.0.shaders.lock().unwrap();
            registry.retain(|w| w.strong_count() > 0);
            registry.iter().filter_map(Weak::upgrade).collect()
        };
        let mut reloaded = 0;
        for shared in live {
            match Shader(shared).reload_if_changed() {
                None => {}
                Some(Ok(())) => reloaded += 1,
                Some(Err(e)) => {
                    eprintln!("[shader] az újratöltés elbukott, az előző változat marad:\n{e}");
                }
            }
        }
        if reloaded > 0 {
            eprintln!("[shader] {reloaded} shader újratöltve");
        }
        reloaded
    }

    /// Render target létrehozása: egy textúra (és opcionálisan mélység), amibe rajzolni lehet.
    pub fn render_target(&self, desc: RenderTargetDesc) -> RenderTarget {
        self.try_render_target(desc).unwrap_or_else(|e| panic!("render target létrehozása: {e}"))
    }

    pub fn try_render_target(&self, desc: RenderTargetDesc) -> Result<RenderTarget> {
        RenderTarget::create(&self.0.dev, desc)
    }

    /// A `target`-be rajzol a closure idejére (a GL `glBindFramebuffer` megfelelője), utána visszaáll
    /// a swapchainre. A target tartalma megmarad, ezért töröld (`gfx.clear`), ha kell. A kész
    /// `target.color()` a closure után textúraként használható.
    pub fn render_to<R>(&self, target: &RenderTarget, draw: impl FnOnce(&Graphics) -> R) -> R {
        self.0.renderer.lock().unwrap().set_target(Some(target.clone()));
        let result = draw(self);
        self.0.renderer.lock().unwrap().set_target(None);
        result
    }

    /// A rajzolási állapot beállítása (blend, cull, topológia), a következő rajzolásoktól érvényes.
    pub fn state(&self, state: State) {
        self.0.renderer.lock().unwrap().set_state(state);
    }

    /// Az aktuális rajzolási állapot (pl. hogy egy külön menet után visszaállítsd).
    pub fn current_state(&self) -> State {
        self.0.renderer.lock().unwrap().state()
    }

    /// Általános rajzolás: a `DrawDesc` mindent tud (indexelt, instanced, offsetek).
    pub fn draw(&self, shader: &Shader, desc: DrawDesc) {
        self.0.renderer.lock().unwrap().draw(shader, &desc);
    }

    /// `glDrawArrays`: `count` vertex a vertex bufferből.
    pub fn draw_arrays(&self, shader: &Shader, vertices: &Buffer, count: u32) {
        self.draw(shader, DrawDesc { vertex_buffers: &[vertices], count, ..Default::default() });
    }

    /// `glDrawArraysInstanced`: `instances` példány, `count` vertexszel. A `vertex_buffers` lehet üres
    /// (vertex pulling: a shader storage bufferből olvas `vertex_index` és `instance_index` alapján).
    pub fn draw_arrays_instanced(&self, shader: &Shader, vertex_buffers: &[&Buffer], count: u32, instances: u32) {
        self.draw(shader, DrawDesc { vertex_buffers, count, instances, ..Default::default() });
    }

    /// `glDrawElements`: `count` index az index bufferből.
    pub fn draw_indexed(&self, shader: &Shader, vertices: &Buffer, indices: &Buffer, count: u32) {
        self.draw(
            shader,
            DrawDesc { vertex_buffers: &[vertices], index_buffer: Some(indices), count, ..Default::default() },
        );
    }

    /// `glDrawElementsInstanced`.
    pub fn draw_indexed_instanced(
        &self,
        shader: &Shader,
        vertex_buffers: &[&Buffer],
        indices: &Buffer,
        count: u32,
        instances: u32,
    ) {
        self.draw(
            shader,
            DrawDesc { vertex_buffers, index_buffer: Some(indices), count, instances, ..Default::default() },
        );
    }

    /// `glMultiDrawArraysIndirect`: `draw_count` parancs (`DrawIndirectCommand`) az `indirect` bufferből,
    /// `offset` bájttól. A parancsokat a GPU is írhatja.
    pub fn draw_arrays_indirect(
        &self,
        shader: &Shader,
        vertex_buffers: &[&Buffer],
        indirect: &Buffer,
        offset: u64,
        draw_count: u32,
    ) {
        self.draw(
            shader,
            DrawDesc {
                vertex_buffers,
                indirect: Some(Indirect { buffer: indirect, offset, draw_count, stride: 0 }),
                ..Default::default()
            },
        );
    }

    /// `glMultiDrawElementsIndirect`: `draw_count` parancs (`DrawIndexedIndirectCommand`).
    pub fn draw_indexed_indirect(
        &self,
        shader: &Shader,
        vertex_buffers: &[&Buffer],
        indices: &Buffer,
        indirect: &Buffer,
        offset: u64,
        draw_count: u32,
    ) {
        self.draw(
            shader,
            DrawDesc {
                vertex_buffers,
                index_buffer: Some(indices),
                indirect: Some(Indirect { buffer: indirect, offset, draw_count, stride: 0 }),
                ..Default::default()
            },
        );
    }

    /// `glMemoryBarrier`: a korábbi shader-írások (storage buffer) láthatók lesznek a következő rajzolásoknak.
    pub fn memory_barrier(&self) {
        self.0.renderer.lock().unwrap().memory_barrier();
    }

    pub(super) fn begin_frame(&self, size: (u32, u32)) -> bool {
        if cfg!(debug_assertions) {
            let mut last = self.0.last_reload_poll.lock().unwrap();
            if last.elapsed() >= RELOAD_POLL_INTERVAL {
                *last = Instant::now();
                drop(last);
                self.reload_shaders();
            }
        }
        self.0.renderer.lock().unwrap().begin_frame(size)
    }

    pub(super) fn end_frame(&self) {
        self.0.renderer.lock().unwrap().end_frame();
    }
}

/// Ablakot, Vulkan contextet és input-ot állít fel, és a GLFW ciklust adja runnernek.
///
/// Beállítás: `WindowDesc` resource beszúrása a plugin hozzáadása előtt.
pub struct GraphicsPlugin;

impl Plugin for GraphicsPlugin {
    fn build(&self, app: &mut App) {
        let desc = app.world().get_resource::<WindowDesc>().cloned().unwrap_or_default();
        app.insert_resource(desc.clone());

        let window = Window::new(&desc).expect("ablak létrehozása");
        let gfx = Graphics::new(&window, &desc).expect("Vulkan inicializálás");

        app.insert_resource(gfx.clone())
            .init_resource::<Cursor>()
            .add_message::<TextInput>()
            .add_message::<WindowResized>()
            .add_message::<WindowFocused>()
            .add_plugins(InputPlugin);

        app.set_runner(move |app| run(app, window, gfx));
    }
}

fn run(mut app: App, mut window: Window, gfx: Graphics) -> AppExit {
    while app.plugins_state() == PluginsState::Adding {
        std::hint::spin_loop();
    }
    app.finish();
    app.cleanup();

    let exit = loop {
        window.pump(app.world_mut());
        let drawing = gfx.begin_frame(window.framebuffer_size());
        app.update();
        if drawing {
            gfx.end_frame();
        }
        if let Some(exit) = app.should_exit() {
            break exit;
        }
    };

    // A felszabadítás sorrendje: world (Graphics-klónok) → context → ablak.
    drop(app);
    drop(gfx);
    drop(window);
    exit
}
