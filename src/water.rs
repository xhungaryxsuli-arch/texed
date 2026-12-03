//! A víz a játékban (játéklogika, nem az engine része): az engine csak a lapokat rajzolja, amiket
//! itt adunk neki. A játék dönti el, hol látszik a víz felszíne, mikor van a kamera víz alatt, és
//! mikor fröccsen.

use crate::{Blocks, Camera};
use bevy_ecs::prelude::*;
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::{IVec3, Vec2, Vec3, Vec4, vec2, vec3};
use f::engine::*;

/// A víz felszíne a blokk tetejétől ennyivel lejjebb áll (a kocka nem teli).
pub const SURFACE_DROP: f32 = 0.125;

/// A víz felszíne egy cellában (világ-koordinátában).
pub fn surface_y(cell: IVec3) -> f32 {
    cell.y as f32 + 1.0 - SURFACE_DROP
}

pub fn is_water(chunks: &Chunks, cell: IVec3) -> bool {
    chunks.block(cell) == Blocks::Water.into()
}

/// A chunk víz-lapjai: minden olyan víz-blokk teteje, amely fölött nincs víz, blokkonként egy lap (a
/// hullámok csúcspontokat mozgatnak). A sarkok mélysége a környező víz-oszlopok átlaga: a part felé
/// simán nullára fogy, így a szín nem ugrik a lapok és a chunkok között.
fn chunk_quads(chunks: &Chunks, chunk: &Chunk) -> Vec<WaterQuad> {
    let water: BlockId = Blocks::Water.into();
    if !chunk.blocks().contains(&water) {
        return Vec::new();
    }
    let origin = chunk.origin();
    let at = |cell: IVec3| -> BlockId {
        match chunk.try_get(cell - origin) {
            Some(b) => b,
            None => chunks.block(cell),
        }
    };
    // A víz-oszlop mélysége a `cell`-ig lefelé: 0 (nincs víz) .. 1 (legalább DEPTH_FULL blokk).
    const DEPTH_FULL: i32 = 5;
    let column = |cell: IVec3| -> f32 {
        let mut n = 0;
        while n < DEPTH_FULL && at(cell - IVec3::Y * n) == water {
            n += 1;
        }
        n as f32 / DEPTH_FULL as f32
    };
    let corner = |cell: IVec3, dx: i32, dz: i32| -> f32 {
        // A (dx, dz) sarok körüli négy oszlop átlaga.
        let mut sum = 0.0;
        for (ox, oz) in [(dx - 1, dz - 1), (dx, dz - 1), (dx - 1, dz), (dx, dz)] {
            sum += column(cell + IVec3::new(ox, 0, oz));
        }
        sum / 4.0
    };

    let mut quads = Vec::new();
    for y in 0..CHUNK_SIZE as i32 {
        for z in 0..CHUNK_SIZE as i32 {
            for x in 0..CHUNK_SIZE as i32 {
                let cell = origin + IVec3::new(x, y, z);
                if at(cell) != water || at(cell + IVec3::Y) == water {
                    continue;
                }
                let mut quad = WaterQuad::horizontal(vec3(cell.x as f32, surface_y(cell), cell.z as f32), vec2(1.0, 1.0));
                quad.depth = [corner(cell, 0, 0), corner(cell, 1, 0), corner(cell, 1, 1), corner(cell, 0, 1)];
                quads.push(quad);
            }
        }
    }
    quads
}

/// Betöltött chunkok víz-lapjai a rendererbe, kitöltéskor törlés.
pub fn sync_surfaces(
    gfx: Res<Graphics>,
    chunks: Res<Chunks>,
    water: Option<ResMut<WaterSurfaceRenderer>>,
    mut loaded: MessageReader<ChunkLoaded>,
    mut unloaded: MessageReader<ChunkUnloaded>,
) {
    let Some(mut water) = water else {
        loaded.clear();
        unloaded.clear();
        return;
    };
    for e in unloaded.read() {
        water.remove(e.handle);
    }
    for e in loaded.read() {
        if let Some(chunk) = chunks.get(e.handle) {
            water.set_surfaces(&gfx, e.handle, &chunk_quads(&chunks, chunk));
        }
    }
}

/// Egy chunk víz-lapjainak újraszámolása (szerkesztés után).
pub fn refresh_chunk(gfx: &Graphics, chunks: &Chunks, water: &mut WaterSurfaceRenderer, handle: ChunkHandle) {
    if let Some(chunk) = chunks.get(handle) {
        water.set_surfaces(gfx, handle, &chunk_quads(chunks, chunk));
    }
}

