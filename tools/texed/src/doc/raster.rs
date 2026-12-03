//! Raszterizálás élsimítás nélkül: egy texel akkor tartozik az alakzathoz, ha a közepe benne van.
//! Ettől lesz tiszta, pixeles a kép. Az eredmény három térkép: szín, mélységi szint, normál.

use super::Texture;
use super::shape::{NormalMode, Shape};
use egui::{Pos2, pos2};

/// A raszterizált textúra. Minden tömb sor-folytonos, a bal felső saroktól.
#[derive(Clone, Debug, PartialEq)]
pub struct Maps {
    /// Méret pixelben.
    pub width: u32,
    pub height: u32,
    /// sRGB, nem előszorzott RGBA.
    pub color: Vec<[u8; 4]>,
    /// Mélységi szint, 0..=5.
    pub depth: Vec<u8>,
    /// Érintőtérben: x jobbra, y lefelé (mint a képen), z kifelé. Egységvektor.
    pub normal: Vec<[f32; 3]>,
    /// Világítás, 0..=255 (0: nem világít).
    pub emissive: Vec<u8>,
}

pub const FLAT: [f32; 3] = [0.0, 0.0, 1.0];
/// A mélység az anyag-atlasz B csatornájában: szint * 255 / 5.
pub const MAX_LEVELS: u8 = f::engine::Pom::MAX_LEVELS;

/// A textúra raszterizálása. `scale` > 1: nagyobb felbontás ugyanabból a vektorból (a
/// szerkesztő sima nézetéhez); a játék mindig `scale = 1`-et kap.
pub fn rasterize(tex: &Texture, scale: u32) -> Maps {
    let (width, height) = (tex.width() * scale, tex.height() * scale);
    let n = (width * height) as usize;
    let mut color = vec![[0u8; 4]; n];
    let mut depth = vec![0u8; n];
    // Alapból lapos: a mélység éleit a játék POM-ja rajzolja valódi falként.
    let mut normal = vec![FLAT; n];
    let mut emissive = vec![0u8; n];

    for shape in tex.shapes.iter().filter(|s| s.visible) {
        let bounds = shape.bounds();
        // A normál pixelenként csak a domború módban változik; a többinél egyszer számoljuk.
        let fixed_normal = match shape.normal {
            NormalMode::Dome { .. } => None,
            mode => Some(shape_normal(mode, Pos2::ZERO, bounds)),
        };
        spans(shape, width, height, scale as f32, |row, x0, x1| {
            let start = (row * width) as usize;
            for x in x0..x1 {
                let i = start + x as usize;
                if let Some(c) = shape.color {
                    color[i] = blend(color[i], c);
                }
                if let Some(d) = shape.depth {
                    depth[i] = d.min(MAX_LEVELS);
                }
                if let Some(e) = shape.emissive {
                    emissive[i] = (e.min(100) as u32 * 255 / 100) as u8;
                }
                let n = match fixed_normal {
                    Some(n) => n,
                    None => shape_normal(shape.normal, pos2(x as f32 + 0.5, row as f32 + 0.5) / scale as f32, bounds),
                };
                if let Some(n) = n {
                    normal[i] = n;
                }
            }
        });
    }
    Maps { width, height, color, depth, normal, emissive }
}

/// Melyik pixel közepe van az alakzatban (páros-páratlan szabály, soronkénti metszéspontokkal):
/// soronként a belső szakaszok `(sor, első, utolsó után)` alakban. Csak az alakzat sorain megy végig,
/// és nem foglal a textúrával akkora maszkot (a 8x-os nézetben ez sokat számít).
fn spans(shape: &Shape, width: u32, height: u32, scale: f32, mut out: impl FnMut(u32, u32, u32)) {
    let polygons: Vec<Vec<Pos2>> =
        shape.flatten().into_iter().map(|poly| poly.into_iter().map(|p| (p.to_vec2() * scale).to_pos2()).collect()).collect();
    let (mut top, mut bottom) = (f32::INFINITY, f32::NEG_INFINITY);
    for p in polygons.iter().flatten() {
        top = top.min(p.y);
        bottom = bottom.max(p.y);
    }
    if !top.is_finite() {
        return;
    }
    let first_row = (top - 0.5).ceil().max(0.0) as u32;
    let last_row = ((bottom - 0.5).floor() as i64 + 1).clamp(0, height as i64) as u32;
    let mut xs = Vec::new();
    for row in first_row..last_row {
        let y = row as f32 + 0.5;
        xs.clear();
        for poly in &polygons {
            for (i, a) in poly.iter().enumerate() {
                let b = poly[(i + 1) % poly.len()];
                if (a.y > y) != (b.y > y) {
                    xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            // A pixel közepe (x + 0.5) a [bal, jobb) szakaszban.
            let first = (pair[0] - 0.5).ceil().max(0.0) as u32;
            let last = ((pair[1] - 0.5).ceil() as i64).clamp(0, width as i64) as u32;
            if first < last {
                out(row, first, last);
            }
        }
    }
}

/// Az alakzat saját normálja a `p` pontban (`None`: automatikus).
fn shape_normal(mode: NormalMode, p: Pos2, bounds: egui::Rect) -> Option<[f32; 3]> {
    match mode {
        NormalMode::Auto => None,
        NormalMode::Flat => Some(FLAT),
        NormalMode::Tilt { direction, slope } => {
            let (d, s) = (direction.to_radians(), slope.to_radians());
            Some([s.sin() * d.cos(), s.sin() * d.sin(), s.cos()])
        }
        NormalMode::Dome { strength } => {
            let half = (bounds.size() / 2.0).max(egui::Vec2::splat(0.5));
            let d = (p - bounds.center()) / half;
            Some(normalize([d.x * strength, d.y * strength, 1.0]))
        }
    }
}

pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / len, v[1] / len, v[2] / len]
}

