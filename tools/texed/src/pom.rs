//! Lépcsős POM, texelenkénti pontos sugárkövetéssel: a CPU-s referencia. A játék shadere
//! (`assets/engine/shaders/chunk.wgsl`: `trace_view`, `sun_blocked`) ugyanezt számolja; ha az
//! egyiket módosítod, a másikat is.
//!
//! A mélységmező texelenként egy egész szint, így a felszín vízszintes lapokból és függőleges
//! falakból áll. A sugár texelről texelre halad (DDA), és pontosan tudja, hogy egy texel alját
//! (`wall = 0`) vagy egy magasabb texel oldalfalát találta el. A fal a magasabb (perem-) texel
//! színét kapja, a normálja a fal iránya: így minden felület egyszínű, éles határral.
//!
//! Koordináták: `q` texelben (0..méret), a mélység szintben (0 = felszín).

use crate::doc::raster::Maps;

type V3 = [f32; 3];

const MAX_STEPS: usize = 64;
const EPS: f32 = 1e-4;
/// Laposan nézve ennél nem nagyobb az eltolás (a sugár ne nyúljon végtelenre).
const MIN_VIEW_Z: f32 = 0.2;

pub struct Tile<'a> {
    pub maps: &'a Maps,
    /// Egy szint mélysége texelben (a halványítással már megszorozva).
    pub depth_px: f32,
}

impl Tile<'_> {
    /// A texel szintje; a csempén kívül körbeér (a csempék ismétlődnek).
    pub fn level(&self, cell: [i32; 2]) -> f32 {
        self.maps.depth[self.index(cell)] as f32
    }

    /// A texel indexe a térképekben, körbeérve.
    pub fn index(&self, cell: [i32; 2]) -> usize {
        let (w, h) = (self.maps.width as i32, self.maps.height as i32);
        (cell[1].rem_euclid(h) * w + cell[0].rem_euclid(w)) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// A texel, amelynek a színe látszik (fal esetén a magasabb, perem-texel).
    pub cell: [i32; 2],
    /// A találat mélysége szintben.
    pub depth: f32,
    /// Fal esetén a fal kifelé mutató normálja érintőtérben (x, y), különben 0.
    pub wall: [f32; 2],
    /// A találat pontja texelben.
    pub point: [f32; 2],
}

impl Hit {
    pub fn is_wall(&self) -> bool {
        self.wall != [0.0, 0.0]
    }

    /// A fény számításának pontja: a találat pontosan (nem a texel közepe, így az árnyék széle a
    /// valódi geometriát követi), falnál egy hajszállal a fal előtt.
    pub fn light_point(&self) -> ([f32; 2], f32) {
        let q = [self.point[0] + self.wall[0] * 0.01, self.point[1] + self.wall[1] * 0.01];
        (q, self.depth)
    }
}

/// Mennyire látja az eget a találat pontja (1: teljesen, kisebb: zugban). Csak a szórt fényt
/// halványítja, a texel színét nem: a mélyebb rész és a falak töve sötétebb, a falak felé finoman
/// átmenettel, így a mélység akkor is olvasható, ha a perem és az alj ugyanolyan színű.
pub fn cavity(tile: &Tile, hit: &Hit) -> f32 {
    if hit.depth <= EPS {
        return 1.0;
    }
    let mut occlusion = 0.0f32;
    if hit.is_wall() {
        // A fal a magasabb texel oldala; a tövénél (a fal előtti, mélyebb texel szintjén) a legsötétebb.
        let front = [hit.cell[0] + hit.wall[0] as i32, hit.cell[1] + hit.wall[1] as i32];
        let (top, bottom) = (tile.level(hit.cell), tile.level(front));
        let t = ((hit.depth - top) / (bottom - top).max(EPS)).clamp(0.0, 1.0);
        occlusion = CAVITY_CORNER * t * t;
    } else {
        // Az alj: a szomszédos magasabb texelek falai felé sötétedik (a szomszéd texel határáig).
        let f = [hit.point[0] - hit.cell[0] as f32, hit.point[1] - hit.cell[1] as f32];
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
            let wall = (hit.depth - tile.level([hit.cell[0] + dx, hit.cell[1] + dy])) * tile.depth_px;
            if wall <= 0.0 {
                continue;
            }
            let gap = |d: i32, f: f32| match d {
                -1 => f,
                1 => 1.0 - f,
                _ => 0.0,
            };
            let dist = (gap(dx, f[0]).powi(2) + gap(dy, f[1]).powi(2)).sqrt().min(1.0);
            let weight = if dx != 0 && dy != 0 { 0.5 } else { 1.0 };
            occlusion += weight * CAVITY_CORNER * (wall * 0.5).min(1.0) * (1.0 - dist).powi(2);
        }
    }
    (1.0 - CAVITY_DEPTH * hit.depth) * (1.0 - occlusion.min(CAVITY_MAX))
}

