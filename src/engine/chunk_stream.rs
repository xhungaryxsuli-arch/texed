//! Chunk-streamelés: a `ChunkStreamer` a fókusz (a játékos) körül tartja betöltve a chunkokat. A
//! közeli, még hiányzókat a legközelebbitől kezdve tölti (frame-enként legfeljebb `max_loads_per_frame`
//! db, hogy ne akadjon a frame), a távolabbiakat kitölti. Hogy mit generáljon és milyen magasan
//! érdemes chunkot tartani egy oszlopban, azt a játék adja (a generátor és az oszlop-tartomány).
//!
//! ```ignore
//! let streamer = ChunkStreamer::new(
//!     10,                                           // sugár chunkban (vízszintesen)
//!     |chunk: &mut Chunk| worldgen(chunk),          // a chunk tartalma (szálbiztos)
//!     |column: IVec2| (0, max_height_chunk(column)),// a tartott chunk-y tartomány az oszlopban (bezárólag)
//! );
//! // Frame-enként a fókusz: `streamer.focus = player_pos;`
//! ```
//!
//! A chunkok betöltése/kitöltése a `Chunks`-on át megy, ezért a `ChunkLoaded` / `ChunkUnloaded` üzenetek
//! (és a rájuk épülő renderelők) magától működnek.

use super::chunks::{CHUNK_SIZE, Chunk, Chunks};
use bevy_app::{App, Plugin, PreUpdate};
use bevy_ecs::prelude::*;
use bevy_math::{IVec2, IVec3, Vec3};
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

type Generator = Arc<dyn Fn(&mut Chunk) + Send + Sync>;
type ColumnRange = Arc<dyn Fn(IVec2) -> (i32, i32) + Send + Sync>;

#[derive(Resource)]
pub struct ChunkStreamer {
    /// A fókusz világ-pozíciója (blokk): ennek a chunkjai töltődnek be.
    pub focus: Vec3,
    /// Betöltési sugár chunkokban (vízszintesen).
    pub radius: i32,
    /// A kitöltés a sugár + ennyi chunknál kezdődik (hogy a határon ne villogjon be-ki).
    pub unload_margin: i32,
    /// Frame-enként legfeljebb ennyi új chunk kerül sorba.
    pub max_loads_per_frame: usize,
    generator: Generator,
    column: ColumnRange,
    cache: HashMap<IVec2, (i32, i32)>,
}

impl ChunkStreamer {
    /// `column`: egy oszlopban (chunk x, z) a tartott chunk-y tartomány alsó és felső széle (bezárólag),
    /// pl. a felszín magasságából; üres (alsó > felső) tartomány: az oszlop nem kell.
    pub fn new(
        radius: i32,
        generator: impl Fn(&mut Chunk) + Send + Sync + 'static,
        column: impl Fn(IVec2) -> (i32, i32) + Send + Sync + 'static,
    ) -> Self {
        Self {
            focus: Vec3::ZERO,
            radius,
            unload_margin: 2,
            max_loads_per_frame: 6,
            generator: Arc::new(generator),
            column: Arc::new(column),
            cache: HashMap::new(),
        }
    }

    fn range(&mut self, column: IVec2) -> RangeInclusive<i32> {
        let (lo, hi) = *self.cache.entry(column).or_insert_with(|| (self.column)(column));
        lo..=hi
    }

    /// A fókusz chunk-oszlopa.
    pub fn center(&self) -> IVec2 {
        IVec2::new((self.focus.x / CHUNK_SIZE as f32).floor() as i32, (self.focus.z / CHUNK_SIZE as f32).floor() as i32)
    }

    /// Egy lépés: a hiányzó közeli chunkok sorba állítása és a távoliak kitöltése.
    pub fn update(&mut self, chunks: &mut Chunks) {
        let center = self.center();
        let r = self.radius;
        let budget = self.max_loads_per_frame.saturating_sub(chunks.pending());

        // Hiányzó chunkok, a legközelebbi elöl.
        let mut missing: Vec<(i32, IVec3)> = Vec::new();
        for dz in -r..=r {
            for dx in -r..=r {
                let dist = dx * dx + dz * dz;
                if dist > r * r {
                    continue;
                }
                let column = center + IVec2::new(dx, dz);
                for y in self.range(column) {
                    let pos = IVec3::new(column.x, y, column.y);
                    if chunks.at(pos).is_none() {
                        missing.push((dist, pos));
                    }
                }
            }
        }
        missing.sort_unstable_by_key(|(dist, pos)| (*dist, pos.y));
        for &(_, pos) in missing.iter().take(budget) {
            let generator = self.generator.clone();
            chunks.load(pos, move |chunk| generator(chunk));
        }

        // Kitöltés: a sugáron + margón kívüliek.
        let limit = (r + self.unload_margin) * (r + self.unload_margin);
        let far: Vec<_> = chunks
            .iter()
            .filter(|(_, c)| {
                let d = c.pos() - IVec3::new(center.x, c.pos().y, center.y);
                d.x * d.x + d.z * d.z > limit
            })
            .map(|(h, _)| h)
            .collect();
        for handle in far {
            chunks.unload(handle);
        }
        if self.cache.len() > 8192 {
            self.cache.retain(|c, _| (*c - center).length_squared() <= limit + 64);
        }
    }
}

fn stream_chunks(streamer: Option<ResMut<ChunkStreamer>>, chunks: Option<ResMut<Chunks>>) {
    if let (Some(mut streamer), Some(mut chunks)) = (streamer, chunks) {
        streamer.update(&mut chunks);
    }
}

/// A `ChunkStreamer` léptetése a `PreUpdate`-ben (a `ChunksPlugin` után kell hozzáadni; a resource-t a játék teszi be).
pub struct ChunkStreamPlugin;

impl Plugin for ChunkStreamPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, stream_chunks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::blocks::BlockId;

    #[test]
    fn loads_nearest_first_within_budget_and_unloads_far_chunks() {
        let mut chunks = Chunks::default();
        let mut s = ChunkStreamer::new(2, |c| c.fill(BlockId(1)), |_| (0, 1));
        s.max_loads_per_frame = 4;
        s.focus = Vec3::new(16.0, 10.0, 16.0);
        s.update(&mut chunks);
        // Nincs még generálva (PostUpdate dolga), de a sorban van, a legközelebbiek.
        assert_eq!(chunks.pending(), 4);
        assert!(chunks.at(IVec3::new(0, 0, 0)).is_some() && chunks.at(IVec3::new(0, 1, 0)).is_some(), "a fókusz chunkja elöl");
        chunks.generate_pending();
        for _ in 0..30 {
            s.update(&mut chunks);
            chunks.generate_pending();
        }
        // Sugár 2 körben: 13 oszlop × 2 magasság.
        assert_eq!(chunks.loaded(), 13 * 2);
        // A fókusz elmozdul: a régi oszlopok kikerülnek.
        s.focus = Vec3::new(16.0 + 32.0 * 20.0, 10.0, 16.0);
        for _ in 0..40 {
            s.update(&mut chunks);
            chunks.generate_pending();
        }
        assert!(chunks.at(IVec3::new(0, 0, 0)).is_none(), "a távoli chunk kitöltődött");
        assert!(chunks.at(IVec3::new(20, 0, 0)).is_some());
    }

    #[test]
    fn empty_column_ranges_load_nothing() {
        let mut chunks = Chunks::default();
        let mut s = ChunkStreamer::new(1, |_| {}, |_| (1, 0));
        s.update(&mut chunks);
        assert_eq!(chunks.pending(), 0);
    }
}
