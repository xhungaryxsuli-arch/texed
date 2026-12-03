//! A `BlockFile` hozzákötése a játék blokk-enumjához és az atlasz-képekhez.

use super::{BlockFile, BlockId, BlockKind, TileId, TileMaterial, TileRect};
use crate::engine::assets::Image;
use std::collections::HashMap;

/// A betöltött `blocks.txt`: az atlaszok képe, a csempék és a blokkok oldalai. Csak CPU-adat,
/// a GPU-ra a `BlockTextures` viszi fel.
#[derive(Clone, Debug)]
pub struct BlockTable {
    atlas: Image,
    material: Option<Image>,
    tiles: Vec<TileRect>,
    materials: Vec<TileMaterial>,
    tile_ids: HashMap<String, TileId>,
    /// `BlockId` szerint indexelve; a 0. (levegő) helyén csak kitöltés van.
    blocks: Vec<[TileId; 6]>,
    /// `BlockId` szerint: folyadék-e (`| liquid`).
    liquid: Vec<bool>,
    /// `BlockId` szerint: átlátszó (kivágott) csempe-e (`| transparent`).
    transparent: Vec<bool>,
}

impl BlockTable {
    pub fn atlas(&self) -> &Image {
        &self.atlas
    }

    /// Az anyag-atlasz (R, G: normál, B: mélység), ha a `tiles:` sor megadta.
    pub fn material(&self) -> Option<&Image> {
        self.material.as_ref()
    }

    pub fn tiles(&self) -> &[TileRect] {
        &self.tiles
    }

    pub fn tile(&self, tile: TileId) -> TileRect {
        self.tiles[tile.0 as usize]
    }

    /// Egy csempe azonosítója név szerint (`tiles:` a `blocks.txt`-ben).
    pub fn tile_id(&self, name: &str) -> Option<TileId> {
        self.tile_ids.get(name).copied()
    }

    /// Csempénként az anyag, a `tiles()` sorrendjében.
    pub fn materials(&self) -> &[TileMaterial] {
        &self.materials
    }

    /// A blokk 6 oldalának csempéje, `Side` szerint indexelve. A levegőre és az ismeretlen
    /// azonosítóra `None`.
    pub fn block(&self, block: BlockId) -> Option<[TileId; 6]> {
        if block.is_air() { None } else { self.blocks.get(block.0 as usize).copied() }
    }

    /// Folyadék-e a blokk (`blocks.txt`: `| liquid`). A levegő és az ismeretlen azonosító nem.
    pub fn is_liquid(&self, block: BlockId) -> bool {
        self.liquid.get(block.0 as usize).copied().unwrap_or(false)
    }

    /// Átlátszó (kivágott csempés, pl. lomb) blokk-e (`blocks.txt`: `| transparent`).
    pub fn is_transparent(&self, block: BlockId) -> bool {
        self.transparent.get(block.0 as usize).copied().unwrap_or(false)
    }

    /// Hány `BlockId` létezik (a levegővel együtt).
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// A szöveg értelmezése. Az atlaszok nevét a `load_image` oldja fel képpé.
    /// Minden hibát összegyűjt, soronként egyet (`sor N: ...`).
    pub fn parse<B: BlockKind>(
        text: &str,
        load_image: impl Fn(&str) -> Result<Image, String>,
    ) -> Result<Self, Vec<String>> {
        let file = BlockFile::parse(text)?;
        Self::from_file::<B>(&file, load_image)
    }

