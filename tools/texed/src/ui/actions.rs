//! Műveletek a kijelölt alakzatokon (egy vagy több): törlés, másolat, mozgatás, rétegsorrend,
//! tükrözés, forgatás, szín. A billentyűk, a vászon jobb-klikkes menüje és a rétegpanel is ezeket hívja.

use super::App;
use crate::doc::shape::Shape;
use egui::{Pos2, Rect, Vec2};

/// Rétegsorrend-változtatás.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Eggyel feljebb.
    Up,
    /// Eggyel lejjebb.
    Down,
    /// Legfelülre.
    Top,
    /// Legalulra.
    Bottom,
}

/// Pontos (lebegőpontos hiba nélküli) síkbeli átalakítás a kijelölés közepe körül.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Vízszintes tükrözés (bal ↔ jobb).
    FlipH,
    /// Függőleges tükrözés (fent ↔ lent).
    FlipV,
    /// Forgatás az óramutató járásával, 90°-onként (1, 2, 3).
    Rotate(u8),
}

impl Turn {
    pub const ALL: [Turn; 5] = [Turn::Rotate(1), Turn::Rotate(2), Turn::Rotate(3), Turn::FlipH, Turn::FlipV];

    pub fn name(self) -> &'static str {
        match self {
            Turn::FlipH => "⬌ Tükrözés vízszintesen",
            Turn::FlipV => "⬍ Tükrözés függőlegesen",
            Turn::Rotate(1) => "⟳ Forgatás 90°",
            Turn::Rotate(2) => "🔄 Forgatás 180°",
            _ => "⟲ Forgatás 270° (90° balra)",
        }
    }

    /// A 2×2-es mátrix (sorfolytonos): `x' = m[0] x + m[1] y`, `y' = m[2] x + m[3] y`. Az y lefelé nő,
    /// így a 90° az óramutató járásával megegyező.
    fn matrix(self) -> [f32; 4] {
        match self {
            Turn::FlipH => [-1.0, 0.0, 0.0, 1.0],
            Turn::FlipV => [1.0, 0.0, 0.0, -1.0],
            Turn::Rotate(k) => match k % 4 {
                1 => [0.0, -1.0, 1.0, 0.0],
                2 => [-1.0, 0.0, 0.0, -1.0],
                3 => [0.0, 1.0, -1.0, 0.0],
                _ => [1.0, 0.0, 0.0, 1.0],
            },
        }
    }

    /// Alakzatok átalakítása a közös befoglaló téglalapjuk közepe körül. A forgatás után a bal felső
    /// sarok a `snap` rácsra kerül (a páratlan oldalhosszú alakzat se csússzon fél texelre).
    pub fn apply(self, shapes: &mut [Shape], snap: f32) {
        let bounds = group_bounds(shapes.iter());
        if !bounds.is_finite() {
            return;
        }
        let (c, m) = (bounds.center(), self.matrix());
        let map = |v: Vec2| Vec2::new(m[0] * v.x + m[1] * v.y, m[2] * v.x + m[3] * v.y);
        for node in shapes.iter_mut().flat_map(|s| s.contours.iter_mut().flatten()) {
            node.pos = c + map(node.pos - c);
            node.cin = map(node.cin);
            node.cout = map(node.cout);
        }
        if let Turn::FlipH | Turn::FlipV = self {
            // A tükrözés megfordítja a kontúrok körüljárását; a kitöltés (páros-páratlan) nem függ tőle.
            return;
        }
        let min = group_bounds(shapes.iter()).min;
        if snap > 0.0 {
            let d = (min.to_vec2() / snap).round() * snap - min.to_vec2();
            for s in shapes.iter_mut() {
                s.translate(d);
            }
        }
    }
}

/// Alakzatok közös befoglaló téglalapja (`Rect::NOTHING`, ha nincs egy sem).
pub fn group_bounds<'a>(shapes: impl Iterator<Item = &'a Shape>) -> Rect {
    shapes.fold(Rect::NOTHING, |r, s| r.union(s.bounds()))
}

impl App {
    /// A kijelölt alakzatok közös befoglaló téglalapja.
    pub(super) fn selection_bounds(&self) -> Option<Rect> {
        let shapes = self.shapes()?;
        let r = group_bounds(self.selection.sorted().into_iter().filter_map(|i| shapes.get(i)));
        r.is_finite().then_some(r)
    }

    /// A kijelölt alakzatok másolata (alulról felfelé).
    pub(super) fn selected_shapes(&self) -> Vec<Shape> {
        let Some(shapes) = self.shapes() else { return Vec::new() };
        self.selection.sorted().into_iter().filter_map(|i| shapes.get(i).cloned()).collect()
    }

    pub(super) fn delete_selected(&mut self) {
        let sel = self.selection.sorted();
        if let Some(shapes) = self.shapes_mut() {
            for &i in sel.iter().rev() {
                if i < shapes.len() {
                    shapes.remove(i);
                }
            }
        }
        self.selection.clear();
        self.tools.reset();
    }

