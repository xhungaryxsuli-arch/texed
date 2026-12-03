//! Chunkok a memóriában. A `Chunks` csak tárol: betölt (generátorral), kitölt, és erről
//! üzenetet küld. A rajzolás a `ChunkRenderer` dolga.
//!
//! ```ignore
//! fn chunkgen(chunk: &mut Chunk) {                       // bármelyik szálon futhat
//!     if chunk.pos().y < 0 { chunk.fill(Blocks::Stone) }
//! }
//!
//! fn setup(mut chunks: ResMut<Chunks>) {
//!     for x in -4..4 { for z in -4..4 { chunks.load(ivec3(x, 0, z), chunkgen); } }
//! }   // a PostUpdate-ben az összes függő chunk párhuzamosan generálódik → ChunkLoaded
//!
//! fn place(mut chunks: ResMut<Chunks>, mut renderer: ResMut<ChunkRenderer>) {
//!     let (pos, local) = world_to_chunk(ivec3(10, 5, -3));
//!     if let Some(h) = chunks.at(pos) && let Some(chunk) = chunks.get_mut(h) {
//!         chunk.set(local, Blocks::Dirt);
//!         renderer.set_dirty(h);
//!     }
//! }
//! ```
//!
//! **Szálak:** a `load` csak feljegyzi a kérést. A `ChunksPlugin` a `PostUpdate` elején az összes
//! addig kért chunkot egyszerre generálja, minden CPU-magon, és megvárja őket (a frame addig áll).
//! A generátor ezért `Send + Sync`: csak a kapott chunkot írhatja, minden mást csak olvashat.

use super::blocks::{BlockId, Side};
use super::chunk_renderer::PrismId;
use super::entity::ModelId;
use bevy_app::{App, Plugin, PostUpdate};
use bevy_ecs::prelude::*;
use bevy_math::{IVec3, UVec3, Vec3};
use std::collections::HashMap;

/// A chunk élhossza blokkban. A chunk kocka: `CHUNK_SIZE³` blokk.
pub const CHUNK_SIZE: u32 = 32;
/// Blokkok száma egy chunkban.
pub const CHUNK_VOLUME: usize = (CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE) as usize;

/// Világ-blokkpozíció → (chunk-pozíció, blokk a chunkon belül).
pub fn world_to_chunk(world: IVec3) -> (IVec3, UVec3) {
    let size = CHUNK_SIZE as i32;
    (world.div_euclid(IVec3::splat(size)), world.rem_euclid(IVec3::splat(size)).as_uvec3())
}

/// Egy lerakott Prism (egyetlen doboz: rönk, lap, oszlop; `ModelKind::Prism`). Az elhelyezést a
/// játék dönti el: tetszőleges float pozíció, nem kötődik a blokk-rácshoz. A chunk mesh-be sül.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrismPlacement {
    pub prism: PrismId,
    /// A lerakott doboz (az elforgatás utáni) legkisebb sarka, chunk-koordinátában, blokk-egységben.
    pub pos: Vec3,
    /// Melyik irányba néz a doboz teteje (`Side::Top`: a modell változatlan).
    pub facing: Side,
}

/// Egy lerakott BlockEntity (`ModelKind::Block`): mozdulatlan, több részes modell egy cellában.
/// A modell origója a cella alján, vízszintesen középen van; az irányát a modell / a játék oldja meg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockEntityPlacement {
    pub model: ModelId,
    pub cell: UVec3,
}

/// Egy chunk blokkjai, Prismjei és BlockEntityi. A pozíció chunk-koordináta: a világban
/// `pos * CHUNK_SIZE`-nál kezdődik. A chunk kitöltésekor minden vele együtt törlődik.
pub struct Chunk {
    pos: IVec3,
    blocks: Box<[BlockId]>,
    prisms: Vec<PrismPlacement>,
    block_entities: Vec<BlockEntityPlacement>,
}

impl Chunk {
    fn index(local: UVec3) -> usize {
        debug_assert!(local.max_element() < CHUNK_SIZE, "a chunkon kívüli pozíció: {local}");
        (local.x + local.z * CHUNK_SIZE + local.y * CHUNK_SIZE * CHUNK_SIZE) as usize
    }

    /// Chunk-koordináta.
    pub fn pos(&self) -> IVec3 {
        self.pos
    }

    /// Az első blokk világ-pozíciója (`pos * CHUNK_SIZE`).
    pub fn origin(&self) -> IVec3 {
        self.pos * CHUNK_SIZE as i32
    }

    pub fn get(&self, local: UVec3) -> BlockId {
        self.blocks[Self::index(local)]
    }

