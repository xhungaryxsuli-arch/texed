//! Póz: részenként az eltérés a nyugalmi állapottól, és a részek mátrixai (modell → világ).

use super::model::EntityModel;
use bevy_math::{EulerRot, Mat4, Quat, Vec3};

/// Egy rész eltérése a nyugalmi póztól. Az animációk és a játék kódja (fejfordítás, célzás) ezt írják.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartPose {
    /// Fok, a nyugalmi forgatáshoz adva (X, Y, Z; először X).
    pub rotation: Vec3,
    /// Modell-egység, a forgásponthoz adva.
    pub position: Vec3,
    pub scale: Vec3,
}

impl PartPose {
    pub const REST: Self = Self { rotation: Vec3::ZERO, position: Vec3::ZERO, scale: Vec3::ONE };

    /// Két eltérés egymás után: a forgatás és az eltolás összeadódik, a méret szorzódik.
    pub fn then(self, other: Self) -> Self {
        Self { rotation: self.rotation + other.rotation, position: self.position + other.position, scale: self.scale * other.scale }
    }
}

impl Default for PartPose {
    fn default() -> Self {
        Self::REST
    }
}

/// Részenként egy `PartPose`, a modell részeinek sorrendjében.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    pub parts: Vec<PartPose>,
}

impl Pose {
    pub fn rest(parts: usize) -> Self {
        Self { parts: vec![PartPose::REST; parts] }
    }

    pub fn reset(&mut self, parts: usize) {
        self.parts.clear();
        self.parts.resize(parts, PartPose::REST);
    }
}

/// Fokban megadott Euler-szögek (először X, aztán Y, aztán Z) kvaternióként.
pub fn euler(deg: Vec3) -> Quat {
    let r = deg * (std::f32::consts::PI / 180.0);
    Quat::from_euler(EulerRot::ZYX, r.z, r.y, r.x)
}

/// A modell hierarchiája feloldva: indexek, feldolgozási sorrend, nyugalmi értékek.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    pub parents: Vec<Option<usize>>,
    /// A szülő mindig előbb van, mint a gyereke.
    pub order: Vec<usize>,
    pub pivots: Vec<Vec3>,
    pub rotations: Vec<Vec3>,
}

impl Skeleton {
    pub fn new(model: &EntityModel) -> Result<Self, String> {
        let parents = model.parents()?;
        let mut order = Vec::with_capacity(parents.len());
        let mut placed = vec![false; parents.len()];
        while order.len() < parents.len() {
            for i in 0..parents.len() {
                if !placed[i] && parents[i].is_none_or(|p| placed[p]) {
                    placed[i] = true;
                    order.push(i);
                }
            }
        }
        Ok(Self {
            parents,
            order,
            pivots: model.parts.iter().map(|p| Vec3::from_array(p.pivot)).collect(),
            rotations: model.parts.iter().map(|p| Vec3::from_array(p.rotation)).collect(),
        })
    }

    pub fn len(&self) -> usize {
        self.parents.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parents.is_empty()
    }

    /// Egy rész helyi mátrixa (a szülő terében).
    pub fn local(&self, part: usize, pose: &PartPose) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            pose.scale,
            euler(self.rotations[part] + pose.rotation),
            self.pivots[part] + pose.position,
        )
    }

    /// Részenként a rész tere → világ. `root`: modell → világ (benne a `1 / UNITS_PER_BLOCK`
    /// skálázással, ha a világ blokkban mér). `out` hossza a részek száma.
    pub fn matrices(&self, pose: &Pose, root: Mat4, out: &mut [Mat4]) {
        for &i in &self.order {
            let parent = self.parents[i].map_or(root, |p| out[p]);
            let local = self.local(i, pose.parts.get(i).unwrap_or(&PartPose::REST));
            out[i] = parent * local;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::entity::model::Part;

    #[test]
    fn children_follow_parents() {
        let model = EntityModel {
            parts: vec![Part::new("kar", Some("test".into()), [0.0, 0.0, 2.0]), Part::new("test", None, [0.0, 10.0, 0.0])],
            animations: Vec::new(),
        };
        let sk = Skeleton::new(&model).unwrap();
        assert_eq!(sk.order, [1, 0]);
        let mut pose = Pose::rest(2);
        pose.parts[1].rotation = Vec3::new(0.0, 90.0, 0.0);
        let mut out = [Mat4::IDENTITY; 2];
        sk.matrices(&pose, Mat4::IDENTITY, &mut out);
        // A törzs 90 fokkal fordul az Y körül: a +Z-n lévő kar a +X-re kerül.
        let arm = out[0].transform_point3(Vec3::ZERO);
        assert!((arm - Vec3::new(2.0, 10.0, 0.0)).length() < 1e-4, "{arm}");
    }

    #[test]
    fn euler_applies_x_first() {
        // Először X 90 fok (Y → Z), aztán Y 90 fok (Z → X).
        let q = euler(Vec3::new(90.0, 90.0, 0.0));
        let v = q * Vec3::Y;
        assert!((v - Vec3::X).length() < 1e-4, "{v}");
    }
}
