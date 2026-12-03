//! Vektoros alakzatok: zárt kontúrok köbös Bézier-szakaszokból, és hogy melyik csatornába írnak.
//! A koordináták texelben vannak (a 64-es textúrán 0..64), az y lefelé nő, mint a képen.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

/// Egy csomópont. A két fogantyú a ponthoz képest relatív; ha mindkettő nulla, sarokpont.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub pos: Pos2,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cin: Vec2,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cout: Vec2,
}

fn is_zero(v: &Vec2) -> bool {
    *v == Vec2::ZERO
}

impl Node {
    pub fn corner(pos: Pos2) -> Self {
        Self { pos, cin: Vec2::ZERO, cout: Vec2::ZERO }
    }

    pub fn is_corner(&self) -> bool {
        self.cin == Vec2::ZERO && self.cout == Vec2::ZERO
    }
}

/// Zárt kontúr; az utolsó pont az elsőhöz csatlakozik.
pub type Contour = Vec<Node>;

/// Hogyan írja az alakzat a normál csatornát.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum NormalMode {
    /// Nem írja: ott az alatta lévő alakzat normálja marad (alapból lapos). A mélység éleit a
    /// játék POM-ja rajzolja valódi falként, ezért a felszín nem dől meg tőlük.
    Auto,
    /// Egyenesen kifelé néz (felülírja az alatta lévő dőlést).
    Flat,
    /// Ferde sík. `direction`: a lejtő iránya fokban (0 = jobbra, 90 = lefelé), `slope`: dőlés fokban.
    Tilt { direction: f32, slope: f32 },
    /// Domború: a közepétől kifelé dől, a szélén `strength`-szel.
    Dome { strength: f32 },
}

impl NormalMode {
    pub const NAMES: [&str; 4] = ["Nem írja", "Lapos", "Dőlt", "Domború"];