    /// Másolat a kijelöltekről, mindegyik az eredetije fölé, `offset`-tel arrébb; az új példányok lesznek kijelölve.
    pub(super) fn duplicate_selected(&mut self, offset: Vec2) {
        let sel = self.selection.sorted();
        let Some(shapes) = self.shapes_mut() else { return };
        let mut new = Vec::new();
        for (k, &i) in sel.iter().enumerate() {
            // Az előző beszúrások eltolják az indexeket.
            let at = i + k;
            let mut copy = shapes[at].clone();
            copy.name += " másolat";
            copy.translate(offset);
            shapes.insert(at + 1, copy);
            new.push(at + 1);
        }
        self.selection.set_many(new);
    }

    /// Új alakzatok beszúrása a kijelölés fölé (vagy legfelülre), és kijelölése.
    pub(super) fn insert_shapes(&mut self, list: Vec<Shape>) {
        let above = self.selection.sorted().last().map(|&i| i + 1);
        let Some(shapes) = self.shapes_mut() else { return };
        let at = above.unwrap_or(shapes.len()).min(shapes.len());
        let n = list.len();
        shapes.splice(at..at, list);
        self.selection.set_many(at..at + n);
        self.tools.reset();
    }

    pub(super) fn translate_selected(&mut self, d: Vec2) {
        let sel = self.selection.sorted();
        if let Some(shapes) = self.shapes_mut() {
            for i in sel {
                shapes[i].translate(d);
            }
        }
    }

    pub(super) fn turn_selected(&mut self, turn: Turn) {
        let sel = self.selection.sorted();
        let snap = self.tools.snap;
        let Some(shapes) = self.shapes_mut() else { return };
        let mut group: Vec<Shape> = sel.iter().map(|&i| shapes[i].clone()).collect();
        turn.apply(&mut group, snap);
        for (&i, s) in sel.iter().zip(group) {
            shapes[i] = s;
        }
    }

    pub(super) fn recolor_selected(&mut self, color: [u8; 4]) {
        let sel = self.selection.sorted();
        if let Some(shapes) = self.shapes_mut() {
            for i in sel {
                shapes[i].color = Some(color);
            }
        }
    }

    /// A kijelölt rétegek mozgatása a sorrendben; az egymás melletti kijelöltek együtt mozognak.
    pub(super) fn reorder_selected(&mut self, how: Order) {
        let sel = self.selection.sorted();
        let Some(shapes) = self.shapes_mut() else { return };
        let n = shapes.len();
        // order[hely] = régi index.
        let mut order: Vec<usize> = (0..n).collect();
        let picked = |i: usize| sel.contains(&i);
        match how {
            Order::Up => {
                for p in (0..n.saturating_sub(1)).rev() {
                    if picked(order[p]) && !picked(order[p + 1]) {
                        order.swap(p, p + 1);
                    }
                }
            }
            Order::Down => {
                for p in 1..n {
                    if picked(order[p]) && !picked(order[p - 1]) {
                        order.swap(p, p - 1);
                    }
                }
            }
            Order::Top => order.sort_by_key(|&i| picked(i)),
            Order::Bottom => order.sort_by_key(|&i| !picked(i)),
        }
        let old = std::mem::take(shapes);
        *shapes = order.iter().map(|&o| old[o].clone()).collect();
        let mut map = vec![0; n];
        for (p, &o) in order.iter().enumerate() {
            map[o] = p;
        }
        self.selection.remap(&map);
    }
}

/// Egy alakzat középpontja: ide igazodik a „beillesztés ide”.
pub fn center_of(shapes: &[Shape]) -> Option<Pos2> {
    let r = group_bounds(shapes.iter());
    r.is_finite().then(|| r.center())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Shape {
        Shape::rect("r", Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)))
    }

    #[test]
    fn quarter_turns_are_exact_and_stay_on_grid() {
        let mut s = vec![rect(2.0, 2.0, 5.0, 4.0)];
        Turn::Rotate(1).apply(&mut s, 1.0);
        let b = s[0].bounds();
        assert_eq!(b.size(), egui::vec2(2.0, 3.0));
        assert_eq!(b.min, b.min.round(), "rácson marad: {b:?}");
        let mut t = vec![rect(2.0, 2.0, 5.0, 4.0)];
        for _ in 0..4 {
            Turn::Rotate(1).apply(&mut t, 0.0);
        }
        Turn::Rotate(2).apply(&mut t, 0.0);
        Turn::Rotate(2).apply(&mut t, 0.0);
        assert_eq!(t[0].bounds().size(), egui::vec2(3.0, 2.0));
        let mut f = vec![rect(0.0, 0.0, 2.0, 2.0), rect(6.0, 0.0, 8.0, 2.0)];
        f[0].name = "bal".into();
        Turn::FlipH.apply(&mut f, 1.0);
        assert_eq!(f[0].bounds().min, pos2(6.0, 0.0), "a csoport közepe körül tükröz");
    }
}
