//! Kijelölés eszköz: kattintás, mozgatás, méretezés a befoglaló téglalap sarkainál.

use super::{Drag, pick};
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

pub fn interact(app: &mut App, response: &Response, x: Xform) {
    let tol = 4.0 / x.zoom;
    if response.drag_started()
        && let Some(press) = response.ctx.input(|i| i.pointer.press_origin())
    {
        let p = x.to_doc(press);
        let shapes = app.shapes().cloned().unwrap_or_default();
        let handle = app.selected.and_then(|sel| {
            let c = corners(shapes[sel].bounds());
            c.iter().position(|&corner| x.to_screen(corner).distance(press) <= HANDLE).map(|i| (sel, c[i], c[(i + 2) % 4]))
        });
        if let Some((sel, corner, anchor)) = handle {
            app.tools.drag = Drag::Scale { anchor, corner, original: shapes[sel].clone() };
        } else if let Some(mut i) = pick(&shapes, p, tol) {
            // Alt + húzás: másolatot visz (az eredeti fölé kerül), mint a Photoshopban.
            if response.ctx.input(|inp| inp.modifiers.alt)
                && let Some(list) = app.shapes_mut()
            {
                let copy = Shape { name: format!("{} másolat", list[i].name), ..list[i].clone() };
                list.insert(i + 1, copy);
                i += 1;
            }
            let original = app.shapes().map(|s| s[i].clone()).unwrap();
            app.selected = Some(i);
            app.tools.drag = Drag::Move { start: p, original };
        }
    }

    if response.dragged()
        && let (Some(sel), Some(pos)) = (app.selected, response.interact_pointer_pos())
    {
        let p = x.to_doc(pos);
        let uniform = response.ctx.input(|i| i.modifiers.shift);
        let updated = match &app.tools.drag {
            Drag::Move { start, original } => {
                let mut s = original.clone();
                s.translate(app.tools.snap_delta(p - *start));
                Some(s)
            }
            Drag::Scale { anchor, corner, original } => {
                let from = *corner - *anchor;
                let to = app.tools.snap(p) - *anchor;
                let axis = |t: f32, f: f32| if f.abs() > 1e-4 { t / f } else { 1.0 };
                let mut factor = vec2(axis(to.x, from.x), axis(to.y, from.y));
                if uniform {
                    let k = factor.x.abs().max(factor.y.abs());
                    factor = vec2(k * factor.x.signum(), k * factor.y.signum());
                }
                let mut s = original.clone();
                s.scale(*anchor, factor);
                Some(s)
            }
            _ => None,
        };
        if let (Some(s), Some(shapes)) = (updated, app.shapes_mut()) {
            shapes[sel] = s;
        }
    }

    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let shapes = app.shapes().cloned().unwrap_or_default();
        app.selected = pick(&shapes, x.to_doc(pos), tol);
        app.tools.node = None;
    }
}
