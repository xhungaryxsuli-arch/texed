//! Könnyű asset-betöltés. Semmi köze a grafikához: a `Graphics` nyers bájtokat kap, az `Image`
//! csak a dekódolt pixelek tartója. Az egész egy resource, nincs külön szerver vagy handle-rendszer.
//!
//! ```ignore
//! app.insert_resource(Assets::new("assets"));   // vagy Assets::default(): ugyanez
//!
//! fn setup(assets: Res<Assets>, gfx: Res<Graphics>) {
//!     let image = assets.load_image("textures/atlas.png").unwrap();
//!     let texture = gfx.texture(TextureDesc::from_image(&image));
//! }
//! ```

use super::blocks::{BlockKind, BlockTable};
use super::internal::TextureDesc;
use bevy_ecs::prelude::*;
use bevy_math::UVec2;
use std::fmt;
use std::path::{Component, Path, PathBuf};

/// Betöltési hiba, a (gyökérhez képesti) útvonallal és az okkal.
#[derive(Debug)]
pub struct AssetError {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "asset `{}`: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for AssetError {}

/// Dekódolt kép: sor-folytonos RGBA8 pixelek, a bal felső saroktól kezdve.
#[derive(Clone, Debug)]
pub struct Image {
    pub size: UVec2,
    pub pixels: Vec<u8>,
}

impl Image {
    /// Képfájl (png, jpeg) dekódolása memóriából.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let decoded = image::load_from_memory(bytes).map_err(|e| e.to_string())?.into_rgba8();
        Ok(Self { size: UVec2::new(decoded.width(), decoded.height()), pixels: decoded.into_raw() })
    }
}

impl<'a> TextureDesc<'a> {
    /// A kép méretével és pixeleivel kitöltött leíró; a többi mezőt a `..default()` adja.
    pub fn from_image(image: &'a Image) -> Self {
        Self { size: image.size, data: Some(&image.pixels), ..Default::default() }
    }
}

/// Fájlbetöltés az asset-mappából.
#[derive(Resource, Clone, Debug)]
pub struct Assets {
    root: PathBuf,
}

impl Default for Assets {
    /// A `assets/` mappa a munkakönyvtárban.
    fn default() -> Self {
        Self::new("assets")
    }
}

impl Assets {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// A gyökérhez képesti útvonal teljes útvonala. A gyökérből kilépő (`..`, abszolút) útvonal hiba.
    pub fn path(&self, relative: impl AsRef<Path>) -> Result<PathBuf, AssetError> {
        let relative = relative.as_ref();
        let escapes = relative.is_absolute()
            || relative.components().any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)));
        if escapes {
            return Err(AssetError {
                path: relative.to_owned(),
                message: "az útvonal nem léphet ki az asset-mappából".into(),
            });
        }
        Ok(self.root.join(relative))
    }

    pub fn read(&self, relative: impl AsRef<Path>) -> Result<Vec<u8>, AssetError> {
        let relative = relative.as_ref();
        let full = self.path(relative)?;
        std::fs::read(&full)
            .map_err(|e| AssetError { path: relative.to_owned(), message: e.to_string() })
    }

    pub fn read_string(&self, relative: impl AsRef<Path>) -> Result<String, AssetError> {
        let relative = relative.as_ref();
        let bytes = self.read(relative)?;
        String::from_utf8(bytes)
            .map_err(|e| AssetError { path: relative.to_owned(), message: e.to_string() })
    }

    /// Képfájl betöltése és dekódolása (png, jpeg). Blokkol, a betöltés ideje alatt.
    pub fn load_image(&self, relative: impl AsRef<Path>) -> Result<Image, AssetError> {
        let relative = relative.as_ref();
        let bytes = self.read(relative)?;
        Image::decode(&bytes).map_err(|message| AssetError { path: relative.to_owned(), message })
    }

    /// A blokkok és csempék leírása (`blocks.txt`), a `B` enum neveihez illesztve. Az atlaszok a
    /// `tiles: <szín>, <anyag>` sorból jönnek, `textures/<név>.png`. Minden hibát egyszerre ad vissza.
    /// Formátum: lásd a `blocks` modult.
    pub fn load_blocks<B: BlockKind>(&self, relative: impl AsRef<Path>) -> Result<BlockTable, AssetError> {
        let relative = relative.as_ref();
        let text = self.read_string(relative)?;
        BlockTable::parse::<B>(&text, |name| {
            self.load_image(format!("textures/{name}.png")).map_err(|e| e.message)
        })
        .map_err(|errors| AssetError { path: relative.to_owned(), message: format!("\n  {}", errors.join("\n  ")) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(width: u32, height: u32, pixels: Vec<u8>) -> Vec<u8> {
        let img = image::RgbaImage::from_raw(width, height, pixels).unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn png_decodes_to_rgba8() {
        let pixels = vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 10, 20, 30, 40];
        let image = Image::decode(&png_bytes(2, 2, pixels.clone())).unwrap();
        assert_eq!(image.size, UVec2::new(2, 2));
        assert_eq!(image.pixels, pixels);
    }

    #[test]
    fn garbage_is_a_decode_error() {
        assert!(Image::decode(b"nem kep").is_err());
    }

    #[test]
    fn load_image_reads_from_the_root() {
        let dir = std::env::temp_dir().join(format!("f_assets_test_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.png"), png_bytes(1, 1, vec![1, 2, 3, 4])).unwrap();

        let assets = Assets::new(&dir);
        let image = assets.load_image("sub/a.png").unwrap();
        assert_eq!(image.pixels, vec![1, 2, 3, 4]);

        let err = assets.load_image("sub/nincs.png").unwrap_err();
        assert_eq!(err.path, PathBuf::from("sub/nincs.png"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn paths_cannot_escape_the_root() {
        let assets = Assets::new("assets");
        assert!(assets.path("../Cargo.toml").is_err());
        assert!(assets.path("/etc/passwd").is_err());
        assert!(assets.path("a/../b.png").is_err());
        assert_eq!(assets.path("textures/a.png").unwrap(), PathBuf::from("assets/textures/a.png"));
    }

    #[test]
    fn texture_desc_from_image_carries_size_and_pixels() {
        let image = Image { size: UVec2::new(2, 1), pixels: vec![0; 8] };
        let desc = TextureDesc::from_image(&image);
        assert_eq!(desc.size, UVec2::new(2, 1));
        assert_eq!(desc.data.map(<[u8]>::len), Some(8));
    }
}
