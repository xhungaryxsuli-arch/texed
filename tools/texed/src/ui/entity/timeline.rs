//! Alul entitás-módban: az animációk idővonala. Klip kiválasztása (vagy a modell nyugalmi póza),
//! lejátszás, keverés-előnézet (más klipek súllyal, a játék keverőjével), és a kulcsok: részenként
//! egy sor, csatornánként egy-egy rombusz (narancs: forgatás, zöld: eltolás, kék: méret).
//!
//! Kulcs: kattintás: kijelölés és odaugrás · húzás: időben mozgatás (Ctrl: illesztés nélkül) ·
//! jobb klikk: görbe, törlés · Del: a kijelölt törlése. Üres sorban dupla kattintás: kulcs mindenre.
//! Szóköz: lejátszás / megállítás, K: kulcs a kijelölt rész minden csatornájára.

use super::parts::key_all;
use super::{KEY_EPS, State};
use crate::ui::App;
use egui::{Color32, DragValue, Pos2, Rect, Sense, Stroke, pos2, vec2};
use f::engine::{Clip, Ease, EntityModel};

const CHANNEL_COLORS: [Color32; 3] = [Color32::from_rgb(240, 150, 70), Color32::from_rgb(120, 210, 110), Color32::from_rgb(110, 160, 245)];
const ROW: f32 = 22.0;
const RULER: f32 = 20.0;
const LABELS: f32 = 130.0;
/// Az idő illesztése húzáskor (s).
const TIME_SNAP: f32 = 0.05;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(ei) = app.entity.current else {
        ui.weak("Nincs kiválasztott entitás.");
        return;
    };
    advance(app, ui, ei);
    clip_bar(app, ui, ei);
    let Some(ci) = app.entity.clip.filter(|&c| c < app.project.content.entities[ei].model.animations.len()) else {
        ui.weak("Modell-üzemmód: a kockákat és a nyugalmi pózt szerkeszted. Válassz vagy hozz létre egy klipet az animáláshoz.");
        return;
    };
    mix_bar(app, ui, ei, ci);
    egui::ScrollArea::vertical().id_salt("timeline_rows").auto_shrink(false).show(ui, |ui| tracks(app, ui, ei, ci));
    keys(app, ui, ei, ci);
}

/// Lejátszás: az idő léptetése.
fn advance(app: &mut App, ui: &egui::Ui, ei: usize) {
    let s = &mut app.entity;
    let Some(clip) = s.clip.and_then(|c| app.project.content.entities[ei].model.animations.get(c)) else {
        s.playing = false;
        return;
    };
    if !s.playing {
        return;
    }
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    s.time += dt * s.speed;
    if clip.looping {
        s.time = s.time.rem_euclid(clip.length.max(1e-3));
    } else if s.time >= clip.length {
        s.time = clip.length;
        s.playing = false;
    }
    ui.ctx().request_repaint();
}

