//! Jobb oldal entitás-módban: az entitás, a részek fája (kockákkal), a kijelölt rész és kocka
//! tulajdonságai. Animáció-üzemmódban a rész helyett a póza szerkeszthető (kulcsot ír).

use super::{KEY_EPS, clip_value, descendants, set_key, tidy};
use crate::ui::App;
use bevy_math::Vec3;
use egui::{DragValue, RichText};
use f::engine::{Channel, Cube, EntityModel, ModelKind, Part};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(ei) = app.entity.current else {
        ui.label("Nincs kiválasztott entitás.");
        return;
    };
    header(app, ui, ei);
    ui.separator();
    if app.project.content.entities[ei].model.kind == ModelKind::Prism {
        prism(app, ui, ei);
        return;
    }
    tree(app, ui, ei);
    ui.separator();
    let Some(part) = app.entity.part.filter(|&p| p < app.project.content.entities[ei].model.parts.len()) else {
        ui.weak("Válassz részt a fában vagy a 3D nézetben.");
        return;
    };
    if app.entity.clip.is_some() {
        pose_editor(app, ui, ei, part);
    } else {
        part_editor(app, ui, ei, part);
    }
    if let Some(cube) = app.entity.cube.filter(|&c| c < app.project.content.entities[ei].model.parts[part].cubes.len()) {
        ui.separator();
        cube_editor(app, ui, ei, part, cube);
        ui.separator();
        super::faces::show(app, ui, ei, part, cube);
    }
}

/// Prism: egyetlen doboz; csak a mérete és az oldalai szerkeszthetők. A doboz sarka és a rész
/// forgáspontja mindig az origóban marad (a 3D nézet gizmója sem tolhatja el).
fn prism(app: &mut App, ui: &mut egui::Ui, ei: usize) {
    let model = &mut app.project.content.entities[ei].model;
    let [part] = model.parts.as_mut_slice() else {
        ui.colored_label(egui::Color32::from_rgb(240, 120, 90), "A Prismnek pontosan egy része kell legyen.");
        return;
    };
    if part.cubes.is_empty() {
        part.cubes.push(Cube::new([0.0; 3], [16.0; 3], ""));
    }
    part.cubes.truncate(1);
    part.pivot = [0.0; 3];
    part.rotation = [0.0; 3];
    part.parent = None;
    let cube = &mut part.cubes[0];
    cube.from = [0.0; 3];
    cube.rotation = [0.0; 3];
    ui.heading("Méret");
    vec3_row(ui, "Méret", &mut cube.size, 0.1, "");
    cube.size = cube.size.map(|v| v.max(0.1));
    ui.horizontal(|ui| {
        ui.label("Gyors:");
        for (label, size) in [("teli", [16.0, 16.0, 16.0]), ("lap ½", [16.0, 8.0, 16.0]), ("lap ¼", [16.0, 4.0, 16.0]), ("oszlop", [4.0, 16.0, 4.0])] {
            if ui.small_button(label).clicked() {
                cube.size = size;
            }
        }
    });
    ui.weak("Egység: 1/16 blokk. A tető +Y felé néz; a rönk „felfelé” állását a játék forgatja.");
    app.entity.part = Some(0);
    app.entity.cube = Some(0);
    ui.separator();
    super::faces::show(app, ui, ei, 0, 0);
}

fn header(app: &mut App, ui: &mut egui::Ui, ei: usize) {
    ui.heading("Entitás");
    let mut name = app.project.content.entities[ei].name.clone();
    ui.horizontal(|ui| {
        ui.label("Név");
        let edit = ui.text_edit_singleline(&mut name);
        if edit.lost_focus() && name != app.project.content.entities[ei].name {
            match app.project.rename_entity(ei, &name) {
                Ok(i) => app.entity.current = Some(i),
                Err(e) => app.status = e,
            }
        }
    });
    let Some(ei) = app.entity.current else { return };
    let kind = app.project.content.entities[ei].model.kind;
    ui.horizontal(|ui| {
        ui.label("Fajta");
        let animations = !app.project.content.entities[ei].model.animations.is_empty();
        ui.add_enabled_ui(kind != ModelKind::Prism, |ui| {
            egui::ComboBox::from_id_salt("model_kind").selected_text(kind.name()).show_ui(ui, |ui| {
                for k in [ModelKind::Entity, ModelKind::Block] {
                    let allowed = k == ModelKind::Entity || !animations;
                    let r = ui.add_enabled(allowed, egui::Button::selectable(kind == k, k.name()));
                    if r.on_disabled_hover_text("Előbb töröld az animációkat").clicked() {
                        app.project.content.entities[ei].model.kind = k;
                        app.entity.clip = None;
                    }
                }
            });
        });
        if kind == ModelKind::Prism {
            ui.weak("(a Prism fajtája nem váltható)");
        }
    });
    let entity = &app.project.content.entities[ei];
    let faces: usize = entity.model.parts.iter().flat_map(|p| &p.cubes).map(|c| c.faces.iter().flatten().count()).sum();
    ui.weak(format!("{} rész · {} oldal · {} animáció · fájl: entities/{}.ent", entity.model.parts.len(), faces, entity.model.animations.len(), entity.name));
    for p in app.project.entity_problems(entity) {
        ui.colored_label(egui::Color32::from_rgb(240, 120, 90), p);
    }
}

