//! A vászon fölé rajzolt segédvonalak: körvonalak, kijelölés, csomópontok, a készülő alakzat.

use super::select::{HANDLE, corners};
use super::{Drag, Tool, draw};
use crate::doc::shape::{Node, cubic, flatten_contour};
use crate::ui::App;
use crate::ui::canvas::Xform;
use egui::{Color32, Painter, Pos2, Rect, Shape as Paint, Stroke, StrokeKind, Vec2};

const FAINT: Color32 = Color32::from_rgba_premultiplied(90, 90, 90, 90);
const ACCENT: Color32 = Color32::from_rgb(255, 200, 40);
const HANDLE_COLOR: Color32 = Color32::from_rgb(90, 180, 255);
const HOVER: Color32 = Color32::from_rgb(120, 200, 255);

pub fn paint(app: &App, painter: &Painter, x: Xform, hover: Option<Pos2>) {
    let Some(shapes) = app.shapes() else { return };
    for (i, shape) in shapes.iter().enumerate().filter(|(_, s)| s.visible) {
        let selected = app.selection.contains(i);
        let stroke = if selected { Stroke::new(1.5, ACCENT) } else { Stroke::new(1.0, FAINT) };
        for contour in &shape.contours {
            let points = flatten_contour(contour).into_iter().map(|p| x.to_screen(p)).collect();
            painter.add(Paint::closed_line(points, stroke));
        }
    }

    // Kijelölő eszköz: az egér alatti (nem kijelölt) alakzat körvonala kiemelve, hogy látszódjon, mit fog meg.
    if app.tool == Tool::Select
        && matches!(app.tools.drag, Drag::None)
        && let Some(h) = hover
        && let Some(i) = super::pick(shapes, x.to_doc(h), 4.0 / x.zoom).filter(|&i| !app.selection.contains(i))
    {
        for contour in &shapes[i].contours {
            let points = flatten_contour(contour).into_iter().map(|p| x.to_screen(p)).collect();
            painter.add(Paint::closed_line(points, Stroke::new(1.0, HOVER)));
        }
    }
    if app.tool == Tool::Select
        && let Some(r) = app.selection_bounds()
    {
        if app.selection.len() > 1 {
            for i in app.selection.sorted() {
                let b = shapes[i].bounds();
                painter.rect_stroke(Rect::from_two_pos(x.to_screen(b.min), x.to_screen(b.max)), 0.0, Stroke::new(1.0, ACCENT.gamma_multiply(0.3)), StrokeKind::Outside);
            }
        }
        let screen = Rect::from_two_pos(x.to_screen(r.min), x.to_screen(r.max));
        painter.rect_stroke(screen, 0.0, Stroke::new(1.0, ACCENT.gamma_multiply(0.6)), StrokeKind::Outside);
        for c in corners(r) {
            square(painter, x.to_screen(c), true);
        }
    }
    if let Drag::Marquee { start, .. } = app.tools.drag
        && let Some(h) = hover
    {
        let r = Rect::from_two_pos(x.to_screen(start), h);
        painter.rect_filled(r, 0.0, HANDLE_COLOR.gamma_multiply(0.12));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, HANDLE_COLOR), StrokeKind::Middle);
    }

    if let Some(sel) = app.selected().filter(|&s| s < shapes.len()) {
        let shape = &shapes[sel];
        match app.tool {
            Tool::Select => {}
            Tool::Nodes | Tool::Pen => {
                for (c, contour) in shape.contours.iter().enumerate() {
                    for (n, node) in contour.iter().enumerate() {
                        node_marker(painter, x, node, app.tools.node == Some((c, n)));
                    }
                }
            }
            _ => {}
        }
    }

    match (&app.tools.drag, app.tool) {
        (Drag::Create { start }, Tool::Rect | Tool::Ellipse) => {
            if let Some(h) = hover {
                let square = painter.ctx().input(|i| i.modifiers.shift);
                let r = draw::creation_rect(app, *start, x.to_doc(h), square);
                let screen = Rect::from_two_pos(x.to_screen(r.min), x.to_screen(r.max));
                if app.tool == Tool::Rect {
                    painter.rect_stroke(screen, 0.0, Stroke::new(1.5, ACCENT), StrokeKind::Middle);
                } else {
                    let s = crate::doc::shape::Shape::ellipse("", r);
                    let points = flatten_contour(&s.contours[0]).into_iter().map(|p| x.to_screen(p)).collect();
                    painter.add(Paint::closed_line(points, Stroke::new(1.5, ACCENT)));
                }
            }
        }
        (_, Tool::Pen) => pen_preview(app, painter, x, hover),
        _ => {}
    }
}

fn pen_preview(app: &App, painter: &Painter, x: Xform, hover: Option<Pos2>) {
    let pen = &app.tools.pen;
    if pen.is_empty() {
        return;
    }
    let mut points = Vec::new();
    for pair in pen.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        for s in 0..16 {
            points.push(x.to_screen(cubic(a.pos, a.pos + a.cout, b.pos + b.cin, b.pos, s as f32 / 16.0)));
        }
    }
    points.push(x.to_screen(pen.last().unwrap().pos));
    if let Some(h) = hover.filter(|_| !matches!(app.tools.drag, Drag::PenNode(_))) {
        points.push(x.to_screen(app.tools.snap(x.to_doc(h))));
    }
    painter.add(Paint::line(points, Stroke::new(1.5, ACCENT)));
    for (i, node) in pen.iter().enumerate() {
        node_marker(painter, x, node, i == 0);
    }
}

fn node_marker(painter: &Painter, x: Xform, node: &Node, selected: bool) {
    let p = x.to_screen(node.pos);
    for h in [node.cin, node.cout].into_iter().filter(|h| *h != Vec2::ZERO) {
        let hp = x.to_screen(node.pos + h);
        painter.line_segment([p, hp], Stroke::new(1.0, HANDLE_COLOR));
        painter.circle_filled(hp, HANDLE * 0.55, HANDLE_COLOR);
    }
    square(painter, p, selected);
}

fn square(painter: &Painter, center: Pos2, filled: bool) {
    let r = Rect::from_center_size(center, Vec2::splat(HANDLE * 1.2));
    painter.rect_filled(r, 0.0, if filled { ACCENT } else { Color32::BLACK });
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
}