/// A `cavity` erősségei: szintenkénti halványulás, a falak tövének sötétsége, a legnagyobb takarás.
const CAVITY_DEPTH: f32 = 0.07;
const CAVITY_CORNER: f32 = 0.45;
const CAVITY_MAX: f32 = 0.6;

/// A nézősugár követése a felszíntől lefelé. `q0`: belépési pont texelben, `view_t`: a szem
/// felé mutató egységvektor érintőtérben.
pub fn trace_view(tile: &Tile, q0: [f32; 2], view_t: V3) -> Hit {
    let z = view_t[2].max(MIN_VIEW_Z);
    let dq = [-view_t[0] / z * tile.depth_px, -view_t[1] / z * tile.depth_px];
    let mut cell = [q0[0].floor() as i32, q0[1].floor() as i32];
    let step = [dq[0].signum() as i32 * (dq[0] != 0.0) as i32, dq[1].signum() as i32 * (dq[1] != 0.0) as i32];
    let mut t_max = [0.0f32; 2];
    let mut t_delta = [f32::INFINITY; 2];
    for a in 0..2 {
        t_max[a] = match step[a] {
            1 => (cell[a] as f32 + 1.0 - q0[a]) / dq[a],
            -1 => (cell[a] as f32 - q0[a]) / dq[a],
            _ => f32::INFINITY,
        };
        if dq[a] != 0.0 {
            t_delta[a] = 1.0 / dq[a].abs();
        }
    }
    let at = |d: f32| [q0[0] + dq[0] * d, q0[1] + dq[1] * d];

    let (mut d_in, mut wall) = (0.0f32, [0.0f32; 2]);
    for _ in 0..MAX_STEPS {
        let level = tile.level(cell);
        if d_in >= level - EPS {
            // Már a texel alja alatt lépünk be: a texel oldalfala (az első texelnél a felszíne).
            return Hit { cell, depth: d_in.max(level), wall, point: at(d_in) };
        }
        let d_out = t_max[0].min(t_max[1]);
        if d_out >= level {
            return Hit { cell, depth: level, wall: [0.0; 2], point: at(level) };
        }
        let a = if t_max[0] < t_max[1] { 0 } else { 1 };
        cell[a] += step[a];
        d_in = t_max[a];
        t_max[a] += t_delta[a];
        wall = [0.0; 2];
        wall[a] = -step[a] as f32;
    }
    let level = tile.level(cell);
    Hit { cell, depth: level, wall: [0.0; 2], point: at(d_in) }
}

