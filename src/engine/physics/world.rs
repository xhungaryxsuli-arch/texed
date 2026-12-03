//! A fizika világa: a chunkok blokkjai (tömör, folyadék, üres), a lerakott Prismek és BlockEntityk
//! doboz-ütköző alakjai, és a lekérdezések rájuk: dobozok egy térrészben, elmerülés folyadékban,
//! sugárkövetés. A chunkok adata a `Chunks`-ból jön; a be nem töltött rész tömör, hogy ne lehessen
//! beleesni a világ széle mögé.

use super::aabb::{Aabb, EPS};
use crate::engine::blocks::{BlockId, BlockTable};
use crate::engine::chunk_renderer::placed_size;
use crate::engine::chunks::{CHUNK_SIZE, Chunks, world_to_chunk};
use bevy_ecs::prelude::*;
use bevy_math::{IVec3, Vec3};
use std::collections::HashMap;

/// Egy blokk fizikai anyaga (a rajta állóra hat).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockPhysics {
    /// A talaj súrlódása / tapadása (1: normál, kisebb: csúszós, nagyobb: tapadós).
    pub friction: f32,
    /// A rajta járó sebességének szorzója (pl. homok, hó: lassabb).
    pub speed: f32,
    /// Visszapattanás: az ütközési sebesség ekkora része fordul vissza (0: nincs).
    pub bounce: f32,
}

impl Default for BlockPhysics {
    fn default() -> Self {
        Self { friction: 1.0, speed: 1.0, bounce: 0.0 }
    }
}

/// Egy cella ütközési szempontból.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    Empty,
    Solid,
    Liquid,
}

/// Egy sugár találata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// A sugár paramétere (távolság az origótól, ha az irány egységvektor).
    pub t: f32,
    pub point: Vec3,
    /// A talált felület kifelé mutató normálja (nulla, ha a sugár már a testben indult).
    pub normal: Vec3,
}

#[derive(Resource)]
pub struct PhysicsWorld {
    liquid: Vec<bool>,
    materials: HashMap<BlockId, BlockPhysics>,
    /// `PrismId` szerint a doboz mérete blokkban (a modell terében).
    prism_sizes: Vec<Vec3>,
    /// A víz felszíne a cella tetejétől ennyivel lejjebb áll (ha fölötte nincs folyadék). Egyezzen
    /// azzal, amit a `WaterSurfaceRenderer`-nek adsz.
    pub liquid_surface_drop: f32,
    /// A BlockEntity ütköző doboza a cellájában (szélesség, magasság, mélység), a cella alján középen.
    pub block_entity_box: Vec3,
    /// A be nem töltött chunk tömör-e (alapból igen).
    pub unloaded_solid: bool,
}

impl PhysicsWorld {
    /// A folyadék-jelzőket a `BlockTable`-ből veszi.
    pub fn new(table: &BlockTable) -> Self {
        Self {
            liquid: (0..table.block_count()).map(|i| table.is_liquid(BlockId(i as u16))).collect(),
            materials: HashMap::new(),
            prism_sizes: Vec::new(),
            liquid_surface_drop: 0.125,
            block_entity_box: Vec3::new(0.9, 0.9, 0.9),
            unloaded_solid: true,
        }
    }

    /// Táblázat nélkül: `flags[blokk-id]` a folyadék-jelző (tesztekhez, szerkesztőkhöz).
    pub fn from_flags(liquid: &[bool]) -> Self {
        Self {
            liquid: liquid.to_vec(),
            materials: HashMap::new(),
            prism_sizes: Vec::new(),
            liquid_surface_drop: 0.125,
            block_entity_box: Vec3::new(0.9, 0.9, 0.9),
            unloaded_solid: true,
        }
    }

    /// A Prismek méretei (`ChunkRenderer::prism_sizes`), hogy ütközhessenek.
    pub fn set_prism_sizes(&mut self, sizes: Vec<Vec3>) {
        self.prism_sizes = sizes;
    }

