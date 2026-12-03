//! Textúra-animáció szerkesztése: az alakzatok kulcskockákkal mozognak (eltolás, forgatás, méret az
//! alakzat közepe körül); exportkor képkockákra raszterizálódik. Az előnézet módban a vászon az
//! aktuális időpont állását mutatja (csak olvasható), az alakzat sávjait itt, a pózsorokban szerkeszted.

use super::App;
use crate::doc::TexAnim;
use bevy_math::Vec3;
use egui::DragValue;
use f::engine::{Channel, Ease};

/// Két kulcs ennél közelebb (s) ugyanannak számít.
const KEY_EPS: f32 = 0.01;

#[derive(Default)]
pub struct State {
    /// A vászon az animáció `time` állását mutatja (a rajzoló eszközök ilyenkor kikapcsoltak).
    pub preview: bool,
    pub time: f32,
    pub playing: bool,
}

impl State {
    /// A gyorsítótár kulcsa: más időpont más kép.
    pub fn cache_key(&self, animated: bool) -> Option<u32> {
        (self.preview && animated).then(|| (self.time * 1000.0) as u32)
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui, index: usize) {
    ui.heading("Animáció");
    if app.project.content.textures[index].tex.animation.is_none() {
        app.anim.preview = false;
        if ui.button("Animálttá tesz").on_hover_text("Kulcskockás mozgás az alakzatokon; exportkor képkockákra bomlik").clicked() {
            app.project.content.textures[index].tex.animation = Some(TexAnim::new());
        }
        return;
    }

    let dt = ui.input(|i| i.stable_dt);
    let anim = app.project.content.textures[index].tex.animation.as_mut().unwrap();
    ui.horizontal(|ui| {
        ui.label("Hossz");
        ui.add(DragValue::new(&mut anim.clip.length).range(0.1..=30.0).speed(0.02).suffix(" s"));
        ui.label("fps");
        ui.add(DragValue::new(&mut anim.fps).range(1.0..=60.0).speed(0.1));
    });
    let frames = anim.frames();
    ui.weak(format!("{frames} kocka · az atlaszban {}× magas csík", frames));
    let length = anim.clip.length;
    app.anim.time = app.anim.time.rem_euclid(length.max(0.01));

    ui.horizontal(|ui| {
        ui.checkbox(&mut app.anim.preview, "Előnézet").on_hover_text("A vászon az időpont szerinti állást mutatja (csak olvasható)");
        let label = if app.anim.playing { "⏸" } else { "▶" };
        if ui.button(label).clicked() {
            app.anim.playing = !app.anim.playing;
            app.anim.preview = true;
        }
    });
    if app.anim.playing {
        app.anim.time = (app.anim.time + dt).rem_euclid(length.max(0.01));
        ui.ctx().request_repaint();
    }
    ui.add(egui::Slider::new(&mut app.anim.time, 0.0..=length).text("idő (s)").fixed_decimals(2));

    if let Some(sel) = app.selected
        && sel < app.project.content.textures[index].tex.shapes.len()
    {
        pose_rows(app, ui, index, sel);
    } else {
        ui.weak("Jelölj ki egy alakzatot a mozgatásához.");
    }

    if ui.small_button("Animáció törlése").clicked() {
        app.project.content.textures[index].tex.animation = None;
        app.anim.preview = false;
        app.anim.playing = false;
    }
}

/// A kijelölt alakzat sávjai az aktuális időpontban; a változtatás kulcsot ír.
fn pose_rows(app: &mut App, ui: &mut egui::Ui, index: usize, sel: usize) {
    let time = app.anim.time;
    let tex = &mut app.project.content.textures[index].tex;
    let name = tex.shapes[sel].name.clone();
    if tex.shapes.iter().filter(|s| s.name == name).count() > 1 {
        ui.colored_label(egui::Color32::from_rgb(240, 120, 90), "Több alakzatnak is ez a neve: együtt mozognak (nevezd át).");
    }
    ui.label(format!("{name}: póz"));
    let Some(anim) = tex.animation.as_mut() else { return };
    for (channel, label, speed, axes) in [
        (Channel::Position, "Eltolás (texel)", 0.1, 2),
        (Channel::Rotation, "Forgatás (°)", 0.5, 1),
        (Channel::Scale, "Méret (×)", 0.01, 2),
    ] {
        let clip = &anim.clip;
        let has_key = clip.track(&name, channel).and_then(|t| t.key_at(time, KEY_EPS)).is_some();
        let current = clip.track(&name, channel).map_or(channel.rest(), |t| t.sample(time, clip.length, clip.looping));
        // A forgatást a z komponens viszi (a modell-animációk csatornája), a többi x, y.
        let mut value = if channel == Channel::Rotation { [current.z, 0.0] } else { [current.x, current.y] };
        let mut changed = false;
        let mut toggle = false;
        ui.horizontal(|ui| {
            toggle = ui.small_button(if has_key { "🔑" } else { "+" }).on_hover_text(if has_key { "Kulcs törlése most" } else { "Kulcs a mostani értékkel" }).clicked();
            ui.add_sized([110.0, 18.0], egui::Label::new(label));
            for v in value.iter_mut().take(axes) {
                changed |= ui.add(DragValue::new(v).speed(speed).max_decimals(2)).changed();
            }
        });
        let to_vec = |v: [f32; 2]| match channel {
            Channel::Rotation => Vec3::new(0.0, 0.0, v[0]),
            _ => Vec3::new(v[0], v[1], 0.0),
        };
        if changed || (toggle && !has_key) {
            let at = anim.clip.wrap(time);
            anim.clip.track_mut(&name, channel).set_key(at, to_vec(value), Ease::Smooth, KEY_EPS);
            anim.clip.sort();
        } else if toggle && has_key {
            let track = anim.clip.track_mut(&name, channel);
            if let Some(k) = track.key_at(time, KEY_EPS) {
                track.keys.remove(k);
            }
            anim.clip.sort();
        }
    }
    ui.weak("Egy sáv kulcsai közt a mozgás simán megy; a hurok varrat nélküli: a végén az első kulcs jön.");
}
