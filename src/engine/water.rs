//! Víz felületek: a `WaterSurfaceRenderer` pontosan azokat a lapokat rajzolja, amiket a játék ad neki
//! (`WaterQuad`); azt, hogy mi víz, milyen magasan áll, és milyen állapotú (nyugodt, áramló, sekély,
//! mély), a játék dönti el. Az engine csak a megjelenést adja: a víz csempéjét (a blokk-atlaszból),
//! színezését, átlátszóságát, görgetését, a hullámokat (a csúcspontok mozognak, a lapokat érdemes
//! blokkonként adni) és a nap csillanását (`WaterMaterial`).
//!
//! ```ignore
//! // A víz csempéje a blokk-atlaszban (texed: textúra a `blocks.txt`-ben).
//! let mut water = WaterSurfaceRenderer::new(&gfx, &assets, &textures, default());
//! water.set_material(WaterMaterial { tile: table.tile_id("water"), ..default() });
//!
//! // Chunk betöltésekor: a játék kiszámolja a lapokat, és chunkonként átadja.
//! water.set_surfaces(&gfx, handle, &quads);       // egy chunk lapjai; újra hívva lecseréli
//! water.remove(handle);                           // a chunk kitöltésekor
//!
//! // Az átlátszatlan világ után, a részecskék előtt:
//! water.draw(&gfx, &chunk_view, time);
//! ```
//!
//! A lapok chunkonként egy bufferben vannak, látótér-vágással. Átlátszóak (alfa-blend, mélységi
//! teszt írás nélkül), és nincs közöttük rendezés: egy síkon fekvő, nem átfedő lapoknál ez pontos.

use super::blocks::{BlockTable, TileId};
use super::chunk_renderer::{BlockTextures, ChunkView, Frustum};
use super::chunks::ChunkHandle;
use super::assets::Assets;
use super::internal::{Blend, Buffer, BufferDesc, Compare, Cull, DepthState, Graphics, Shader, ShaderSource, State};
use bevy_ecs::prelude::*;
use bevy_math::{Vec2, Vec3};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;

/// Egy víz-lap: egy négyszög a világban. A játék adja meg, hogy hol és milyen állapotban van.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterQuad {
    /// Egy sarok (világ-koordináta, blokk).
    pub origin: Vec3,
    /// A két él: a négyszög `origin`, `origin + edge_u`, `origin + edge_u + edge_v`, `origin + edge_v`.
    pub edge_u: Vec3,
    pub edge_v: Vec3,
    /// Plusz görgetés ezen a lapon (csempe-ismétlés / s), pl. folyó vízhez.
    pub flow: Vec2,
    /// Sarkonként a mélység (`origin`, `+edge_u`, `+edge_u+edge_v`, `+edge_v` sorrendben): 0 sekély
    /// (part), 1 mély. Az átlátszóság és a hullámok ereje ezek között simán változik, így a szomszédos
    /// lapok (és chunkok) között nincs ugrás.
    pub depth: [f32; 4],
}

impl WaterQuad {
    /// Vízszintes lap (tetejű víz): `size` (x, z) a `min` sarokból, `y` magasságban.
    pub fn horizontal(min: Vec3, size: Vec2) -> Self {
        Self { origin: min, edge_u: Vec3::new(size.x, 0.0, 0.0), edge_v: Vec3::new(0.0, 0.0, size.y), flow: Vec2::ZERO, depth: [0.5; 4] }
    }
}

/// A víz megjelenése.
#[derive(Clone, Copy, Debug)]
pub struct WaterMaterial {
    /// A víz csempéje a blokk-atlaszban; `None`: sima szín.
    pub tile: Option<TileId>,
    /// A csempe színével szorzódó szín (lineáris RGB).
    pub color: Vec3,
    /// Átlátszatlanság sekélyen és mélyen (0..1).
    pub opacity: [f32; 2],
    /// Görgetés (csempe-ismétlés / s).
    pub scroll: Vec2,
    /// Egy csempe-ismétlés hány blokk.
    pub uv_scale: f32,
    /// A hullámok magassága (blokk; a csúcs és a völgy közti távolság fele). 0: sík víz.
    pub wave_height: f32,
    /// A fő hullám hossza (blokk).
    pub wave_length: f32,
    /// A hullámok sebessége (1: alap).
    pub wave_speed: f32,
    /// A nap csillanásának erőssége.
    pub glint: f32,
}

impl Default for WaterMaterial {
    fn default() -> Self {
        Self {
            tile: None,
            color: Vec3::new(0.25, 0.5, 0.8),
            opacity: [0.55, 0.85],
            scroll: Vec2::new(0.02, 0.01),
            uv_scale: 2.0,
            wave_height: 0.07,
            wave_length: 6.0,
            wave_speed: 1.0,
            glint: 0.3,
        }
    }
}

/// A shader `QuadIn` instance-adata.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuQuad {
    origin_flow_x: [f32; 4],
    edge_u_flow_y: [f32; 4],
    edge_v: [f32; 4],
    depth: [f32; 4],
}
crate::impl_vertex!(GpuQuad { origin_flow_x: F32x4, edge_u_flow_y: F32x4, edge_v: F32x4, depth: F32x4 });

