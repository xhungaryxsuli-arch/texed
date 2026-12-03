//! Az entitás-modell fájlformátuma (`entities/<név>.ent`, RON): részek (csontok) hierarchiája,
//! a részekhez rögzített kockák és lapok, és az animációk. A texed írja, a játék olvassa; mindkettő
//! ezeket a típusokat használja, így a szerkesztő előnézete ugyanazt számolja, mint a játék.
//!
//! Egység: 1 = 1/16 blokk (`UNITS_PER_BLOCK`). Tengelyek: +Y fel, az entitás eleje +Z (dél) felé néz.
//!
//! - **Rész** (`Part`): forgáspont (a szülő forgáspontjához képest) és nyugalmi forgatás. Az animációk
//!   a részeket mozgatják, a kockák a részük terében vannak.
//! - **Kocka** (`Cube`): tetszőleges méretű doboz; oldalanként egy textúra (vagy semmi: az az oldal
//!   nem rajzolódik). Egy **lap** ugyanez nulla vastagsággal, csak két oldallal (`Cube::plane`).

use super::animation::Clip;
use crate::engine::blocks::Side;
use serde::{Deserialize, Serialize};

/// Ennyi modell-egység egy blokk.
pub const UNITS_PER_BLOCK: f32 = 16.0;

/// A modell fajtája: mit rajzol belőle a játék, és mit szerkeszthet a texed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelKind {
    /// Mozgó, animálható entitás (`EntityRenderer`).
    #[default]
    Entity,
    /// Blokkhoz kötött, soha nem mozgó, animáció nélküli több részes modell. A játék a chunkban
    /// egy cellához rendeli; az irányáról a modell vagy a játék gondoskodik.
    Block,
    /// Egyetlen doboz, amiből csak a méret és az oldalak textúrái szerkeszthetők (rönk, lap, oszlop).
    /// Pontosan egy rész, abban egy kocka; a kocka sarka a rész forgáspontjában van.
    Prism,
}

impl ModelKind {
    pub const ALL: [ModelKind; 3] = [ModelKind::Entity, ModelKind::Block, ModelKind::Prism];

    pub fn name(self) -> &'static str {
        match self {
            ModelKind::Entity => "Entitás",
            ModelKind::Block => "BlockEntity",
            ModelKind::Prism => "Prism",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EntityModel {
    #[serde(default, skip_serializing_if = "is_entity")]
    pub kind: ModelKind,
    /// A részek; a szülő megelőzheti vagy követheti a gyereket, a sorrend a szerkesztőé.
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub animations: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    /// A szülő rész neve; `None`: a modell gyökeréhez kötött.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Forgáspont a szülő forgáspontjához (gyökérnél a modell origójához) képest.
    #[serde(default)]
    pub pivot: [f32; 3],
    /// Nyugalmi forgatás fokban (X, Y, Z; először X).
    #[serde(default, skip_serializing_if = "is_zero3")]
    pub rotation: [f32; 3],
    #[serde(default)]
    pub cubes: Vec<Cube>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cube {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// A doboz sarka a rész forgáspontjához képest.
    pub from: [f32; 3],
    /// Méret; egy tengelyen 0 is lehet (lap).
    pub size: [f32; 3],
    /// Forgatás fokban a doboz közepe körül.
    #[serde(default, skip_serializing_if = "is_zero3")]
    pub rotation: [f32; 3],
    /// Oldalanként (`Side` sorrend: t b n s e w) a textúra; `None`: az oldal nem rajzolódik.
    pub faces: [Option<FaceTex>; 6],
}

/// Egy oldal textúrája.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceTex {
    /// A textúra neve (a texedben, és az export után az entitás-atlaszban).
    pub texture: String,
    /// A textúra egy része texelben (x, y, szélesség, magasság); `None`: az egész textúra.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f32; 4]>,
    /// Negyed fordulatok az óramutató irányába (0..=3).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub rotation: u8,
    /// Vízszintes tükrözés.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror: bool,
}

fn is_entity(k: &ModelKind) -> bool {
    *k == ModelKind::Entity
}
fn is_zero3(v: &[f32; 3]) -> bool {
    *v == [0.0; 3]
}
fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}
fn is_false(v: &bool) -> bool {
    !*v
}

impl FaceTex {
    pub fn new(texture: impl Into<String>) -> Self {
        Self { texture: texture.into(), rect: None, rotation: 0, mirror: false }
    }
}

impl Cube {
    /// Doboz, minden oldalán ugyanazzal a textúrával.
    pub fn new(from: [f32; 3], size: [f32; 3], texture: &str) -> Self {
        Self { name: String::new(), from, size, rotation: [0.0; 3], faces: std::array::from_fn(|_| Some(FaceTex::new(texture))) }
    }