    /// Mint a `get`, de a chunkon kívülre `None`.
    pub fn try_get(&self, local: IVec3) -> Option<BlockId> {
        let inside = local.cmpge(IVec3::ZERO).all() && local.cmplt(IVec3::splat(CHUNK_SIZE as i32)).all();
        inside.then(|| self.get(local.as_uvec3()))
    }

    pub fn set(&mut self, local: UVec3, block: impl Into<BlockId>) {
        self.blocks[Self::index(local)] = block.into();
    }

    pub fn fill(&mut self, block: impl Into<BlockId>) {
        self.blocks.fill(block.into());
    }

    /// Az összes blokk, `x + z*32 + y*32*32` sorrendben.
    pub fn blocks(&self) -> &[BlockId] {
        &self.blocks
    }

    pub fn blocks_mut(&mut self) -> &mut [BlockId] {
        &mut self.blocks
    }

    /// Prism lerakása (a generátorból is hívható). Lásd `PrismPlacement`.
    pub fn add_prism(&mut self, prism: PrismId, pos: Vec3, facing: Side) {
        self.prisms.push(PrismPlacement { prism, pos, facing });
    }

    /// BlockEntity lerakása a `cell` cellába.
    pub fn add_block_entity(&mut self, model: ModelId, cell: UVec3) {
        debug_assert!(cell.max_element() < CHUNK_SIZE, "a chunkon kívüli cella: {cell}");
        self.block_entities.push(BlockEntityPlacement { model, cell });
    }

    pub fn prisms(&self) -> &[PrismPlacement] {
        &self.prisms
    }

    pub fn block_entities(&self) -> &[BlockEntityPlacement] {
        &self.block_entities
    }
}

/// Egy chunk azonosítója. Olcsó (`Copy`). Kitöltés után a régi handle érvénytelen lesz, akkor is,
/// ha ugyanoda új chunk töltődik: a `get` rá `None`-t ad.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChunkHandle {
    slot: u32,
    generation: u32,
}

/// Egy chunk betöltődött (legenerálódott, olvasható).
#[derive(Message, Clone, Copy, Debug)]
pub struct ChunkLoaded {
    pub handle: ChunkHandle,
    pub pos: IVec3,
}

/// Egy chunk kitöltődött; a handle-je ettől kezdve érvénytelen.
#[derive(Message, Clone, Copy, Debug)]
pub struct ChunkUnloaded {
    pub handle: ChunkHandle,
    pub pos: IVec3,
}

type Generator = Box<dyn Fn(&mut Chunk) + Send + Sync>;

enum SlotState {
    Free,
    Pending { pos: IVec3, generator: Generator },
    /// Épp generálódik (a chunk egy worker szálnál van).
    Generating { pos: IVec3 },
    Loaded(Chunk),
}

struct Slot {
    generation: u32,
    state: SlotState,
}

enum Event {
    Loaded(ChunkLoaded),
    Unloaded(ChunkUnloaded),
}

/// A betöltött chunkok. A `ChunksPlugin` hozza létre.
#[derive(Resource, Default)]
pub struct Chunks {
    slots: Vec<Slot>,
    free_slots: Vec<u32>,
    by_pos: HashMap<IVec3, ChunkHandle>,
    /// Kitöltött chunkok blokktömbjei, újrahasznosításra.
    free_blocks: Vec<Box<[BlockId]>>,
    pending: usize,
    events: Vec<Event>,
}

impl Chunks {
    /// Kéri a `pos` chunk betöltését. A `generator` a `PostUpdate`-ben fut le, egy csupa levegő
    /// chunkon, párhuzamosan a többi függő chunkkal; utána jön a `ChunkLoaded`.
    /// Ha a pozíción már van (vagy töltődik) chunk, annak a handle-jét adja, és nem generál újra.
    pub fn load(&mut self, pos: IVec3, generator: impl Fn(&mut Chunk) + Send + Sync + 'static) -> ChunkHandle {
        if let Some(&handle) = self.by_pos.get(&pos) {
            return handle;
        }
        let state = SlotState::Pending { pos, generator: Box::new(generator) };
        let handle = match self.free_slots.pop() {
            Some(slot) => {
                let s = &mut self.slots[slot as usize];
                s.state = state;
                ChunkHandle { slot, generation: s.generation }
            }
            None => {
                self.slots.push(Slot { generation: 0, state });
                ChunkHandle { slot: self.slots.len() as u32 - 1, generation: 0 }
            }
        };
        self.by_pos.insert(pos, handle);
        self.pending += 1;
        handle
    }