fn clip_bar(app: &mut App, ui: &mut egui::Ui, ei: usize) {
    let mut key_now = None;
    ui.horizontal_wrapped(|ui| {
        let model = &mut app.project.content.entities[ei].model;
        let s = &mut app.entity;
        let current = s.clip.and_then(|c| model.animations.get(c)).map_or("— modell (nyugalmi póz) —".to_string(), |c| c.name.clone());
        let before = s.clip;
        egui::ComboBox::from_id_salt("clip").width(170.0).selected_text(current).show_ui(ui, |ui| {
            ui.selectable_value(&mut s.clip, None, "— modell (nyugalmi póz) —");
            for (i, c) in model.animations.iter().enumerate() {
                ui.selectable_value(&mut s.clip, Some(i), &c.name);
            }
        });
        if ui.button("+ Klip").clicked() {
            let name = unique_clip_name(model, "anim");
            model.animations.push(Clip::new(name, 1.0));
            s.clip = Some(model.animations.len() - 1);
        }
        if let Some(ci) = s.clip {
            if ui.button("🗐 Másolat").clicked() {
                let mut copy = model.animations[ci].clone();
                copy.name = unique_clip_name(model, &copy.name);
                model.animations.push(copy);
                s.clip = Some(model.animations.len() - 1);
            } else if ui.button("🗑 Törlés").clicked() {
                model.animations.remove(ci);
                s.clip = None;
            }
        }
        if s.clip != before {
            s.time = 0.0;
            s.key = None;
            s.playing = false;
            s.cube = None;
            s.face = None;
        }
        let Some(ci) = s.clip else { return };
        ui.separator();
        let clip = &mut model.animations[ci];
        let mut name = clip.name.clone();
        if ui.add(egui::TextEdit::singleline(&mut name).desired_width(90.0)).changed() {
            let name = crate::doc::project::sanitize(&name);
            if !name.is_empty() {
                clip.name = name;
            }
        }
        ui.add(DragValue::new(&mut clip.length).range(0.05..=60.0).speed(0.01).suffix(" s")).on_hover_text("A klip hossza");
        ui.checkbox(&mut clip.looping, "hurok");
        ui.separator();
        if ui.button("⏮").on_hover_text("Az elejére").clicked() {
            s.time = 0.0;
        }
        let play = if s.playing { "⏸" } else { "▶" };
        if ui.button(play).on_hover_text("Lejátszás / megállítás (Szóköz)").clicked() {
            toggle_play(s, clip);
        }
        ui.add(DragValue::new(&mut s.time).range(0.0..=clip.length).speed(0.01).suffix(" s").max_decimals(2));
        ui.add(DragValue::new(&mut s.speed).range(0.05..=4.0).speed(0.01).prefix("seb. ").suffix("×"));
        ui.separator();
        if let Some(p) = s.part
            && ui.button("🔑 Kulcs").on_hover_text("K: a kijelölt rész minden csatornájára, most").clicked()
        {
            key_now = Some(p);
        }
    });
    if let Some(p) = key_now {
        key_all(app, ei, p);
    }
}

fn toggle_play(s: &mut State, clip: &Clip) {
    s.playing = !s.playing;
    if s.playing && !clip.looping && s.time >= clip.length {
        s.time = 0.0;
    }
}

fn unique_clip_name(model: &EntityModel, base: &str) -> String {
    (1..).map(|i| if i == 1 { base.to_string() } else { format!("{base}_{i}") }).find(|n| model.clip_index(n).is_none()).unwrap()
}

/// Más klipek bekeverése az előnézetbe (pl. séta + bólintás), a játék keverési szabályával.
fn mix_bar(app: &mut App, ui: &mut egui::Ui, ei: usize, ci: usize) {
    let model = &app.project.content.entities[ei].model;
    if model.animations.len() < 2 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Keverés:").on_hover_text("Előnézet: ezek a klipek is futnak, súllyal (a játékban `play` rétegezve)");
        for (i, clip) in model.animations.iter().enumerate().filter(|(i, _)| *i != ci) {
            let pos = app.entity.mix.iter().position(|(c, _)| *c == i);
            let mut on = pos.is_some();
            if ui.checkbox(&mut on, &clip.name).changed() {
                match pos {
                    Some(p) => {
                        app.entity.mix.remove(p);
                    }
                    None => app.entity.mix.push((i, 1.0)),
                }
            }
            if let Some(p) = app.entity.mix.iter().position(|(c, _)| *c == i) {
                ui.add(egui::Slider::new(&mut app.entity.mix[p].1, 0.0..=1.0).show_value(false)).on_hover_text("súly");
            }
        }
    });
}

fn time_to_x(rect: Rect, length: f32, t: f32) -> f32 {
    rect.left() + t / length.max(1e-3) * rect.width()
}

fn x_to_time(rect: Rect, length: f32, x: f32) -> f32 {
    ((x - rect.left()) / rect.width() * length).clamp(0.0, length)
}

fn snap_time(t: f32, ctrl: bool) -> f32 {
    if ctrl { t } else { (t / TIME_SNAP).round() * TIME_SNAP }
}

