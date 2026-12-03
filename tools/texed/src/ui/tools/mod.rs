//! A vászon eszközei: kijelölés, csomópont-szerkesztés, toll, téglalap, ellipszis. Mindegyik a
//! vászon `Response`-át kapja (egér) és a `Xform`-ot (dokumentum ↔ képernyő).

pub mod clipboard;
mod draw;
mod nodes;
mod overlay;
mod select;

pub use overlay::paint as paint_overlay;

use super::App;
use super::canvas::Xform;
use crate::doc::shape::{Node, Shape};
use egui::{Key, Pos2, Response, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Nodes,
    Pen,
    Rect,
    Ellipse,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::Select, Tool::Nodes, Tool::Pen, Tool::Rect, Tool::Ellipse];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Kijelölés",
            Tool::Nodes => "Csomópontok",
            Tool::Pen => "Toll",
            Tool::Rect => "Téglalap",
            Tool::Ellipse => "Ellipszis",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Tool::Select => "⬉",
            Tool::Nodes => "⚓",
            Tool::Pen => "🖊",
            Tool::Rect => "◻",
            Tool::Ellipse => "⭕",
        }
    }

    pub fn key(self) -> Key {
        match self {
            Tool::Select => Key::V,
            Tool::Nodes => Key::A,
            Tool::Pen => Key::P,
            Tool::Rect => Key::R,
            Tool::Ellipse => Key::E,
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Tool::Select => "katt.: kijelölés (Ctrl/Shift: hozzáad/elvesz, Alt: az alatta lévő) · húzás üres helyen vagy Ctrl/Shift-tel: keret · kijelölt húzása: mozgatás (Alt: másolat) · sarok: méretezés · jobb katt.: menü",
            Tool::Nodes => "pont húzása: mozgatás (Alt: fogantyúk kihúzása) · szakasz húzása: görbítés · fogantyú (Alt: törött) · dupla katt.: sarok/sima, új pont · Del",
            Tool::Pen => "katt.: új pont · lerakott pont húzása: mozgatás · első pontra katt. vagy Enter: kész (Shift: lyuk) · a kijelölt alakzat pontja/szakasza húzható · Backspace, Esc",
            Tool::Rect | Tool::Ellipse => "húzás: új alakzat (Shift: négyzet/kör)",
        }
    }
}

/// Mit csinál éppen a húzás.
#[derive(Default)]
enum Drag {
    #[default]
    None,
    Pan,
    /// A kijelölt alakzatok mozgatása (index, eredeti).
    Move { start: Pos2, originals: Vec<(usize, Shape)> },
    /// A kijelölés méretezése a közös befoglaló téglalap sarkánál.
    Scale { anchor: Pos2, corner: Pos2, originals: Vec<(usize, Shape)> },
    /// Keretes kijelölés (dokumentum-koordinátában). `additive`: Ctrl/Shift, a meglévőhöz ad.
    Marquee { start: Pos2, additive: bool },
    Node { contour: usize, node: usize, part: nodes::Part },
    /// Szakasz hajlítása: a `t`-nél fogott pont követi az egeret.
    Bend { contour: usize, segment: usize, t: f32, start: Pos2, original: Vec<Node> },
    Create { start: Pos2 },
    /// A tollal épülő kontúr egy pontjának mozgatása.
    PenNode(usize),
}

pub struct ToolState {
    /// Rácsra illesztés lépése texelben (0: nincs).
    pub snap: f32,
    drag: Drag,
    /// A tollal épülő kontúr.
    pen: Vec<Node>,
    /// Kijelölt csomópont (kontúr, pont) a kijelölt alakzatban.
    node: Option<(usize, usize)>,
    /// A menüből kért beillesztés módja (a vágólap tartalma a következő képkockában jön).
    pub paste: Option<clipboard::PasteMode>,
    /// Ahol a jobb-klikkes menü nyílt (dokumentum-koordináta): ide illeszt a „Beillesztés ide”.
    pub menu_at: Option<Pos2>,
}

impl Default for ToolState {
    fn default() -> Self {
        Self { snap: 1.0, drag: Drag::None, pen: Vec::new(), node: None, paste: None, menu_at: None }
    }
}

impl ToolState {
    pub fn reset(&mut self) {
        self.drag = Drag::None;
        self.pen.clear();
        self.node = None;
    }

    pub fn snap(&self, p: Pos2) -> Pos2 {
        if self.snap > 0.0 { (p / self.snap).round() * self.snap } else { p }
    }

    /// Eltolás illesztése: a lépés egész számú többszöröse (így a rácson lévő pontok rácson maradnak).
    pub fn snap_delta(&self, d: Vec2) -> Vec2 {
        if self.snap > 0.0 { (d / self.snap).round() * self.snap } else { d }
    }

