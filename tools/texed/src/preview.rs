//! CPU-s előnézet: egy kocka sugárkövetéssel, ugyanazzal a lépcsős POM-mal (`pom`) és fénnyel, mint a
//! játék shadere (`assets/engine/shaders/chunk.wgsl`). Ha az egyiket módosítod, a másikat is.

use crate::doc::raster::{MAX_LEVELS, Maps};
use crate::pom;
use f::engine::CORNERS;

type V3 = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Kamera a kocka körül (radián).
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    /// A nap iránya (fok).
    pub sun_azimuth: f32,
    pub sun_elevation: f32,
    pub pom: bool,
    pub normals: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { yaw: 0.7, pitch: 0.45, distance: 2.6, sun_azimuth: 35.0, sun_elevation: 50.0, pom: true, normals: true }
    }
}

/// Egy oldal a rajzoláshoz: a térképek és egy szint mélysége texelben.
pub struct Face<'a> {
    pub maps: &'a Maps,
    pub level_depth: f32,
}

/// RGBA kép, `size` x `size`. `faces`: `Side` sorrendben (t b n s e w).
pub fn render(faces: &[Face; 6], s: &Settings, size: u32) -> Vec<u8> {
    let center = [0.5, 0.5, 0.5];
    let dir = [s.yaw.cos() * s.pitch.cos(), s.pitch.sin(), s.yaw.sin() * s.pitch.cos()];
    let eye = add(center, scale(dir, s.distance));
    let forward = scale(dir, -1.0);
    let right = normalize(cross(forward, [0.0, 1.0, 0.0]));
    let up = cross(right, forward);
    let (az, el) = (s.sun_azimuth.to_radians(), s.sun_elevation.to_radians());
    let sun = [az.cos() * el.cos(), el.sin(), az.sin() * el.cos()];
    let half = (20f32).to_radians().tan();

    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let px = ((x as f32 + 0.5) / size as f32 * 2.0 - 1.0) * half;
            let py = (1.0 - (y as f32 + 0.5) / size as f32 * 2.0) * half;
            let ray = normalize(add(forward, add(scale(right, px), scale(up, py))));
            let color = match hit_cube(eye, ray) {
                Some((side, point)) => shade(&faces[side], side, point, eye, sun, s),
                None => {
                    let t = y as f32 / size as f32;
                    [0.55 + 0.15 * t, 0.62 + 0.1 * t, 0.7, 1.0]
                }
            };
            out.extend(color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    out
}

fn shade(face: &Face, side: usize, point: V3, eye: V3, sun: V3, s: &Settings) -> [f32; 4] {
    let [t, b, n] = tangent_frame(side);
    let c0 = CORNERS[side][0].map(|v| v as f32);
    let rel = sub(point, c0);
    let maps = face.maps;
    let size = maps.width as f32;
    let q0 = [dot(rel, t) * size, (1.0 + dot(rel, b)) * size];
    let to_eye = normalize(sub(eye, point));
    let view_t = [dot(to_eye, t), dot(to_eye, b), dot(to_eye, n)];
    let sun_t = [dot(sun, t), dot(sun, b), dot(sun, n)];

    let tile = pom::Tile { maps, depth_px: face.level_depth };
    let hit = if s.pom && maps.levels() > 0 {
        pom::trace_view(&tile, q0, view_t)
    } else {
        pom::Hit { cell: [q0[0].floor() as i32, q0[1].floor() as i32], depth: 0.0, wall: [0.0; 2], point: q0 }
    };
    let i = tile.index(hit.cell);

    let tn = if hit.is_wall() {
        [hit.wall[0], hit.wall[1], 0.0]
    } else if s.normals {
        maps.normal[i]
    } else {
        [0.0, 0.0, 1.0]
    };
    let normal = normalize(add(add(scale(t, tn[0]), scale(b, tn[1])), scale(n, tn[2])));
    let (q, depth) = hit.light_point();
    let lit = s.pom && !pom::sun_blocked(&tile, q, depth, sun_t);
    let direct = if lit || !s.pom { dot(normal, sun).max(0.0) } else { 0.0 };
    let open = if s.pom { pom::cavity(&tile, &hit) } else { 1.0 };
    let light = AMBIENT * open + SUN * direct;
    let light = light + (1.0 - light).max(0.0) * maps.emissive[i] as f32 / 255.0;
    let [r, g, bl, _] = maps.color[i].map(|c| srgb_to_linear(c as f32 / 255.0));
    let rgb = [r, g, bl].map(|c| linear_to_srgb(c * light));
    [rgb[0], rgb[1], rgb[2], 1.0]
}

/// Szórt fény és a nap ereje; a játék demójában a `main.rs` adja ugyanezt.
const AMBIENT: f32 = 0.4;
const SUN: f32 = 0.85;

/// Érintő (+u), +v (lefelé a képen), normál; ugyanaz, mint a shaderben.
fn tangent_frame(side: usize) -> [V3; 3] {
    const T: [V3; 6] = [[1., 0., 0.], [1., 0., 0.], [-1., 0., 0.], [1., 0., 0.], [0., 0., -1.], [0., 0., 1.]];
    const B: [V3; 6] = [[0., 0., 1.], [0., 0., -1.], [0., -1., 0.], [0., -1., 0.], [0., -1., 0.], [0., -1., 0.]];
    const N: [V3; 6] = [[0., 1., 0.], [0., -1., 0.], [0., 0., -1.], [0., 0., 1.], [1., 0., 0.], [-1., 0., 0.]];
    [T[side], B[side], N[side]]
}

/// A sugár belépési pontja az egységkockába és a belépés oldala (`Side` sorszám).
fn hit_cube(origin: V3, dir: V3) -> Option<(usize, V3)> {
    let (mut t_near, mut t_far, mut side) = (f32::NEG_INFINITY, f32::INFINITY, 0);
    // Tengelyenként: a pozitív oldal, a negatív oldal sorszáma.
    let sides = [(4, 5), (0, 1), (3, 2)];
    for axis in 0..3 {
        if dir[axis].abs() < 1e-8 {
            if origin[axis] < 0.0 || origin[axis] > 1.0 {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((0.0 - origin[axis]) / dir[axis], (1.0 - origin[axis]) / dir[axis]);
        let (enter, leave) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
        if enter > t_near {
            t_near = enter;
            side = if dir[axis] < 0.0 { sides[axis].0 } else { sides[axis].1 };
        }
        t_far = t_far.min(leave);
    }
    (t_near <= t_far && t_near > 0.0).then(|| (side, add(origin, scale(dir, t_near))))
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, s: f32) -> V3 {
    a.map(|v| v * s)
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn normalize(a: V3) -> V3 {
    scale(a, 1.0 / dot(a, a).sqrt().max(1e-8))
}

const _: () = assert!(MAX_LEVELS == 5);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_hits_the_facing_side() {
        let (side, p) = hit_cube([0.5, 3.0, 0.5], [0.0, -1.0, 0.0]).unwrap();
        assert_eq!(side, 0);
        assert!((p[1] - 1.0).abs() < 1e-6);
        assert_eq!(hit_cube([3.0, 0.5, 0.5], [-1.0, 0.0, 0.0]).unwrap().0, 4);
        assert_eq!(hit_cube([0.5, 0.5, -3.0], [0.0, 0.0, 1.0]).unwrap().0, 2);
        assert!(hit_cube([3.0, 3.0, 3.0], [1.0, 0.0, 0.0]).is_none());
    }
}