/// A részek fája: gyökerek, alattuk a gyerekek és a kockák; fölötte a műveletek.
fn tree(app: &mut App, ui: &mut egui::Ui, ei: usize) {
    ui.horizontal_wrapped(|ui| {
        ui.heading("Részek");
        if ui.small_button("+ Rész").on_hover_text("Új rész (csont) a kijelölt alá").clicked() {
            add_part(app, ei);
        }
        {
            if ui.small_button("+ Kocka").clicked() {
                add_cube(app, ei, false);
            }
            if ui.small_button("+ Lap").on_hover_text("Két oldalú, nulla vastag lap (fű, farok, szárny)").clicked() {
                add_cube(app, ei, true);
            }
            if ui.small_button("🗐").on_hover_text("Másolat (kocka vagy rész)").clicked() {
                duplicate(app, ei);
            }
            if ui.small_button("🗑").on_hover_text("Törlés (kocka vagy rész; a gyerekek a szülőre kerülnek)").clicked() {
                delete(app, ei);
            }
        }
    });
    let model = &app.project.content.entities[ei].model;
    let mut clicked: Option<(usize, Option<usize>)> = None;
    let mut menu: Option<(usize, Option<usize>, Act)> = None;
    let roots: Vec<usize> = (0..model.parts.len())
        .filter(|&i| model.parts[i].parent.as_ref().is_none_or(|p| model.part_index(p).is_none()))
        .collect();
    ui.scope(|ui| {
        let mut stack: Vec<(usize, usize)> = roots.iter().rev().map(|&r| (r, 0)).collect();
        let mut seen = vec![false; model.parts.len()];
        while let Some((p, depth)) = stack.pop() {
            if std::mem::replace(&mut seen[p], true) {
                continue;
            }
            let part = &model.parts[p];
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 14.0);
                let selected = app.entity.part == Some(p) && app.entity.cube.is_none();
                let keyed = app.entity.clip.and_then(|c| model.animations.get(c)).is_some_and(|c| c.tracks.iter().any(|t| t.part == part.name));
                let text = format!("{} {}", if keyed { "🔑" } else { "•" }, part.name);
                let r = ui.selectable_label(selected, text);
                if r.clicked() {
                    clicked = Some((p, None));
                }
                r.context_menu(|ui| {
                    if let Some(a) = context_items(ui, false) {
                        menu = Some((p, None, a));
                    }
                });
            });
            {
                for (ci, cube) in part.cubes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_space(depth as f32 * 14.0 + 18.0);
                        let kind = if cube.is_plane() { "⬜" } else { "▣" };
                        let name = if cube.name.is_empty() { format!("{kind} #{ci}") } else { format!("{kind} {}", cube.name) };
                        let size = cube.size.map(|v| format!("{v}")).join("×");
                        let selected = app.entity.part == Some(p) && app.entity.cube == Some(ci);
                        let r = ui.selectable_label(selected, format!("{name}  {size}"));
                        if r.clicked() {
                            clicked = Some((p, Some(ci)));
                        }
                        r.context_menu(|ui| {
                            if let Some(a) = context_items(ui, true) {
                                menu = Some((p, Some(ci), a));
                            }
                        });
                    });
                }
            }
            for (j, child) in model.parts.iter().enumerate().rev() {
                if child.parent.as_ref() == Some(&part.name) {
                    stack.push((j, depth + 1));
                }
            }
        }
    });
    if let Some((p, cube)) = clicked {
        app.entity.part = Some(p);
        app.entity.cube = cube;
        app.entity.face = None;
    }
    if let Some((p, cube, act)) = menu {
        app.entity.part = Some(p);
        app.entity.cube = cube;
        app.entity.face = None;
        match act {
            Act::AddPart => add_part(app, ei),
            Act::AddCube => add_cube(app, ei, false),
            Act::AddPlane => add_cube(app, ei, true),
            Act::Duplicate => duplicate(app, ei),
            Act::Delete => delete(app, ei),
        }
        ui.ctx().request_repaint();
    }
}

#[derive(Clone, Copy)]
enum Act {
    AddPart,
    AddCube,
    AddPlane,
    Duplicate,
    Delete,
}

