//! Vágólap: Ctrl+C / Ctrl+X / Ctrl+V a kijelölt alakzattal. A rendszer vágólapján szövegként
//! (RON) utazik, így textúrák között és két texed ablak között is működik. A más méretű
//! textúrába beillesztett alakzat arányosan követi a méretet.

use crate::doc::shape::Shape;
use crate::ui::App;
use egui::{Event, Pos2, Vec2};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "texed-alakzat\n";

#[derive(Serialize, Deserialize)]
struct Clip {
    /// A forrás textúra mérete.
    size: [u32; 2],
    shape: Shape,
}

pub fn handle(app: &mut App, ctx: &egui::Context) {
    let events = ctx.input(|i| i.events.clone());
    for event in events {
        match event {
            Event::Copy => copy(app, ctx, false),
            Event::Cut => copy(app, ctx, true),
            Event::Paste(text) => paste(app, &text),
            _ => {}
        }
    }
}

fn copy(app: &mut App, ctx: &egui::Context, cut: bool) {
    let (Some(tex), Some(sel)) = (app.current, app.selected) else { return };
    let tex = &mut app.project.content.textures[tex].tex;
    let clip = Clip { size: tex.size, shape: tex.shapes[sel].clone() };
    let text = ron::ser::to_string(&clip).expect("az alakzat mindig szerializálható");
    ctx.copy_text(format!("{PREFIX}{text}"));
    if cut {
        tex.shapes.remove(sel);
        app.selected = None;
        app.tools.reset();
    }
    app.status = format!("vágólapra: {}", clip.shape.name);
}

fn paste(app: &mut App, text: &str) {
    let Some(ron_text) = text.strip_prefix(PREFIX) else { return };
    let Some(index) = app.current else { return };
    let mut clip: Clip = match ron::from_str(ron_text) {
        Ok(c) => c,
        Err(e) => {
            app.status = format!("a vágólap nem olvasható: {e}");
            return;
        }
    };
    let step = app.tools.step();
    let tex = &mut app.project.content.textures[index].tex;
    if clip.size != tex.size && clip.size.iter().all(|&s| s > 0) {
        let k = Vec2::new(tex.size[0] as f32 / clip.size[0] as f32, tex.size[1] as f32 / clip.size[1] as f32);
        clip.shape.scale(Pos2::ZERO, k);
    }
    // Ha pontosan ott már van egy ugyanilyen (pl. ugyanabba a textúrába illesztünk), kicsit arrébb.
    while tex.shapes.iter().any(|s| s.contours == clip.shape.contours) {
        clip.shape.translate(Vec2::splat(step));
    }
    let at = app.selected.map_or(tex.shapes.len(), |s| s + 1).min(tex.shapes.len());
    tex.shapes.insert(at, clip.shape);
    app.selected = Some(at);
    app.tools.reset();
    app.status = "beillesztve".into();
}
