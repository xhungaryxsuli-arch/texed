//! Új alakzatok: toll (pontonként, Bézier-fogantyúkkal), téglalap, ellipszis.

use super::select::HANDLE;
use super::{Drag, Tool, nodes};
use crate::doc::shape::{Node, Shape};
use crate::ui::App;
use crate::ui::canvas::Xform;
use egui::{Key, Pos2, Rect, Response, Vec2};

/// Toll: csak pontokat rak le (egyenes szakaszok); a görbítés utána jön, a szakaszok vagy a
/// pontok húzásával. A lerakott pontok rajzolás közben is húzhatók.
pub fn pen(app: &mut App, response: &Response, x: Xform) {
    let pen_node_at = |app: &App, screen: Pos2| {
        app.tools.pen.iter().position(|n| x.to_screen(n.pos).distance(screen) <= HANDLE + 2.0)
    };
    let (shift, alt) = response.ctx.input(|i| (i.modifiers.shift, i.modifiers.alt));

    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        match pen_node_at(app, pos) {
            Some(0) if app.tools.pen.len() >= 3 => finish_pen(app, shift),
            Some(_) => {}
            None => {
                let p = app.tools.snap(x.to_doc(pos));
                app.tools.pen.push(Node::corner(p));
            }
        }
    }
    if response.drag_started()
        && let Some(press) = response.ctx.input(|i| i.pointer.press_origin())
    {
        if let Some(i) = pen_node_at(app, press) {
            app.tools.drag = Drag::PenNode(i);
        } else if app.tools.pen.is_empty() && nodes::begin_edit(app, press, x, alt) {
            // A kész (kijelölt) alakzat pontja, fogantyúja vagy szakasza: alakítás.
        } else {
            // Húzással lerakott pont: oda kerül, ahol az egér felenged; görbe nem lesz belőle.
            let p = app.tools.snap(x.to_doc(press));
            app.tools.pen.push(Node::corner(p));
            app.tools.drag = Drag::PenNode(app.tools.pen.len() - 1);
        }
    }
    if response.dragged() {
        if let (Drag::PenNode(i), Some(pos)) = (&app.tools.drag, response.interact_pointer_pos()) {
            let target = app.tools.snap(x.to_doc(pos));
            if let Some(node) = app.tools.pen.get_mut(*i) {
                node.pos = target;
            }
        } else {
            nodes::drag_edit(app, response, x);
        }
    }
}

pub fn pen_keys(app: &mut App, ctx: &egui::Context) {
    let (enter, escape, back, shift) = ctx.input(|i| {
        (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape), i.key_pressed(Key::Backspace), i.modifiers.shift)
    });
    if enter {
        finish_pen(app, shift);
    } else if escape {
        app.tools.pen.clear();
    } else if back {
        app.tools.pen.pop();
    }
}

/// A tollal rajzolt kontúr lezárása: új alakzat, vagy (`as_hole`) új kontúr a kijelöltben.
fn finish_pen(app: &mut App, as_hole: bool) {
    let contour = std::mem::take(&mut app.tools.pen);
    if contour.len() < 3 {
        app.status = "a kontúrhoz legalább 3 pont kell".into();
        return;
    }
    match (as_hole, app.selected()) {
        (true, Some(sel)) => {
            if let Some(shapes) = app.shapes_mut() {
                shapes[sel].contours.push(contour);
            }
        }
        _ => {
            let shape = Shape::new("", contour);
            add_shape(app, shape, "alakzat");
        }
    }
    app.status = "kész: a szakaszok húzásával görbíthetsz (toll vagy Csomópontok, A)".into();
}

pub fn create(app: &mut App, response: &Response, x: Xform) {
    if response.drag_started()
        && let Some(press) = response.ctx.input(|i| i.pointer.press_origin())
    {
        app.tools.drag = Drag::Create { start: app.tools.snap(x.to_doc(press)) };
    }
    if response.drag_stopped()
        && let (Drag::Create { start }, Some(pos)) = (&app.tools.drag, response.interact_pointer_pos())
    {
        let rect = creation_rect(app, *start, x.to_doc(pos), response.ctx.input(|i| i.modifiers.shift));
        if rect.width() > 0.0 && rect.height() > 0.0 {
            let ellipse = app.tool == Tool::Ellipse;
            let shape = if ellipse { Shape::ellipse("", rect) } else { Shape::rect("", rect) };
            add_shape(app, shape, if ellipse { "ellipszis" } else { "téglalap" });
        }
    }
}

/// A húzás téglalapja illesztve; `square`: négyzet (a hosszabb oldal szerint).
pub fn creation_rect(app: &App, start: Pos2, current: Pos2, square: bool) -> Rect {
    let end = app.tools.snap(current);
    let mut d = end - start;
    if square {
        let k = d.x.abs().max(d.y.abs());
        d = Vec2::new(k * d.x.signum(), k * d.y.signum());
    }
    Rect::from_two_pos(start, start + d)
}

fn add_shape(app: &mut App, mut shape: Shape, kind: &str) {
    let paint = app.paint;
    let Some(shapes) = app.shapes_mut() else { return };
    shape.name = format!("{kind} {}", shapes.len() + 1);
    shape.color = Some(paint);
    shapes.push(shape);
    let last = shapes.len() - 1;
    app.selection.set(Some(last));
}