/// Fröccsenés a `pos` ponton (a víz felszínén): a vízcseppek felfelé és kifelé repülnek, a gravitáció
/// visszahúzza őket, egy kis gyűrű pedig szétterül a felszínen. `strength`: 1 egy átlagos fröccsenés.
pub fn splash(particles: &mut ParticleRenderer, pos: Vec3, strength: f32, seed: &mut u32) {
    let mut rand = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed % 10_000) as f32 / 10_000.0
    };
    let drops = (24.0 * strength) as u32 + 6;
    for _ in 0..drops {
        let angle = rand() * std::f32::consts::TAU;
        let out = 0.6 + rand() * 1.6 * strength;
        let up = 2.5 + rand() * 3.5 * strength;
        let shade = 0.75 + rand() * 0.25;
        particles.spawn(ParticleDesc {
            pos: pos + Vec3::Y * 0.05,
            vel: vec3(angle.cos() * out, up, angle.sin() * out),
            accel: vec3(0.0, -14.0, 0.0),
            drag: 0.4,
            life: 0.5 + rand() * 0.4,
            size: [0.09 + rand() * 0.05, 0.04],
            color: [Vec4::new(0.6 * shade, 0.8 * shade, 1.0, 0.95), Vec4::new(0.8, 0.92, 1.0, 0.0)],
            fade_in: 0.0,
            shape: ParticleShape::Square,
            ..default()
        });
    }
    // Szétterülő hullámgyűrű.
    for i in 0..14 {
        let angle = i as f32 / 14.0 * std::f32::consts::TAU;
        particles.spawn(ParticleDesc {
            pos: pos + Vec3::Y * 0.02,
            vel: vec3(angle.cos(), 0.0, angle.sin()) * (1.4 * strength + 0.5),
            drag: 2.5,
            life: 0.7,
            size: [0.16, 0.05],
            color: [Vec4::new(0.85, 0.95, 1.0, 0.55), Vec4::new(0.85, 0.95, 1.0, 0.0)],
            fade_in: 0.0,
            shape: ParticleShape::Soft,
            ..default()
        });
    }
}

/// A kamera víz alatt van-e (a felszín alatt egy víz-cellában).
fn camera_underwater(chunks: &Chunks, pos: Vec3) -> bool {
    let cell = pos.floor().as_ivec3();
    is_water(chunks, cell) && pos.y < surface_y(cell)
}

/// A víz alatti effekt erőssége a kamera helyzete szerint, simítva; a felszínen átlépve fröccsen.
pub fn underwater(
    cam: Res<Camera>,
    chunks: Res<Chunks>,
    dt: Res<DeltaTime>,
    mut effects: ResMut<EffectRenderer>,
    mut particles: ResMut<ParticleRenderer>,
    mut was_under: Local<bool>,
    mut seed: Local<u32>,
) {
    let under = camera_underwater(&chunks, cam.pos);
    if let Some(effect) = effects.get_mut::<WaterEffect>() {
        let target = if under { 1.0 } else { 0.0 };
        let k = (dt.as_secs_f32() * 6.0).min(1.0);
        effect.strength += (target - effect.strength) * k;
        if (effect.strength - target).abs() < 0.003 {
            effect.strength = target;
        }
    }
    if under != *was_under {
        *was_under = under;
        let cell = cam.pos.floor().as_ivec3();
        if *seed == 0 {
            *seed = 0x2545_f491;
        }
        splash(&mut particles, vec3(cam.pos.x, surface_y(cell), cam.pos.z), 0.8, &mut seed);
    }
}

/// V: fröccsenés a nézett pont előtt, ahol a sugár eléri a víz felszínét (próbaként).
pub fn throw_splash(
    keys: Res<ButtonInput<KeyCode>>,
    cam: Res<Camera>,
    chunks: Res<Chunks>,
    mut particles: ResMut<ParticleRenderer>,
    mut seed: Local<u32>,
) {
    if !keys.just_pressed(KeyCode::KeyV) {
        return;
    }
    if *seed == 0 {
        *seed = 0x9e37_79b9;
    }
    let forward = cam.forward();
    for i in 0..400 {
        let p = cam.pos + forward * (i as f32 * 0.25);
        let cell = p.floor().as_ivec3();
        if is_water(&chunks, cell) && p.y < surface_y(cell) {
            splash(&mut particles, vec3(p.x, surface_y(cell), p.z), 1.2, &mut seed);
            return;
        }
    }
}

