//! Kijelölés eszköz: kattintás (Ctrl/Shift: hozzáad/elvesz, Alt: az alatta lévő), keretes kijelölés,
//! a kijelölés mozgatása és méretezése a közös befoglaló téglalap sarkainál.
//!
//! Mikor mozgat a húzás, és mikor keretez? Mozgat, ha a kijelölt alakzaton kezdődik, vagy egy olyan
//! (nem kijelölt) alakzaton, ami nem tölti ki az egész textúrát. Keretez üres helyen, a háttérszerű
//! (egész textúrát kitöltő) alakzaton, és mindig, ha Ctrl vagy Shift le van nyomva. Így a háttér
//! nem mozdul el véletlenül, ha több alakzatot akarsz bekeretezni.

use super::{Drag, pick, pick_all};
use crate::doc::shape::Shape;
use crate::ui::App;
use crate::ui::canvas::Xform;
use egui::{Pos2, Rect, Response, vec2};

/// A sarokfogantyúk sugara képpontban.
pub const HANDLE: f32 = 6.0;

/// A befoglaló téglalap sarkai: bal felső, jobb felső, jobb alsó, bal alsó.
pub fn corners(r: Rect) -> [Pos2; 4] {
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
}

/// Háttérszerű-e: a befoglaló téglalapja lefedi az egész textúrát.
fn is_backdrop(shape: &Shape, size: [u32; 2]) -> bool {
    let b = shape.bounds();
    b.min.x <= 0.0 && b.min.y <= 0.0 && b.max.x >= size[0] as f32 && b.max.y >= size[1] as f32
}

pub fn interact(app: &mut App, response: &Response, x: Xform) {
    let tol = 4.0 / x.zoom;
    let (alt, add) = response.ctx.input(|i| (i.modifiers.alt, i.modifiers.command || i.modifiers.shift));
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(press) = response.ctx.input(|i| i.pointer.press_origin())
    {
        begin_drag(app, press, x, tol, alt, add);
    }

    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let p = x.to_doc(pos);
        let uniform = response.ctx.input(|i| i.modifiers.shift);
        let snap = app.tools.snap;
        let updated: Vec<(usize, Shape)> = match &app.tools.drag {
            Drag::Move { start, originals } => {
                let d = app.tools.snap_delta(p - *start);
                originals.iter().map(|(i, s)| (*i, { let mut s = s.clone(); s.translate(d); s })).collect()
            }
            Drag::Scale { anchor, corner, originals } => {
                let from = *corner - *anchor;
                let to = if snap > 0.0 { app.tools.snap(p) } else { p } - *anchor;
                let axis = |t: f32, f: f32| if f.abs() > 1e-4 { t / f } else { 1.0 };
                let mut factor = vec2(axis(to.x, from.x), axis(to.y, from.y));
                if uniform {
                    let k = factor.x.abs().max(factor.y.abs());
                    factor = vec2(k * factor.x.signum(), k * factor.y.signum());
                }
                originals.iter().map(|(i, s)| (*i, { let mut s = s.clone(); s.scale(*anchor, factor); s })).collect()
            }
            _ => Vec::new(),
        };
        if let Some(shapes) = app.shapes_mut() {
            for (i, s) in updated {
                shapes[i] = s;
            }
        }
    }

    if response.drag_stopped()
        && let Drag::Marquee { start, additive } = app.tools.drag
        && let Some(pos) = response.interact_pointer_pos()
    {
        let area = Rect::from_two_pos(start, x.to_doc(pos));
        let shapes = app.shapes().cloned().unwrap_or_default();
        let inside: Vec<usize> = (0..shapes.len())
            .filter(|&i| shapes[i].visible && !shapes[i].locked && area.contains_rect(shapes[i].bounds()))
            .collect();
        if !additive {
            app.selection.clear();
        }
        for i in inside {
            app.selection.add(i);
        }
        app.tools.node = None;
    }

    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        click(app, x.to_doc(pos), tol, alt, add);
    }
}

fn begin_drag(app: &mut App, press: Pos2, x: Xform, tol: f32, alt: bool, add: bool) {
    let p = x.to_doc(press);
    let shapes = app.shapes().cloned().unwrap_or_default();
    let size = app.current.map_or([0, 0], |i| app.project.content.textures[i].tex.size);

    // Méretezés: a kijelölés közös keretének sarka.
    if let Some(bounds) = app.selection_bounds()
        && !add
    {
        let c = corners(bounds);
        if let Some(k) = c.iter().position(|&corner| x.to_screen(corner).distance(press) <= HANDLE) {
            let originals = app.selection.sorted().into_iter().map(|i| (i, shapes[i].clone())).collect();
            app.tools.drag = Drag::Scale { anchor: c[(k + 2) % 4], corner: c[k], originals };
            return;
        }
    }

    // Kijelölt alakzaton kezdődik (akkor is, ha egy másik van fölötte): a kijelölés mozog. A háttérszerű
    // alakzat kijelölve sem mozdul húzásra (nyilakkal igen), hogy a keretezés mindig működjön.
    let on_selected = pick_all(&shapes, p, tol).any(|i| app.selection.contains(i) && !is_backdrop(&shapes[i], size));
    let top = pick(&shapes, p, tol);
    let movable_top = top.filter(|&i| !is_backdrop(&shapes[i], size));
    if add || (!on_selected && movable_top.is_none()) {
        app.tools.drag = Drag::Marquee { start: p, additive: add };
        return;
    }
    if !on_selected && let Some(i) = movable_top {
        app.selection.set(Some(i));
    }
    // Alt + húzás: másolatot visz (az eredetik fölé kerülnek), mint a Photoshopban.
    if alt {
        app.duplicate_selected(egui::Vec2::ZERO);
    }
    let list = app.shapes().cloned().unwrap_or_default();
    let originals = app.selection.sorted().into_iter().map(|i| (i, list[i].clone())).collect();
    app.tools.node = None;
    app.tools.drag = Drag::Move { start: p, originals };
}

fn click(app: &mut App, p: Pos2, tol: f32, alt: bool, add: bool) {
    let shapes = app.shapes().cloned().unwrap_or_default();
    app.tools.node = None;
    if alt {
        // Alt + katt.: az elsődleges kijelölt alatti következő alakzat a ponton (körbe jár).
        let hits: Vec<usize> = pick_all(&shapes, p, tol).collect();
        let next = match app.selected().and_then(|s| hits.iter().position(|&h| h == s)) {
            Some(k) => hits.get(k + 1).or(hits.first()).copied(),
            None => hits.first().copied(),
        };
        app.selection.set(next);
        return;
    }
    let hit = pick(&shapes, p, tol);
    match (hit, add) {
        (Some(i), true) => app.selection.toggle(i),
        (None, true) => {}
        (hit, false) => app.selection.set(hit),
    }
}