    /// Kitölti a chunkot (a még nem generáltat is). `ChunkUnloaded` csak a betöltöttekről megy.
    /// `false`: a handle már érvénytelen volt.
    pub fn unload(&mut self, handle: ChunkHandle) -> bool {
        let Some(slot) = self.slot_mut(handle) else { return false };
        let state = std::mem::replace(&mut slot.state, SlotState::Free);
        slot.generation = slot.generation.wrapping_add(1);
        let pos = match state {
            SlotState::Free => unreachable!(),
            SlotState::Generating { .. } => unreachable!("generálás közben nincs unload"),
            SlotState::Pending { pos, .. } => {
                self.pending -= 1;
                pos
            }
            SlotState::Loaded(chunk) => {
                self.free_blocks.push(chunk.blocks);
                self.events.push(Event::Unloaded(ChunkUnloaded { handle, pos: chunk.pos }));
                chunk.pos
            }
        };
        self.by_pos.remove(&pos);
        self.free_slots.push(handle.slot);
        true
    }

    /// A betöltött chunk. `None`: érvénytelen handle, vagy még nem generálódott le.
    pub fn get(&self, handle: ChunkHandle) -> Option<&Chunk> {
        match &self.slot(handle)?.state {
            SlotState::Loaded(chunk) => Some(chunk),
            _ => None,
        }
    }

    /// Szerkesztéshez. Ha látszania is kell, utána `ChunkRenderer::set_dirty`.
    pub fn get_mut(&mut self, handle: ChunkHandle) -> Option<&mut Chunk> {
        match &mut self.slot_mut(handle)?.state {
            SlotState::Loaded(chunk) => Some(chunk),
            _ => None,
        }
    }

    pub fn is_loaded(&self, handle: ChunkHandle) -> bool {
        self.get(handle).is_some()
    }

    /// A `pos` chunk handle-je (akkor is, ha még csak töltődik).
    pub fn at(&self, pos: IVec3) -> Option<ChunkHandle> {
        self.by_pos.get(&pos).copied()
    }

    /// A betöltött chunkok.
    pub fn iter(&self) -> impl Iterator<Item = (ChunkHandle, &Chunk)> {
        self.slots.iter().enumerate().filter_map(|(i, s)| match &s.state {
            SlotState::Loaded(chunk) => Some((ChunkHandle { slot: i as u32, generation: s.generation }, chunk)),
            _ => None,
        })
    }

    /// Blokk világ-pozíció alapján; nem betöltött helyen levegő.
    pub fn block(&self, world: IVec3) -> BlockId {
        let (pos, local) = world_to_chunk(world);
        self.at(pos).and_then(|h| self.get(h)).map_or(BlockId::AIR, |c| c.get(local))
    }

    /// Hány chunk vár generálásra.
    pub fn pending(&self) -> usize {
        self.pending
    }

    /// Hány chunk van betöltve.
    pub fn loaded(&self) -> usize {
        self.by_pos.len() - self.pending
    }

    fn slot(&self, handle: ChunkHandle) -> Option<&Slot> {
        let slot = self.slots.get(handle.slot as usize)?;
        (slot.generation == handle.generation && !matches!(slot.state, SlotState::Free)).then_some(slot)
    }

    fn slot_mut(&mut self, handle: ChunkHandle) -> Option<&mut Slot> {
        let slot = self.slots.get_mut(handle.slot as usize)?;
        (slot.generation == handle.generation && !matches!(slot.state, SlotState::Free)).then_some(slot)
    }

    /// Legenerálja az összes függő chunkot, minden magon, és megvárja őket.
    pub fn generate_pending(&mut self) {
        if self.pending == 0 {
            return;
        }
        struct Job {
            slot: u32,
            chunk: Chunk,
            generator: Generator,
        }

        let mut jobs = Vec::with_capacity(self.pending);
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if !matches!(slot.state, SlotState::Pending { .. }) {
                continue;
            }
            let SlotState::Pending { pos, generator } =
                std::mem::replace(&mut slot.state, SlotState::Generating { pos: IVec3::ZERO })
            else {
                unreachable!()
            };
            slot.state = SlotState::Generating { pos };
            let blocks = self.free_blocks.pop().unwrap_or_else(|| vec![BlockId::AIR; CHUNK_VOLUME].into());
            jobs.push(Job { slot: i as u32, chunk: Chunk { pos, blocks, prisms: Vec::new(), block_entities: Vec::new() }, generator });
        }
        self.pending = 0;

        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let per_thread = jobs.len().div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            for part in jobs.chunks_mut(per_thread) {
                scope.spawn(move || {
                    for job in part {
                        job.chunk.fill(BlockId::AIR); // az újrahasznosított tömb régi tartalma
                        (job.generator)(&mut job.chunk);
                    }
                });
            }
        });

        for job in jobs {
            let slot = &mut self.slots[job.slot as usize];
            let handle = ChunkHandle { slot: job.slot, generation: slot.generation };
            self.events.push(Event::Loaded(ChunkLoaded { handle, pos: job.chunk.pos }));
            slot.state = SlotState::Loaded(job.chunk);
        }
    }
}

