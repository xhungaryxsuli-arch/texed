//! A szerkesztő adatai, UI nélkül: vektoros textúrák, entitás-modellek, raszterizálás, projekt
//! (fájlok, export).

pub mod history;
pub mod pack;
pub mod palette;
pub mod project;
pub mod raster;
pub mod shape;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use f::engine::{Channel, Clip};
use shape::Shape;

/// Egy textúra vektoros forrása (`textures/src/<név>.vtex`, RON). A neve a fájlnév.
///
/// A koordináták texelben vannak (0..szélesség, 0..magasság). A méret (az export felbontása)
/// szabadon állítható; ilyenkor az alakzatok arányosan követik (nyújtás), vagy a helyükön maradnak
/// (a vászon bővül / vágódik).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    /// Szélesség, magasság texelben. A fájlban egy szám, ha négyzetes.
    #[serde(serialize_with = "write_size", deserialize_with = "read_size")]
    pub size: [u32; 2],
    /// Egy mélységi szint mélysége texelben (POM).
    pub depth: f32,
    /// Alulról felfelé: a később jövő festi felül a korábbit.
    pub shapes: Vec<Shape>,
    /// Animáció: az alakzatok (név szerint) kulcskockákkal mozognak; exportkor képkockákra
    /// raszterizálódik (egymás alatt az atlaszban), a játék pedig lejátssza.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<TexAnim>,
}

/// Egy textúra animációja: kulcskockás klip (alakzatnév = a sáv `part`-ja; eltolás texelben, forgatás
/// fokban, méret szorzóként az alakzat közepe körül) és a képkocka-sebesség.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TexAnim {
    /// Képkocka / s az exportban (a kockák száma: `length * fps`).
    pub fps: f32,
    pub clip: Clip,
}

impl TexAnim {
    pub const MAX_FRAMES: u32 = 64;

    pub fn new() -> Self {
        Self { fps: 8.0, clip: Clip::new("anim", 1.0) }
    }

    /// Az exportált képkockák száma (legalább 2, különben nincs mit lejátszani).
    pub fn frames(&self) -> u32 {
        ((self.clip.length * self.fps).round() as u32).clamp(2, Self::MAX_FRAMES)
    }

    /// A `k`. képkocka időpontja a klipben (a hurok varrat nélküli: az utolsó kocka után az első jön).
    pub fn frame_time(&self, k: u32) -> f32 {
        k as f32 * self.clip.length / self.frames() as f32
    }
}

impl Default for TexAnim {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SizeRepr {
    Square(u32),
    Rect(u32, u32),
}

fn write_size<S: Serializer>(size: &[u32; 2], s: S) -> Result<S::Ok, S::Error> {
    if size[0] == size[1] { SizeRepr::Square(size[0]) } else { SizeRepr::Rect(size[0], size[1]) }.serialize(s)
}

fn read_size<'de, D: Deserializer<'de>>(d: D) -> Result<[u32; 2], D::Error> {
    Ok(match SizeRepr::deserialize(d)? {
        SizeRepr::Square(n) => [n, n],
        SizeRepr::Rect(w, h) => [w, h],
    })
}

impl Texture {
    /// Gyors méretek (négyzetes blokk-csempékhez); bármilyen más méret is beírható.
    pub const SIZES: [u32; 3] = [16, 32, 64];
    pub const DEFAULT_SIZE: u32 = 64;
    /// Egy oldal legnagyobb mérete texelben.
    pub const MAX_SIDE: u32 = 512;

    pub fn new(size: [u32; 2]) -> Self {
        Self { size, depth: f::engine::Pom::DEFAULT_DEPTH, shapes: Vec::new(), animation: None }
    }

    /// Az animáció `time`-kori állása: az alakzatok a sávjaik szerint elmozdítva (a kulcs nélküliek a
    /// helyükön). Animáció nélkül önmaga másolata.
    pub fn posed(&self, time: f32) -> Texture {
        let mut out = self.clone();
        let Some(anim) = &self.animation else { return out };
        let clip = &anim.clip;
        let t = clip.wrap(time);
        for shape in &mut out.shapes {
            let sample = |channel: Channel| clip.track(&shape.name, channel).map_or(channel.rest(), |tr| tr.sample(t, clip.length, clip.looping));
            let (position, rotation, scale) = (sample(Channel::Position), sample(Channel::Rotation), sample(Channel::Scale));
            if position == Channel::Position.rest() && rotation == Channel::Rotation.rest() && scale == Channel::Scale.rest() {
                continue;
            }
            let center = shape.bounds().center();
            shape.scale(center, egui::vec2(scale.x, scale.y));
            shape.rotate(center, rotation.z);
            shape.translate(egui::vec2(position.x, position.y));
        }
        out
    }