/// `top` a `base` fölé (nem előszorzott alfa).
fn blend(base: [u8; 4], top: [u8; 4]) -> [u8; 4] {
    let ta = top[3] as f32 / 255.0;
    if ta >= 1.0 {
        return top;
    }
    let ba = base[3] as f32 / 255.0;
    let a = ta + ba * (1.0 - ta);
    if a <= 0.0 {
        return [0; 4];
    }
    let mix = |t: u8, b: u8| ((t as f32 * ta + b as f32 * ba * (1.0 - ta)) / a).round() as u8;
    [mix(top[0], base[0]), mix(top[1], base[1]), mix(top[2], base[2]), (a * 255.0).round() as u8]
}

impl Maps {
    /// A legmélyebb használt szint (0: nincs POM).
    pub fn levels(&self) -> u8 {
        self.depth.iter().copied().max().unwrap_or(0)
    }

    /// Van-e a normálnak a laptól eltérő része.
    pub fn has_normals(&self) -> bool {
        self.normal.iter().any(|n| n[2] < 0.999)
    }

    pub fn color_rgba(&self) -> Vec<u8> {
        self.color.iter().flatten().copied().collect()
    }

    /// Van-e világító része.
    pub fn has_emissive(&self) -> bool {
        self.emissive.iter().any(|&e| e > 0)
    }

    /// Az anyag-atlasz pixelei: R, G = normál x, y (0..1-re képezve), B = szint / 5, A = világítás.
    pub fn material_rgba(&self) -> Vec<u8> {
        let encode = |v: f32| ((v * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
        (0..self.normal.len())
            .flat_map(|i| {
                let (n, d) = (self.normal[i], self.depth[i] as u32);
                [encode(n[0]), encode(n[1]), (d * 255 / MAX_LEVELS as u32) as u8, self.emissive[i]]
            })
            .collect()
    }

    #[cfg(test)]
    pub fn index(&self, x: u32, y: u32) -> usize {
        (y.min(self.height - 1) * self.width + x.min(self.width - 1)) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;

    fn tex_with(shapes: Vec<Shape>) -> Texture {
        Texture { size: [8, 8], depth: 2.0, shapes, animation: None }
    }

    #[test]
    fn pixel_centers_decide_coverage() {
        // 2.4..5.6: a 2-es pixel közepe (2.5) benne, az 5-ösé (5.5) is, a 6-osé nem.
        let s = Shape::rect("r", Rect::from_min_max(pos2(2.4, 0.0), pos2(5.6, 1.0)));
        let maps = rasterize(&tex_with(vec![s]), 1);
        let row: Vec<bool> = (0..8).map(|x| maps.color[x][3] > 0).collect();
        assert_eq!(row, [false, false, true, true, true, true, false, false]);
        assert!(maps.color[8..].iter().all(|c| c[3] == 0), "csak az első sor");
    }

    #[test]
    fn later_shapes_paint_over_and_depth_keeps_surface_flat() {
        let mut bg = Shape::rect("bg", Rect::from_min_max(pos2(0.0, 0.0), pos2(8.0, 8.0)));
        bg.color = Some([255, 0, 0, 255]);
        bg.depth = Some(0);
        let mut pit = Shape::rect("pit", Rect::from_min_max(pos2(2.0, 2.0), pos2(6.0, 6.0)));
        pit.color = None;
        pit.depth = Some(3);
        pit.emissive = Some(100);
        let maps = rasterize(&tex_with(vec![bg, pit]), 1);
        assert_eq!(maps.levels(), 3);
        assert_eq!(maps.color[maps.index(3, 3)], [255, 0, 0, 255], "a `None` szín nem fest");
        assert_eq!(maps.depth[maps.index(3, 3)], 3);
        // A gödör széle nem dönti meg a felszínt: a falat a POM rajzolja.
        assert!(maps.normal.iter().all(|n| *n == FLAT));
        assert!(!maps.has_normals());
        assert!(maps.has_emissive());
        let mat = maps.material_rgba();
        assert_eq!(mat[maps.index(3, 3) * 4 + 2], 153, "3 / 5 * 255");
        assert_eq!((mat[maps.index(3, 3) * 4 + 3], mat[3]), (255, 0), "világítás csak a gödörben");
    }

    #[test]
    fn explicit_normals_and_scale() {
        let mut s = Shape::rect("t", Rect::from_min_max(pos2(0.0, 0.0), pos2(8.0, 8.0)));
        s.normal = NormalMode::Tilt { direction: 0.0, slope: 90.0 };
        let maps = rasterize(&tex_with(vec![s.clone()]), 2);
        assert_eq!((maps.width, maps.height), (16, 16));
        assert!((maps.normal[0][0] - 1.0).abs() < 1e-5);
        s.normal = NormalMode::Dome { strength: 1.0 };
        let maps = rasterize(&tex_with(vec![s]), 1);
        assert!(maps.normal[maps.index(0, 4)][0] < 0.0 && maps.normal[maps.index(7, 4)][0] > 0.0);
    }

    #[test]
    fn translucent_colors_blend() {
        assert_eq!(blend([0, 0, 0, 255], [255, 255, 255, 128]), [128, 128, 128, 255]);
        assert_eq!(blend([0; 4], [10, 20, 30, 0]), [0; 4]);
    }
}
