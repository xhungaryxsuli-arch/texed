//! Részecskék: a `ParticleRenderer` szimulálja (sebesség, gyorsulás, légellenállás, élettartam) és
//! kamera felé forduló négyszögekként, egy instancolt draw hívással rajzolja őket. A játék dönti el,
//! mikor és hol születnek (por, szikra, fröccsenés): az engine csak azt rajzolja, amit kér.
//!
//! ```ignore
//! fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>) {
//!     commands.insert_resource(ParticleRenderer::new(&gfx, &assets, &textures, &table, default()));
//! }
//!
//! fn emit(mut particles: ResMut<ParticleRenderer>) {
//!     particles.spawn(ParticleDesc { pos, vel: Vec3::Y, accel: vec3(0.0, -9.8, 0.0), life: 1.0, ..default() });
//! }
//!
//! fn draw(gfx: Res<Graphics>, particles: Res<ParticleRenderer>) {
//!     particles.draw(&gfx, &ParticleView::new(view_proj, camera_forward));   // az átlátszatlanok után
//! }
//! ```
//!
//! **Textúra:** `ParticleDesc::tile` a blokk-atlasz egy csempéje (a `color` szorozza). Animált csempénél a
//! képkockák vagy az élettartam alatt játszódnak le (`anim_over_life`), vagy a csempe ritmusában ismétlődnek.
//! A csempe `emissive` texelei és az `emission` fénytől függetlenek; a többit a `ParticleView::lit` fényei
//! világítják. `facing: Flat`: vízszintes lap (hullámgyűrű), különben a kamera felé fordul.
//!
//! Az `update(dt)`-t a `ParticlePlugin` hívja a `PreUpdate`-ben. A részecskék átlátszóak (alfa-blend,
//! mélységi teszt írás nélkül), nincs rendezés: apró részecskéknél ez nem látszik.

use super::assets::Assets;
use super::blocks::{BlockTable, TileId};
use super::chunk_renderer::{BlockTextures, Lighting};
use super::internal::{Blend, BufferDesc, Compare, Cull, DeltaTime, DepthState, Graphics, Shader, ShaderSource, State};
use bevy_app::{App, Plugin, PreUpdate};
use bevy_ecs::prelude::*;
use bevy_math::{Mat4, Vec3, Vec4};
use bytemuck::{Pod, Zeroable};

/// A részecske alakja.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParticleShape {
    /// Éles négyzet (pixeles kép).
    #[default]
    Square,
    /// Puha szélű kör.
    Soft,
}

/// Hogyan áll a részecske négyszöge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParticleFacing {
    /// Mindig a kamera felé fordul.
    #[default]
    Camera,
    /// Vízszintes lap a világban (pl. hullámgyűrű a víz felszínén).
    Flat,
}

/// Egy új részecske. Az `Default` egy fehér, 1 másodperces, mozdulatlan négyzet.
#[derive(Clone, Copy, Debug)]
pub struct ParticleDesc {
    pub pos: Vec3,
    /// Kezdősebesség (blokk / s).
    pub vel: Vec3,
    /// Állandó gyorsulás (blokk / s²), pl. a gravitáció: `(0, -9.8, 0)`.
    pub accel: Vec3,
    /// Légellenállás (1 / s): a sebesség ennyivel csillapodik.
    pub drag: f32,
    /// Élettartam (s).
    pub life: f32,
    /// Méret (blokk) az elején és a végén; közte lineárisan változik.
    pub size: [f32; 2],
    /// Szín + alfa az elején és a végén.
    pub color: [Vec4; 2],
    /// Az élettartam eleje (0..1 törtrésze), amely alatt az alfa nulláról nő (lágy megjelenés).
    pub fade_in: f32,
    pub shape: ParticleShape,
    pub facing: ParticleFacing,
    /// Textúra: a blokk-atlasz egy csempéje (a `color` szorozza). Animált csempénél lásd `anim_over_life`.
    /// A csempe világító texelei (`emissive`) fénytől függetlenek.
    pub tile: Option<TileId>,
    /// Animált csempénél: `true`: a képkockák a részecske élettartama alatt játszódnak le egyszer
    /// (fröccsenés, robbanás); `false`: a csempe saját ritmusában ismétlődnek.
    pub anim_over_life: bool,
    /// Fényfüggetlenség 0..1: 1 = a saját színe látszik, a fénytől és az árnyéktól függetlenül.
    pub emission: f32,
    /// Kezdeti elforgatás és forgási sebesség (radián, radián / s).
    pub rotation: f32,
    pub spin: f32,
}