/// `Chunks` resource, `ChunkLoaded`/`ChunkUnloaded` és a hozzájuk tartozó rendszerek a `PostUpdate`-ben:
/// függő chunkok generálása → üzenetek → `ChunkRenderer` frissítése (ha van ilyen resource).
pub struct ChunksPlugin;

impl Plugin for ChunksPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Chunks>()
            .add_message::<ChunkLoaded>()
            .add_message::<ChunkUnloaded>()
            .add_message::<super::chunk_renderer::ChunkMeshLoaded>()
            .add_message::<super::chunk_renderer::ChunkMeshUnloaded>()
            .add_systems(PostUpdate, (generate_chunks, super::chunk_renderer::sync_chunk_renderer).chain());
    }
}

fn generate_chunks(
    mut chunks: ResMut<Chunks>,
    mut loaded: MessageWriter<ChunkLoaded>,
    mut unloaded: MessageWriter<ChunkUnloaded>,
) {
    chunks.generate_pending();
    for event in chunks.events.drain(..) {
        match event {
            Event::Loaded(e) => {
                loaded.write(e);
            }
            Event::Unloaded(e) => {
                unloaded.write(e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stone(chunk: &mut Chunk) {
        chunk.fill(BlockId(3));
        chunk.set(UVec3::new(1, 2, 3), BlockId(7));
    }

    #[test]
    fn world_to_chunk_handles_negatives() {
        assert_eq!(world_to_chunk(IVec3::new(0, 31, 32)), (IVec3::new(0, 0, 1), UVec3::new(0, 31, 0)));
        assert_eq!(world_to_chunk(IVec3::new(-1, -32, -33)), (IVec3::new(-1, -1, -2), UVec3::new(31, 0, 31)));
    }

    #[test]
    fn load_generates_in_parallel_and_reports() {
        let mut chunks = Chunks::default();
        let handles: Vec<_> = (0..20).map(|i| chunks.load(IVec3::new(i, 0, 0), stone)).collect();
        assert_eq!(chunks.pending(), 20);
        assert!(chunks.get(handles[0]).is_none(), "generálás előtt nem olvasható");
        assert_eq!(chunks.load(IVec3::new(0, 0, 0), stone), handles[0], "ugyanaz a pozíció");

        chunks.generate_pending();
        assert_eq!(chunks.pending(), 0);
        assert_eq!(chunks.loaded(), 20);
        let c = chunks.get(handles[5]).unwrap();
        assert_eq!(c.pos(), IVec3::new(5, 0, 0));
        assert_eq!(c.get(UVec3::new(1, 2, 3)), BlockId(7));
        assert_eq!(c.get(UVec3::ZERO), BlockId(3));
        assert_eq!(chunks.block(IVec3::new(5 * 32 + 1, 2, 3)), BlockId(7));
        assert_eq!(chunks.events.iter().filter(|e| matches!(e, Event::Loaded(_))).count(), 20);
    }

    #[test]
    fn unload_invalidates_handle_and_reuses_memory() {
        let mut chunks = Chunks::default();
        let a = chunks.load(IVec3::ZERO, stone);
        chunks.generate_pending();
        assert!(chunks.unload(a));
        assert!(!chunks.unload(a));
        assert!(chunks.get(a).is_none());
        assert_eq!(chunks.at(IVec3::ZERO), None);

        // Ugyanaz a slot, új generáció; az újrahasznosított tömb tiszta.
        let b = chunks.load(IVec3::ZERO, |_| {});
        assert_ne!(a, b);
        chunks.generate_pending();
        assert!(chunks.get(a).is_none());
        assert!(chunks.get(b).unwrap().blocks().iter().all(|b| b.is_air()));
    }

    #[test]
    fn unloading_a_pending_chunk_cancels_it() {
        let mut chunks = Chunks::default();
        let a = chunks.load(IVec3::ZERO, stone);
        assert!(chunks.unload(a));
        chunks.generate_pending();
        assert_eq!(chunks.loaded(), 0);
        assert!(chunks.events.is_empty());
    }

    #[test]
    fn get_mut_edits() {
        let mut chunks = Chunks::default();
        let a = chunks.load(IVec3::new(-1, 0, 0), |_| {});
        chunks.generate_pending();
        chunks.get_mut(a).unwrap().set(UVec3::new(31, 0, 0), BlockId(2));
        assert_eq!(chunks.block(IVec3::new(-1, 0, 0)), BlockId(2));
    }
}
