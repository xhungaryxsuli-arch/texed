//! Chunkok rajzolása. Minden látható blokk-oldal egy `Face`: egy instancolt quad (8 bájt), a
//! shader bontja ki 6 vertexszé. A face csak a pozícióját, az oldalát és a csempéjét viszi; a
//! csempe téglalapját a shader a `tiles` storage bufferből olvassa.
//!
//! ```ignore
//! fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>) {
//!     let table = assets.load_blocks::<Blocks>("blocks.txt").unwrap();
//!     let textures = BlockTextures::new(&gfx, &table);          // atlasz + csempék a GPU-n
//!     commands.insert_resource(ChunkRenderer::new(&gfx, &assets, &table, &textures, default()));
//! }
//!
//! fn draw(gfx: Res<Graphics>, renderer: Res<ChunkRenderer>) {
//!     renderer.draw(&gfx, view_proj);
//! }
//! ```
//!
//! Újraépítés: a `ChunksPlugin` magától újraépíti a betöltött chunkot és a szomszédait (a határon
//! lévő oldalak és az AO miatt), kitöltéskor eldobja a mesh-t. Szerkesztés után: `set_dirty(handle)`,
//! vagy egy blokk átírása után `set_dirty_around(&chunks, világpozíció)` (a szomszéd chunkokat is,
//! ha a blokk a határon van).
//!
//! **Voxel Ambient Occlusion** (`ChunkRendererDesc::ambient_occlusion`): a quad minden sarka
//! annyira sötétebb, ahány tömör blokk veszi körül (0–3 szint), a shader a sarkok között átmenetet
//! számol. Költsége a meshelésnél van (sarkonként 3 blokk lekérdezése), a rajzolás ugyanannyi.
//! A piszkos chunkok a `PostUpdate`-ben, párhuzamosan épülnek újra.

use super::assets::Assets;
use super::blocks::{BlockId, BlockTable, Side, TileId};
use super::chunks::{CHUNK_SIZE, Chunk, ChunkHandle, ChunkLoaded, ChunkUnloaded, Chunks};
use super::internal::{Buffer, BufferDesc, Filter, Graphics, Mips, Shader, ShaderSource, Texture, TextureDesc, Wrap};
use bevy_ecs::prelude::*;
use bevy_math::{IVec3, Mat4, UVec3};
use bytemuck::{Pod, Zeroable};
use std::collections::{HashMap, HashSet};

/// Egy látható blokk-oldal, instancolt quadként.
///
/// `data`: `x | y << 5 | z << 10 | side << 15 | ao << 18 | flip << 26`
/// - x, y, z: a blokk helye a chunkban, side: a `Side`,
/// - ao: sarkonként 2 bit (0 = legsötétebb, 3 = nincs takarás), a sarkok sorrendje kívülről nézve:
///   bal alsó, jobb alsó, jobb felső, bal felső,
/// - flip: a quad a másik átlója mentén vágódik háromszögekre (hogy az AO átmenet ne legyen ferde).
///
/// `tile`: a `TileId`. A maradék bitek a későbbieké (fény, greedy méret).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq, Eq, Debug)]
pub struct Face {
    pub data: u32,
    pub tile: u32,
}
crate::impl_vertex!(Face { data: U32, tile: U32 });

impl Face {
    /// Takarás nélküli face (mind a 4 sarok AO-ja 3).
    pub fn new(local: UVec3, side: Side, tile: TileId) -> Self {
        Self::with_ao(local, side, tile, [3; 4])
    }

    /// Face sarkonkénti AO-val (0..=3, `CORNERS` sorrendben).
    pub fn with_ao(local: UVec3, side: Side, tile: TileId, ao: [u8; 4]) -> Self {
        let packed = ao.iter().enumerate().fold(0u32, |acc, (i, &a)| acc | ((a.min(3) as u32) << (i * 2)));
        // A sötétebb átló mentén vágunk, különben az interpoláció ferde csíkot rajzol.
        let flip = (ao[0] as u32 + ao[2] as u32) < (ao[1] as u32 + ao[3] as u32);
        Self {
            data: local.x | local.y << 5 | local.z << 10 | (side as u32) << 15 | packed << 18 | (flip as u32) << 26,
            tile: tile.0 as u32,
        }
    }

