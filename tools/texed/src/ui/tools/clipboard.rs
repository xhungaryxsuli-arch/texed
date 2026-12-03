//! Vágólap: Ctrl+C / Ctrl+X / Ctrl+V a kijelölt alakzatokkal. A rendszer vágólapján szövegként
//! (RON) utazik, így textúrák között és két texed ablak között is működik. A más méretű
//! textúrába beillesztett alakzat arányosan követi a méretet.
//!
//! Beillesztési módok: sima (Ctrl+V: ha ugyanott már van ilyen, kicsit arrébb), helyben (Ctrl+Shift+V),
//! az egér helyére, és elforgatva / tükrözve (a jobb-klikkes menüből).

use crate::doc::shape::Shape;
use crate::ui::App;
use crate::ui::actions::{Turn, center_of};
use egui::{Event, Pos2, Vec2};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "texed-alakzat\n";

#[derive(Serialize, Deserialize)]
struct Clip {
    /// A forrás textúra mérete.
    size: [u32; 2],
    /// Régi formátum: egyetlen alakzat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shape: Option<Shape>,
    #[serde(default)]
    shapes: Vec<Shape>,
}

/// Hogyan kerüljön a vásznra a beillesztett alakzat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PasteMode {
    /// Ugyanoda; ha ott már van egy ugyanilyen, egy lépéssel arrébb.
    Offset,
    /// Pontosan ugyanoda.
    InPlace,
    /// A közepe erre a pontra (dokumentum-koordináta).
    At(Pos2),
    /// Helyben, elforgatva vagy tükrözve.
    Turned(Turn),
}

/// Beillesztés a menüből: a vágólap tartalmát az egui a következő képkockában küldi (`Event::Paste`).
pub fn request_paste(app: &mut App, ctx: &egui::Context, mode: PasteMode) {
    app.tools.paste = Some(mode);
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
}

pub fn handle(app: &mut App, ctx: &egui::Context) {
    let (events, shift) = ctx.input(|i| (i.events.clone(), i.modifiers.shift));
    for event in events {
        match event {
            Event::Copy => copy(app, ctx, false),
            Event::Cut => copy(app, ctx, true),
            Event::Paste(text) => {
                let default = if shift { PasteMode::InPlace } else { PasteMode::Offset };
                let mode = app.tools.paste.take().unwrap_or(default);
                paste(app, &text, mode);
            }
            _ => {}
        }
    }
}

pub fn copy(app: &mut App, ctx: &egui::Context, cut: bool) {
    let Some(tex) = app.current else { return };
    let shapes = app.selected_shapes();
    if shapes.is_empty() {
        return;
    }
    let size = app.project.content.textures[tex].tex.size;
    let what = if shapes.len() == 1 { shapes[0].name.clone() } else { format!("{} alakzat", shapes.len()) };
    let clip = Clip { size, shape: None, shapes };
    let text = ron::ser::to_string(&clip).expect("az alakzat mindig szerializálható");
    ctx.copy_text(format!("{PREFIX}{text}"));
    if cut {
        app.delete_selected();
    }
    app.status = format!("vágólapra: {what}");
}

fn paste(app: &mut App, text: &str, mode: PasteMode) {
    let Some(ron_text) = text.strip_prefix(PREFIX) else {
        app.status = "a vágólapon nincs texed-alakzat".into();
        return;
    };
    let Some(index) = app.current else { return };
    let clip: Clip = match ron::from_str(ron_text) {
        Ok(c) => c,
        Err(e) => {
            app.status = format!("a vágólap nem olvasható: {e}");
            return;
        }
    };
    let mut shapes: Vec<Shape> = clip.shape.into_iter().chain(clip.shapes).collect();
    let step = app.tools.step();
    let snap = app.tools.snap;
    let tex = &app.project.content.textures[index].tex;
    if clip.size != tex.size && clip.size.iter().all(|&s| s > 0) {
        let k = Vec2::new(tex.size[0] as f32 / clip.size[0] as f32, tex.size[1] as f32 / clip.size[1] as f32);
        for s in &mut shapes {
            s.scale(Pos2::ZERO, k);
        }
    }
    match mode {
        PasteMode::Offset => {
            // Ha pontosan ott már van egy ugyanilyen (pl. ugyanabba a textúrába illesztünk), kicsit arrébb.
            while shapes.iter().any(|c| tex.shapes.iter().any(|s| s.contours == c.contours)) {
                shapes.iter_mut().for_each(|s| s.translate(Vec2::splat(step)));
            }
        }
        PasteMode::InPlace => {}
        PasteMode::At(p) => {
            if let Some(c) = center_of(&shapes) {
                let d = app.tools.snap_delta(p - c);
                shapes.iter_mut().for_each(|s| s.translate(d));
            }
        }
        PasteMode::Turned(turn) => turn.apply(&mut shapes, snap),
    }
    let n = shapes.len();
    app.insert_shapes(shapes);
    app.status = if n == 1 { "beillesztve".into() } else { format!("{n} alakzat beillesztve") };
}