/// A fa soraihoz tartozó jobb klikk menü; a kiválasztott műveletet adja vissza.
fn context_items(ui: &mut egui::Ui, is_cube: bool) -> Option<Act> {
    let mut out = None;
    if !is_cube {
        if ui.button("+ Rész alá").clicked() {
            out = Some(Act::AddPart);
        }
        if ui.button("+ Kocka").clicked() {
            out = Some(Act::AddCube);
        }
        if ui.button("+ Lap").clicked() {
            out = Some(Act::AddPlane);
        }
        ui.separator();
    }
    if ui.button("🗐 Másolat").clicked() {
        out = Some(Act::Duplicate);
    }
    if ui.button("🗑 Törlés").clicked() {
        out = Some(Act::Delete);
    }
    if out.is_some() {
        ui.close();
    }
    out
}

fn unique_part_name(model: &EntityModel, base: &str) -> String {
    (1..).map(|i| if i == 1 { base.to_string() } else { format!("{base}_{i}") }).find(|n| model.part_index(n).is_none()).unwrap()
}

fn default_texture(app: &App, ei: usize) -> String {
    let model = &app.project.content.entities[ei].model;
    model.textures().into_iter().next().or_else(|| app.project.content.textures.first().map(|e| e.name.clone())).unwrap_or_default()
}

fn add_part(app: &mut App, ei: usize) {
    let parent = app.entity.part;
    let model = &mut app.project.content.entities[ei].model;
    let name = unique_part_name(model, "resz");
    let parent_name = parent.map(|p| model.parts[p].name.clone());
    model.parts.push(Part::new(name, parent_name, [0.0, if parent.is_some() { 0.0 } else { 8.0 }, 0.0]));
    app.entity.select_part(Some(model.parts.len() - 1));
}

fn add_cube(app: &mut App, ei: usize, plane: bool) {
    if app.entity.part.is_none() {
        add_part(app, ei);
    }
    let Some(p) = app.entity.part else { return };
    let tex = default_texture(app, ei);
    let cube = if plane { Cube::plane([-4.0, -4.0, 0.0], [8.0, 8.0], &tex) } else { Cube::new([-2.0, -2.0, -2.0], [4.0, 4.0, 4.0], &tex) };
    let cubes = &mut app.project.content.entities[ei].model.parts[p].cubes;
    cubes.push(cube);
    app.entity.cube = Some(cubes.len() - 1);
    app.entity.face = None;
}

fn duplicate(app: &mut App, ei: usize) {
    let Some(p) = app.entity.part else { return };
    let model = &mut app.project.content.entities[ei].model;
    match app.entity.cube {
        Some(c) => {
            let mut copy = model.parts[p].cubes[c].clone();
            copy.from[0] += 1.0;
            model.parts[p].cubes.push(copy);
            app.entity.cube = Some(model.parts[p].cubes.len() - 1);
        }
        None => {
            let mut copy = model.parts[p].clone();
            copy.name = unique_part_name(model, &copy.name);
            model.parts.push(copy);
            app.entity.select_part(Some(model.parts.len() - 1));
        }
    }
}

fn delete(app: &mut App, ei: usize) {
    let Some(p) = app.entity.part else { return };
    let model = &mut app.project.content.entities[ei].model;
    match app.entity.cube {
        Some(c) => {
            model.parts[p].cubes.remove(c);
            app.entity.cube = None;
            app.entity.face = None;
        }
        None => {
            model.remove_part(p);
            app.entity.select_part(None);
        }
    }
}

fn vec3_row(ui: &mut egui::Ui, label: &str, v: &mut [f32; 3], speed: f64, suffix: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([70.0, 18.0], egui::Label::new(label));
        for (axis, value) in ["x", "y", "z"].iter().zip(v.iter_mut()) {
            changed |= ui.add(DragValue::new(value).speed(speed).prefix(format!("{axis} ")).suffix(suffix).max_decimals(2)).changed();
        }
    });
    changed
}

fn part_editor(app: &mut App, ui: &mut egui::Ui, ei: usize, p: usize) {
    ui.heading("Rész");
    let model = &mut app.project.content.entities[ei].model;
    let mut name = model.parts[p].name.clone();
    ui.horizontal(|ui| {
        ui.label("Név");
        let edit = ui.text_edit_singleline(&mut name);
        let name = crate::doc::project::sanitize(&name);
        if edit.lost_focus() && !name.is_empty() && name != model.parts[p].name {
            if model.part_index(&name).is_some() {
                app.status = format!("már van `{name}` rész");
            } else {
                model.rename_part(p, &name);
            }
        }
    });
    let blocked = descendants(model, p);
    let current = model.parts[p].parent.clone();
    ui.horizontal(|ui| {
        ui.label("Szülő");
        egui::ComboBox::from_id_salt("part_parent").selected_text(current.as_deref().unwrap_or("(gyökér)")).show_ui(ui, |ui| {
            if ui.selectable_label(current.is_none(), "(gyökér)").clicked() {
                model.parts[p].parent = None;
            }
            for (j, other) in model.parts.clone().iter().enumerate() {
                if !blocked.contains(&j) && ui.selectable_label(current.as_ref() == Some(&other.name), &other.name).clicked() {
                    model.parts[p].parent = Some(other.name.clone());
                }
            }
        });
    });
    let part = &mut model.parts[p];
    vec3_row(ui, "Forgáspont", &mut part.pivot, 0.1, "");
    vec3_row(ui, "Forgatás", &mut part.rotation, 0.5, "°");
    ui.weak("A forgáspont a szülőéhez képest van; a kockák a rész forgáspontjához.");
}