    pub fn set_block_physics(&mut self, block: impl Into<BlockId>, material: BlockPhysics) {
        self.materials.insert(block.into(), material);
    }

    pub fn block_physics(&self, block: BlockId) -> BlockPhysics {
        self.materials.get(&block).copied().unwrap_or_default()
    }

    pub fn is_liquid_block(&self, block: BlockId) -> bool {
        self.liquid.get(block.0 as usize).copied().unwrap_or(false)
    }

    /// Egy cella fajtája. A be nem töltött chunk `unloaded_solid` szerint tömör.
    pub fn cell(&self, chunks: &Chunks, cell: IVec3) -> CellKind {
        let (pos, local) = world_to_chunk(cell);
        match chunks.at(pos).and_then(|h| chunks.get(h)) {
            None if self.unloaded_solid => CellKind::Solid,
            None => CellKind::Empty,
            Some(chunk) => {
                let block = chunk.get(local);
                if block.is_air() {
                    CellKind::Empty
                } else if self.is_liquid_block(block) {
                    CellKind::Liquid
                } else {
                    CellKind::Solid
                }
            }
        }
    }

    /// A blokk egy cellában (a be nem töltött: levegő).
    pub fn block(&self, chunks: &Chunks, cell: IVec3) -> BlockId {
        chunks.block(cell)
    }

    /// A folyadék felszínének magassága a cellában (a cella aljától): 1 - drop, ha fölötte nincs
    /// folyadék, különben 1 (a teljes cella).
    fn liquid_top(&self, chunks: &Chunks, cell: IVec3) -> f32 {
        if self.cell(chunks, cell + IVec3::Y) == CellKind::Liquid { 1.0 } else { 1.0 - self.liquid_surface_drop }
    }

    /// A pont folyadékban van-e (a felszín alatt).
    pub fn liquid_at(&self, chunks: &Chunks, p: Vec3) -> bool {
        let cell = p.floor().as_ivec3();
        self.cell(chunks, cell) == CellKind::Liquid && p.y - cell.y as f32 <= self.liquid_top(chunks, cell)
    }