    pub fn ao(&self) -> [u8; 4] {
        std::array::from_fn(|i| ((self.data >> (18 + i * 2)) & 3) as u8)
    }

    pub fn flipped(&self) -> bool {
        (self.data >> 26) & 1 == 1
    }
}

/// Oldalanként a quad 4 sarka az egységkockában, kívülről nézve az óramutatóval ellentétesen
/// (bal alsó, jobb alsó, jobb felső, bal felső). Ugyanez a táblázat van a `chunk.wgsl`-ben.
pub const CORNERS: [[[i32; 3]; 4]; 6] = [
    [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]], // top
    [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]], // bottom
    [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]], // north
    [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]], // south
    [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]], // east
    [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]], // west
];

/// A blokk-csempék a GPU-n: az atlasz textúra és a `tiles` storage buffer (csempénként egy
/// `vec4`: uv min.xy, uv max.xy). Olcsón klónozható; több renderer is használhatja ugyanazt.
#[derive(Clone)]
pub struct BlockTextures {
    pub atlas: Texture,
    pub tiles: Buffer,
}

impl BlockTextures {
    pub fn new(gfx: &Graphics, table: &BlockTable) -> Self {
        let image = table.atlas();
        let atlas = gfx.texture(TextureDesc {
            filter: Filter::Nearest,
            mips: Mips::None,
            wrap: Wrap::Clamp,
            ..TextureDesc::from_image(image)
        });
        let size = image.size.as_vec2();
        let uvs: Vec<[f32; 4]> = table
            .tiles()
            .iter()
            .map(|t| {
                // Egy kicsit beljebb a széltől: a pontos határon a Nearest mintavétel a szomszéd
                // csempe pixelét is eltalálhatja (vékony csíkok a blokkok között).
                let inset = 0.01;
                let min = (t.min.as_vec2() + inset) / size;
                let max = ((t.max + 1).as_vec2() - inset) / size;
                [min.x, min.y, max.x, max.y]
            })
            .collect();
        // Üres storage buffer nem lehet; a `max(1)` miatt mindig legalább egy elem.
        let uvs = if uvs.is_empty() { vec![[0.0; 4]] } else { uvs };
        let tiles = gfx.buffer(&uvs, BufferDesc::storage());
        Self { atlas, tiles }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ChunkRendererDesc {
    /// Saját shader. `None`: `assets/engine/shaders/chunk.wgsl`.
    pub shader: Option<ShaderSource>,
    /// Voxel Ambient Occlusion: sötétebb sarkok és illesztések. Alapból ki.
    pub ambient_occlusion: bool,
}

/// A chunk mesh-e (újra)épült.
#[derive(Message, Clone, Copy, Debug)]
pub struct ChunkMeshLoaded {
    pub handle: ChunkHandle,
}

/// A chunk mesh-e eldobódott.
#[derive(Message, Clone, Copy, Debug)]
pub struct ChunkMeshUnloaded {
    pub handle: ChunkHandle,
}

struct Mesh {
    /// `None`: nincs látható oldal (pl. csupa levegő).
    faces: Option<Buffer>,
    count: u32,
    origin: IVec3,
}

#[derive(Resource)]
pub struct ChunkRenderer {
    shader: Shader,
    textures: BlockTextures,
    /// `BlockId` szerint: a 6 oldal csempéje (a `BlockTable`-ből másolva).
    block_tiles: Vec<[TileId; 6]>,
    ambient_occlusion: bool,
    meshes: HashMap<ChunkHandle, Mesh>,
    dirty: HashSet<ChunkHandle>,
    events: Vec<(ChunkHandle, bool)>,
}

impl ChunkRenderer {
    /// A `gfx` és az `assets` csak itt kell (shader betöltése, textúrák bekötése), nem tárolja őket.
    pub fn new(
        gfx: &Graphics,
        assets: &Assets,
        table: &BlockTable,
        textures: &BlockTextures,
        desc: ChunkRendererDesc,
    ) -> Self {
        let source = desc.shader.unwrap_or_else(|| {
            ShaderSource::file(assets.path("engine/shaders/chunk.wgsl").expect("engine shader útvonal"))
        });
        let shader = gfx.shader(source);
        shader.texture("atlas", &textures.atlas);
        shader.buffer("tiles", &textures.tiles);

        let block_tiles = (0..table.block_count())
            .map(|i| table.block(BlockId(i as u16)).unwrap_or([TileId(0); 6]))
            .collect();

        Self {
            shader,
            textures: textures.clone(),
            block_tiles,
            ambient_occlusion: desc.ambient_occlusion,
            meshes: HashMap::new(),
            dirty: HashSet::new(),
            events: Vec::new(),
        }
    }

    /// A chunk a `PostUpdate`-ben újraépül (pl. szerkesztés után).
    pub fn set_dirty(&mut self, handle: ChunkHandle) {
        self.dirty.insert(handle);
    }

    /// Egy blokk átírása után: a blokk chunkja, és ha a blokk a chunk szélén van, az összes
    /// szomszéd chunk, amelyiket érinti (az oldalak és az AO miatt, átlósan is).
    pub fn set_dirty_around(&mut self, chunks: &Chunks, world: IVec3) {
        let (pos, local) = super::chunks::world_to_chunk(world);
        let last = CHUNK_SIZE - 1;
        let range = |v: u32| (if v == 0 { -1 } else { 0 })..=(if v == last { 1 } else { 0 });
        for dy in range(local.y) {
            for dz in range(local.z) {
                for dx in range(local.x) {
                    if let Some(h) = chunks.at(pos + IVec3::new(dx, dy, dz)) {
                        self.set_dirty(h);
                    }
                }
            }
        }
    }

    /// Eldobja a chunk mesh-ét. Kitöltéskor magától megtörténik.
    pub fn remove(&mut self, handle: ChunkHandle) {
        self.dirty.remove(&handle);
        if self.meshes.remove(&handle).is_some() {
            self.events.push((handle, false));
        }
    }

    pub fn textures(&self) -> &BlockTextures {
        &self.textures
    }

    /// A shader, pl. saját uniformok beállításához.
    pub fn shader(&self) -> &Shader {
        &self.shader
    }

    /// Hány chunknak van mesh-e, és összesen hány face-e.
    pub fn stats(&self) -> (usize, u64) {
        (self.meshes.len(), self.meshes.values().map(|m| m.count as u64).sum())
    }

    /// Az összes chunk kirajzolása chunkonként egy draw hívással. A mélységi tesztet és a
    /// cullingot a hívó állítja (`gfx.state`).
    pub fn draw(&self, gfx: &Graphics, view_proj: Mat4) {
        self.shader.uniform("view_proj", view_proj);
        for mesh in self.meshes.values() {
            let Some(faces) = &mesh.faces else { continue };
            self.shader.uniform("chunk_origin", mesh.origin.as_vec3());
            gfx.draw_arrays_instanced(&self.shader, &[faces], 6, mesh.count);
        }
    }

    /// A piszkos chunkok újraépítése: a face-ek párhuzamosan, a feltöltés utána egyben.
    fn rebuild(&mut self, gfx: &Graphics, chunks: &Chunks) {
        if self.dirty.is_empty() {
            return;
        }
        let dirty: Vec<(ChunkHandle, &Chunk)> =
            self.dirty.drain().filter_map(|h| chunks.get(h).map(|c| (h, c))).collect();

        let mut built: Vec<Vec<Face>> = vec![Vec::new(); dirty.len()];
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let per_thread = dirty.len().div_ceil(threads).max(1);
        let block_tiles = &self.block_tiles;
        let ao = self.ambient_occlusion;
        std::thread::scope(|scope| {
            for (jobs, out) in dirty.chunks(per_thread).zip(built.chunks_mut(per_thread)) {
                scope.spawn(move || {
                    for ((_, chunk), faces) in jobs.iter().zip(out) {
                        *faces = build_faces(chunks, chunk, block_tiles, ao);
                    }
                });
            }
        });

        for ((handle, chunk), faces) in dirty.into_iter().zip(built) {
            let buffer = (!faces.is_empty()).then(|| gfx.buffer(&faces, BufferDesc::instance::<Face>()));
            self.meshes.insert(handle, Mesh { faces: buffer, count: faces.len() as u32, origin: chunk.origin() });
            self.events.push((handle, true));
        }
    }
}

/// Egy chunk látható oldalai. Egy oldal akkor látszik, ha a szomszéd blokk levegő; a chunk
/// határán a szomszéd chunkból néz (ha az nincs betöltve, levegőnek veszi). `ao`: sarkonkénti
/// takarás számítása (a szomszéd chunkokból is, átlósan).
pub fn build_faces(chunks: &Chunks, chunk: &Chunk, block_tiles: &[[TileId; 6]], ao: bool) -> Vec<Face> {
    // A 3x3x3 környező chunk (a középső maga a chunk), hogy a határon túli blokkok is olcsók legyenek.
    let near: [Option<&Chunk>; 27] = std::array::from_fn(|i| {
        let d = IVec3::new(i as i32 % 3, i as i32 / 3 % 3, i as i32 / 9) - 1;
        if d == IVec3::ZERO { Some(chunk) } else { chunks.at(chunk.pos() + d).and_then(|h| chunks.get(h)) }
    });
    let size = IVec3::splat(CHUNK_SIZE as i32);
    let solid = |p: IVec3| -> bool {
        if let Some(b) = chunk.try_get(p) {
            return !b.is_air();
        }
        let d = p.div_euclid(size) + 1;
        near[(d.x + d.y * 3 + d.z * 9) as usize].is_some_and(|c| !c.get(p.rem_euclid(size).as_uvec3()).is_air())
    };

    let mut faces = Vec::new();
    for y in 0..CHUNK_SIZE {
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let local = UVec3::new(x, y, z);
                let block = chunk.get(local);
                if block.is_air() {
                    continue;
                }
                let Some(tiles) = block_tiles.get(block.0 as usize) else { continue };
                for side in Side::ALL {
                    let normal = side.normal();
                    let front = local.as_ivec3() + normal;
                    if solid(front) {
                        continue;
                    }
                    let tile = tiles[side as usize];
                    if !ao {
                        faces.push(Face::new(local, side, tile));
                        continue;
                    }
                    let levels = CORNERS[side as usize].map(|corner| {
                        // A sarok felé mutató két érintőirány (a normál tengelyén 0).
                        let c = IVec3::from_array(corner) * 2 - 1;
                        let (mut u, mut v) = (IVec3::ZERO, IVec3::ZERO);
                        for axis in 0..3 {
                            if normal[axis] == 0 {
                                if u == IVec3::ZERO {
                                    u[axis] = c[axis];
                                } else {
                                    v[axis] = c[axis];
                                }
                            }
                        }
                        corner_ao(solid(front + u), solid(front + v), solid(front + u + v))
                    });
                    faces.push(Face::with_ao(local, side, tile, levels));
                }
            }
        }
    }
    faces
}