    /// Lap: `size` szélesség (X) és magasság (Y), a doboz Z-vastagsága 0, csak az északi és a déli
    /// oldala látszik (két oldalú).
    pub fn plane(from: [f32; 3], size: [f32; 2], texture: &str) -> Self {
        let mut faces: [Option<FaceTex>; 6] = Default::default();
        faces[Side::North as usize] = Some(FaceTex { mirror: true, ..FaceTex::new(texture) });
        faces[Side::South as usize] = Some(FaceTex::new(texture));
        Self { name: String::new(), from, size: [size[0], size[1], 0.0], rotation: [0.0; 3], faces }
    }

    pub fn is_plane(&self) -> bool {
        self.size.contains(&0.0)
    }

    /// Egy oldal mérete modell-egységben (a textúra u, v irányában), `Side` szerint.
    pub fn face_size(&self, side: Side) -> [f32; 2] {
        let [x, y, z] = self.size;
        match side {
            Side::Top | Side::Bottom => [x, z],
            Side::North | Side::South => [x, y],
            Side::East | Side::West => [z, y],
        }
    }
}

impl Part {
    pub fn new(name: impl Into<String>, parent: Option<String>, pivot: [f32; 3]) -> Self {
        Self { name: name.into(), parent, pivot, rotation: [0.0; 3], cubes: Vec::new() }
    }
}

impl EntityModel {
    pub fn part_index(&self, name: &str) -> Option<usize> {
        self.parts.iter().position(|p| p.name == name)
    }

    pub fn clip_index(&self, name: &str) -> Option<usize> {
        self.animations.iter().position(|c| c.name == name)
    }

    /// Részenként a szülő indexe. Hibás, ha egy szülő nem létezik, ha két rész neve azonos, vagy ha
    /// a hierarchiában kör van.
    pub fn parents(&self) -> Result<Vec<Option<usize>>, String> {
        for (i, p) in self.parts.iter().enumerate() {
            if self.parts[..i].iter().any(|q| q.name == p.name) {
                return Err(format!("két `{}` nevű rész", p.name));
            }
        }
        let parents: Vec<Option<usize>> = self
            .parts
            .iter()
            .map(|p| match &p.parent {
                None => Ok(None),
                Some(name) => self.part_index(name).map(Some).ok_or(format!("`{}`: nincs `{name}` szülő", p.name)),
            })
            .collect::<Result<_, _>>()?;
        for start in 0..parents.len() {
            let mut at = parents[start];
            for _ in 0..parents.len() {
                match at {
                    Some(i) if i == start => return Err(format!("`{}`: kör a hierarchiában", self.parts[start].name)),
                    Some(i) => at = parents[i],
                    None => break,
                }
            }
        }
        Ok(parents)
    }

    /// A Prism egyetlen doboza (`None`, ha a modell nem Prism vagy hibás).
    pub fn prism_cube(&self) -> Option<&Cube> {
        match (self.kind, self.parts.as_slice()) {
            (ModelKind::Prism, [part]) => part.cubes.first(),
            _ => None,
        }
    }

    /// A Prism mérete modell-egységben.
    pub fn prism_size(&self) -> Option<[f32; 3]> {
        self.prism_cube().map(|c| c.size)
    }