/// Takarja-e a csempe saját domborzata a napot a `q` pontból (`depth` mélységről). `sun_t`: a nap
/// felé mutató egységvektor érintőtérben.
pub fn sun_blocked(tile: &Tile, q: [f32; 2], depth: f32, sun_t: V3) -> bool {
    if depth <= EPS {
        return false;
    }
    if sun_t[2] <= 0.0 {
        return true;
    }
    // Felfelé haladva szintenként ennyit lép oldalra.
    let dq = [sun_t[0] / sun_t[2] * tile.depth_px, sun_t[1] / sun_t[2] * tile.depth_px];
    let mut cell = [q[0].floor() as i32, q[1].floor() as i32];
    let step = [dq[0].signum() as i32 * (dq[0] != 0.0) as i32, dq[1].signum() as i32 * (dq[1] != 0.0) as i32];
    let mut t_max = [f32::INFINITY; 2];
    let mut t_delta = [f32::INFINITY; 2];
    for a in 0..2 {
        if step[a] != 0 {
            let edge = if step[a] > 0 { cell[a] as f32 + 1.0 } else { cell[a] as f32 };
            t_max[a] = (edge - q[a]) / dq[a];
            t_delta[a] = 1.0 / dq[a].abs();
        }
    }
    for _ in 0..MAX_STEPS {
        let a = if t_max[0] < t_max[1] { 0 } else { 1 };
        let up = t_max[a];
        if up >= depth {
            return false;
        }
        cell[a] += step[a];
        t_max[a] += t_delta[a];
        // A sugár itt a legmélyebb ebben a texelben; ha a texel felszíne fölötte van, takar.
        if tile.level(cell) < depth - up - EPS {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Texture, raster::rasterize, shape::Shape};
    use egui::{Rect, pos2};

    /// 16x16, a közepén egy 8x8-as, 2 szint mély gödör.
    fn pit() -> Maps {
        let mut tex = Texture::with_background([16, 16], [200, 200, 200, 255]);
        let mut pit = Shape::rect("pit", Rect::from_min_max(pos2(4.0, 4.0), pos2(12.0, 12.0)));
        pit.depth = Some(2);
        tex.shapes.push(pit);
        rasterize(&tex, 1)
    }

    fn norm(v: V3) -> V3 {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        v.map(|x| x / l)
    }

    #[test]
    fn straight_view_hits_the_floor_below() {
        let maps = pit();
        let tile = Tile { maps: &maps, depth_px: 2.0 };
        let hit = trace_view(&tile, [8.5, 8.5], [0.0, 0.0, 1.0]);
        assert_eq!((hit.cell, hit.depth, hit.wall), ([8, 8], 2.0, [0.0, 0.0]));
        let rim = trace_view(&tile, [1.5, 8.5], [0.0, 0.0, 1.0]);
        assert_eq!((rim.cell, rim.depth), ([1, 8], 0.0));
    }

    #[test]
    fn oblique_view_hits_the_far_wall_with_its_rim_color() {
        let maps = pit();
        let tile = Tile { maps: &maps, depth_px: 2.0 };
        // A szem jobbra van (+u), a sugár balra halad: a gödör bal falát (x = 4) éri el.
        let v = norm([0.9, 0.0, 0.3]);
        let hit = trace_view(&tile, [5.5, 8.5], v);
        assert!(hit.is_wall(), "{hit:?}");
        assert_eq!(hit.cell, [3, 8], "a perem texele");
        assert_eq!(hit.wall, [1.0, 0.0], "a fal a gödör felé (+u) néz");
        assert!((hit.point[0] - 4.0).abs() < 1e-4);
        assert!(hit.depth > 0.0 && hit.depth < 2.0);
    }

    #[test]
    fn self_shadow_inside_the_pit() {
        let maps = pit();
        let tile = Tile { maps: &maps, depth_px: 2.0 };
        // 45°-os nap balról (−u): a 4 texel mély gödörben 4 texelnyi árnyék a bal falnál.
        let sun = norm([-1.0, 0.0, 1.0]);
        assert!(sun_blocked(&tile, [7.5, 8.5], 2.0, sun));
        assert!(!sun_blocked(&tile, [8.5, 8.5], 2.0, sun));
        assert!(sun_blocked(&tile, [4.5, 8.5], 2.0, sun));
        assert!(!sun_blocked(&tile, [11.5, 8.5], 2.0, sun));
        assert!(!sun_blocked(&tile, [1.5, 8.5], 0.0, sun), "a felszínt semmi nem takarja");
        assert!(!sun_blocked(&tile, [6.5, 8.5], 2.0, [0.0, 0.0, 1.0]), "delelő nap");
    }

    #[test]
    fn light_point_is_exact() {
        let maps = pit();
        let tile = Tile { maps: &maps, depth_px: 2.0 };
        let hit = trace_view(&tile, [8.3, 8.7], [0.0, 0.0, 1.0]);
        assert_eq!(hit.light_point(), ([8.3, 8.7], 2.0));
        let wall = trace_view(&tile, [5.5, 8.2], norm([0.9, 0.0, 0.3]));
        let (q, d) = wall.light_point();
        assert!((q[0] - 4.01).abs() < 1e-4 && (q[1] - 8.2).abs() < 1e-4, "{q:?}");
        assert_eq!(d, wall.depth);
    }

    #[test]
    fn cavity_darkens_toward_walls_and_depth_only() {
        let maps = pit();
        let tile = Tile { maps: &maps, depth_px: 2.0 };
        let straight = [0.0, 0.0, 1.0];
        let rim = trace_view(&tile, [1.5, 8.5], straight);
        assert_eq!(cavity(&tile, &rim), 1.0, "a felszín nyitott");
        let middle = cavity(&tile, &trace_view(&tile, [8.5, 8.5], straight));
        let near_wall = cavity(&tile, &trace_view(&tile, [4.1, 8.5], straight));
        let corner = cavity(&tile, &trace_view(&tile, [4.1, 4.1], straight));
        assert!(middle < 1.0 && near_wall < middle && corner < near_wall, "{middle} {near_wall} {corner}");
        // A fal melletti texel túlsó szélén már nincs falárnyék: folytonos a következő texellel.
        let edge = cavity(&tile, &trace_view(&tile, [4.999, 8.5], straight));
        assert!((edge - middle).abs() < 1e-3);
        // A fal a tövénél sötétebb, mint a tetején.
        let v = norm([0.9, 0.0, 0.3]);
        let high = trace_view(&tile, [4.6, 8.5], v);
        let low = trace_view(&tile, [7.5, 8.5], v);
        assert!(high.is_wall() && low.is_wall() && high.depth < low.depth);
        assert!(cavity(&tile, &low) < cavity(&tile, &high));
    }
}
