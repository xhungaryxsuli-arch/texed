//! Tengelyhez igazított doboz (AABB): az ütközés és a sugárkövetés alapja.

use bevy_math::{IVec3, Vec3};

/// Ennél kisebb rést/átfedést nem veszünk figyelembe (a lebegőpontos zaj és a „tapadás” ellen).
pub const EPS: f32 = 1e-4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    /// Egy blokk-cella.
    pub fn cell(cell: IVec3) -> Self {
        let min = cell.as_vec3();
        Self { min, max: min + Vec3::ONE }
    }

    /// Doboz a talppontjával (alsó lap közepe) és a méretével (szélesség, magasság, mélység).
    pub fn from_feet(feet: Vec3, size: Vec3) -> Self {
        let half = Vec3::new(size.x * 0.5, 0.0, size.z * 0.5);
        Self { min: feet - half, max: feet + half + Vec3::new(0.0, size.y, 0.0) }
    }

    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// A talppont (az alsó lap közepe).
    pub fn feet(&self) -> Vec3 {
        Vec3::new((self.min.x + self.max.x) * 0.5, self.min.y, (self.min.z + self.max.z) * 0.5)
    }

    pub fn translate(&mut self, d: Vec3) {
        self.min += d;
        self.max += d;
    }

    pub fn translated(self, d: Vec3) -> Self {
        Self { min: self.min + d, max: self.max + d }
    }

    /// Minden irányban `v`-vel nagyobb.
    pub fn grow(self, v: Vec3) -> Self {
        Self { min: self.min - v, max: self.max + v }
    }

    /// A doboz és az általa `d` mentén súrolt tér együtt.
    pub fn swept(self, d: Vec3) -> Self {
        Self { min: self.min.min(self.min + d), max: self.max.max(self.max + d) }
    }

    /// Átfedés (érintés nem számít).
    pub fn overlaps(&self, o: &Aabb) -> bool {
        self.min.x < o.max.x - EPS
            && self.max.x > o.min.x + EPS
            && self.min.y < o.max.y - EPS
            && self.max.y > o.min.y + EPS
            && self.min.z < o.max.z - EPS
            && self.max.z > o.min.z + EPS
    }

    pub fn contains(&self, p: Vec3) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }

    /// Sugár-doboz metszés (slab-módszer): `(t, normál)` a belépésnél, ha a sugár `max_t`-n belül eltalálja.
    /// Ha a kezdőpont a dobozban van, `t = 0` és a normál nulla.
    pub fn ray(&self, origin: Vec3, dir: Vec3, max_t: f32) -> Option<(f32, Vec3)> {
        let (mut t_near, mut t_far) = (0.0f32, max_t);
        let mut normal = Vec3::ZERO;
        for axis in 0..3 {
            if dir[axis].abs() < 1e-8 {
                if origin[axis] < self.min[axis] || origin[axis] > self.max[axis] {
                    return None;
                }
                continue;
            }
            let inv = 1.0 / dir[axis];
            let (mut t0, mut t1) = ((self.min[axis] - origin[axis]) * inv, (self.max[axis] - origin[axis]) * inv);
            // A belépő lap normálja a haladási iránnyal szemben áll.
            let n = -Vec3::AXES[axis] * dir[axis].signum();
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            if t0 > t_near {
                t_near = t0;
                normal = n;
            }
            t_far = t_far.min(t1);
            if t_near > t_far {
                return None;
            }
        }
        Some((t_near, normal))
    }
}

/// Egy tengely mentén a `d` elmozdulás levágása a `boxes` ellen: mennyit mehet a `bb` ezen a tengelyen.
/// Csak azok a dobozok számítanak, amelyek a másik két tengelyen átfedik a `bb`-t.
pub fn clip_axis(boxes: &[Aabb], bb: &Aabb, axis: usize, mut d: f32) -> f32 {
    let (a, b) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    for o in boxes {
        if bb.min[a] >= o.max[a] - EPS || bb.max[a] <= o.min[a] + EPS || bb.min[b] >= o.max[b] - EPS || bb.max[b] <= o.min[b] + EPS {
            continue;
        }
        if d > 0.0 && bb.max[axis] <= o.min[axis] + EPS {
            d = d.min(o.min[axis] - bb.max[axis]);
        } else if d < 0.0 && bb.min[axis] >= o.max[axis] - EPS {
            d = d.max(o.max[axis] - bb.min[axis]);
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_stops_at_a_wall_and_ignores_boxes_beside() {
        let wall = Aabb::new(Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 1.0, 1.0));
        let body = Aabb::new(Vec3::new(0.0, 0.0, 0.2), Vec3::new(0.5, 1.0, 0.7));
        assert!((clip_axis(&[wall], &body, 0, 5.0) - 1.5).abs() < 1e-5);
        let beside = body.translated(Vec3::new(0.0, 0.0, 2.0));
        assert_eq!(clip_axis(&[wall], &beside, 0, 5.0), 5.0);
        // Hátrafelé nincs akadály.
        assert_eq!(clip_axis(&[wall], &body, 0, -5.0), -5.0);
    }

    #[test]
    fn ray_hits_the_near_face_with_its_normal() {
        let b = Aabb::new(Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 1.0, 1.0));
        let (t, n) = b.ray(Vec3::new(0.0, 0.5, 0.5), Vec3::X, 10.0).unwrap();
        assert!((t - 2.0).abs() < 1e-5 && n == -Vec3::X, "{t} {n}");
        assert!(b.ray(Vec3::new(0.0, 2.0, 0.5), Vec3::X, 10.0).is_none());
        assert!(b.ray(Vec3::new(0.0, 0.5, 0.5), Vec3::X, 1.0).is_none(), "túl rövid");
        let inside = b.ray(Vec3::new(2.5, 0.5, 0.5), Vec3::X, 10.0).unwrap();
        assert_eq!(inside.0, 0.0);
    }

    #[test]
    fn feet_round_trip() {
        let bb = Aabb::from_feet(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.6, 1.8, 0.6));
        assert!((bb.feet() - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-6);
        assert!((bb.size() - Vec3::new(0.6, 1.8, 0.6)).length() < 1e-6);
    }
}