    /// Ellenőrzés betöltés után: hierarchia, animációk részei, a fajta szabályai.
    pub fn validate(&self) -> Result<(), String> {
        self.parents()?;
        if self.kind != ModelKind::Entity && !self.animations.is_empty() {
            return Err(format!("{}: nem lehet animációja", self.kind.name()));
        }
        if self.kind == ModelKind::Prism && !(self.parts.len() == 1 && self.parts[0].cubes.len() == 1) {
            return Err("Prism: pontosan egy rész és egy kocka kell".into());
        }
        for clip in &self.animations {
            for track in &clip.tracks {
                if self.part_index(&track.part).is_none() {
                    return Err(format!("`{}` animáció: nincs `{}` rész", clip.name, track.part));
                }
            }
        }
        Ok(())
    }

    /// Egy rész átnevezése a hivatkozásokkal (gyerekek, animációk) együtt.
    pub fn rename_part(&mut self, index: usize, new_name: &str) {
        let old = std::mem::replace(&mut self.parts[index].name, new_name.to_string());
        for p in &mut self.parts {
            if p.parent.as_deref() == Some(old.as_str()) {
                p.parent = Some(new_name.to_string());
            }
        }
        for track in self.animations.iter_mut().flat_map(|c| c.tracks.iter_mut()) {
            if track.part == old {
                track.part = new_name.to_string();
            }
        }
    }

    /// Egy rész törlése: a gyerekei a szülőjére kerülnek, az animációs sávjai törlődnek.
    pub fn remove_part(&mut self, index: usize) {
        let removed = self.parts.remove(index);
        for p in &mut self.parts {
            if p.parent.as_deref() == Some(removed.name.as_str()) {
                p.parent = removed.parent.clone();
                for (a, b) in p.pivot.iter_mut().zip(removed.pivot) {
                    *a += b;
                }
            }
        }
        for clip in &mut self.animations {
            clip.tracks.retain(|t| t.part != removed.name);
        }
    }

    /// Az összes hivatkozott textúra neve (ismétlés nélkül).
    pub fn textures(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for face in self.parts.iter().flat_map(|p| &p.cubes).flat_map(|c| c.faces.iter().flatten()) {
            if !out.contains(&face.texture) {
                out.push(face.texture.clone());
            }
        }
        out
    }

    pub fn to_ron(&self) -> String {
        let config = ron::ser::PrettyConfig::new().depth_limit(5).struct_names(false);
        ron::ser::to_string_pretty(self, config).expect("a modell mindig szerializálható")
    }

    pub fn from_ron(text: &str) -> Result<Self, String> {
        let model: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        model.validate()?;
        Ok(model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> EntityModel {
        let mut body = Part::new("test", None, [0.0, 10.0, 0.0]);
        body.cubes.push(Cube::new([-5.0, -4.0, -8.0], [10.0, 8.0, 16.0], "bor"));
        let mut head = Part::new("fej", Some("test".into()), [0.0, 2.0, 8.0]);
        head.cubes.push(Cube::plane([-2.0, 0.0, 0.0], [4.0, 4.0], "arc"));
        EntityModel { parts: vec![head, body], ..Default::default() }
    }

    #[test]
    fn parents_resolve_in_any_order_and_detect_errors() {
        let mut m = model();
        assert_eq!(m.parents().unwrap(), vec![Some(1), None]);
        m.parts[1].parent = Some("fej".into());
        assert!(m.parents().unwrap_err().contains("kör"));
        m.parts[1].parent = Some("nincs".into());
        assert!(m.parents().is_err());
    }

    #[test]
    fn ron_round_trip_and_rename() {
        let mut m = model();
        let back = EntityModel::from_ron(&m.to_ron()).unwrap();
        assert_eq!(back, m);
        m.rename_part(1, "torzs");
        assert_eq!(m.parts[0].parent.as_deref(), Some("torzs"));
        assert_eq!(m.textures(), ["arc", "bor"]);
        assert!(m.parts[0].cubes[0].is_plane());
    }

    #[test]
    fn removing_a_parent_keeps_children_in_place() {
        let mut m = model();
        m.remove_part(1);
        assert_eq!(m.parts[0].parent, None);
        assert_eq!(m.parts[0].pivot, [0.0, 12.0, 8.0]);
    }
}