struct Group {
    min: Vec3,
    max: Vec3,
    buffer: Buffer,
    count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct WaterSurfaceDesc {
    /// Saját shader. `None`: `assets/engine/shaders/water_surface.wgsl`.
    pub shader: Option<ShaderSource>,
}

#[derive(Resource)]
pub struct WaterSurfaceRenderer {
    shader: Shader,
    /// A csempék téglalapja (min, méret) és animációja (képkockák, fps), a `BlockTable`-ből.
    tiles: Vec<([f32; 2], [f32; 2], u32, f32)>,
    material: WaterMaterial,
    groups: HashMap<ChunkHandle, Group>,
}

impl WaterSurfaceRenderer {
    /// A `table` a víz csempéjének kikereséséhez kell (`WaterMaterial::tile`).
    pub fn new(gfx: &Graphics, assets: &Assets, textures: &BlockTextures, table: &BlockTable, desc: WaterSurfaceDesc) -> Self {
        let source = desc.shader.unwrap_or_else(|| {
            ShaderSource::file(assets.path("engine/shaders/water_surface.wgsl").expect("engine shader útvonal"))
        });
        let shader = gfx.shader(source);
        shader.texture("atlas", &textures.atlas);
        let tiles = table
            .tiles()
            .iter()
            .zip(table.materials())
            .map(|(t, m)| (t.min.as_vec2().to_array(), t.size().as_vec2().to_array(), m.frames, m.fps))
            .collect();
        Self { shader, tiles, material: WaterMaterial::default(), groups: HashMap::new() }
    }

    pub fn set_material(&mut self, material: WaterMaterial) {
        self.material = material;
    }

    pub fn material(&self) -> &WaterMaterial {
        &self.material
    }

    /// Egy chunk lapjai (a korábbiakat lecseréli). Üres lista = nincs víz a chunkban.
    pub fn set_surfaces(&mut self, gfx: &Graphics, chunk: ChunkHandle, quads: &[WaterQuad]) {
        if quads.is_empty() {
            self.groups.remove(&chunk);
            return;
        }
        let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        let gpu: Vec<GpuQuad> = quads
            .iter()
            .map(|q| {
                for corner in [q.origin, q.origin + q.edge_u, q.origin + q.edge_v, q.origin + q.edge_u + q.edge_v] {
                    min = min.min(corner);
                    max = max.max(corner);
                }
                GpuQuad {
                    origin_flow_x: [q.origin.x, q.origin.y, q.origin.z, q.flow.x],
                    edge_u_flow_y: [q.edge_u.x, q.edge_u.y, q.edge_u.z, q.flow.y],
                    edge_v: [q.edge_v.x, q.edge_v.y, q.edge_v.z, 0.0],
                    depth: q.depth,
                }
            })
            .collect();
        // A hullámok miatt egy kicsit magasabb a határ.
        let buffer = gfx.buffer(&gpu, BufferDesc::instance::<GpuQuad>());
        self.groups.insert(chunk, Group { min: min - Vec3::splat(1.0), max: max + Vec3::splat(1.0), buffer, count: gpu.len() as u32 });
    }

    pub fn remove(&mut self, chunk: ChunkHandle) {
        self.groups.remove(&chunk);
    }

    /// Hány lap él összesen.
    pub fn len(&self) -> usize {
        self.groups.values().map(|g| g.count as usize).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// A lapok kirajzolása: az átlátszatlan világ után, a részecskék előtt. `time`: másodperc (a
    /// görgetéshez és a hullámokhoz). A mélységi teszt be van kapcsolva, a mélységet nem írja.
    pub fn draw(&self, gfx: &Graphics, view: &ChunkView, time: f32) {
        if self.groups.is_empty() {
            return;
        }
        let m = &self.material;
        let s = &self.shader;
        let light = view.lighting;
        s.uniform("view_proj", view.view_proj);
        s.uniform("camera", view.camera);
        s.uniform("sun_dir", light.sun_dir.normalize_or_zero());
        s.uniform("sun_color", light.sun_color);
        s.uniform("ambient", light.ambient);
        let (tile_min, tile_size, valid, frames, fps) = match m.tile.and_then(|t| self.tiles.get(t.0 as usize)) {
            Some((min, size, frames, fps)) => (*min, *size, 1u32, *frames, *fps),
            None => ([0.0; 2], [1.0; 2], 0u32, 0, 0.0),
        };
        s.uniform("tile_frames", frames);
        s.uniform("tile_fps", fps);
        s.uniform("tile_min", Vec2::from_array(tile_min));
        s.uniform("tile_size", Vec2::from_array(tile_size));
        s.uniform("tile_valid", valid);
        s.uniform("time", time);
        s.uniform("color", m.color);
        s.uniform("opacity", Vec2::from_array(m.opacity));
        s.uniform("scroll", m.scroll);
        s.uniform("uv_scale", m.uv_scale.max(0.01));
        s.uniform("wave_height", m.wave_height);
        s.uniform("wave_length", m.wave_length.max(0.5));
        s.uniform("wave_speed", m.wave_speed);
        s.uniform("glint", m.glint);

        let previous = gfx.current_state();
        gfx.state(State {
            blend: Some(Blend::alpha()),
            depth: Some(DepthState { compare: Compare::Less, write: false }),
            cull: Cull::None,
            ..previous
        });
        let frustum = Frustum::new(view.view_proj);
        for group in self.groups.values().filter(|g| frustum.sees(g.min, g.max)) {
            gfx.draw_arrays_instanced(s, &[&group.buffer], 6, group.count);
        }
        gfx.state(previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_quad_spans_x_and_z() {
        let q = WaterQuad::horizontal(Vec3::new(1.0, 5.0, 2.0), Vec2::new(3.0, 4.0));
        assert_eq!(q.origin + q.edge_u + q.edge_v, Vec3::new(4.0, 5.0, 6.0));
    }
}