    pub fn index(&self) -> usize {
        match self {
            Self::Auto => 0,
            Self::Flat => 1,
            Self::Tilt { .. } => 2,
            Self::Dome { .. } => 3,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Flat,
            2 => Self::Tilt { direction: 90.0, slope: 30.0 },
            3 => Self::Dome { strength: 1.0 },
            _ => Self::Auto,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub name: String,
    #[serde(default = "yes")]
    pub visible: bool,
    /// Páros-páratlan szabállyal töltve: a belső kontúr lyukat vág.
    pub contours: Vec<Contour>,
    /// Szín (sRGB, nem előszorzott RGBA). `None`: nem fest színt.
    pub color: Option<[u8; 4]>,
    /// Mélységi szint (0 = felszín, 5 = legmélyebb). `None`: nem írja a mélységet.
    pub depth: Option<u8>,
    pub normal: NormalMode,
    /// Világítás 0..=100 %: ott a saját színe látszik, fénytől és árnyéktól függetlenül. `None`: nem írja.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive: Option<u8>,
    /// Zárolt: a vásznon nem jelölhető ki és nem mozdul (pl. a háttér); a rétegpanelből igen.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn yes() -> bool {
    true
}

/// A kör Bézier-közelítésének fogantyúhossza a sugárhoz képest.
const KAPPA: f32 = 0.552_284_8;

/// Bézier-szakaszonként ennyi egyenes a kitöltéshez és a rajzoláshoz.
const CURVE_STEPS: usize = 16;

impl Shape {
    pub fn new(name: impl Into<String>, contour: Contour) -> Self {
        Self {
            name: name.into(),
            visible: true,
            contours: vec![contour],
            color: Some([128, 128, 128, 255]),
            depth: None,
            normal: NormalMode::Auto,
            emissive: None,
            locked: false,
        }
    }

    pub fn rect(name: impl Into<String>, rect: Rect) -> Self {
        let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
        Self::new(name, corners.map(Node::corner).to_vec())
    }

    pub fn ellipse(name: impl Into<String>, rect: Rect) -> Self {
        let (c, r) = (rect.center(), rect.size() / 2.0);
        let (kx, ky) = (vec2(r.x * KAPPA, 0.0), vec2(0.0, r.y * KAPPA));
        let nodes = vec![
            Node { pos: pos2(c.x, c.y - r.y), cin: -kx, cout: kx },
            Node { pos: pos2(c.x + r.x, c.y), cin: -ky, cout: ky },
            Node { pos: pos2(c.x, c.y + r.y), cin: kx, cout: -kx },
            Node { pos: pos2(c.x - r.x, c.y), cin: ky, cout: -ky },
        ];
        Self::new(name, nodes)
    }

    /// A kontúrok egyenes szakaszokra bontva (zárt sokszögek, az utolsó pont nem ismétlődik).
    pub fn flatten(&self) -> Vec<Vec<Pos2>> {
        self.contours.iter().filter(|c| c.len() >= 2).map(|c| flatten_contour(c)).collect()
    }

    pub fn bounds(&self) -> Rect {
        let mut rect = Rect::NOTHING;
        for polygon in self.flatten() {
            for p in polygon {
                rect.extend_with(p);
            }
        }
        rect
    }

    /// Benne van-e a pont (páros-páratlan szabály).
    pub fn contains(&self, p: Pos2) -> bool {
        self.flatten().iter().map(|poly| crossings(poly, p)).sum::<usize>() % 2 == 1
    }

    /// Minden pont eltolása.
    pub fn translate(&mut self, d: Vec2) {
        for node in self.contours.iter_mut().flatten() {
            node.pos += d;
        }
    }

    /// Forgatás az `origin` körül `degrees` fokkal (a kép koordinátáiban: y lefelé, így pozitív = az óramutató
    /// járásával megegyező). A fogantyúk is forognak.
    pub fn rotate(&mut self, origin: Pos2, degrees: f32) {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let turn = |v: Vec2| vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos);
        for node in self.contours.iter_mut().flatten() {
            node.pos = origin + turn(node.pos - origin);
            node.cin = turn(node.cin);
            node.cout = turn(node.cout);
        }
    }

    /// Nyújtás az `origin` körül tengelyenként `factor`-ral (negatív: tükrözés).
    pub fn scale(&mut self, origin: Pos2, factor: Vec2) {
        for node in self.contours.iter_mut().flatten() {
            node.pos = origin + (node.pos - origin) * factor;
            node.cin = node.cin * factor;
            node.cout = node.cout * factor;
        }
    }
}

/// Az `i`. szakasz (az `i`. ponttól a következőig) kettévágása `t`-nél, az alak megtartásával
/// (de Casteljau). Az új pont az `i + 1`. helyre kerül; visszaadja az indexét.
pub fn split_segment(contour: &mut Contour, i: usize, t: f32) -> usize {
    let j = (i + 1) % contour.len();
    let (a, b) = (contour[i], contour[j]);
    let at = i + 1;
    if a.cout == Vec2::ZERO && b.cin == Vec2::ZERO {
        contour.insert(at, Node::corner(a.pos.lerp(b.pos, t)));
        return at;
    }
    let (p0, p1, p2, p3) = (a.pos, a.pos + a.cout, b.pos + b.cin, b.pos);
    let (p01, p12, p23) = (p0.lerp(p1, t), p1.lerp(p2, t), p2.lerp(p3, t));
    let (p012, p123) = (p01.lerp(p12, t), p12.lerp(p23, t));
    let mid = p012.lerp(p123, t);
    contour[i].cout = p01 - p0;
    contour[j].cin = p23 - p3;
    contour.insert(at, Node { pos: mid, cin: p012 - mid, cout: p123 - mid });
    at
}

/// Sarokpontból sima pont (a szomszédok irányába álló fogantyúkkal), simából sarok.
pub fn toggle_smooth(contour: &mut Contour, i: usize) {
    let n = contour.len();
    let node = &contour[i];
    if !node.is_corner() {
        contour[i].cin = Vec2::ZERO;
        contour[i].cout = Vec2::ZERO;
        return;
    }
    let (prev, next) = (contour[(i + n - 1) % n].pos, contour[(i + 1) % n].pos);
    let dir = (next - prev) / 6.0;
    contour[i].cin = -dir;
    contour[i].cout = dir;
}

/// Sima-e a pont: mindkét fogantyúja van, és egy egyenesbe, ellentétes irányba néznek.
pub fn is_smooth(node: &Node) -> bool {
    let (a, b) = (node.cin, node.cout);
    a != Vec2::ZERO && b != Vec2::ZERO && a.normalized().dot(b.normalized()) < -0.995
}

/// A szemközti fogantyú az új irányba, a saját hosszát megtartva.
pub fn mirror(moved: Vec2, other: Vec2) -> Vec2 {
    if other == Vec2::ZERO || moved == Vec2::ZERO { other } else { -moved.normalized() * other.length() }
}

/// A szakasz hajlítása: az `i`. szakasz `t`-beli pontja `delta`-val arrébb kerül, a két végpont
/// helyben marad (csak a fogantyúk változnak). Az egyenes szakaszból így lesz görbe. A sima
/// végpontok simák maradnak (a túloldali fogantyú követi az irányt). `original`-ból számol, hogy
/// a húzás ne halmozza a hibát.
pub fn bend(original: &Contour, i: usize, t: f32, delta: Vec2) -> Contour {
    let mut out = original.clone();
    let j = (i + 1) % out.len();
    let t = t.clamp(0.05, 0.95);
    // Az Inkscape súlyozása: a fogott ponthoz közelebbi fogantyú mozog jobban.
    let w = if t <= 1.0 / 6.0 {
        0.0
    } else if t <= 0.5 {
        ((6.0 * t - 1.0) / 2.0).powi(3) / 2.0
    } else if t <= 5.0 / 6.0 {
        (1.0 - ((6.0 * (1.0 - t) - 1.0) / 2.0).powi(3)) / 2.0 + 0.5
    } else {
        1.0
    };
    let u = 1.0 - t;
    let off_a = delta * ((1.0 - w) / (3.0 * t * u * u));
    let off_b = delta * (w / (3.0 * t * t * u));
    let (a, b) = (original[i], original[j]);
    out[i].cout = a.cout + off_a;
    out[j].cin = b.cin + off_b;
    if is_smooth(&a) {
        out[i].cin = mirror(out[i].cout, a.cin);
    }
    if is_smooth(&b) {
        out[j].cout = mirror(out[j].cin, b.cout);
    }
    out
}

/// Egy kontúr pontjai: szakaszonként `CURVE_STEPS` pont, ha görbe, különben csak a kezdőpont.
pub fn flatten_contour(contour: &[Node]) -> Vec<Pos2> {
    let mut out = Vec::new();
    for (i, a) in contour.iter().enumerate() {
        let b = &contour[(i + 1) % contour.len()];
        out.push(a.pos);
        if a.cout != Vec2::ZERO || b.cin != Vec2::ZERO {
            let (p1, p2) = (a.pos + a.cout, b.pos + b.cin);
            for s in 1..CURVE_STEPS {
                out.push(cubic(a.pos, p1, p2, b.pos, s as f32 / CURVE_STEPS as f32));
            }
        }
    }
    out
}

pub fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let v = p0.to_vec2() * (u * u * u)
        + p1.to_vec2() * (3.0 * u * u * t)
        + p2.to_vec2() * (3.0 * u * t * t)
        + p3.to_vec2() * (t * t * t);
    v.to_pos2()
}