/// Por a levegőben: a kamera körül lassan lebegő, apró, puha részecskék.
pub fn ambient_particles(cam: Res<Camera>, dt: Res<DeltaTime>, mut particles: ResMut<ParticleRenderer>, mut seed: Local<u32>, mut carry: Local<f32>) {
    if *seed == 0 {
        *seed = 0xdead_beef;
    }
    let mut rand = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed % 10_000) as f32 / 10_000.0
    };
    // Másodpercenként ~50 új részecske.
    *carry += dt.as_secs_f32() * 50.0;
    while *carry >= 1.0 {
        *carry -= 1.0;
        let offset = vec3(rand() - 0.5, rand() - 0.5, rand() - 0.5) * 2.0 * 24.0;
        let drift = Vec2::new(rand() - 0.5, rand() - 0.5) * 0.4;
        particles.spawn(ParticleDesc {
            pos: cam.pos + offset,
            vel: vec3(drift.x, 0.05 + rand() * 0.1, drift.y),
            drag: 0.3,
            life: 6.0 + rand() * 4.0,
            size: [0.05 + rand() * 0.05, 0.03],
            color: [Vec4::new(1.0, 1.0, 0.9, 0.5), Vec4::new(1.0, 1.0, 0.9, 0.0)],
            fade_in: 0.15,
            shape: ParticleShape::Soft,
            ..default()
        });
    }
}

/// A demó részecske-bemutatójához a blokk-atlasz néhány csempéje (a játék kéri le név szerint).
#[derive(Resource, Clone, Copy)]
pub struct DemoTiles {
    pub water: Option<TileId>,
    pub cobble: Option<TileId>,
    pub grass: Option<TileId>,
    pub heart: Option<TileId>,
}

/// X: részecske-bemutató a nézett pont előtt: animált (a képkockák az élettartam alatt játszódnak le),
/// világító (a csempe `emissive` texelei és az `emission`) és lapként fekvő, textúrázott részecskék.
pub fn particle_showcase(
    keys: Res<ButtonInput<KeyCode>>,
    cam: Res<Camera>,
    tiles: Res<DemoTiles>,
    mut particles: ResMut<ParticleRenderer>,
    mut seed: Local<u32>,
) {
    if !keys.just_pressed(KeyCode::KeyX) {
        return;
    }
    if *seed == 0 {
        *seed = 0x7f4a_7c15;
    }
    let mut rand = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed % 10_000) as f32 / 10_000.0
    };
    let center = cam.pos + cam.forward() * 6.0;
    // 1. Animált víz-sprite-ok: a képkockák egyszer lejátszódnak.
    for _ in 0..4 {
        particles.spawn(ParticleDesc {
            pos: center + vec3(rand() - 0.5, rand() * 0.5, rand() - 0.5) * 2.0,
            vel: vec3(0.0, 0.4, 0.0),
            life: 1.8,
            size: [0.7, 0.9],
            color: [Vec4::ONE, Vec4::new(1.0, 1.0, 1.0, 0.0)],
            tile: tiles.water,
            anim_over_life: true,
            spin: rand() - 0.5,
            ..default()
        });
    }
    // 2. Világító parázs: a kő csempe világító texelei fénytől függetlenek, a többi része árnyékolt.
    for _ in 0..10 {
        let angle = rand() * std::f32::consts::TAU;
        particles.spawn(ParticleDesc {
            pos: center + Vec3::Y * 0.5,
            vel: vec3(angle.cos() * 1.2, 1.5 + rand() * 2.0, angle.sin() * 1.2),
            accel: vec3(0.0, -2.5, 0.0),
            drag: 0.6,
            life: 2.0 + rand(),
            size: [0.35, 0.1],
            color: [Vec4::ONE, Vec4::new(1.0, 0.6, 0.4, 0.0)],
            tile: tiles.cobble,
            emission: 0.6,
            spin: (rand() - 0.5) * 6.0,
            ..default()
        });
    }
    // 3. Lehulló levelek: füvet mintázó, a fénytől függő, forgó részecskék.
    for _ in 0..12 {
        particles.spawn(ParticleDesc {
            pos: center + vec3(rand() - 0.5, 1.5 + rand(), rand() - 0.5) * 2.0,
            vel: vec3(rand() - 0.5, 0.0, rand() - 0.5),
            accel: vec3(0.0, -1.2, 0.0),
            drag: 1.5,
            life: 3.0,
            size: [0.25, 0.25],
            color: [Vec4::ONE, Vec4::new(1.0, 1.0, 1.0, 0.0)],
            tile: tiles.grass,
            spin: (rand() - 0.5) * 8.0,
            ..default()
        });
    }
    // 4. Vízszintes, szétterülő hullámgyűrűk (lapként): a víz csempéjéből.
    for i in 0..2 {
        particles.spawn(ParticleDesc {
            pos: center - Vec3::Y * 1.0,
            life: 1.6 + i as f32 * 0.4,
            size: [0.4, 3.0 + i as f32 * 1.5],
            color: [Vec4::new(1.0, 1.0, 1.0, 0.8), Vec4::new(1.0, 1.0, 1.0, 0.0)],
            tile: tiles.water,
            anim_over_life: false,
            facing: ParticleFacing::Flat,
            rotation: i as f32 * 0.8,
            ..default()
        });
    }
}
