//! Chunk meshelés: minden látható blokk-oldal egy `Face` (8 bájt), sarkonkénti AO-val.

use crate::engine::blocks::{BlockId, Side, TileId};
use super::prism::{PrismDef, face_map, placed_size};
use crate::engine::chunks::{CHUNK_SIZE, Chunk, Chunks};
use bevy_math::{IVec3, UVec3, Vec3};
use std::collections::HashMap;
use bytemuck::{Pod, Zeroable};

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

/// Egy chunk látható oldalai. Egy oldal akkor látszik, ha a szomszéd blokk levegő; a chunk
/// határán a szomszéd chunkból néz (ha az nincs betöltve, levegőnek veszi). `ao`: sarkonkénti
/// takarás számítása (a szomszéd chunkokból is, átlósan).
pub fn build_faces(chunks: &Chunks, chunk: &Chunk, block_tiles: &[[TileId; 6]], flags: &[u8], ao: bool) -> Vec<Face> {
    let near = Near::new(chunks, chunk, flags);
    let solid = |p: IVec3| near.solid(p);

    let mut faces = Vec::new();
    for y in 0..CHUNK_SIZE {
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let local = UVec3::new(x, y, z);
                let block = chunk.get(local);
                if block.is_air() || has_flag(flags, block, LIQUID) {
                    continue;
                }
                let Some(tiles) = block_tiles.get(block.0 as usize) else { continue };
                for side in Side::ALL {
                    let normal = side.normal();
                    let front = local.as_ivec3() + normal;
                    if solid(front) {
                        continue;
                    }
                    // Két azonos átlátszó blokk (lomb) között nincs oldal.
                    if has_flag(flags, block, TRANSPARENT) && near.block(front) == block {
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

/// A chunk és a 26 szomszédja: egy blokk tömörsége chunkhatáron át is olcsón kérdezhető.
struct Near<'a> {
    chunk: &'a Chunk,
    near: [Option<&'a Chunk>; 27],
    flags: &'a [u8],
}

/// A blokk jelzői (`ChunkRenderer`-ben `BlockId` szerint): folyadék (nem kerül a meshbe), átlátszó (nem takar).
pub const LIQUID: u8 = 1;
pub const TRANSPARENT: u8 = 2;

fn has_flag(flags: &[u8], block: BlockId, flag: u8) -> bool {
    flags.get(block.0 as usize).is_some_and(|f| f & flag != 0)
}

impl<'a> Near<'a> {
    fn new(chunks: &'a Chunks, chunk: &'a Chunk, flags: &'a [u8]) -> Self {
        let near = std::array::from_fn(|i| {
            let d = IVec3::new(i as i32 % 3, i as i32 / 3 % 3, i as i32 / 9) - 1;
            if d == IVec3::ZERO { Some(chunk) } else { chunks.at(chunk.pos() + d).and_then(|h| chunks.get(h)) }
        });
        Self { chunk, near, flags }
    }

    /// Tömör-e a blokk (chunk-koordinátában, a chunkon kívül is); a be nem töltött és a folyadék nem.
    fn solid(&self, p: IVec3) -> bool {
        let block = match self.chunk.try_get(p) {
            Some(b) => b,
            None => {
                let size = IVec3::splat(CHUNK_SIZE as i32);
                let d = p.div_euclid(size) + 1;
                match self.near[(d.x + d.y * 3 + d.z * 9) as usize] {
                    Some(c) => c.get(p.rem_euclid(size).as_uvec3()),
                    None => return false,
                }
            }
        };
        !block.is_air() && !has_flag(self.flags, block, LIQUID | TRANSPARENT)
    }

    /// A blokk (a be nem töltött chunkban levegő).
    fn block(&self, p: IVec3) -> BlockId {
        if let Some(b) = self.chunk.try_get(p) {
            return b;
        }
        let size = IVec3::splat(CHUNK_SIZE as i32);
        let d = p.div_euclid(size) + 1;
        self.near[(d.x + d.y * 3 + d.z * 9) as usize].map_or(BlockId::AIR, |c| c.get(p.rem_euclid(size).as_uvec3()))
    }
}

/// Egy lerakott Prism egy oldala, instancolt quadként (32 bájt). A quad az `min` + `size` doboz
/// `side` oldala; a csempe `uv` része (u8 / 255-ödekben, bal-fent / jobb-lent) kerül rá.
///
/// `meta`: `side | rot << 3 | tile << 5` (rot: a csempe-sarkok eltolása elforgatott Prismnél).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq, Debug)]
pub struct PrismFace {
    pub min: [f32; 3],
    pub meta: u32,
    pub size: [f32; 3],
    pub uv: u32,
}
crate::impl_vertex!(PrismFace { min: F32x3, meta: U32, size: F32x3, uv: U32 });

impl PrismFace {
    pub fn new(min: Vec3, size: Vec3, side: Side, rot: u8, tile: TileId, uv: [f32; 4]) -> Self {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        Self {
            min: min.to_array(),
            meta: side as u32 | (rot as u32) << 3 | (tile.0 as u32) << 5,
            size: size.to_array(),
            uv: q(uv[0]) | q(uv[1]) << 8 | q(uv[2]) << 16 | q(uv[3]) << 24,
        }
    }

    pub fn side(&self) -> u32 {
        self.meta & 7
    }
}

const EPS: f32 = 1e-4;

/// A doboz által érintett cellák (min..=max, egész koordináta).
fn cells_of(min: Vec3, max: Vec3) -> (IVec3, IVec3) {
    ((min + EPS).floor().as_ivec3(), ((max - EPS).ceil().as_ivec3() - 1).max((min + EPS).floor().as_ivec3()))
}

/// Egy chunk lerakott Prismjeinek látható oldalai. Egy oldal kimarad, ha egy cellahatárra esik, és
/// a túloldalon végig tömör blokk áll, vagy egy másik Prism fedi le pontosan (a chunk Prismjei közt).
pub fn build_prism_faces(chunks: &Chunks, chunk: &Chunk, defs: &[PrismDef], flags: &[u8]) -> Vec<PrismFace> {
    let placed = chunk.prisms();
    if placed.is_empty() {
        return Vec::new();
    }
    let near = Near::new(chunks, chunk, flags);
    // Minden Prism: a doboza lerakva.
    let boxes: Vec<Option<(Vec3, Vec3)>> =
        placed.iter().map(|p| defs.get(p.prism.0 as usize).map(|d| (p.pos, p.pos + placed_size(d.size, p.facing)))).collect();
    // Cella -> az azt érintő Prismek (a Prism-Prism takaráshoz).
    let mut by_cell: HashMap<IVec3, Vec<u32>> = HashMap::new();
    for (i, b) in boxes.iter().enumerate() {
        let Some((min, max)) = b else { continue };
        let (lo, hi) = cells_of(*min, *max);
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    by_cell.entry(IVec3::new(x, y, z)).or_default().push(i as u32);
                }
            }
        }
    }

    let mut out = Vec::new();
    for (i, p) in placed.iter().enumerate() {
        let (Some(def), Some((min, max))) = (defs.get(p.prism.0 as usize), boxes[i]) else { continue };
        let map = face_map(p.facing);
        for (model_side, (side, rot)) in map.into_iter().enumerate() {
            let Some(face) = def.faces[model_side] else { continue };
            let axis = match side {
                Side::Top | Side::Bottom => 1,
                Side::North | Side::South => 2,
                Side::East | Side::West => 0,
            };
            let positive = side.normal()[axis] > 0;
            let plane = if positive { max[axis] } else { min[axis] };
            // A cellahatáron fekvő oldalt a túloldali cellák takarhatják.
            if (plane - plane.round()).abs() < EPS {
                let mut lo = min;
                let mut hi = max;
                lo[axis] = plane;
                hi[axis] = plane;
                let (mut clo, mut chi) = cells_of(lo, hi);
                let outside = plane.round() as i32 - if positive { 0 } else { 1 };
                clo[axis] = outside;
                chi[axis] = outside;
                let mut covered = true;
                'cells: for z in clo.z..=chi.z {
                    for y in clo.y..=chi.y {
                        for x in clo.x..=chi.x {
                            let cell = IVec3::new(x, y, z);
                            if near.solid(cell) {
                                continue;
                            }
                            // Nem tömör: egy szomszéd Prism a teljes cella-részletet fedheti? Csak ha a
                            // fedés az egész oldalra szól, lásd lent; itt a cella nem takar.
                            covered = false;
                            break 'cells;
                        }
                    }
                }
                if covered {
                    continue;
                }
                // Egy szomszéd Prism pontosan fedi-e (a túloldali lapja ugyanabban a síkban, és nagyobb).
                let mut hidden = false;
                'q: for z in clo.z..=chi.z {
                    for y in clo.y..=chi.y {
                        for x in clo.x..=chi.x {
                            for &q in by_cell.get(&IVec3::new(x, y, z)).into_iter().flatten() {
                                let Some((qmin, qmax)) = boxes[q as usize] else { continue };
                                if q as usize == i {
                                    continue;
                                }
                                let q_plane = if positive { qmin[axis] } else { qmax[axis] };
                                if (q_plane - plane).abs() > EPS {
                                    continue;
                                }
                                let inside = (0..3).filter(|&a| a != axis).all(|a| qmin[a] <= min[a] + EPS && qmax[a] >= max[a] - EPS);
                                if inside {
                                    hidden = true;
                                    break 'q;
                                }
                            }
                        }
                    }
                }
                if hidden {
                    continue;
                }
            }
            out.push(PrismFace::new(min, max - min, side, rot, face.tile, face.uv));
        }
    }
    out
}