fn cube_editor(app: &mut App, ui: &mut egui::Ui, ei: usize, p: usize, c: usize) {
    let cube = &mut app.project.content.entities[ei].model.parts[p].cubes[c];
    ui.heading(if cube.is_plane() { "Lap" } else { "Kocka" });
    ui.horizontal(|ui| {
        ui.label("Név");
        ui.text_edit_singleline(&mut cube.name);
    });
    vec3_row(ui, "Sarok", &mut cube.from, 0.1, "");
    if vec3_row(ui, "Méret", &mut cube.size, 0.1, "") {
        cube.size = cube.size.map(|v| v.max(0.0));
    }
    vec3_row(ui, "Forgatás", &mut cube.rotation, 0.5, "°");
    ui.horizontal(|ui| {
        if ui.small_button("Forgáspont köré").on_hover_text("A rész forgáspontja a kocka közepe legyen").clicked() {
            cube.from = cube.size.map(|v| -v / 2.0);
        }
        if ui.small_button("Talpra").on_hover_text("A kocka alja a forgáspont magasságában").clicked() {
            cube.from[1] = 0.0;
        }
    });
}

/// Animáció-üzemmód: a rész póza az aktuális időpontban, csatornánként; a változtatás kulcsot ír.
fn pose_editor(app: &mut App, ui: &mut egui::Ui, ei: usize, p: usize) {
    let Some(ci) = app.entity.clip else { return };
    let model = &app.project.content.entities[ei].model;
    let name = model.parts[p].name.clone();
    let Some(clip) = model.animations.get(ci) else { return };
    let time = clip.wrap(app.entity.time);
    ui.heading(format!("{name}: póz"));
    ui.label(RichText::new(format!("{} · {time:.2} s", clip.name)).color(egui::Color32::from_rgb(255, 150, 90)));
    for (channel, label, speed, suffix) in [
        (Channel::Rotation, "Forgatás", 0.5, "°"),
        (Channel::Position, "Eltolás", 0.1, ""),
        (Channel::Scale, "Méret", 0.01, "×"),
    ] {
        let model = &app.project.content.entities[ei].model;
        let clip = &model.animations[ci];
        let has_key = clip.track(&name, channel).and_then(|t| t.key_at(time, KEY_EPS)).is_some();
        let mut value = clip_value(&app.entity, model, p, channel).to_array();
        let mut changed = false;
        let mut toggle = false;
        ui.horizontal(|ui| {
            let icon = if has_key { "🔑" } else { "+" };
            let hint = if has_key { "Kulcs törlése ebben az időpontban" } else { "Kulcs a mostani értékkel" };
            toggle = ui.small_button(icon).on_hover_text(hint).clicked();
            changed = vec3_row(ui, label, &mut value, speed, suffix);
        });
        let model = &mut app.project.content.entities[ei].model;
        if changed || (toggle && !has_key) {
            set_key(&app.entity, model, p, channel, tidy(Vec3::from_array(value)));
        } else if toggle && has_key {
            let track = model.animations[ci].track_mut(&name, channel);
            if let Some(k) = track.key_at(time, KEY_EPS) {
                track.keys.remove(k);
            }
            model.animations[ci].sort();
        }
    }
    ui.horizontal(|ui| {
        if ui.button("🔑 Kulcs mindenre").on_hover_text("K: mindhárom csatorna kulcsa most").clicked() {
            key_all(app, ei, p);
        }
    });
    ui.weak("A 3D nézetben a gizmó is kulcsot ír. A 🔑 jelű részeknek van sávjuk ebben a klipben.");
}

/// A rész mindhárom csatornájára kulcs az aktuális értékkel.
pub fn key_all(app: &mut App, ei: usize, p: usize) {
    for channel in Channel::ALL {
        let value = clip_value(&app.entity, &app.project.content.entities[ei].model, p, channel);
        set_key(&app.entity, &mut app.project.content.entities[ei].model, p, channel, tidy(value));
    }
}
