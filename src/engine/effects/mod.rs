//! Utófeldolgozás: a jelenet egy offscreen targetre rajzolódik (színnel és mintavételezhető
//! mélységgel), utána az aktív `Effect`-ek teljes képernyős menetekként dolgozzák fel egymás
//! kimenetét, az utolsó a képernyőre ír. Az engine a mechanizmust adja (targetek, láncolás, mélység,
//! kamera-mátrixok); azt, hogy mikor és mekkora erővel fut egy effekt (pl. víz alatt), a játék dönti el.
//!
//! ```ignore
//! fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>) {
//!     let mut effects = EffectRenderer::default();
//!     effects.add(WaterEffect::new(&gfx, &assets));
//!     commands.insert_resource(effects);
//! }
//!
//! fn think(mut effects: ResMut<EffectRenderer>) {
//!     // A játék dönti el: a kamera víz alatt van-e.
//!     effects.get_mut::<WaterEffect>().unwrap().strength = if underwater { 1.0 } else { 0.0 };
//! }
//!
//! fn draw(gfx: Res<Graphics>, mut effects: ResMut<EffectRenderer>) {
//!     // Ha nincs aktív effekt, a jelenet közvetlenül a képernyőre rajzolódik (nincs többletköltség).
//!     effects.scene(&gfx, |gfx| draw_world(gfx));
//!     effects.finish(&gfx, &EffectView { view_proj, camera, near: 0.1, far: 1000.0 }, dt);
//!     // ... utána a HUD a képernyőre.
//! }
//! ```
//!
//! **Saját effekt:** az `Effect` trait két metódusa: `active` (fut-e most) és `apply` (egy teljes
//! képernyős menet, `EffectInput::bind`-dal a shaderbe kötve a bemenetet és a kamerát). A shader az
//! `effect_common.wgsl`-t includolja. Az offscreen jelenet nem multisample-ös (az MSAA ilyenkor nem
//! hat; nem kell hozzá, ha az utófeldolgozás él).

mod underwater;

pub use underwater::WaterEffect;

use super::internal::{Cull, Format, Graphics, RenderTarget, RenderTargetDesc, Shader, State, Texture};
use bevy_ecs::prelude::*;
use bevy_math::{Mat4, UVec2, Vec2, Vec3};
use std::any::Any;

/// A kamera az effektekhez.
#[derive(Clone, Copy, Debug)]
pub struct EffectView {
    pub view_proj: Mat4,
    pub camera: Vec3,
    /// A vetítés közeli és távoli síkja (a mélység visszaszámolásához).
    pub near: f32,
    pub far: f32,
}

/// Egy effekt bemenete.
pub struct EffectInput<'a> {
    /// A bemenet színe: az első effektnél a jelenet, utána az előző effekt kimenete.
    pub color: &'a Texture,
    /// A jelenet mélysége.
    pub depth: &'a Texture,
    pub view: &'a EffectView,
    /// Az előző frame `view_proj`-a (kameramozgás-elmosáshoz).
    pub prev_view_proj: Mat4,
    /// Idő másodpercben.
    pub time: f32,
    /// A kép mérete pixelben.
    pub size: UVec2,
}

impl EffectInput<'_> {
    /// A közös bemenetek bekötése a shaderbe (`effect_common.wgsl`: `scene`, `scene_depth`, `fx`).
    pub fn bind(&self, shader: &Shader) {
        shader.texture("scene", self.color);
        shader.texture("scene_depth", self.depth);
        shader.uniform("inv_view_proj", self.view.view_proj.inverse());
        shader.uniform("prev_view_proj", self.prev_view_proj);
        shader.uniform("view_proj", self.view.view_proj);
        shader.uniform("camera", self.view.camera);
        shader.uniform("time", self.time);
        shader.uniform("screen", Vec2::new(self.size.x as f32, self.size.y as f32));
        shader.uniform("near", self.view.near);
        shader.uniform("far", self.view.far);
    }
}

/// Egy utófeldolgozó effekt.
pub trait Effect: Any + Send + Sync {
    /// Fut-e ebben a frame-ben. Ha egyik effekt sem aktív, a jelenet közvetlenül a képernyőre rajzolódik.
    fn active(&self) -> bool;