fn tracks(app: &mut App, ui: &mut egui::Ui, ei: usize, ci: usize) {
    let model = app.project.content.entities[ei].model.clone();
    let clip = &model.animations[ci];
    let length = clip.length;
    let rows = model.parts.len();
    let width = ui.available_width();
    let (response, painter) = ui.allocate_painter(vec2(width, RULER + rows as f32 * ROW + 4.0), Sense::click_and_drag());
    let full = response.rect;
    let area = Rect::from_min_max(pos2(full.left() + LABELS, full.top()), pos2(full.right() - 8.0, full.bottom()));
    let ctrl = ui.input(|i| i.modifiers.command);
    painter.rect_filled(full, 0.0, Color32::from_gray(30));

    // Vonalzó.
    let step = if length > 4.0 { 0.5 } else { 0.1 };
    let mut t = 0.0;
    while t <= length + 1e-4 {
        let x = time_to_x(area, length, t);
        let major = ((t / (step * 5.0)).round() * step * 5.0 - t).abs() < 1e-3;
        painter.line_segment([pos2(x, full.top() + if major { 4.0 } else { 12.0 }), pos2(x, full.bottom())], Stroke::new(1.0, Color32::from_white_alpha(if major { 30 } else { 10 })));
        if major {
            painter.text(pos2(x + 2.0, full.top() + 2.0), egui::Align2::LEFT_TOP, format!("{t:.1}"), egui::FontId::monospace(10.0), Color32::GRAY);
        }
        t += step;
    }

    // Sorok és kulcsok.
    let mut key_spots: Vec<(Pos2, usize, usize, usize)> = Vec::new(); // (hely, rész, sáv, kulcs)
    for (pi, part) in model.parts.iter().enumerate() {
        let y = full.top() + RULER + pi as f32 * ROW;
        let row = Rect::from_min_size(pos2(full.left(), y), vec2(full.width(), ROW));
        if app.entity.part == Some(pi) {
            painter.rect_filled(row, 0.0, Color32::from_rgba_unmultiplied(255, 200, 60, 20));
        }
        painter.text(pos2(full.left() + 6.0, y + ROW / 2.0), egui::Align2::LEFT_CENTER, &part.name, egui::FontId::proportional(13.0), Color32::from_gray(200));
        for (ti, track) in clip.tracks.iter().enumerate().filter(|(_, t)| t.part == part.name) {
            let ch = track.channel as usize;
            let ky = y + ROW / 2.0 + (ch as f32 - 1.0) * 6.0;
            for (ki, key) in track.keys.iter().enumerate() {
                let p = pos2(time_to_x(area, length, key.time), ky);
                let selected = app.entity.key == Some((ti, ki));
                diamond(&painter, p, if selected { 6.0 } else { 4.5 }, CHANNEL_COLORS[ch], selected, key.ease);
                key_spots.push((p, pi, ti, ki));
            }
        }
    }
    // Lejátszófej.
    let x = time_to_x(area, length, clip.wrap(app.entity.time));
    painter.line_segment([pos2(x, full.top()), pos2(x, full.bottom())], Stroke::new(1.5, Color32::from_rgb(255, 90, 90)));

    let pointer = response.interact_pointer_pos();
    let near_key = |p: Pos2| key_spots.iter().filter(|k| k.0.distance(p) < 8.0).min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p))).copied();
    let row_of = |p: Pos2| (((p.y - full.top() - RULER) / ROW).floor() as isize).try_into().ok().filter(|&r: &usize| r < rows);

    // Kulcs húzása / vonalzó húzása.
    if response.drag_started()
        && let Some(p) = ui.input(|i| i.pointer.press_origin())
    {
        if let Some((_, pi, ti, ki)) = near_key(p) {
            app.entity.key = Some((ti, ki));
            app.entity.part = Some(pi);
        } else {
            app.entity.key = None;
        }
    }
    if response.dragged()
        && let Some(p) = pointer
    {
        match app.entity.key {
            Some((ti, ki)) if response.drag_started() || ui.input(|i| i.pointer.primary_down()) => {
                let t = snap_time(x_to_time(area, length, p.x), ctrl);
                move_key(app, ei, ci, ti, ki, t);
            }
            _ => app.entity.time = snap_time(x_to_time(area, length, p.x), ctrl),
        }
    }
    if response.clicked()
        && let Some(p) = pointer
    {
        match near_key(p) {
            Some((kp, pi, ti, ki)) => {
                app.entity.key = Some((ti, ki));
                app.entity.part = Some(pi);
                app.entity.time = x_to_time(area, length, kp.x);
            }
            None => {
                app.entity.key = None;
                app.entity.time = snap_time(x_to_time(area, length, p.x), ctrl);
                if let Some(r) = row_of(p) {
                    app.entity.select_part(Some(r));
                }
            }
        }
    }
    if response.double_clicked()
        && let Some(p) = pointer
        && near_key(p).is_none()
        && let Some(r) = row_of(p)
    {
        app.entity.select_part(Some(r));
        app.entity.time = snap_time(x_to_time(area, length, p.x), ctrl);
        key_all(app, ei, r);
    }
    response.context_menu(|ui| key_menu(app, ui, ei, ci));
}

