//! Blokkok és csempék. A játék egy enumban sorolja fel a blokkjait (`blocks!`), a kinézetüket a
//! `blocks.txt` írja le; betöltés után minden név eltűnik, csak számok maradnak:
//!
//! - `BlockId(u16)`: 0 mindig a levegő, utána az enum sorrendje (Grass = 1, ...),
//! - `TileId(u16)`: a csempe sorszáma a `tiles:` szekcióban,
//! - `BlockTable`: blokkonként a 6 oldal csempéje, csempénként a téglalapja az atlaszban.
//!
//! ```text
//! # megjegyzés
//! tiles: tileset                 # textures/tileset.png
//! grass_top:  32, 0, 63, 31      # pixel: x1, y1, x2, y2 (bezárólag, ahogy az Aseprite mutatja)
//! grass_side:  0, 0, 31, 31
//! stone:      96, 0, 127, 31
//!
//! blocks:
//! Grass: t: grass_top, nsew: grass_side, b: stone    # t b n s e w, tetszőlegesen összevonva
//! Stone: stone                                        # egy név: mind a 6 oldal
//! ```

use super::assets::Image;
use bevy_math::UVec2;
use std::collections::HashMap;

/// Egy blokk típusa a chunkban. A `0` a levegő.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord)]
pub struct BlockId(pub u16);

impl BlockId {
    pub const AIR: BlockId = BlockId(0);

    pub fn is_air(self) -> bool {
        self == Self::AIR
    }
}

/// Csempe sorszáma (a `tiles:` szekció sorrendjében, 0-tól).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct TileId(pub u16);

/// Egy blokk oldala. A sorrend (és a szám) a `[TileId; 6]` indexe és a shader `side` mezője is.
/// Égtájak: észak = -Z, dél = +Z, kelet = +X, nyugat = -X.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Side {
    Top = 0,
    Bottom = 1,
    North = 2,
    South = 3,
    East = 4,
    West = 5,
}

impl Side {
    pub const ALL: [Side; 6] = [Side::Top, Side::Bottom, Side::North, Side::South, Side::East, Side::West];

    /// Kifelé mutató egységvektor (blokk-koordinátában).
    pub fn normal(self) -> bevy_math::IVec3 {
        use bevy_math::IVec3;
        match self {
            Side::Top => IVec3::Y,
            Side::Bottom => IVec3::NEG_Y,
            Side::North => IVec3::NEG_Z,
            Side::South => IVec3::Z,
            Side::East => IVec3::X,
            Side::West => IVec3::NEG_X,
        }
    }

    fn from_letter(c: char) -> Option<Side> {
        Some(match c {
            't' => Side::Top,
            'b' => Side::Bottom,
            'n' => Side::North,
            's' => Side::South,
            'e' => Side::East,
            'w' => Side::West,
            _ => return None,
        })
    }
}

/// A játék blokk-enumja. A `blocks!` makró valósítja meg.
pub trait BlockKind: Copy + 'static {
    /// A változatok nevei, az enum sorrendjében. Ezekre keres a `blocks.txt`-ben.
    const NAMES: &'static [&'static str];
    fn id(self) -> BlockId;
}

/// Blokk-enum a `BlockKind`-dal és `Into<BlockId>`-vel együtt. Az első változat a `BlockId(1)`.
///
/// ```ignore
/// blocks! {
///     pub enum Blocks { Grass, Dirt, Stone }
/// }
/// chunk.set(pos, Blocks::Grass);
/// ```
#[macro_export]
macro_rules! blocks {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($variant:ident),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        #[repr(u16)]
        $vis enum $name { $($variant),+ }

        impl $crate::engine::BlockKind for $name {
            const NAMES: &'static [&'static str] = &[$(stringify!($variant)),+];
            fn id(self) -> $crate::engine::BlockId {
                $crate::engine::BlockId(self as u16 + 1)
            }
        }

        impl ::std::convert::From<$name> for $crate::engine::BlockId {
            fn from(block: $name) -> Self {
                $crate::engine::BlockKind::id(block)
            }
        }
    };
}

/// Csempe az atlaszban, pixelben, bezárólag (`max` a jobb alsó pixel maga).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TileRect {
    pub min: UVec2,
    pub max: UVec2,
}

/// A betöltött `blocks.txt`: az atlasz képe, a csempék és a blokkok oldalai. Csak CPU-adat,
/// a GPU-ra a `BlockTextures` viszi fel.
#[derive(Clone, Debug)]
pub struct BlockTable {
    atlas: Image,
    tiles: Vec<TileRect>,
    /// `BlockId` szerint indexelve; a 0. (levegő) helyén csak kitöltés van.
    blocks: Vec<[TileId; 6]>,
}

impl BlockTable {
    pub fn atlas(&self) -> &Image {
        &self.atlas
    }

