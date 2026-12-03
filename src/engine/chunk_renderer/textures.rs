//! A blokk-csempék a GPU-n: a színatlasz, az anyag-atlasz és csempénként egy `GpuTile`.

use crate::engine::blocks::{BlockTable, TileMaterial, TileRect};
use crate::engine::internal::{Buffer, BufferDesc, Filter, Format, Graphics, Mips, Texture, TextureDesc, Wrap};
use bytemuck::{Pod, Zeroable};

/// A shader `Tile` structja (`chunk.wgsl`), 32 bájt.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq, Debug)]
pub struct GpuTile {
    /// A csempe bal felső pixele és mérete az atlaszban.
    pub min: [u32; 2],
    pub size: [u32; 2],
    /// Egy mélységi szint a face méretéhez képest (1 = egy blokk). 0, ha nincs POM.
    pub level_depth: f32,
    /// POM-szintek száma (0: nincs POM). Ennyi lépésben keres a shader.
    pub levels: u32,
    /// `GpuTile::NORMAL`: van normal mapje, `GpuTile::EMISSIVE`: világít.
    pub flags: u32,
    /// Animáció: `frames | round(fps * 16) << 8` (0: nem animált).
    pub anim: u32,
}

impl GpuTile {
    pub const NORMAL: u32 = 1;
    pub const EMISSIVE: u32 = 2;

    pub fn new(rect: TileRect, material: TileMaterial) -> Self {
        let size = rect.size();
        let (levels, level_depth) = match material.pom {
            // A mélység texelben van, a face pedig egy csempényi texel széles.
            Some(pom) => (pom.levels as u32, pom.depth / size.x.max(1) as f32),
            None => (0, 0.0),
        };
        Self {
            min: rect.min.to_array(),
            size: size.to_array(),
            level_depth,
            levels,
            flags: if material.normal { Self::NORMAL } else { 0 } | if material.emissive { Self::EMISSIVE } else { 0 },
            anim: if material.is_animated() {
                material.frames.min(255) | ((material.fps * 16.0).round() as u32).min(0xff_ffff) << 8
            } else {
                0
            },
        }
    }
}

/// Olcsón klónozható; több renderer is használhatja ugyanazt. A shader `textureLoad`-dal, pontos
/// texelekre olvas (nincs szűrés, nincs mip), így nincs átszivárgás a szomszéd csempékből.
#[derive(Clone)]
pub struct BlockTextures {
    /// Színatlasz (sRGB).
    pub atlas: Texture,
    /// Anyag-atlasz (lineáris): R, G = a normál x, y; B = mélységi szint / 5; A = világítás. Ha a `blocks.txt`
    /// nem ad meg ilyet, egy 1x1-es lapos kép, hogy a shader kötése mindig érvényes legyen.
    pub material: Texture,
    /// `GpuTile`-ok a `tiles` storage bufferben.
    pub tiles: Buffer,
}

impl BlockTextures {
    pub fn new(gfx: &Graphics, table: &BlockTable) -> Self {
        fn pixel_exact(desc: TextureDesc<'_>) -> TextureDesc<'_> {
            TextureDesc { filter: Filter::Nearest, mips: Mips::None, wrap: Wrap::Clamp, ..desc }
        }
        let atlas = gfx.texture(pixel_exact(TextureDesc::from_image(table.atlas())));
        let flat: [u8; 4] = [128, 128, 0, 0];
        let material_desc = match table.material() {
            Some(image) => TextureDesc::from_image(image),
            None => TextureDesc { size: bevy_math::UVec2::ONE, data: Some(&flat[..]), ..Default::default() },
        };
        let material = gfx.texture(pixel_exact(TextureDesc { format: Format::Rgba8Unorm, ..material_desc }));

        let mut tiles: Vec<GpuTile> =
            table.tiles().iter().zip(table.materials()).map(|(r, m)| GpuTile::new(*r, *m)).collect();
        // Üres storage buffer nem lehet.
        if tiles.is_empty() {
            tiles.push(GpuTile::zeroed());
        }
        let tiles = gfx.buffer(&tiles, BufferDesc::storage());
        Self { atlas, material, tiles }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::blocks::Pom;
    use bevy_math::UVec2;

    #[test]
    fn gpu_tile_layout_and_depth() {
        assert_eq!(std::mem::size_of::<GpuTile>(), 32);
        let rect = TileRect { min: UVec2::new(64, 0), max: UVec2::new(127, 63) };
        let t = GpuTile::new(rect, TileMaterial { normal: true, pom: Some(Pom { levels: 4, depth: 2.0 }), emissive: true, ..Default::default() });
        assert_eq!((t.min, t.size, t.levels, t.flags), ([64, 0], [64, 64], 4, GpuTile::NORMAL | GpuTile::EMISSIVE));
        assert!((t.level_depth - 2.0 / 64.0).abs() < 1e-6);
        let plain = GpuTile::new(rect, TileMaterial::default());
        assert_eq!((plain.levels, plain.flags, plain.level_depth), (0, 0, 0.0));
    }
}
