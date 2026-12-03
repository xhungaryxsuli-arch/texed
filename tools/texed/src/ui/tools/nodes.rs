//! Csomópont-szerkesztés: pontok és Bézier-fogantyúk húzása, szakaszok hajlítása (így lesz az
//! egyenesből görbe), új pont a szakaszon, sarok/sima váltás. A toll is ezt használja a kész
//! alakzatok utólagos alakítására.

use super::select::HANDLE;
use super::{Drag, pick};
use crate::doc::shape::{Shape, bend, cubic, mirror, split_segment, toggle_smooth};
use crate::ui::App;
use crate::ui::canvas::Xform;
use egui::{Pos2, Response, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Anchor,
    In,
    Out,
    /// Új, szimmetrikus fogantyúk kihúzása a pontból (Alt + pont húzása).
    Pull,
}

/// A képernyőpont alatti pont vagy fogantyú (a fogantyúk elöl, mert a pontra eshetnek).
pub fn hit(shape: &Shape, screen: Pos2, x: Xform) -> Option<(usize, usize, Part)> {
    let near = |p: Pos2| x.to_screen(p).distance(screen) <= HANDLE;
    for (c, contour) in shape.contours.iter().enumerate() {
        for (n, node) in contour.iter().enumerate() {
            if node.cin != Vec2::ZERO && near(node.pos + node.cin) {
                return Some((c, n, Part::In));
            }
            if node.cout != Vec2::ZERO && near(node.pos + node.cout) {
                return Some((c, n, Part::Out));
            }
        }
    }
    shape.contours.iter().enumerate().find_map(|(c, contour)| {
        contour.iter().position(|node| near(node.pos)).map(|n| (c, n, Part::Anchor))
    })
}

/// A szakasz (kontúr, kezdőpont, t) a képernyőpont közelében.
pub fn segment_at(shape: &Shape, screen: Pos2, x: Xform) -> Option<(usize, usize, f32)> {
    const SAMPLES: usize = 48;
    let mut best: Option<(f32, usize, usize, f32)> = None;
    for (c, contour) in shape.contours.iter().enumerate() {
        for (i, a) in contour.iter().enumerate() {
            let b = contour[(i + 1) % contour.len()];
            for s in 0..=SAMPLES {
                let t = s as f32 / SAMPLES as f32;
                let p = cubic(a.pos, a.pos + a.cout, b.pos + b.cin, b.pos, t);
                let d = x.to_screen(p).distance(screen);
                if d <= HANDLE && best.is_none_or(|(bd, ..)| d < bd) {
                    best = Some((d, c, i, t));
                }
            }
        }
    }
    best.map(|(_, c, i, t)| (c, i, t))
}

/// Húzás kezdete a kijelölt alakzaton: pont, fogantyú vagy szakasz. `false`, ha egyiket sem érte.
pub fn begin_edit(app: &mut App, press: Pos2, x: Xform, alt: bool) -> bool {
    let Some(shape) = app.selected().and_then(|i| app.shapes().map(|s| s[i].clone())) else { return false };
    if let Some((contour, node, part)) = hit(&shape, press, x) {
        let part = if alt && part == Part::Anchor { Part::Pull } else { part };
        app.tools.node = Some((contour, node));
        app.tools.drag = Drag::Node { contour, node, part };
        return true;
    }
    if let Some((contour, segment, t)) = segment_at(&shape, press, x) {
        // A végpontokhoz nagyon közel a hajlítás szélsőséges lenne; ott inkább a pont fogható.
        if (0.04..=0.96).contains(&t) {
            let original = shape.contours[contour].clone();
            app.tools.node = None;
            app.tools.drag = Drag::Bend { contour, segment, t, start: x.to_doc(press), original };
            return true;
        }
    }
    false
}

/// A `begin_edit`-tel kezdett húzás folytatása.
pub fn drag_edit(app: &mut App, response: &Response, x: Xform) {
    let (Some(sel), Some(pos)) = (app.selected(), response.interact_pointer_pos()) else { return };
    let broken = response.ctx.input(|i| i.modifiers.alt);
    let doc = x.to_doc(pos);
    let target = app.tools.snap(doc);
    let drag = std::mem::take(&mut app.tools.drag);
    if let Some(shapes) = app.shapes_mut() {
        match &drag {
            Drag::Node { contour, node, part } => {
                let n = &mut shapes[sel].contours[*contour][*node];
                match part {
                    Part::Anchor => n.pos = target,
                    Part::In => {
                        n.cin = target - n.pos;
                        if !broken {
                            n.cout = mirror(n.cin, n.cout);
                        }
                    }
                    Part::Out => {
                        n.cout = target - n.pos;
                        if !broken {
                            n.cin = mirror(n.cout, n.cin);
                        }
                    }
                    Part::Pull => {
                        n.cout = target - n.pos;
                        n.cin = -n.cout;
                    }
                }
            }
            Drag::Bend { contour, segment, t, start, original } => {
                shapes[sel].contours[*contour] = bend(original, *segment, *t, doc - *start);
            }
            _ => {}
        }
    }
    app.tools.drag = drag;
}

pub fn interact(app: &mut App, response: &Response, x: Xform) {
    let Some(pos) = response.interact_pointer_pos() else { return };
    let selected_shape = app.selected().and_then(|i| app.shapes().map(|s| s[i].clone()));

    if response.drag_started()
        && let Some(press) = response.ctx.input(|i| i.pointer.press_origin())
    {
        let alt = response.ctx.input(|i| i.modifiers.alt);
        if !begin_edit(app, press, x, alt) {
            select_under(app, press, x);
        }
    }

    if response.dragged() {
        drag_edit(app, response, x);
    }

    if response.double_clicked()
        && let (Some(sel), Some(shape)) = (app.selected(), selected_shape.as_ref())
    {
        let shapes = app.shapes_mut().unwrap();
        if let Some((c, n, Part::Anchor)) = hit(shape, pos, x) {
            toggle_smooth(&mut shapes[sel].contours[c], n);
            app.tools.node = Some((c, n));
        } else if let Some((c, i, t)) = segment_at(shape, pos, x) {
            let n = split_segment(&mut shapes[sel].contours[c], i, t);
            app.tools.node = Some((c, n));
        }
    } else if response.clicked() {
        match selected_shape.as_ref().and_then(|s| hit(s, pos, x)) {
            Some((c, n, _)) => app.tools.node = Some((c, n)),
            None => {
                // A kijelölt alakzat szakaszára kattintva marad a kijelölés (dupla katt.-hoz).
                let on_segment = selected_shape.as_ref().is_some_and(|s| segment_at(s, pos, x).is_some());
                if !on_segment {
                    select_under(app, pos, x);
                }
            }
        }
    }
}

fn select_under(app: &mut App, screen: Pos2, x: Xform) {
    let shapes = app.shapes().cloned().unwrap_or_default();
    app.selection.set(pick(&shapes, x.to_doc(screen), 4.0 / x.zoom));
    app.tools.node = None;
}

/// A kijelölt pont törlése; a háromnál kevesebb pontú kontúr az egész kontúrral együtt megy
/// (az utolsó kontúr nem, hogy az alakzat ne tűnjön el véletlenül).
pub fn delete_selected(app: &mut App) {
    let (Some(sel), Some((c, n))) = (app.selected(), app.tools.node.take()) else { return };
    let Some(shapes) = app.shapes_mut() else { return };
    let shape = &mut shapes[sel];
    if shape.contours[c].len() > 3 {
        shape.contours[c].remove(n);
    } else if shape.contours.len() > 1 {
        shape.contours.remove(c);
    }
}