    /// A `region`-t érintő ütköző dobozok: tömör blokkok, Prismek, BlockEntityk.
    pub fn boxes_in(&self, chunks: &Chunks, region: Aabb, out: &mut Vec<Aabb>) {
        let lo = (region.min + EPS).floor().as_ivec3();
        let hi = (region.max - EPS).floor().as_ivec3();
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let cell = IVec3::new(x, y, z);
                    if self.cell(chunks, cell) == CellKind::Solid {
                        out.push(Aabb::cell(cell));
                    }
                }
            }
        }
        self.list_boxes_in(chunks, region, out);
    }

    /// A `bb` térfogatának mekkora hányada van folyadékban (0..1).
    pub fn submerged(&self, chunks: &Chunks, bb: &Aabb) -> f32 {
        let volume = bb.size().x * bb.size().y * bb.size().z;
        if volume <= 0.0 {
            return 0.0;
        }
        let lo = (bb.min + EPS).floor().as_ivec3();
        let hi = (bb.max - EPS).floor().as_ivec3();
        let mut inside = 0.0;
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let cell = IVec3::new(x, y, z);
                    if self.cell(chunks, cell) != CellKind::Liquid {
                        continue;
                    }
                    let top = cell.y as f32 + self.liquid_top(chunks, cell);
                    let oy = (bb.max.y.min(top) - bb.min.y.max(cell.y as f32)).max(0.0);
                    let ox = (bb.max.x.min(cell.x as f32 + 1.0) - bb.min.x.max(cell.x as f32)).max(0.0);
                    let oz = (bb.max.z.min(cell.z as f32 + 1.0) - bb.min.z.max(cell.z as f32)).max(0.0);
                    inside += ox * oy * oz;
                }
            }
        }
        (inside / volume).clamp(0.0, 1.0)
    }

    /// Sugárkövetés a tömör blokkokra, Prismekre és BlockEntitykre. `dir` egységvektor.
    pub fn raycast(&self, chunks: &Chunks, origin: Vec3, dir: Vec3, max: f32) -> Option<RayHit> {
        let dir = dir.normalize_or_zero();
        if dir == Vec3::ZERO {
            return None;
        }
        let mut best: Option<(f32, Vec3)> = None;

        // Blokkok: Amanatides-Woo rácsbejárás.
        let mut cell = origin.floor().as_ivec3();
        if self.cell(chunks, cell) == CellKind::Solid {
            best = Some((0.0, Vec3::ZERO));
        } else {
            let step = IVec3::new(dir.x.signum() as i32, dir.y.signum() as i32, dir.z.signum() as i32);
            let mut t_max = Vec3::ZERO;
            let mut t_delta = Vec3::ZERO;
            for a in 0..3 {
                if dir[a].abs() < 1e-8 {
                    t_max[a] = f32::INFINITY;
                    t_delta[a] = f32::INFINITY;
                } else {
                    let next = if step[a] > 0 { cell[a] as f32 + 1.0 } else { cell[a] as f32 };
                    t_max[a] = (next - origin[a]) / dir[a];
                    t_delta[a] = (1.0 / dir[a]).abs();
                }
            }
            loop {
                let axis = if t_max.x < t_max.y && t_max.x < t_max.z { 0 } else if t_max.y < t_max.z { 1 } else { 2 };
                let t = t_max[axis];
                if t > max {
                    break;
                }
                cell[axis] += step[axis];
                t_max[axis] += t_delta[axis];
                if self.cell(chunks, cell) == CellKind::Solid {
                    let mut n = Vec3::ZERO;
                    n[axis] = -step[axis] as f32;
                    best = Some((t, n));
                    break;
                }
            }
        }

        // Prismek és BlockEntityk: a sugár környezetének dobozai.
        let end = origin + dir * best.map_or(max, |b| b.0.min(max));
        let region = Aabb::new(origin.min(end), origin.max(end)).grow(Vec3::splat(0.01));
        let mut boxes = Vec::new();
        self.list_boxes_in(chunks, region, &mut boxes);
        for b in boxes {
            if let Some((t, n)) = b.ray(origin, dir, max)
                && best.is_none_or(|(bt, _)| t < bt)
            {
                best = Some((t, n));
            }
        }
        best.map(|(t, normal)| RayHit { t, point: origin + dir * t, normal })
    }

    /// Csak a Prismek és BlockEntityk dobozai (a blokkok nélkül).
    fn list_boxes_in(&self, chunks: &Chunks, region: Aabb, out: &mut Vec<Aabb>) {
        let size = IVec3::splat(CHUNK_SIZE as i32);
        let (clo, chi) = (region.min.floor().as_ivec3().div_euclid(size), region.max.floor().as_ivec3().div_euclid(size));
        for cz in clo.z..=chi.z {
            for cy in clo.y..=chi.y {
                for cx in clo.x..=chi.x {
                    let Some(chunk) = chunks.at(IVec3::new(cx, cy, cz)).and_then(|h| chunks.get(h)) else { continue };
                    let origin = chunk.origin().as_vec3();
                    for p in chunk.prisms() {
                        let Some(&prism) = self.prism_sizes.get(p.prism.0 as usize) else { continue };
                        let min = origin + p.pos;
                        let b = Aabb::new(min, min + placed_size(prism, p.facing));
                        if b.overlaps(&region) {
                            out.push(b);
                        }
                    }
                    for e in chunk.block_entities() {
                        let center = origin + e.cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
                        let half = Vec3::new(self.block_entity_box.x * 0.5, 0.0, self.block_entity_box.z * 0.5);
                        let b = Aabb::new(center - half, center + half + Vec3::new(0.0, self.block_entity_box.y, 0.0));
                        if b.overlaps(&region) {
                            out.push(b);
                        }
                    }
                }
            }
        }
    }
}