/// Hányszor metszi a pontból jobbra induló sugár a sokszöget.
fn crossings(poly: &[Pos2], p: Pos2) -> usize {
    let mut count = 0;
    for (i, a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if x > p.x {
                count += 1;
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_and_bounds() {
        let s = Shape::rect("r", Rect::from_min_max(pos2(2.0, 2.0), pos2(10.0, 6.0)));
        assert!(s.contains(pos2(5.0, 5.0)));
        assert!(!s.contains(pos2(11.0, 5.0)));
        assert_eq!(s.bounds(), Rect::from_min_max(pos2(2.0, 2.0), pos2(10.0, 6.0)));
    }

    #[test]
    fn ellipse_is_round_and_hole_cuts() {
        let mut s = Shape::ellipse("e", Rect::from_center_size(pos2(32.0, 32.0), vec2(40.0, 40.0)));
        let b = s.bounds();
        assert!((b.width() - 40.0).abs() < 0.1 && (b.height() - 40.0).abs() < 0.1, "{b:?}");
        assert!(!s.contains(pos2(32.0 + 19.0, 32.0 + 19.0)), "a sarok kívül van");
        assert!(s.contains(pos2(32.0, 32.0)));
        let hole = Shape::rect("h", Rect::from_center_size(pos2(32.0, 32.0), vec2(4.0, 4.0)));
        s.contours.push(hole.contours[0].clone());
        assert!(!s.contains(pos2(32.0, 32.0)));
        assert!(s.contains(pos2(32.0, 20.0)));
    }

    #[test]
    fn split_keeps_the_curve() {
        let mut s = Shape::ellipse("e", Rect::from_min_max(pos2(0.0, 0.0), pos2(20.0, 20.0)));
        let before = cubic(
            s.contours[0][0].pos,
            s.contours[0][0].pos + s.contours[0][0].cout,
            s.contours[0][1].pos + s.contours[0][1].cin,
            s.contours[0][1].pos,
            0.5,
        );
        let at = split_segment(&mut s.contours[0], 0, 0.5);
        assert_eq!(at, 1);
        assert_eq!(s.contours[0].len(), 5);
        assert!((s.contours[0][1].pos - before).length() < 1e-4);
        toggle_smooth(&mut s.contours[0], 1);
        assert!(s.contours[0][1].is_corner());
        toggle_smooth(&mut s.contours[0], 1);
        assert!(!s.contours[0][1].is_corner());
    }

    #[test]
    fn bend_moves_the_grabbed_point() {
        let s = Shape::rect("r", Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0)));
        let c = &s.contours[0];
        for t in [0.1, 0.3, 0.5, 0.8] {
            let d = vec2(1.5, 3.0);
            let bent = bend(c, 0, t, d);
            let (a, b) = (bent[0], bent[1]);
            let before = cubic(c[0].pos, c[0].pos, c[1].pos, c[1].pos, t);
            let after = cubic(a.pos, a.pos + a.cout, b.pos + b.cin, b.pos, t);
            assert!((after - (before + d)).length() < 1e-3, "t={t}: {after:?}");
            assert_eq!((a.pos, b.pos), (c[0].pos, c[1].pos), "a végpontok helyben maradnak");
        }
        // A sima pont sima marad.
        let e = Shape::ellipse("e", Rect::from_min_max(pos2(0.0, 0.0), pos2(20.0, 20.0)));
        let bent = bend(&e.contours[0], 0, 0.5, vec2(2.0, -1.0));
        assert!(is_smooth(&bent[0]) && is_smooth(&bent[1]));
    }

    #[test]
    fn scale_and_translate() {
        let mut s = Shape::rect("r", Rect::from_min_max(pos2(0.0, 0.0), pos2(4.0, 4.0)));
        s.scale(pos2(0.0, 0.0), vec2(2.0, 0.5));
        s.translate(vec2(1.0, 1.0));
        assert_eq!(s.bounds(), Rect::from_min_max(pos2(1.0, 1.0), pos2(9.0, 3.0)));
    }
}
