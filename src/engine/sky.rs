//! Égbolt: a `SkyRenderer` a jelenet hátterét rajzolja a nézési irányból számolva (nincs kocka vagy
//! textúra): színátmenet a horizont és a zenit között, nap és hold, csillagok, felhők. A játék minden
//! frame-ben megadja a `Sky` paramétereit (színek, nap/hold iránya, felhők); azt, hogy ezek a napszaktól
//! és az időjárástól hogyan függnek, a játék számolja.
//!
//! ```ignore
//! let sky = SkyRenderer::new(&gfx, &assets);                 // resource
//! // Frame-enként, a jelenet törlése után, minden más előtt:
//! sky.draw(&gfx, view_proj, camera, &params, time);
//! ```

use super::assets::Assets;
use super::effects::draw_fullscreen;
use super::internal::{Graphics, Shader, ShaderSource};
use bevy_ecs::prelude::*;
use bevy_math::{Mat4, Vec3};

/// Az égbolt paraméterei (lineáris RGB).
#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub zenith: Vec3,
    pub horizon: Vec3,
    /// A horizont alatti szín.
    pub ground: Vec3,
    /// A nap felé mutató egységvektor.
    pub sun_dir: Vec3,
    pub sun_color: Vec3,
    /// A nap szögsugara radiánban.
    pub sun_size: f32,
    pub moon_dir: Vec3,
    pub moon_color: Vec3,
    pub moon_size: f32,
    /// A csillagok láthatósága (0 nappal .. 1 éjjel).
    pub stars: f32,
    pub cloud_color: Vec3,
    /// A felhők borítása (0 tiszta .. 1 borult).
    pub cloud_coverage: f32,
    /// A felhőréteg magassága a kamera fölött (blokk).
    pub cloud_height: f32,
    /// A felhők sodródása (blokk-ritmusú egység / s).
    pub cloud_speed: f32,
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            zenith: Vec3::new(0.25, 0.45, 0.85),
            horizon: Vec3::new(0.6, 0.75, 0.92),
            ground: Vec3::new(0.3, 0.35, 0.4),
            sun_dir: Vec3::new(0.3, 0.8, 0.3).normalize(),
            sun_color: Vec3::new(1.0, 0.95, 0.8),
            sun_size: 0.045,
            moon_dir: -Vec3::new(0.3, 0.8, 0.3).normalize(),
            moon_color: Vec3::new(0.8, 0.85, 1.0),
            moon_size: 0.035,
            stars: 0.0,
            cloud_color: Vec3::ONE,
            cloud_coverage: 0.45,
            cloud_height: 220.0,
            cloud_speed: 0.01,
        }
    }
}

#[derive(Resource)]
pub struct SkyRenderer {
    shader: Shader,
}

impl SkyRenderer {
    pub fn new(gfx: &Graphics, assets: &Assets) -> Self {
        let source = ShaderSource::file(assets.path("engine/shaders/sky.wgsl").expect("engine shader útvonal"));
        Self { shader: gfx.shader(source) }
    }

    /// Az égbolt kirajzolása a teljes képre, mélységírás nélkül: a jelenet törlése után, a világ előtt.
    pub fn draw(&self, gfx: &Graphics, view_proj: Mat4, camera: Vec3, sky: &Sky, time: f32) {
        let s = &self.shader;
        s.uniform("inv_view_proj", view_proj.inverse());
        s.uniform("camera", camera);
        s.uniform("zenith", sky.zenith);
        s.uniform("horizon", sky.horizon);
        s.uniform("ground", sky.ground);
        s.uniform("sun_dir", sky.sun_dir.normalize_or_zero());
        s.uniform("sun_color", sky.sun_color);
        s.uniform("moon_dir", sky.moon_dir.normalize_or_zero());
        s.uniform("moon_color", sky.moon_color);
        s.uniform("cloud_color", sky.cloud_color);
        s.uniform("sun_size", sky.sun_size);
        s.uniform("moon_size", sky.moon_size);
        s.uniform("stars", sky.stars);
        s.uniform("time", time);
        s.uniform("cloud_coverage", sky.cloud_coverage);
        s.uniform("cloud_height", sky.cloud_height);
        s.uniform("cloud_speed", sky.cloud_speed);
        draw_fullscreen(gfx, s);
    }
}