/// A klasszikus voxel AO: két oldalszomszéd együtt teljesen besötétít, különben a tömörek száma számít.
fn corner_ao(side1: bool, side2: bool, corner: bool) -> u8 {
    if side1 && side2 { 0 } else { 3 - (side1 as u8 + side2 as u8 + corner as u8) }
}

/// A `ChunksPlugin` rendszere: chunk-üzenetek → piszkos jelölés, újraépítés, mesh-üzenetek.
pub(super) fn sync_chunk_renderer(
    gfx: Res<Graphics>,
    chunks: Res<Chunks>,
    renderer: Option<ResMut<ChunkRenderer>>,
    mut loaded: MessageReader<ChunkLoaded>,
    mut unloaded: MessageReader<ChunkUnloaded>,
    mut mesh_loaded: MessageWriter<ChunkMeshLoaded>,
    mut mesh_unloaded: MessageWriter<ChunkMeshUnloaded>,
) {
    let Some(mut renderer) = renderer else {
        loaded.clear();
        unloaded.clear();
        return;
    };
    // Az átlós szomszédok is, mert az AO a sarkokon át is néz.
    let touch_neighbors = |renderer: &mut ChunkRenderer, pos: IVec3| {
        for i in 0..27 {
            let d = IVec3::new(i % 3, i / 3 % 3, i / 9) - 1;
            if d != IVec3::ZERO
                && let Some(h) = chunks.at(pos + d)
                && chunks.is_loaded(h)
            {
                renderer.set_dirty(h);
            }
        }
    };
    for e in unloaded.read() {
        renderer.remove(e.handle);
        touch_neighbors(&mut renderer, e.pos);
    }
    for e in loaded.read() {
        renderer.set_dirty(e.handle);
        touch_neighbors(&mut renderer, e.pos);
    }

    renderer.rebuild(&gfx, &chunks);
    for (handle, built) in renderer.events.drain(..) {
        if built {
            mesh_loaded.write(ChunkMeshLoaded { handle });
        } else {
            mesh_unloaded.write(ChunkMeshUnloaded { handle });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_packing() {
        let f = Face::new(UVec3::new(31, 1, 2), Side::West, TileId(9));
        assert_eq!(f.data & 31, 31);
        assert_eq!((f.data >> 5) & 31, 1);
        assert_eq!((f.data >> 10) & 31, 2);
        assert_eq!((f.data >> 15) & 7, Side::West as u32);
        assert_eq!(f.tile, 9);
    }

    #[test]
    fn single_block_has_six_faces_and_borders_use_neighbors() {
        let tiles = vec![[TileId(0); 6], [TileId(1); 6]];
        let mut chunks = Chunks::default();
        let a = chunks.load(IVec3::ZERO, |c| c.set(UVec3::new(31, 0, 0), BlockId(1)));
        chunks.generate_pending();
        let faces = build_faces(&chunks, chunks.get(a).unwrap(), &tiles, false);
        assert_eq!(faces.len(), 6);

        // A keleti szomszédban egy blokk közvetlenül mellette: a keleti oldal eltűnik.
        let b = chunks.load(IVec3::X, |c| c.set(UVec3::new(0, 0, 0), BlockId(1)));
        chunks.generate_pending();
        let faces = build_faces(&chunks, chunks.get(a).unwrap(), &tiles, false);
        assert_eq!(faces.len(), 5);
        assert!(faces.iter().all(|f| (f.data >> 15) & 7 != Side::East as u32));
        assert_eq!(build_faces(&chunks, chunks.get(b).unwrap(), &tiles, false).len(), 5);
    }

    #[test]
    fn ao_packing_and_flip() {
        let f = Face::with_ao(UVec3::new(3, 4, 5), Side::Top, TileId(2), [0, 3, 1, 3]);
        assert_eq!(f.ao(), [0, 3, 1, 3]);
        assert!(f.flipped(), "a 0-2 átló sötétebb → a másik átló mentén vág");
        assert_eq!(f.data & 0x3ffff, Face::new(UVec3::new(3, 4, 5), Side::Top, TileId(2)).data & 0x3ffff);
        assert!(!Face::new(UVec3::ZERO, Side::Top, TileId(0)).flipped());
        assert_eq!(corner_ao(true, true, false), 0);
        assert_eq!(corner_ao(false, false, true), 2);
        assert_eq!(corner_ao(false, false, false), 3);
    }

    #[test]
    fn ao_darkens_corners_next_to_walls_across_chunks() {
        let tiles = vec![[TileId(0); 6], [TileId(1); 6]];
        let mut chunks = Chunks::default();
        // Padló a chunk sarkában, fölötte (átlósan, a szomszéd chunkban) egy blokk.
        let a = chunks.load(IVec3::ZERO, |c| c.set(UVec3::new(31, 0, 31), BlockId(1)));
        chunks.load(IVec3::new(1, 0, 1), |c| c.set(UVec3::new(0, 1, 0), BlockId(1)));
        chunks.generate_pending();
        let faces = build_faces(&chunks, chunks.get(a).unwrap(), &tiles, true);
        let top = faces.iter().find(|f| (f.data >> 15) & 7 == Side::Top as u32).unwrap();
        // A top sarkai: (0,1,1) (1,1,1) (1,1,0) (0,1,0); csak az (1,1,1) sarok néz a blokk felé.
        assert_eq!(top.ao(), [3, 2, 3, 3]);
        let side = faces.iter().find(|f| (f.data >> 15) & 7 == Side::West as u32).unwrap();
        assert_eq!(side.ao(), [3; 4]);
    }

    #[test]
    fn full_chunk_only_has_its_shell() {
        let tiles = vec![[TileId(0); 6], [TileId(1); 6]];
        let mut chunks = Chunks::default();
        let a = chunks.load(IVec3::ZERO, |c| c.fill(BlockId(1)));
        chunks.generate_pending();
        let faces = build_faces(&chunks, chunks.get(a).unwrap(), &tiles, false);
        assert_eq!(faces.len(), 6 * 32 * 32);
    }
}