    pub fn tiles(&self) -> &[TileRect] {
        &self.tiles
    }

    pub fn tile(&self, tile: TileId) -> TileRect {
        self.tiles[tile.0 as usize]
    }

    /// A blokk 6 oldalának csempéje, `Side` szerint indexelve. A levegőre és az ismeretlen
    /// azonosítóra `None`.
    pub fn block(&self, block: BlockId) -> Option<[TileId; 6]> {
        if block.is_air() { None } else { self.blocks.get(block.0 as usize).copied() }
    }

    /// Hány `BlockId` létezik (a levegővel együtt).
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// A szöveg értelmezése. Az atlasz nevét a `load_atlas` oldja fel képpé.
    /// Minden hibát összegyűjt, soronként egyet (`sor N: ...`).
    pub fn parse<B: BlockKind>(
        text: &str,
        load_atlas: impl FnOnce(&str) -> Result<Image, String>,
    ) -> Result<Self, Vec<String>> {
        let mut errors = Vec::new();
        let mut atlas_name: Option<(usize, String)> = None;
        let mut tile_lines: Vec<(usize, String, [u32; 4])> = Vec::new();
        let mut block_lines: Vec<(usize, String, String)> = Vec::new();

        #[derive(PartialEq)]
        enum Section {
            None,
            Tiles,
            Blocks,
        }
        let mut section = Section::None;

        for (i, raw) in text.lines().enumerate() {
            let line_no = i + 1;
            let line = raw.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, rest)) = line.split_once(':') else {
                errors.push(format!("sor {line_no}: hiányzik a `:` (`név: ...`)"));
                continue;
            };
            let (key, rest) = (key.trim(), rest.trim());

            if key == "tiles" {
                if atlas_name.is_some() {
                    errors.push(format!("sor {line_no}: csak egy `tiles:` szekció lehet (egyelőre egy atlasz)"));
                } else if rest.is_empty() {
                    errors.push(format!("sor {line_no}: a `tiles:` után az atlasz neve kell (pl. `tiles: tileset`)"));
                } else {
                    atlas_name = Some((line_no, rest.to_string()));
                }
                section = Section::Tiles;
                continue;
            }
            if key == "blocks" {
                if !rest.is_empty() {
                    errors.push(format!("sor {line_no}: a `blocks:` sorban nem lehet más"));
                }
                section = Section::Blocks;
                continue;
            }

            match section {
                Section::None => {
                    errors.push(format!("sor {line_no}: `tiles:` vagy `blocks:` szekción kívül"));
                }
                Section::Tiles => {
                    let nums: Vec<_> = rest.split(',').map(|s| s.trim().parse::<u32>()).collect();
                    match nums.as_slice() {
                        [Ok(a), Ok(b), Ok(c), Ok(d)] => tile_lines.push((line_no, key.to_string(), [*a, *b, *c, *d])),
                        _ => errors.push(format!(
                            "sor {line_no}: a `{key}` csempéhez 4 szám kell: x1, y1, x2, y2"
                        )),
                    }
                }
                Section::Blocks => block_lines.push((line_no, key.to_string(), rest.to_string())),
            }
        }

        // Atlasz.
        let atlas = match &atlas_name {
            None => {
                errors.push("hiányzik a `tiles: <atlasz>` sor".into());
                None
            }
            Some((line_no, name)) => match load_atlas(name) {
                Ok(image) => Some(image),
                Err(e) => {
                    errors.push(format!("sor {line_no}: a(z) `{name}` atlasz nem tölthető be: {e}"));
                    None
                }
            },
        };

        // Csempék.
        let mut tiles = Vec::new();
        let mut tile_ids: HashMap<String, TileId> = HashMap::new();
        for (line_no, name, [x1, y1, x2, y2]) in tile_lines {
            if tile_ids.contains_key(&name) {
                errors.push(format!("sor {line_no}: a(z) `{name}` csempe kétszer szerepel"));
                continue;
            }
            if x1 > x2 || y1 > y2 {
                errors.push(format!("sor {line_no}: `{name}`: x1 <= x2 és y1 <= y2 kell"));
                continue;
            }
            if let Some(atlas) = &atlas
                && (x2 >= atlas.size.x || y2 >= atlas.size.y)
            {
                errors.push(format!(
                    "sor {line_no}: `{name}` kilóg az atlaszból ({}x{})",
                    atlas.size.x, atlas.size.y
                ));
                continue;
            }
            tile_ids.insert(name, TileId(tiles.len() as u16));
            tiles.push(TileRect { min: UVec2::new(x1, y1), max: UVec2::new(x2, y2) });
        }

        // Blokkok.
        let mut found: HashMap<String, (usize, [TileId; 6])> = HashMap::new();
        for (line_no, name, rest) in block_lines {
            if found.contains_key(&name) {
                errors.push(format!("sor {line_no}: a(z) `{name}` blokk kétszer szerepel"));
                continue;
            }
            if !B::NAMES.contains(&name.as_str()) {
                errors.push(format!(
                    "sor {line_no}: a(z) `{name}` blokk nincs az enumban (van: {})",
                    B::NAMES.join(", ")
                ));
                continue;
            }
            match parse_sides(&rest, &tile_ids) {
                Ok(sides) => {
                    found.insert(name, (line_no, sides));
                }
                Err(e) => errors.push(format!("sor {line_no}: `{name}`: {e}")),
            }
        }

        let mut blocks = vec![[TileId(0); 6]];
        for name in B::NAMES {
            match found.get(*name) {
                Some((_, sides)) => blocks.push(*sides),
                None => errors.push(format!("a(z) `{name}` blokk hiányzik a `blocks:` szekcióból")),
            }
        }

        match atlas {
            Some(atlas) if errors.is_empty() => Ok(Self { atlas, tiles, blocks }),
            _ => Err(errors),
        }
    }
}

