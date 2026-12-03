//! Jobb oldal, alul: 3D előnézet egy kockán (a szerkesztett textúra, vagy egy blokk 6 oldala).

use super::App;
use crate::doc::raster::{Maps, rasterize};
use crate::preview::{self, Face, Settings};
use egui::{ColorImage, Sense, Slider, TextureHandle, TextureOptions};

/// A CPU-s render felbontása (a képernyőn felnagyítva, pixelesen).
const RESOLUTION: u32 = 200;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Texture,
    Block(usize),
}

pub struct State {
    settings: Settings,
    target: Target,
    cache: Option<(Key, TextureHandle)>,
    /// Az utolsó render ideje (s); húzás közben legfeljebb `THROTTLE`-ként frissül.
    rendered_at: f64,
}

/// Húzás (szerkesztés) közben ennyi másodpercenként rajzolódik újra az előnézet: a CPU-s render és a
/// hat oldal raszterizálása képkockánként a vászon akadását okozta.
const THROTTLE: f64 = 0.15;

#[derive(Clone, Copy, PartialEq)]
struct Key {
    target: Target,
    current: Option<usize>,
    revision: u64,
    settings: Settings,
}

impl Default for State {
    fn default() -> Self {
        Self { settings: Settings::default(), target: Target::Texture, cache: None, rendered_at: 0.0 }
    }
}

impl State {
    pub fn show_block(&mut self, block: usize) {
        self.target = Target::Block(block);
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Előnézet");
    let blocks = &app.project.content.blocks;
    if let Target::Block(b) = app.preview.target
        && b >= blocks.len()
    {
        app.preview.target = Target::Texture;
    }
    let target_name = |t: Target| match t {
        Target::Texture => "szerkesztett textúra".to_string(),
        Target::Block(b) => format!("blokk: {}", blocks[b].name),
    };
    egui::ComboBox::from_id_salt("preview_target").selected_text(target_name(app.preview.target)).show_ui(ui, |ui| {
        ui.selectable_value(&mut app.preview.target, Target::Texture, target_name(Target::Texture));
        for b in 0..blocks.len() {
            ui.selectable_value(&mut app.preview.target, Target::Block(b), target_name(Target::Block(b)));
        }
    });

    let width = ui.available_width().min(360.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, width), Sense::drag());
    let s = &mut app.preview.settings;
    if response.dragged() {
        let d = response.drag_delta();
        s.yaw += d.x * 0.01;
        s.pitch = (s.pitch + d.y * 0.01).clamp(-1.4, 1.4);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        s.distance = (s.distance * (-scroll * 0.002).exp()).clamp(1.4, 8.0);
    }
    if let Some(texture) = render(app, ui.ctx()) {
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        ui.painter().image(texture.id(), rect, uv, egui::Color32::WHITE);
    }

    let s = &mut app.preview.settings;
    ui.add(Slider::new(&mut s.sun_azimuth, 0.0..=360.0).text("nap iránya (°)"));
    ui.add(Slider::new(&mut s.sun_elevation, 5.0..=90.0).text("nap magassága (°)"));
    ui.horizontal(|ui| {
        ui.checkbox(&mut s.pom, "POM");
        ui.checkbox(&mut s.normals, "Normal map");
    });
    ui.weak("Húzás: forgatás · görgő: közelítés. A játék shaderével azonos számítás.");
}

fn render(app: &mut App, ctx: &egui::Context) -> Option<TextureHandle> {
    let key = Key { target: app.preview.target, current: app.current, revision: app.revision, settings: app.preview.settings };
    if let Some((cached, texture)) = &app.preview.cache
        && *cached == key
    {
        return Some(texture.clone());
    }
    // Csak a tartalom változott, és még tart a húzás: a régi kép marad egy darabig.
    let now = ctx.input(|i| i.time);
    if let Some((cached, texture)) = &app.preview.cache
        && cached.revision != key.revision
        && (Key { revision: key.revision, ..*cached }) == key
        && ctx.input(|i| i.pointer.any_down())
        && now - app.preview.rendered_at < THROTTLE
    {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(THROTTLE));
        return Some(texture.clone());
    }
    app.preview.rendered_at = now;
    let textures = &app.project.content.textures;
    let indices: [usize; 6] = match key.target {
        Target::Texture => [key.current?; 6],
        Target::Block(b) => {
            let sides = &app.project.content.blocks[b].sides;
            let mut out = [0; 6];
            for (o, name) in out.iter_mut().zip(sides) {
                *o = app.project.texture_index(name)?;
            }
            out
        }
    };
    // Ugyanazt a textúrát csak egyszer raszterizálja (a szerkesztett textúra mind a hat oldalon az).
    let mut unique: Vec<usize> = indices.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let maps: Vec<Maps> = unique.iter().map(|&i| rasterize(&textures[i].tex, 1)).collect();
    let map_of = |side: usize| &maps[unique.binary_search(&indices[side]).unwrap()];
    let faces: [Face; 6] = std::array::from_fn(|side| Face { maps: map_of(side), level_depth: textures[indices[side]].tex.depth });
    let pixels = preview::render(&faces, &key.settings, RESOLUTION);
    let image = ColorImage::from_rgba_unmultiplied([RESOLUTION as usize; 2], &pixels);
    let texture = ctx.load_texture("preview", image, TextureOptions::NEAREST);
    app.preview.cache = Some((key, texture.clone()));
    Some(texture)
}
