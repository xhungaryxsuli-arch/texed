//! A víz alatti effekt: kékes szín, mélységi köd, kameramozgás-elmosás és enyhe hullámzás egyben.
//! Az engine nem tudja, mikor van a kamera víz alatt: a játék állítja a `strength`-et (0..1; érdemes
//! simítani, hogy a víz felszínén átlépve ne ugorjon a kép).

use super::{Effect, EffectInput, draw_fullscreen};
use crate::engine::assets::Assets;
use crate::engine::internal::{Graphics, Shader, ShaderSource};
use bevy_math::Vec3;

pub struct WaterEffect {
    /// 0: kikapcsolva (nem fut), 1: teljes hatás.
    pub strength: f32,
    /// A kép ezzel szorzódik (lineáris RGB).
    pub tint: Vec3,
    pub fog_color: Vec3,
    /// A köd sűrűsége (1 / blokk): `1 - exp(-sűrűség * távolság)`.
    pub fog_density: f32,
    /// A kameramozgás-elmosás ereje (0: nincs, 1: a teljes elmozdulás mentén).
    pub blur: f32,
    /// A hullámzó torzítás ereje.
    pub wobble: f32,
    shader: Shader,
}

impl WaterEffect {
    pub fn new(gfx: &Graphics, assets: &Assets) -> Self {
        let shader = gfx.shader(ShaderSource::file(assets.path("engine/shaders/effect_water.wgsl").expect("engine shader útvonal")));
        Self {
            strength: 0.0,
            tint: Vec3::new(0.45, 0.75, 1.0),
            fog_color: Vec3::new(0.04, 0.16, 0.3),
            fog_density: 0.06,
            blur: 0.8,
            wobble: 1.0,
            shader,
        }
    }
}

impl Effect for WaterEffect {
    fn active(&self) -> bool {
        self.strength > 0.002
    }

    fn apply(&mut self, gfx: &Graphics, input: &EffectInput) {
        input.bind(&self.shader);
        self.shader.uniform("tint", self.tint);
        self.shader.uniform("fog_color", self.fog_color);
        self.shader.uniform("fog_density", self.fog_density);
        self.shader.uniform("strength", self.strength.clamp(0.0, 1.0));
        self.shader.uniform("blur", self.blur);
        self.shader.uniform("wobble", self.wobble);
        draw_fullscreen(gfx, &self.shader);
    }
}
