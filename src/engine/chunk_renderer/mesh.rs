//! Chunk meshelés: minden látható blokk-oldal egy `Face` (8 bájt), sarkonkénti AO-val.

use crate::engine::blocks::{Side, TileId};
use crate::engine::chunks::{CHUNK_SIZE, Chunk, Chunks};
use bevy_math::{IVec3, UVec3};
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