    /// Egy már feldolgozott `BlockFile` ellenőrzése és feloldása.
    pub fn from_file<B: BlockKind>(
        file: &BlockFile,
        load_image: impl Fn(&str) -> Result<Image, String>,
    ) -> Result<Self, Vec<String>> {
        let mut errors = Vec::new();
        let mut load = |name: &str| {
            load_image(name).map_err(|e| errors.push(format!("a(z) `{name}` atlasz nem tölthető be: {e}"))).ok()
        };
        let atlas = load(&file.atlas);
        let material = file.material.as_deref().and_then(&mut load);
        if let (Some(a), Some(m)) = (&atlas, &material)
            && a.size != m.size
        {
            errors.push(format!("az anyag-atlasz ({}) nem akkora, mint a színatlasz ({})", m.size, a.size));
        }

        // Csempék.
        let mut tile_ids: HashMap<&str, TileId> = HashMap::new();
        for t in &file.tiles {
            let line = t.line;
            if tile_ids.contains_key(t.name.as_str()) {
                errors.push(format!("sor {line}: a(z) `{}` csempe kétszer szerepel", t.name));
                continue;
            }
            // Animált csempénél a további kockák a téglalap alatt vannak.
            let last_row = t.rect.max.y + t.material.frames.saturating_sub(1) * (t.rect.max.y - t.rect.min.y + 1);
            if let Some(atlas) = &atlas
                && (t.rect.max.x >= atlas.size.x || last_row >= atlas.size.y)
            {
                errors.push(format!("sor {line}: `{}` kilóg az atlaszból ({}x{})", t.name, atlas.size.x, atlas.size.y));
            }
            let uses_material = t.material.normal || t.material.pom.is_some() || t.material.emissive;
            if uses_material && file.material.is_none() {
                errors.push(format!(
                    "sor {line}: `{}`: a `normal`/`pom`/`emissive` csempékhez anyag-atlasz kell (`tiles: {}, <anyag>`)",
                    t.name, file.atlas
                ));
            }
            tile_ids.insert(&t.name, TileId(tile_ids.len() as u16));
        }

        // Blokkok.
        let mut found: HashMap<&str, ([TileId; 6], bool, bool)> = HashMap::new();
        for b in &file.blocks {
            let line = b.line;
            if found.contains_key(b.name.as_str()) {
                errors.push(format!("sor {line}: a(z) `{}` blokk kétszer szerepel", b.name));
                continue;
            }
            if !B::NAMES.contains(&b.name.as_str()) {
                errors.push(format!(
                    "sor {line}: a(z) `{}` blokk nincs az enumban (van: {})",
                    b.name,
                    B::NAMES.join(", ")
                ));
                continue;
            }
            let mut sides = [TileId(0); 6];
            for (side, tile) in sides.iter_mut().zip(&b.sides) {
                match tile_ids.get(tile.as_str()) {
                    Some(id) => *side = *id,
                    None => errors.push(format!("sor {line}: `{}`: ismeretlen csempe: `{tile}`", b.name)),
                }
            }
            found.insert(&b.name, (sides, b.liquid, b.transparent));
        }

        let mut blocks = vec![[TileId(0); 6]];
        let mut liquid = vec![false];
        let mut transparent = vec![false];
        for name in B::NAMES {
            match found.get(*name) {
                Some((sides, is_liquid, is_transparent)) => {
                    blocks.push(*sides);
                    liquid.push(*is_liquid);
                    transparent.push(*is_transparent);
                }
                None => errors.push(format!("a(z) `{name}` blokk hiányzik a `blocks:` szekcióból")),
            }
        }

        match atlas {
            Some(atlas) if errors.is_empty() => Ok(Self {
                atlas,
                material,
                tiles: file.tiles.iter().map(|t| t.rect).collect(),
                materials: file.tiles.iter().map(|t| t.material).collect(),
                tile_ids: tile_ids.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
                blocks,
                liquid,
                transparent,
            }),
            _ => Err(errors),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Side;
    use super::*;
    use bevy_math::UVec2;

    #[derive(Clone, Copy)]
    enum Test {
        Grass,
        Stone,
    }
    impl BlockKind for Test {
        const NAMES: &'static [&'static str] = &["Grass", "Stone"];
        fn id(self) -> BlockId {
            BlockId(self as u16 + 1)
        }
    }

    fn image(_: &str) -> Result<Image, String> {
        Ok(Image { size: UVec2::new(64, 32), pixels: vec![0; 64 * 32 * 4] })
    }

    const GOOD: &str = "
        # teszt
        tiles: atlas, mat
        top:  0, 0, 31, 31, normal
        side: 32, 0, 63, 31, pom 2   # második

        blocks:
        Grass: t: top, nsew: side, b: side
        Stone: side
    ";

    #[test]
    fn parses_tiles_and_sides() {
        let table = BlockTable::parse::<Test>(GOOD, image).unwrap();
        assert_eq!(table.tiles().len(), 2);
        assert_eq!(table.tile(TileId(1)), TileRect { min: UVec2::new(32, 0), max: UVec2::new(63, 31) });
        assert!(table.materials()[0].normal);
        assert_eq!(table.materials()[1].pom.map(|p| p.levels), Some(2));
        assert!(table.material().is_some());
        let grass = table.block(Test::Grass.id()).unwrap();
        assert_eq!(grass[Side::Top as usize], TileId(0));
        assert_eq!(grass[Side::Bottom as usize], TileId(1));
        assert_eq!(grass[Side::West as usize], TileId(1));
        assert_eq!(table.block(Test::Stone.id()).unwrap(), [TileId(1); 6]);
        assert_eq!(table.block(BlockId::AIR), None);
        assert_eq!(table.block_count(), 3);
    }

    #[test]
    fn reports_every_problem() {
        let text = "
            tiles: atlas
            a: 0, 0, 31, 31
            big: 0, 0, 64, 10
            shiny: 0, 0, 1, 1, normal
            blocks:
            Grass: t: nope, nsewb: a
            Dirt: a
        ";
        let all = BlockTable::parse::<Test>(text, image).unwrap_err().join("\n");
        for needle in [
            "kilóg",
            "anyag-atlasz kell",
            "ismeretlen csempe: `nope`",
            "`Dirt` blokk nincs az enumban",
            "`Stone` blokk hiányzik",
        ] {
            assert!(all.contains(needle), "{needle}: {all}");
        }
    }

    #[test]
    fn missing_atlas_is_an_error() {
        let all = BlockTable::parse::<Test>("tiles: x\nblocks:\n", |_| Err("nincs".into())).unwrap_err().join("\n");
        assert!(all.contains("nem tölthető be"), "{all}");
    }

    #[test]
    fn material_must_match_atlas_size() {
        let load = |name: &str| {
            let size = if name == "mat" { UVec2::new(16, 16) } else { UVec2::new(64, 32) };
            Ok(Image { size, pixels: vec![0; (size.x * size.y * 4) as usize] })
        };
        let all = BlockTable::parse::<Test>(GOOD, load).unwrap_err().join("\n");
        assert!(all.contains("nem akkora"), "{all}");
    }
}