fn diamond(painter: &egui::Painter, c: Pos2, r: f32, color: Color32, selected: bool, ease: Ease) {
    let pts = vec![pos2(c.x, c.y - r), pos2(c.x + r, c.y), pos2(c.x, c.y + r), pos2(c.x - r, c.y)];
    let stroke = Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { Color32::WHITE } else { Color32::BLACK });
    // A lépcsős kulcs üres: ott ugrik az érték.
    let fill = if ease == Ease::Step { Color32::from_gray(30) } else { color };
    painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
}

/// Kulcs áthelyezése időben; a kijelölés követi a rendezés után.
fn move_key(app: &mut App, ei: usize, ci: usize, ti: usize, ki: usize, time: f32) {
    let Some(track) = app.project.content.entities[ei].model.animations[ci].tracks.get_mut(ti) else { return };
    let Some(key) = track.keys.get_mut(ki) else { return };
    if (key.time - time).abs() < 1e-6 {
        return;
    }
    // Ugyanoda nem kerülhet két kulcs.
    if track.keys.iter().enumerate().any(|(i, k)| i != ki && (k.time - time).abs() <= KEY_EPS) {
        return;
    }
    track.keys[ki].time = time;
    let moved = track.keys[ki];
    track.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
    let new_index = track.keys.iter().position(|k| *k == moved).unwrap_or(ki);
    app.entity.key = Some((ti, new_index));
    app.entity.time = time;
}

fn key_menu(app: &mut App, ui: &mut egui::Ui, ei: usize, ci: usize) {
    let Some((ti, ki)) = app.entity.key else {
        ui.weak("Nincs kijelölt kulcs");
        return;
    };
    let clip = &mut app.project.content.entities[ei].model.animations[ci];
    let Some(key) = clip.tracks.get_mut(ti).and_then(|t| t.keys.get_mut(ki)) else { return };
    ui.label("Görbe a következő kulcsig:");
    for (ease, name) in Ease::ALL.iter().zip(["lineáris", "lassuló (sima)", "lépcső", "spline (folyamatos)"]) {
        if ui.radio_value(&mut key.ease, *ease, name).clicked() {
            ui.close();
        }
    }
    ui.separator();
    if ui.button("Kulcs törlése").clicked() {
        delete_key(app, ei, ci);
        ui.close();
    }
}

fn delete_key(app: &mut App, ei: usize, ci: usize) {
    let Some((ti, ki)) = app.entity.key.take() else { return };
    let clip = &mut app.project.content.entities[ei].model.animations[ci];
    if let Some(track) = clip.tracks.get_mut(ti)
        && ki < track.keys.len()
    {
        track.keys.remove(ki);
    }
    clip.sort();
}

fn keys(app: &mut App, ui: &egui::Ui, ei: usize, ci: usize) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let pressed = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
    if pressed(egui::Key::Space) {
        let clip = app.project.content.entities[ei].model.animations[ci].clone();
        toggle_play(&mut app.entity, &clip);
    }
    if pressed(egui::Key::K)
        && let Some(p) = app.entity.part
    {
        key_all(app, ei, p);
    }
    if (pressed(egui::Key::Delete) || pressed(egui::Key::Backspace)) && app.entity.key.is_some() {
        delete_key(app, ei, ci);
    }
}
