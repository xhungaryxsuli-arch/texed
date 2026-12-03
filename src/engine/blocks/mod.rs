//! Blokkok és csempék. A játék egy enumban sorolja fel a blokkjait (`blocks!`), a kinézetüket a
//! `blocks.txt` írja le; betöltés után minden név eltűnik, csak számok maradnak:
//!
//! - `BlockId(u16)`: 0 mindig a levegő, utána az enum sorrendje (Grass = 1, ...),
//! - `TileId(u16)`: a csempe sorszáma a `tiles:` szekcióban,
//! - `BlockTable`: blokkonként a 6 oldal csempéje, csempénként a téglalapja és az anyaga.
//!
//! ```text
//! # megjegyzés
//! tiles: blocks, blocks_mat          # textures/blocks.png (szín) + textures/blocks_mat.png (anyag, opcionális)
//! grass_top:  0, 0, 63, 63, normal   # pixel: x1, y1, x2, y2 (bezárólag), utána a csempe anyaga
//! grass_side: 64, 0, 127, 63
//! stone:      128, 0, 191, 63, normal, pom 3, depth 2
//!
//! blocks:
//! Grass: t: grass_top, nsew: grass_side, b: stone    # t b n s e w, tetszőlegesen összevonva
//! Stone: stone                                        # egy név: mind a 6 oldal
//! Leaves: leaves | transparent                       # `| transparent`: kivágott csempe (lomb): nem takar, de tömör
//! Water: water | liquid                               # `| liquid`: folyadék: nem tömör, nem kerül a meshbe
//! ```
//!
//! Anyag (csak ha van anyag-atlasz, ugyanakkora, mint a színatlasz; A = világítás):
//! - `normal`: a csempének normal mapje van (anyag-atlasz R, G = a normál x, y),
//! - `pom N`: parallax occlusion mapping N mélységi szinttel (1..=5, anyag-atlasz B = mélység),
//! - `depth D`: egy szint mélysége texelben (alapból 2), csak `pom` mellett.
//! - `frames N`, `fps F`: animált csempe: N képkocka egymás alatt az atlaszban (a téglalap az első), F kocka/s
//!   (alapból 8). A shader az időből (`ChunkView::time`) választ kockát.
//! - `emissive`: világít (anyag-atlasz A = erősség): ott a saját színe látszik, fénytől és árnyéktól függetlenül.
//!
//! A szöveg két lépésben dolgozódik fel: a `BlockFile` csak a szintaxis (ezt a textúraszerkesztő
//! is használja, írni is tudja), a `BlockTable` pedig a játék enumjához és a képekhez köti.

mod file;
mod table;

pub use file::{BlockDef, BlockFile, Pom, TileDef, TileMaterial};
pub use table::BlockTable;

use bevy_math::UVec2;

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

/// Csempe az atlaszban, pixelben, bezárólag (`max` a jobb alsó pixel maga).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TileRect {
    pub min: UVec2,
    pub max: UVec2,
}

impl TileRect {
    /// A csempe mérete pixelben.
    pub fn size(&self) -> UVec2 {
        self.max - self.min + 1
    }
}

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
    /// Az oldalak betűi a `blocks.txt`-ben, `ALL` sorrendben.
    pub const LETTERS: [char; 6] = ['t', 'b', 'n', 's', 'e', 'w'];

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

    pub fn letter(self) -> char {
        Self::LETTERS[self as usize]
    }

    pub fn from_letter(c: char) -> Option<Side> {
        Self::LETTERS.iter().position(|&l| l == c).map(|i| Self::ALL[i])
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