/// `grass` vagy `t: grass_top, nsew: grass_side, b: dirt`.
fn parse_sides(rest: &str, tile_ids: &HashMap<String, TileId>) -> Result<[TileId; 6], String> {
    let lookup = |name: &str| tile_ids.get(name).copied().ok_or_else(|| format!("ismeretlen csempe: `{name}`"));

    if !rest.contains(':') {
        let name = rest.trim();
        if name.is_empty() || name.contains(',') {
            return Err("egy csempenév, vagy `oldalak: csempe` párok kellenek".into());
        }
        return Ok([lookup(name)?; 6]);
    }

    let mut sides: [Option<TileId>; 6] = [None; 6];
    for part in rest.split(',') {
        let Some((letters, tile)) = part.split_once(':') else {
            return Err(format!("`{}`: `oldalak: csempe` alak kell", part.trim()));
        };
        let tile = lookup(tile.trim())?;
        let letters = letters.trim();
        if letters.is_empty() {
            return Err("hiányzó oldalbetűk (t b n s e w)".into());
        }
        for c in letters.chars() {
            let side = Side::from_letter(c).ok_or_else(|| format!("ismeretlen oldal: `{c}` (t b n s e w)"))?;
            if sides[side as usize].replace(tile).is_some() {
                return Err(format!("a(z) `{c}` oldal kétszer van megadva"));
            }
        }
    }

    let missing: String = Side::ALL
        .iter()
        .zip("tbnsew".chars())
        .filter(|(side, _)| sides[**side as usize].is_none())
        .map(|(_, c)| c)
        .collect();
    if !missing.is_empty() {
        return Err(format!("hiányzó oldalak: {missing}"));
    }
    Ok(sides.map(Option::unwrap))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn atlas(_: &str) -> Result<Image, String> {
        Ok(Image { size: UVec2::new(64, 32), pixels: vec![0; 64 * 32 * 4] })
    }

    const GOOD: &str = "
        # teszt
        tiles: atlas
        top:  0, 0, 31, 31
        side: 32, 0, 63, 31   # második

        blocks:
        Grass: t: top, nsew: side, b: side
        Stone: side
    ";

    #[test]
    fn parses_tiles_and_sides() {
        let table = BlockTable::parse::<Test>(GOOD, atlas).unwrap();
        assert_eq!(table.tiles().len(), 2);
        assert_eq!(table.tile(TileId(1)), TileRect { min: UVec2::new(32, 0), max: UVec2::new(63, 31) });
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
            blocks:
            Grass: t: a, nsw: a
            Dirt: a
        ";
        let errors = BlockTable::parse::<Test>(text, atlas).unwrap_err();
        let all = errors.join("\n");
        assert!(all.contains("kilóg"), "{all}");
        assert!(all.contains("hiányzó oldalak: be"), "{all}");
        assert!(all.contains("`Dirt` blokk nincs az enumban"), "{all}");
        assert!(all.contains("`Stone` blokk hiányzik"), "{all}");
        assert!(all.contains("`Grass` blokk hiányzik"), "{all}");
    }

    #[test]
    fn unknown_tile_and_double_side() {
        let text = "tiles: atlas\na: 0,0,1,1\nblocks:\nGrass: t: nope, b: a\nStone: tt: a, bnsew: a";
        let all = BlockTable::parse::<Test>(text, atlas).unwrap_err().join("\n");
        assert!(all.contains("ismeretlen csempe: `nope`"), "{all}");
        assert!(all.contains("kétszer van megadva"), "{all}");
    }

    #[test]
    fn missing_atlas_is_an_error() {
        let all = BlockTable::parse::<Test>("tiles: x\nblocks:\n", |_| Err("nincs".into())).unwrap_err().join("\n");
        assert!(all.contains("nem tölthető be"), "{all}");
    }
}