/// A klasszikus voxel AO: két oldalszomszéd együtt teljesen besötétít, különben a tömörek száma számít.
fn corner_ao(side1: bool, side2: bool, corner: bool) -> u8 {
    if side1 && side2 { 0 } else { 3 - (side1 as u8 + side2 as u8 + corner as u8) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::blocks::BlockId;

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
        let faces = build_faces(&chunks, chunks.get(a).unwrap(), &tiles, &[], false);
        assert_eq!(faces.len(), 6);

        // A keleti szomszédban egy blokk közvetlenül mellette: a keleti oldal eltűnik.
        let b = chunks.load(IVec3::X, |c| c.set(UVec3::new(0, 0, 0), BlockId(1)));
        chunks.generate_pending();
        let faces = build_faces(&chunks, chunks.get(a).unwrap(), &tiles, &[], false);
        assert_eq!(faces.len(), 5);
        assert!(faces.iter().all(|f| (f.data >> 15) & 7 != Side::East as u32));
        assert_eq!(build_faces(&chunks, chunks.get(b).unwrap(), &tiles, &[], false).len(), 5);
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
        let faces = build_faces(&chunks, chunks.get(a).unwrap(), &tiles, &[], true);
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
        let faces = build_faces(&chunks, chunks.get(a).unwrap(), &tiles, &[], false);
        assert_eq!(faces.len(), 6 * 32 * 32);
    }
}
