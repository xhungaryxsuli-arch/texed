//! A chunkokban lerakott BlockEntityk megjelenítése (a Prismek a chunk mesh-be sülnek). Egy chunk betöltésekor a listáikból
//! egy mozdulatlan `EntityRenderer`-csoport születik (ugyanaz a shader, textúra, normál/POM,
//! világítás és árnyék, mint az entitásoknak), a chunk kitöltésekor eltűnnek.
//!
//! Az elhelyezés a játéké: `Chunk::add_prism` / `Chunk::add_block_entity` a generátorból.

use super::renderer::{EntityRenderer, StaticGroupId};
use crate::engine::chunks::{ChunkHandle, ChunkLoaded, ChunkUnloaded, Chunks, CHUNK_SIZE};
use bevy_ecs::prelude::*;
use bevy_math::{Mat4, Vec3};
use std::collections::HashMap;

/// Chunkonként a belőle született mozdulatlan csoport.
#[derive(Resource, Default)]
pub struct ChunkModels {
    groups: HashMap<ChunkHandle, StaticGroupId>,
}

impl ChunkModels {
    /// Hány chunknak van lerakott modellje.
    pub fn len(&self) -> usize {
        self.groups.len()
    }
}

/// Egy chunk BlockEntityi egyetlen csoportként kerülnek a rendererbe: modellenként egy
/// draw hívás, chunkonként egy buffer, látótér-vágással.
pub(super) fn sync_chunk_models(
    mut loaded: MessageReader<ChunkLoaded>,
    mut unloaded: MessageReader<ChunkUnloaded>,
    chunks: Res<Chunks>,
    renderer: Option<ResMut<EntityRenderer>>,
    mut spawned: ResMut<ChunkModels>,
) {
    let Some(mut renderer) = renderer else { return };
    for e in unloaded.read() {
        if let Some(id) = spawned.groups.remove(&e.handle) {
            renderer.remove_static_group(id);
        }
    }
    for e in loaded.read() {
        let Some(chunk) = chunks.get(e.handle) else { continue };
        if chunk.block_entities().is_empty() {
            continue;
        }
        let origin = chunk.origin().as_vec3();
        let mut instances = Vec::with_capacity(chunk.block_entities().len());
        for b in chunk.block_entities() {
            debug_assert!(b.cell.max_element() < CHUNK_SIZE);
            let at = origin + b.cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
            instances.push((b.model, Mat4::from_translation(at)));
        }
        // A chunk kockája, két blokkal kibővítve (a BlockEntityk kilóghatnak a cellából).
        let id = renderer.add_static_group(&instances, origin - Vec3::splat(2.0), origin + Vec3::splat(CHUNK_SIZE as f32 + 2.0));
        spawned.groups.insert(e.handle, id);
    }
}