    pub fn width(&self) -> u32 {
        self.size[0]
    }

    pub fn height(&self) -> u32 {
        self.size[1]
    }

    pub fn is_square(&self) -> bool {
        self.size[0] == self.size[1]
    }

    /// Új textúra egy alapszínű háttérrel.
    pub fn with_background(size: [u32; 2], color: [u8; 4]) -> Self {
        let mut tex = Self::new(size);
        let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let mut bg = Shape::rect("háttér", full);
        bg.color = Some(color);
        bg.depth = Some(0);
        tex.shapes.push(bg);
        tex
    }

    /// Új méret. `stretch`: az alakzatok arányosan követik; különben a helyükön maradnak (a vászon
    /// jobbra és lefelé bővül vagy vágódik).
    pub fn resize(&mut self, size: [u32; 2], stretch: bool) {
        let size = size.map(|s| s.clamp(1, Self::MAX_SIDE));
        if stretch && size != self.size {
            let k = egui::vec2(size[0] as f32 / self.size[0] as f32, size[1] as f32 / self.size[1] as f32);
            for s in &mut self.shapes {
                s.scale(egui::Pos2::ZERO, k);
            }
        }
        self.size = size;
    }

    pub fn to_ron(&self) -> String {
        let config = ron::ser::PrettyConfig::new().depth_limit(4).struct_names(false);
        ron::ser::to_string_pretty(self, config).expect("a textúra mindig szerializálható")
    }

    pub fn from_ron(text: &str) -> Result<Self, String> {
        let tex: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        if tex.size.iter().any(|&s| s == 0 || s > Self::MAX_SIDE) {
            return Err(format!("a méret oldalanként 1..={} lehet, nem {:?}", Self::MAX_SIDE, tex.size));
        }
        Ok(tex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ron_round_trip() {
        let mut tex = Texture::with_background([64, 64], [10, 20, 30, 255]);
        tex.shapes.push(shape::Shape::ellipse("kő", egui::Rect::from_min_max(egui::pos2(4.0, 4.0), egui::pos2(20.0, 12.0))));
        let text = tex.to_ron();
        assert!(text.contains("size: 64,"), "négyzetes: egy szám, mint a régi fájlokban");
        assert_eq!(Texture::from_ron(&text).unwrap(), tex);
        assert!(Texture::from_ron("(size: 0, depth: 2.0, shapes: [])").is_err());
    }

    #[test]
    fn posed_moves_shapes_with_their_tracks_and_loops() {
        let mut tex = Texture::new([16, 16]);
        tex.shapes.push(shape::Shape::rect("a", egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(4.0, 4.0))));
        tex.shapes.push(shape::Shape::rect("b", egui::Rect::from_min_max(egui::pos2(8.0, 8.0), egui::pos2(12.0, 12.0))));
        let mut anim = TexAnim::new();
        let track = anim.clip.track_mut("a", Channel::Position);
        track.set_key(0.0, f::engine::Channel::Position.rest(), f::engine::Ease::Linear, 0.01);
        track.set_key(0.5, bevy_math::Vec3::new(8.0, 0.0, 0.0), f::engine::Ease::Linear, 0.01);
        anim.clip.sort();
        tex.animation = Some(anim);
        assert_eq!(tex.posed(0.0), { let mut t = tex.clone(); t.animation = tex.animation.clone(); t });
        let half = tex.posed(0.5);
        assert_eq!(half.shapes[0].bounds().min, egui::pos2(8.0, 0.0), "a sáv szerint elmozdult");
        assert_eq!(half.shapes[1].bounds(), tex.shapes[1].bounds(), "a kulcs nélküli a helyén marad");
        // 1 s hosszú hurok: az 1.0 az 0.0-val egyezik.
        assert_eq!(tex.posed(1.0).shapes[0].bounds(), tex.posed(0.0).shapes[0].bounds());
        let text = tex.to_ron();
        assert_eq!(Texture::from_ron(&text).unwrap(), tex, "az animáció a fájlban is megmarad");
    }

    #[test]
    fn rectangular_sizes_and_resize_modes() {
        let mut tex = Texture::with_background([16, 8], [1, 2, 3, 255]);
        let back = Texture::from_ron(&tex.to_ron()).unwrap();
        assert_eq!(back.size, [16, 8]);
        tex.resize([32, 8], true);
        assert_eq!(tex.shapes[0].bounds().max, egui::pos2(32.0, 8.0), "nyújtás");
        tex.resize([32, 16], false);
        assert_eq!(tex.shapes[0].bounds().max, egui::pos2(32.0, 8.0), "a vászon bővül, az alakzat marad");
    }
}
