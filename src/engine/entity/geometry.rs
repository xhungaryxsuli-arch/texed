//! A modell kockáinak oldalai négyszögekként, a részük terében, textúra-koordinátákkal. Ezt rajzolja
//! a játék (`EntityRenderer`) és a texed előnézete is.
//!
//! Egy oldal: `origin` a bal felső sarok (a textúra (0, 0) pontja nézve kívülről), `edge_u` jobbra,
//! `edge_v` lefelé; a kifelé mutató normál `edge_v × edge_u`. A sarkok ugyanazok, mint a blokkoknál
//! (`CORNERS`), így az oldalak iránya és a textúrák állása is.

use super::model::{Cube, EntityModel, FaceTex};
use super::pose::euler;
use crate::engine::blocks::Side;
use crate::engine::chunk_renderer::CORNERS;
use bevy_math::{Vec2, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct FaceGeom {
    pub part: usize,
    /// A kocka indexe a részen belül.
    pub cube: usize,
    pub side: Side,
    pub origin: Vec3,
    pub edge_u: Vec3,
    pub edge_v: Vec3,
    pub texture: String,
    /// A textúra pixeleiben: a bal felső sarok, és a két él (u, v irányban).
    pub uv: FaceUv,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceUv {
    pub origin: Vec2,
    pub u: Vec2,
    pub v: Vec2,
}

impl FaceUv {
    /// Az oldal (`cu`, `cv`) ∈ 0..1 pontjához tartozó textúrapont.
    pub fn at(&self, cu: f32, cv: f32) -> Vec2 {
        self.origin + self.u * cu + self.v * cv
    }

    /// A lefedett téglalap a textúrában (min, max).
    pub fn rect(&self) -> (Vec2, Vec2) {
        let (a, b) = (self.origin, self.origin + self.u + self.v);
        (a.min(b), a.max(b))
    }
}

impl FaceGeom {
    pub fn normal(&self) -> Vec3 {
        self.edge_v.cross(self.edge_u).normalize_or_zero()
    }

    /// A négy sarok: bal felső, jobb felső, jobb alsó, bal alsó.
    pub fn corners(&self) -> [Vec3; 4] {
        let o = self.origin;
        [o, o + self.edge_u, o + self.edge_u + self.edge_v, o + self.edge_v]
    }
}

/// A modell összes látható oldala. `texture_size`: a textúra mérete pixelben név szerint (`None`:
/// ismeretlen textúra, az oldal kimarad).
pub fn faces(model: &EntityModel, texture_size: impl Fn(&str) -> Option<Vec2>) -> Vec<FaceGeom> {
    let mut out = Vec::new();
    for (pi, part) in model.parts.iter().enumerate() {
        for (ci, cube) in part.cubes.iter().enumerate() {
            for side in Side::ALL {
                let Some(tex) = &cube.faces[side as usize] else { continue };
                let Some(size) = texture_size(&tex.texture) else { continue };
                let (origin, edge_u, edge_v) = face_quad(cube, side);
                out.push(FaceGeom { part: pi, cube: ci, side, origin, edge_u, edge_v, texture: tex.texture.clone(), uv: face_uv(tex, size) });
            }
        }
    }
    out
}

/// Az oldal négyszöge a rész terében: bal felső sarok, u és v él.
pub fn face_quad(cube: &Cube, side: Side) -> (Vec3, Vec3, Vec3) {
    let c = CORNERS[side as usize].map(|p| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32));
    let (from, size) = (Vec3::from_array(cube.from), Vec3::from_array(cube.size));
    let rot = euler(Vec3::from_array(cube.rotation));
    let center = from + size * 0.5;
    let place = |p: Vec3| center + rot * (from + p * size - center);
    // A sarkok: bal alsó, jobb alsó, jobb felső, bal felső.
    let top_left = place(c[3]);
    (top_left, place(c[2]) - top_left, place(c[0]) - top_left)
}

/// A textúra-koordináták: a téglalap (vagy az egész textúra), tükrözéssel és forgatással.
pub fn face_uv(tex: &FaceTex, texture_size: Vec2) -> FaceUv {
    let [x, y, w, h] = tex.rect.unwrap_or([0.0, 0.0, texture_size.x, texture_size.y]);
    let (min, size) = (Vec2::new(x, y), Vec2::new(w, h));
    let map = |cu: f32, cv: f32| -> Vec2 {
        let mut st = Vec2::new(if tex.mirror { 1.0 - cu } else { cu }, cv);
        // A textúra az óramutató irányába fordul: az oldal pontja a visszafelé forgatott textúrapontot mutatja.
        for _ in 0..tex.rotation % 4 {
            st = Vec2::new(st.y, 1.0 - st.x);
        }
        min + st * size
    };
    let origin = map(0.0, 0.0);
    FaceUv { origin, u: map(1.0, 0.0) - origin, v: map(0.0, 1.0) - origin }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::entity::model::Part;

    #[test]
    fn south_face_points_out_and_maps_the_whole_texture() {
        let mut part = Part::new("p", None, [0.0; 3]);
        part.cubes.push(Cube::new([0.0, 0.0, 0.0], [4.0, 2.0, 6.0], "t"));
        let model = EntityModel { parts: vec![part], animations: Vec::new() };
        let faces = faces(&model, |_| Some(Vec2::new(8.0, 4.0)));
        assert_eq!(faces.len(), 6);
        let south = faces.iter().find(|f| f.side == Side::South).unwrap();
        assert_eq!(south.origin, Vec3::new(0.0, 2.0, 6.0));
        assert_eq!((south.edge_u, south.edge_v), (Vec3::new(4.0, 0.0, 0.0), Vec3::new(0.0, -2.0, 0.0)));
        assert_eq!(south.normal(), Vec3::Z);
        assert_eq!(south.uv, FaceUv { origin: Vec2::ZERO, u: Vec2::new(8.0, 0.0), v: Vec2::new(0.0, 4.0) });
        let top = faces.iter().find(|f| f.side == Side::Top).unwrap();
        assert_eq!(top.normal(), Vec3::Y);
    }

    #[test]
    fn rotated_and_mirrored_uvs() {
        let mut tex = FaceTex::new("t");
        tex.rect = Some([2.0, 0.0, 4.0, 4.0]);
        tex.rotation = 1;
        let uv = face_uv(&tex, Vec2::splat(16.0));
        // 90 fok: a bal felső saroknál a textúra bal alsó sarka látszik.
        assert_eq!(uv.at(0.0, 0.0), Vec2::new(2.0, 4.0));
        assert_eq!(uv.at(1.0, 0.0), Vec2::new(2.0, 0.0));
        assert_eq!(uv.rect(), (Vec2::new(2.0, 0.0), Vec2::new(6.0, 4.0)));
        tex.rotation = 0;
        tex.mirror = true;
        assert_eq!(face_uv(&tex, Vec2::splat(16.0)).at(0.0, 0.0), Vec2::new(6.0, 0.0));
    }
}