    pub fn step(&self) -> f32 {
        if self.snap > 0.0 { self.snap } else { 1.0 }
    }
}

/// Az egér és a billentyűk kezelése a vásznon.
pub fn interact(app: &mut App, response: &Response, x: Xform) {
    let ctx = response.ctx.clone();
    let space = ctx.input(|i| i.key_down(Key::Space));
    if response.drag_started_by(egui::PointerButton::Middle) || (space && response.drag_started()) {
        app.tools.drag = Drag::Pan;
    }
    if matches!(app.tools.drag, Drag::Pan) {
        app.canvas.pan(response.drag_delta());
        if response.drag_stopped() {
            app.tools.drag = Drag::None;
        }
        return;
    }

    match app.tool {
        Tool::Select => select::interact(app, response, x),
        Tool::Nodes => nodes::interact(app, response, x),
        Tool::Pen => draw::pen(app, response, x),
        Tool::Rect | Tool::Ellipse => draw::create(app, response, x),
    }
    if response.drag_stopped() {
        app.tools.drag = Drag::None;
    }
    super::menu::canvas_menu(app, response, x);
    if !ctx.egui_wants_keyboard_input() {
        keys(app, &ctx);
    }
}

/// Közös billentyűk: törlés, mozgatás nyilakkal, másolat, kijelölés megszüntetése.
fn keys(app: &mut App, ctx: &egui::Context) {
    let pressed = |key| ctx.input(|i| i.key_pressed(key));
    clipboard::handle(app, ctx);
    if app.tool == Tool::Pen {
        draw::pen_keys(app, ctx);
        return;
    }
    if pressed(Key::Escape) {
        app.selection.clear();
        app.tools.node = None;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::A)) {
        let n = app.shapes().map_or(0, Vec::len);
        let pickable: Vec<usize> = (0..n).filter(|&i| app.shapes().is_some_and(|s| s[i].visible && !s[i].locked)).collect();
        app.selection.set_many(pickable);
    }
    if app.selection.is_empty() {
        return;
    }
    if pressed(Key::Delete) || pressed(Key::Backspace) {
        if app.tool == Tool::Nodes && app.tools.node.is_some() {
            nodes::delete_selected(app);
        } else {
            app.delete_selected();
        }
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::D)) {
        app.duplicate_selected(Vec2::splat(app.tools.step()));
        return;
    }
    // Rétegsorrend, mint a Photoshopban: Ctrl+] / Ctrl+[ (Shift-tel: legfelülre / legalulra).
    let order = ctx.input_mut(|i| {
        use super::actions::Order;
        let cs = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        if i.consume_key(cs, Key::CloseBracket) {
            Some(Order::Top)
        } else if i.consume_key(cs, Key::OpenBracket) {
            Some(Order::Bottom)
        } else if i.consume_key(egui::Modifiers::COMMAND, Key::CloseBracket) {
            Some(Order::Up)
        } else if i.consume_key(egui::Modifiers::COMMAND, Key::OpenBracket) {
            Some(Order::Down)
        } else {
            None
        }
    });
    if let Some(order) = order {
        app.reorder_selected(order);
        return;
    }
    let step = app.tools.step();
    let nudge = [(Key::ArrowLeft, -Vec2::X), (Key::ArrowRight, Vec2::X), (Key::ArrowUp, -Vec2::Y), (Key::ArrowDown, Vec2::Y)]
        .into_iter()
        .filter(|(k, _)| pressed(*k))
        .map(|(_, d)| d * step)
        .fold(Vec2::ZERO, |a, b| a + b);
    if nudge != Vec2::ZERO {
        app.translate_selected(nudge);
    }
}

/// A legfelső látható, nem zárolt alakzat a ponton, vagy aminek a körvonala `tol` texelen belül van.
pub fn pick(shapes: &[Shape], p: Pos2, tol: f32) -> Option<usize> {
    pick_all(shapes, p, tol).next()
}

/// Az összes eltalált alakzat felülről lefelé.
fn pick_all(shapes: &[Shape], p: Pos2, tol: f32) -> impl Iterator<Item = usize> + '_ {
    shapes.iter().enumerate().rev().filter(|(_, s)| s.visible && !s.locked).filter(move |(_, s)| s.contains(p) || near_outline(s, p, tol)).map(|(i, _)| i)
}

fn near_outline(shape: &Shape, p: Pos2, tol: f32) -> bool {
    shape.flatten().iter().any(|poly| {
        (0..poly.len()).any(|i| distance_to_segment(p, poly[i], poly[(i + 1) % poly.len()]) <= tol)
    })
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}
