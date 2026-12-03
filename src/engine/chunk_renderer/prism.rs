//! Prismek: egyetlen, tengelyhez igazított doboz (rönk, lap, oszlop), amit a worldgen a chunkba
//! ír (`Chunk::add_prism`), és a chunk mesh-be sül, mint a blokkok. A modell a texed `ModelKind::Prism`
//! fájlja; a textúrái a blokkok atlaszában vannak (ugyanazok a csempék, POM, normál, világítás).

use crate::engine::blocks::{BlockTable, Side, TileId};
use crate::engine::entity::{EntityLibrary, UNITS_PER_BLOCK};
use super::mesh::CORNERS;
use bevy_math::{Quat, Vec3};

/// Egy regisztrált Prism azonosítója (`ChunkRenderer::prism`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PrismId(pub u16);

/// Egy oldal: a csempe és a csempe egy része (0..1, bal-fent, jobb-lent).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrismFaceDef {
    pub tile: TileId,
    pub uv: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrismDef {
    pub name: String,
    /// A doboz mérete blokk-egységben, a modell terében (Top = felfelé).
    pub size: Vec3,
    /// `Side` szerint; `None`: az oldal nem rajzolódik.
    pub faces: [Option<PrismFaceDef>; 6],
}

/// A `ModelKind::Prism` modellek a blokk-csempékre kötve. Hiányzó csempe: figyelmeztetés, az oldal kimarad.
pub fn load_defs(table: &BlockTable, library: &EntityLibrary) -> Vec<PrismDef> {
    let mut out = Vec::new();
    for (name, model) in &library.models {
        let Some(cube) = model.prism_cube() else { continue };
        let faces = std::array::from_fn(|i| {
            let face = cube.faces[i].as_ref()?;
            let Some(tile) = table.tile_id(&face.texture) else {
                eprintln!("[prism] `{name}`: nincs `{}` csempe a blokk-atlaszban (texed: mentés + export)", face.texture);
                return None;
            };
            if face.rotation != 0 || face.mirror {
                eprintln!("[prism] `{name}`: a forgatás és a tükrözés még nem támogatott");
            }
            let size = table.tile(tile).size().as_vec2();
            let uv = match face.rect {
                Some([x, y, w, h]) => [x / size.x, y / size.y, (x + w) / size.x, (y + h) / size.y],
                None => [0.0, 0.0, 1.0, 1.0],
            };
            Some(PrismFaceDef { tile, uv })
        });
        out.push(PrismDef { name: name.clone(), size: Vec3::from_array(cube.size) / UNITS_PER_BLOCK, faces });
    }
    out
}

/// A Prism elforgatása: a teteje a `facing` felé néz.
pub fn facing_rotation(facing: Side) -> Quat {
    match facing {
        Side::Top => Quat::IDENTITY,
        Side::Bottom => Quat::from_rotation_x(std::f32::consts::PI),
        side => Quat::from_rotation_arc(Vec3::Y, side.normal().as_vec3()),
    }
}

/// A Prism mérete lerakva (blokk-egységben, az elforgatás után).
pub fn placed_size(size: Vec3, facing: Side) -> Vec3 {
    (facing_rotation(facing) * size).abs()
}

fn side_of(normal: Vec3) -> Side {
    *Side::ALL.iter().find(|s| s.normal().as_vec3().distance(normal) < 1e-3).expect("tengelyhez igazított normál")
}

/// Modell-oldalanként: melyik világ-oldalra kerül, és hány sarokkal tolódik el a csempe-koordináta
/// (a világ-oldal `c`. sarka a modell-oldal `(c + rot) % 4`. sarkának csempe-pontját kapja).
pub fn face_map(facing: Side) -> [(Side, u8); 6] {
    let r = facing_rotation(facing);
    std::array::from_fn(|i| {
        let side = Side::ALL[i];
        let world = side_of(r * side.normal().as_vec3());
        let target = CORNERS[world as usize][0].map(|v| v as f32);
        let rot = (0..4)
            .find(|&j| {
                let p = Vec3::from_array(CORNERS[i][j].map(|v| v as f32));
                (r * (p - 0.5) + 0.5).distance(Vec3::from_array(target)) < 1e-3
            })
            .expect("a sarok megfelelője") as u8;
        (world, rot)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_is_identity() {
        for (i, (side, rot)) in face_map(Side::Top).into_iter().enumerate() {
            assert_eq!((side, rot), (Side::ALL[i], 0));
        }
    }

    #[test]
    fn lying_log_maps_top_to_the_side() {
        let map = face_map(Side::East);
        assert_eq!(map[Side::Top as usize].0, Side::East);
        assert_eq!(map[Side::Bottom as usize].0, Side::West);
        // A modell oldalai mind különböző világ-oldalra kerülnek.
        let mut worlds: Vec<u8> = map.iter().map(|(s, _)| *s as u8).collect();
        worlds.sort();
        worlds.dedup();
        assert_eq!(worlds.len(), 6);
    }

    #[test]
    fn rotated_size_swaps_axes() {
        assert!(placed_size(Vec3::new(4.0, 16.0, 4.0) / 16.0, Side::East).distance(Vec3::new(1.0, 0.25, 0.25)) < 1e-4);
        assert!(placed_size(Vec3::new(1.0, 0.5, 1.0), Side::Bottom).distance(Vec3::new(1.0, 0.5, 1.0)) < 1e-4);
    }
}
