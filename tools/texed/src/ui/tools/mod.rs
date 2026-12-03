//! A vászon eszközei: kijelölés, csomópont-szerkesztés, toll, téglalap, ellipszis. Mindegyik a
//! vászon `Response`-át kapja (egér) és a `Xform`-ot (dokumentum ↔ képernyő).

mod clipboard;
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
            Tool::Select => "kattintás: kijelölés · húzás: mozgatás (Alt: másolat) · sarok: méretezés (Shift: arány) · nyilak, Del · Ctrl+C/X/V/D",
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
    Move { start: Pos2, original: Shape },
    Scale { anchor: Pos2, corner: Pos2, original: Shape },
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
}

impl Default for ToolState {
    fn default() -> Self {
        Self { snap: 1.0, drag: Drag::None, pen: Vec::new(), node: None }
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

    fn step(&self) -> f32 {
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
        app.selected = None;
        app.tools.node = None;
    }
    let Some(sel) = app.selected else { return };
    if pressed(Key::Delete) || pressed(Key::Backspace) {
        if app.tool == Tool::Nodes && app.tools.node.is_some() {
            nodes::delete_selected(app);
        } else if let Some(shapes) = app.shapes_mut() {
            shapes.remove(sel);
            app.selected = None;
        }
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::D)) {
        let step = app.tools.step();
        if let Some(shapes) = app.shapes_mut() {
            let mut copy = shapes[sel].clone();
            copy.name += " másolat";
            copy.translate(Vec2::splat(step));
            shapes.push(copy);
            app.selected = Some(shapes.len() - 1);
        }
        return;
    }
    let step = app.tools.step();
    let nudge = [(Key::ArrowLeft, -Vec2::X), (Key::ArrowRight, Vec2::X), (Key::ArrowUp, -Vec2::Y), (Key::ArrowDown, Vec2::Y)]
        .into_iter()
        .filter(|(k, _)| pressed(*k))
        .map(|(_, d)| d * step)
        .fold(Vec2::ZERO, |a, b| a + b);
    if nudge != Vec2::ZERO
        && let Some(shapes) = app.shapes_mut()
    {
        shapes[sel].translate(nudge);
    }
}

/// A legfelső látható alakzat a ponton, vagy aminek a körvonala `tol` texelen belül van.
fn pick(shapes: &[Shape], p: Pos2, tol: f32) -> Option<usize> {
    shapes.iter().enumerate().rev().filter(|(_, s)| s.visible).find(|(_, s)| s.contains(p) || near_outline(s, p, tol)).map(|(i, _)| i)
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
