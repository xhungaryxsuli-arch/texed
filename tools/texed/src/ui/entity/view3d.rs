//! A 3D nézet kamerája: keringés egy pont körül, vetítés a képernyőre (tűlyuk-kamera).

use bevy_math::{Vec2, Vec3};
use egui::{Pos2, Rect, pos2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    /// A nézett pont modell-egységben.
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self { target: Vec3::new(0.0, 8.0, 0.0), yaw: 0.9, pitch: 0.4, distance: 56.0 }
    }
}

const FOV: f32 = 0.75;
const NEAR: f32 = 0.5;

/// Egy képkocka kamerája a nézet téglalapjával.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub rect: Rect,
    focal: f32,
}

impl Orbit {
    pub fn camera(&self, rect: Rect) -> Camera {
        let dir = Vec3::new(self.yaw.cos() * self.pitch.cos(), self.pitch.sin(), self.yaw.sin() * self.pitch.cos());
        let eye = self.target + dir * self.distance;
        let forward = -dir;
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(forward);
        Camera { eye, forward, right, up, rect, focal: rect.height() * 0.5 / (FOV * 0.5).tan() }
    }

    pub fn orbit(&mut self, delta: egui::Vec2) {
        self.yaw += delta.x * 0.01;
        self.pitch = (self.pitch + delta.y * 0.01).clamp(-1.5, 1.5);
    }

    /// Eltolás a képernyő síkjában (pixelben).
    pub fn pan(&mut self, cam: &Camera, delta: egui::Vec2) {
        let k = self.distance / cam.focal;
        self.target += (-cam.right * delta.x + cam.up * delta.y) * k;
    }

    pub fn zoom(&mut self, scroll: f32) {
        self.distance = (self.distance * (-scroll * 0.0015).exp()).clamp(4.0, 400.0);
    }
}

impl Camera {
    /// Képernyőpont és mélység (a kamera előtt), vagy `None`, ha a közeli sík mögött van.
    pub fn project(&self, p: Vec3) -> Option<(Pos2, f32)> {
        let v = p - self.eye;
        let z = v.dot(self.forward);
        if z < NEAR {
            return None;
        }
        let s = self.focal / z;
        let c = self.rect.center();
        Some((pos2(c.x + v.dot(self.right) * s, c.y - v.dot(self.up) * s), z))
    }

    /// Egy modelltérbeli irány képernyőn (pixel / egység) a `p` pontban.
    pub fn screen_dir(&self, p: Vec3, dir: Vec3) -> Option<Vec2> {
        let (a, _) = self.project(p)?;
        let (b, _) = self.project(p + dir)?;
        Some(Vec2::new(b.x - a.x, b.y - a.y))
    }
}

/// Benne van-e a pont a (konvex vagy konkáv) sokszögben.
pub fn inside(poly: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

pub fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_projects_to_the_center() {
        let orbit = Orbit::default();
        let cam = orbit.camera(Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 100.0)));
        let (p, depth) = cam.project(orbit.target).unwrap();
        assert!((p - pos2(100.0, 50.0)).length() < 1e-3 && (depth - orbit.distance).abs() < 1e-3);
        let (above, _) = cam.project(orbit.target + Vec3::Y).unwrap();
        assert!(above.y < 50.0, "a +Y felfelé látszik");
        assert!(cam.project(cam.eye - cam.forward).is_none());
        assert!(inside(&[pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0)], pos2(5.0, 5.0)));
    }
}
