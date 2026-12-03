//! A szerkesztő adatai, UI nélkül: vektoros textúrák, raszterizálás, projekt (fájlok, export).

pub mod history;
pub mod pack;
pub mod palette;
pub mod project;
pub mod raster;
pub mod shape;

use serde::{Deserialize, Serialize};
use shape::Shape;

/// Egy csempe vektoros forrása (`textures/src/<név>.vtex`, RON). A neve a fájlnév.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    /// Négyzetes, ennyi texel széles a játékban (legfeljebb 64).
    pub size: u32,
    /// Egy mélységi szint mélysége texelben (POM).
    pub depth: f32,
    /// Alulról felfelé: a később jövő festi felül a korábbit.
    pub shapes: Vec<Shape>,
}

impl Texture {
    pub const SIZES: [u32; 3] = [16, 32, 64];
    pub const DEFAULT_SIZE: u32 = 64;

    pub fn new(size: u32) -> Self {
        Self { size, depth: f::engine::Pom::DEFAULT_DEPTH, shapes: Vec::new() }
    }

    /// Új textúra egy alapszínű háttérrel.
    pub fn with_background(size: u32, color: [u8; 4]) -> Self {
        let mut tex = Self::new(size);
        let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(size as f32));
        let mut bg = Shape::rect("háttér", full);
        bg.color = Some(color);
        bg.depth = Some(0);
        tex.shapes.push(bg);
        tex
    }

    pub fn to_ron(&self) -> String {
        let config = ron::ser::PrettyConfig::new().depth_limit(4).struct_names(false);
        ron::ser::to_string_pretty(self, config).expect("a textúra mindig szerializálható")
    }

    pub fn from_ron(text: &str) -> Result<Self, String> {
        let tex: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        if tex.size == 0 || tex.size > 64 {
            return Err(format!("a méret 1..=64 lehet, nem {}", tex.size));
        }
        Ok(tex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ron_round_trip() {
        let mut tex = Texture::with_background(64, [10, 20, 30, 255]);
        tex.shapes.push(shape::Shape::ellipse("kő", egui::Rect::from_min_max(egui::pos2(4.0, 4.0), egui::pos2(20.0, 12.0))));
        let text = tex.to_ron();
        assert_eq!(Texture::from_ron(&text).unwrap(), tex);
        assert!(Texture::from_ron("(size: 0, depth: 2.0, shapes: [])").is_err());
    }
}