    /// Egy teljes képernyős menet: a kimenet már be van kötve (a következő effekt bemenete, vagy a
    /// képernyő). `draw_fullscreen`-nel rajzolható.
    fn apply(&mut self, gfx: &Graphics, input: &EffectInput);
}

/// Egy teljes képernyős háromszög a shaderrel (a `vs_main` az `effect_common.wgsl`-ből jön): blend és
/// mélységi teszt nélkül, a state-et visszaállítja.
pub fn draw_fullscreen(gfx: &Graphics, shader: &Shader) {
    let previous = gfx.current_state();
    gfx.state(State { blend: None, depth: None, cull: Cull::None, ..previous });
    gfx.draw_arrays_instanced(shader, &[], 3, 1);
    gfx.state(previous);
}

struct Targets {
    size: UVec2,
    scene: RenderTarget,
    ping: RenderTarget,
    pong: RenderTarget,
}

impl Targets {
    fn new(gfx: &Graphics, size: UVec2) -> Self {
        let color = |depth: bool| RenderTargetDesc {
            size,
            format: Format::Rgba8Srgb,
            depth,
            sample_depth: depth,
            filter: super::internal::Filter::Nearest,
            wrap: super::internal::Wrap::Clamp,
        };
        Self { size, scene: gfx.render_target(color(true)), ping: gfx.render_target(color(false)), pong: gfx.render_target(color(false)) }
    }
}

/// A jelenet és az effektek lánca.
#[derive(Resource, Default)]
pub struct EffectRenderer {
    effects: Vec<Box<dyn Effect>>,
    targets: Option<Targets>,
    prev_view_proj: Option<Mat4>,
    time: f32,
    /// A `scene` ebben a frame-ben offscreen rajzolt-e (a `finish` ebből tudja, kell-e dolgoznia).
    offscreen: bool,
}

impl EffectRenderer {
    /// Új effekt a lánc végére (a hozzáadás sorrendjében futnak).
    pub fn add<E: Effect>(&mut self, effect: E) {
        self.effects.push(Box::new(effect));
    }

    /// Egy effekt a típusa szerint (a módosításához: erő, szín).
    pub fn get_mut<E: Effect>(&mut self) -> Option<&mut E> {
        self.effects.iter_mut().find_map(|e| (e.as_mut() as &mut dyn Any).downcast_mut::<E>())
    }

    /// Van-e aktív effekt.
    pub fn is_active(&self) -> bool {
        self.effects.iter().any(|e| e.active())
    }

    /// A jelenet rajzolása. Aktív effektnél az offscreen targetre (a `draw` a `gfx.clear`-t is hívja),
    /// különben közvetlenül a képernyőre.
    pub fn scene(&mut self, gfx: &Graphics, draw: impl FnOnce(&Graphics)) {
        self.offscreen = self.is_active();
        if !self.offscreen {
            draw(gfx);
            return;
        }
        let size = gfx.size();
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            self.targets = Some(Targets::new(gfx, size));
        }
        let scene = self.targets.as_ref().unwrap().scene.clone();
        gfx.render_to(&scene, draw);
    }

    /// Az effektek láncának lefuttatása; az utolsó a képernyőre ír. Ha a `scene` közvetlenül rajzolt,
    /// nem csinál semmit (csak az előző kamera-mátrixot jegyzi meg).
    pub fn finish(&mut self, gfx: &Graphics, view: &EffectView, dt: f32) {
        self.time += dt;
        let prev = self.prev_view_proj.replace(view.view_proj).unwrap_or(view.view_proj);
        if !std::mem::take(&mut self.offscreen) {
            return;
        }
        let Some(targets) = &self.targets else { return };
        let Some(depth) = targets.scene.depth() else { return };
        let (scene, ping, pong) = (targets.scene.clone(), targets.ping.clone(), targets.pong.clone());
        let size = targets.size;
        let time = self.time;

        let mut active: Vec<&mut Box<dyn Effect>> = self.effects.iter_mut().filter(|e| e.active()).collect();
        let count = active.len();
        let mut source = scene.color().clone();
        for (i, effect) in active.iter_mut().enumerate() {
            let input = EffectInput { color: &source, depth, view, prev_view_proj: prev, time, size };
            if i + 1 == count {
                effect.apply(gfx, &input);
            } else {
                let target = if i % 2 == 0 { &ping } else { &pong };
                gfx.render_to(target, |g| effect.apply(g, &input));
                source = target.color().clone();
            }
        }
    }
}