impl Default for ParticleDesc {
    fn default() -> Self {
        Self {
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
            accel: Vec3::ZERO,
            drag: 0.0,
            life: 1.0,
            size: [0.1, 0.1],
            color: [Vec4::ONE; 2],
            fade_in: 0.0,
            shape: ParticleShape::Square,
            facing: ParticleFacing::Camera,
            tile: None,
            anim_over_life: false,
            emission: 0.0,
            rotation: 0.0,
            spin: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ParticleRendererDesc {
    /// Egyszerre élő részecskék legnagyobb száma; ha betelt, az új nem születik meg.
    pub max: usize,
    /// Saját shader. `None`: `assets/engine/shaders/particle.wgsl`.
    pub shader: Option<ShaderSource>,
}

impl Default for ParticleRendererDesc {
    fn default() -> Self {
        Self { max: 100_000, shader: None }
    }
}

/// A kamera a rajzoláshoz.
#[derive(Clone, Copy, Debug)]
pub struct ParticleView {
    pub view_proj: Mat4,
    /// A kamera jobb és felfelé iránya (a négyszögek ezekkel fordulnak a kamera felé).
    pub right: Vec3,
    pub up: Vec3,
    /// A fények (a nem világító részecskékhez). Alapból teljesen világos, árnyék nélkül.
    pub lighting: Lighting,
}

impl ParticleView {
    /// A kamera iránya (`forward`) alapján, a világ felfelé iránya Y.
    pub fn new(view_proj: Mat4, forward: Vec3) -> Self {
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let right = if right == Vec3::ZERO { Vec3::X } else { right };
        let lighting = Lighting { sun_dir: Vec3::Y, sun_color: Vec3::ZERO, ambient: Vec3::ONE };
        Self { view_proj, right, up: right.cross(forward).normalize_or_zero(), lighting }
    }

    /// A részecskék a megadott fényekkel világítódnak (a világító / emissziós részek kivételével).
    pub fn lit(mut self, lighting: Lighting) -> Self {
        self.lighting = lighting;
        self
    }
}

/// A shader `ParticleIn` instance-adata.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuParticle {
    pos: [f32; 3],
    size: f32,
    color: [f32; 4],
    /// alak | tájolás << 8, csempe (`u32::MAX`: nincs), képkocka.
    flags: [u32; 3],
    /// fényfüggetlenség, elforgatás.
    extra: [f32; 2],
}
crate::impl_vertex!(GpuParticle { pos: F32x3, size: F32, color: F32x4, flags: U32x3, extra: F32x2 });

#[derive(Clone, Copy)]
struct Particle {
    desc: ParticleDesc,
    age: f32,
}

impl Particle {
    /// Egy lépés; `false`, ha lejárt.
    fn step(&mut self, dt: f32) -> bool {
        self.age += dt;
        if self.age >= self.desc.life {
            return false;
        }
        self.desc.vel = (self.desc.vel + self.desc.accel * dt) * (-self.desc.drag * dt).exp();
        self.desc.pos += self.desc.vel * dt;
        self.desc.rotation += self.desc.spin * dt;
        true
    }
}

#[derive(Resource)]
pub struct ParticleRenderer {
    shader: Shader,
    max: usize,
    particles: Vec<Particle>,
    /// Csempénként (képkockák, fps) a `BlockTable`-ből.
    tiles: Vec<(u32, f32)>,
    /// Az `update`-ek összideje (a csempék saját ritmusához).
    time: f32,
}

impl ParticleRenderer {
    /// A `textures` és a `table` a textúrázott részecskékhez kell (a blokk-atlasz csempéi).
    pub fn new(gfx: &Graphics, assets: &Assets, textures: &BlockTextures, table: &BlockTable, desc: ParticleRendererDesc) -> Self {
        let source = desc.shader.unwrap_or_else(|| {
            ShaderSource::file(assets.path("engine/shaders/particle.wgsl").expect("engine shader útvonal"))
        });
        let shader = gfx.shader(source);
        shader.texture("atlas", &textures.atlas);
        shader.texture("material", &textures.material);
        shader.buffer("tiles", &textures.tiles);
        let tiles = table.materials().iter().map(|m| (m.frames, m.fps)).collect();
        Self { shader, max: desc.max, particles: Vec::new(), tiles, time: 0.0 }
    }

    /// Új részecske. `false`: betelt a készlet, vagy az élettartam nem pozitív.
    pub fn spawn(&mut self, desc: ParticleDesc) -> bool {
        if self.particles.len() >= self.max || desc.life <= 0.0 {
            return false;
        }
        self.particles.push(Particle { desc, age: 0.0 });
        true
    }

    /// Hány részecske él.
    pub fn len(&self) -> usize {
        self.particles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Minden részecske eltüntetése.
    pub fn clear(&mut self) {
        self.particles.clear();
    }

    /// A szimuláció `dt` másodperccel előre (a `ParticlePlugin` hívja frame-enként).
    pub fn update(&mut self, dt: f32) {
        self.time += dt;
        let mut i = 0;
        while i < self.particles.len() {
            if self.particles[i].step(dt) {
                i += 1;
            } else {
                self.particles.swap_remove(i);
            }
        }
    }

    /// A részecskék kirajzolása. A hívó dönti el a helyét a frame-ben (az átlátszatlan világ után);
    /// a mélységi tesztet bekapcsolja, a mélységet nem írja, a blendet beállítja, a state-et visszaállítja.
    pub fn draw(&self, gfx: &Graphics, view: &ParticleView) {
        if self.particles.is_empty() {
            return;
        }
        let instances: Vec<GpuParticle> = self
            .particles
            .iter()
            .map(|p| {
                let t = p.age / p.desc.life;
                let mut color = p.desc.color[0].lerp(p.desc.color[1], t);
                if p.desc.fade_in > 0.0 {
                    color.w *= (t / p.desc.fade_in).min(1.0);
                }
                let (tile, frame) = match p.desc.tile {
                    Some(tile) => {
                        let (frames, fps) = self.tiles.get(tile.0 as usize).copied().unwrap_or((0, 0.0));
                        let frame = if frames <= 1 {
                            0
                        } else if p.desc.anim_over_life {
                            ((t * frames as f32) as u32).min(frames - 1)
                        } else {
                            (self.time * fps) as u32 % frames
                        };
                        (tile.0 as u32, frame)
                    }
                    None => (u32::MAX, 0),
                };
                GpuParticle {
                    pos: p.desc.pos.to_array(),
                    size: p.desc.size[0] + (p.desc.size[1] - p.desc.size[0]) * t,
                    color: color.to_array(),
                    flags: [p.desc.shape as u32 | (p.desc.facing as u32) << 8, tile, frame],
                    extra: [p.desc.emission, p.desc.rotation],
                }
            })
            .collect();
        let buffer = gfx.dynamic_buffer(&instances, BufferDesc::instance::<GpuParticle>());
        self.shader.uniform("view_proj", view.view_proj);
        self.shader.uniform("right", view.right);
        self.shader.uniform("up", view.up);
        self.shader.uniform("sun_color", view.lighting.sun_color);
        self.shader.uniform("ambient", view.lighting.ambient);
        let previous = gfx.current_state();
        gfx.state(State {
            blend: Some(Blend::alpha()),
            depth: Some(DepthState { compare: Compare::Less, write: false }),
            cull: Cull::None,
            ..previous
        });
        gfx.draw_arrays_instanced(&self.shader, &[&buffer], 6, instances.len() as u32);
        gfx.state(previous);
    }
}

fn update_particles(dt: Option<Res<DeltaTime>>, renderer: Option<ResMut<ParticleRenderer>>) {
    if let (Some(dt), Some(mut renderer)) = (dt, renderer) {
        renderer.update(dt.as_secs_f32());
    }
}

/// A részecskék léptetése frame-enként (`PreUpdate`). A `ParticleRenderer` resource-ot a játék teszi be.
pub struct ParticlePlugin;

impl Plugin for ParticlePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, update_particles);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_axes_are_orthogonal() {
        let v = ParticleView::new(Mat4::IDENTITY, Vec3::new(0.3, -0.2, 0.9).normalize());
        let f = Vec3::new(0.3, -0.2, 0.9).normalize();
        assert!(v.right.dot(v.up).abs() < 1e-5 && v.right.dot(f).abs() < 1e-5 && v.up.dot(f).abs() < 1e-5);
        // Függőlegesen lefelé nézve sincs nulla vektor.
        assert!(ParticleView::new(Mat4::IDENTITY, -Vec3::Y).right.length() > 0.9);
    }

    #[test]
    fn gravity_and_expiry() {
        let mut p = Particle {
            desc: ParticleDesc { vel: Vec3::Y * 10.0, accel: Vec3::new(0.0, -10.0, 0.0), life: 0.5, ..Default::default() },
            age: 0.0,
        };
        for _ in 0..30 {
            assert!(p.step(0.01));
        }
        assert!(p.desc.pos.y > 0.5 && p.desc.pos.y < 3.0, "{}", p.desc.pos.y);
        while p.step(0.01) {}
        assert!(p.age >= 0.5);
    }

    #[test]
    fn drag_slows_down() {
        let mut p = Particle { desc: ParticleDesc { vel: Vec3::X * 8.0, drag: 2.0, life: 5.0, ..Default::default() }, age: 0.0 };
        for _ in 0..100 {
            p.step(0.01);
        }
        assert!(p.desc.vel.x < 8.0 * (-2.0f32).exp() * 1.2);
    }
}
