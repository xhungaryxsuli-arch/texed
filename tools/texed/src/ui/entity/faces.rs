//! A kijelölt kocka oldalainak textúrázása: oldalanként textúra, forgatás, tükrözés, a textúra egy
//! része. Új textúra is készíthető az oldalak méretéből (texel / egység sűrűséggel): oldalanként
//! külön, vagy egy kiterített doboz-textúra, amin minden oldal a saját téglalapját kapja.

use super::side_name;
use crate::doc::Texture;
use crate::doc::shape::Shape;
use crate::ui::App;
use egui::DragValue;
use f::engine::{Cube, FaceTex, Side};

pub fn show(app: &mut App, ui: &mut egui::Ui, ei: usize, p: usize, c: usize) {
    ui.heading("Oldalak");
    let names: Vec<String> = app.project.content.textures.iter().map(|e| e.name.clone()).collect();
    let mut goto = None;
    {
        let cube = &mut app.project.content.entities[ei].model.parts[p].cubes[c];
        ui.horizontal(|ui| {
            ui.label("Mind");
            let mut all = String::new();
            if texture_combo(ui, "faces_all", &mut all, &names) {
                for face in cube.faces.iter_mut().flatten() {
                    face.texture = all.clone();
                    face.rect = None;
                }
            }
        });
        egui::Grid::new("faces").num_columns(5).spacing([6.0, 3.0]).show(ui, |ui| {
            for side in Side::ALL {
                let selected = app.entity.face == Some(side);
                if ui.selectable_label(selected, side_name(side)).clicked() {
                    app.entity.face = Some(side);
                }
                let face = &mut cube.faces[side as usize];
                let mut on = face.is_some();
                if ui.checkbox(&mut on, "").on_hover_text("Rajzolódjon-e ez az oldal").changed() {
                    *face = on.then(|| FaceTex::new(names.first().cloned().unwrap_or_default()));
                }
                match face {
                    Some(tex) => {
                        texture_combo(ui, ("face", side as usize), &mut tex.texture, &names);
                        ui.horizontal(|ui| {
                            if ui.small_button(format!("↻{}", tex.rotation as u32 * 90)).on_hover_text("Forgatás 90°-kal").clicked() {
                                tex.rotation = (tex.rotation + 1) % 4;
                            }
                            ui.toggle_value(&mut tex.mirror, "⬌").on_hover_text("Tükrözés");
                        });
                        if ui.small_button("✏").on_hover_text("A textúra szerkesztése").clicked() {
                            goto = Some(tex.texture.clone());
                        }
                    }
                    None => {
                        ui.weak("—");
                        ui.label("");
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
    }
    if let Some(name) = goto {
        app.goto_texture(&name);
        return;
    }
    selected_face(app, ui, ei, p, c);
    ui.separator();
    generators(app, ui, ei, p, c);
}

fn texture_combo(ui: &mut egui::Ui, id: impl egui::AsIdSalt, value: &mut String, names: &[String]) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).width(120.0).selected_text(value.as_str()).show_ui(ui, |ui| {
        for name in names {
            changed |= ui.selectable_value(value, name.clone(), name).changed();
        }
    });
    changed
}

/// A kijelölt oldal textúra-téglalapja.
fn selected_face(app: &mut App, ui: &mut egui::Ui, ei: usize, p: usize, c: usize) {
    let Some(side) = app.entity.face else {
        ui.weak("Kattints egy oldalra (itt vagy a 3D nézetben) a részleteihez.");
        return;
    };
    let density = app.entity.density;
    let cube = &app.project.content.entities[ei].model.parts[p].cubes[c];
    let [fw, fh] = cube.face_size(side);
    let Some(tex) = cube.faces[side as usize].clone() else { return };
    let tex_size = app.project.texture_index(&tex.texture).map(|i| app.project.content.textures[i].tex.size);
    ui.label(format!("{}: {fw}×{fh} egység", side_name(side)));
    if let Some([tw, th]) = tex_size {
        let ideal = [(fw * density).round(), (fh * density).round()];
        let used = tex.rect.map_or([tw as f32, th as f32], |r| [r[2], r[3]]);
        let note = if used == ideal { "pontos texel-sűrűség".to_string() } else { format!("{}×{} lenne pontos", ideal[0], ideal[1]) };
        ui.weak(format!("textúra: {tw}×{th}, használt rész: {}×{} ({note})", used[0], used[1]));
    }
    let face = app.project.content.entities[ei].model.parts[p].cubes[c].faces[side as usize].as_mut().unwrap();
    ui.horizontal(|ui| {
        let mut part = face.rect.is_some();
        if ui.checkbox(&mut part, "A textúra része").on_hover_text("Csak egy téglalap a textúrából (pl. doboz-textúránál)").changed() {
            face.rect = part.then(|| {
                let [tw, th] = tex_size.unwrap_or([16, 16]);
                [0.0, 0.0, tw as f32, th as f32]
            });
        }
    });
    if let Some(r) = &mut face.rect {
        ui.horizontal(|ui| {
            for (label, v) in ["x", "y", "sz", "m"].iter().zip(r.iter_mut()) {
                ui.add(DragValue::new(v).speed(0.25).prefix(format!("{label} ")).max_decimals(2));
            }
        });
    }
}

fn generators(app: &mut App, ui: &mut egui::Ui, ei: usize, p: usize, c: usize) {
    ui.horizontal(|ui| {
        ui.label("Új textúra");
        ui.add(DragValue::new(&mut app.entity.density).range(0.25..=8.0).speed(0.05).suffix(" texel/egység"))
            .on_hover_text("Az új textúrák felbontása: ennyi texel jut egy modell-egységre (1 egység = 1/16 blokk)");
    });
    ui.horizontal_wrapped(|ui| {
        let face = app.entity.face;
        if ui.add_enabled(face.is_some(), egui::Button::new("a kijelölt oldalnak")).clicked()
            && let Some(side) = face
        {
            new_face_texture(app, ei, p, c, side);
        }
        if ui.button("oldalanként").on_hover_text("Minden rajzolt oldal saját, pontos méretű textúrát kap").clicked() {
            for side in Side::ALL {
                if app.project.content.entities[ei].model.parts[p].cubes[c].faces[side as usize].is_some() {
                    new_face_texture(app, ei, p, c, side);
                }
            }
        }
        if ui.button("kiterített doboz").on_hover_text("Egy textúra az egész kockának, oldalanként egy-egy téglalappal").clicked() {
            box_texture(app, ei, p, c);
        }
    });
}

fn texel_size(v: f32, density: f32) -> u32 {
    ((v * density).round() as u32).clamp(1, Texture::MAX_SIDE)
}

fn base_name(app: &App, ei: usize, p: usize) -> String {
    let e = &app.project.content.entities[ei];
    format!("{}_{}", e.name, e.model.parts[p].name)
}

fn new_face_texture(app: &mut App, ei: usize, p: usize, c: usize, side: Side) {
    let density = app.entity.density;
    let cube = &app.project.content.entities[ei].model.parts[p].cubes[c];
    let [w, h] = cube.face_size(side);
    let size = [texel_size(w, density), texel_size(h, density)];
    let name = format!("{}_{}", base_name(app, ei, p), side.letter());
    let index = app.project.add_texture(&name, Texture::with_background(size, app.paint));
    let name = app.project.content.textures[index].name.clone();
    if let Some(face) = &mut app.project.content.entities[ei].model.parts[p].cubes[c].faces[side as usize] {
        face.texture = name.clone();
        face.rect = None;
        face.rotation = 0;
    }
    app.status = format!("új textúra: {name} ({}×{})", size[0], size[1]);
}

/// Az oldalak helye a kiterített textúrán: (x, y, szélesség, magasság) texelben.
///
/// ```text
///         [teteje][alja ]
/// [nyugat][dél   ][kelet][észak]
/// ```
/// Így a szomszédos oldalak élei a textúrán is szomszédosak (dél = elöl).
pub fn box_layout(cube: &Cube, density: f32) -> ([u32; 2], [[u32; 4]; 6]) {
    let t = |v: f32| if v <= 0.0 { 0 } else { texel_size(v, density) };
    let (w, h, d) = (t(cube.size[0]), t(cube.size[1]), t(cube.size[2]));
    let mut r = [[0; 4]; 6];
    r[Side::Top as usize] = [d, 0, w, d];
    r[Side::Bottom as usize] = [d + w, 0, w, d];
    r[Side::West as usize] = [0, d, d, h];
    r[Side::South as usize] = [d, d, w, h];
    r[Side::East as usize] = [d + w, d, d, h];
    r[Side::North as usize] = [2 * d + w, d, w, h];
    ([(2 * d + 2 * w).max(1), (d + h).max(1)], r)
}

fn box_texture(app: &mut App, ei: usize, p: usize, c: usize) {
    let density = app.entity.density;
    let cube = app.project.content.entities[ei].model.parts[p].cubes[c].clone();
    let (size, rects) = box_layout(&cube, density);
    let mut tex = Texture::new(size);
    let shade = |k: f32| {
        let [r, g, b, a] = app.paint;
        [(r as f32 * k).min(255.0) as u8, (g as f32 * k).min(255.0) as u8, (b as f32 * k).min(255.0) as u8, a]
    };
    for side in Side::ALL {
        let [x, y, w, h] = rects[side as usize];
        if cube.faces[side as usize].is_none() || w == 0 || h == 0 {
            continue;
        }
        let k = match side {
            Side::Top => 1.15,
            Side::Bottom => 0.75,
            Side::North | Side::South => 1.0,
            Side::East | Side::West => 0.9,
        };
        let rect = egui::Rect::from_min_size(egui::pos2(x as f32, y as f32), egui::vec2(w as f32, h as f32));
        let mut shape = Shape::rect(side_name(side), rect);
        shape.color = Some(shade(k));
        tex.shapes.push(shape);
    }
    let index = app.project.add_texture(&base_name(app, ei, p), tex);
    let name = app.project.content.textures[index].name.clone();
    let cube = &mut app.project.content.entities[ei].model.parts[p].cubes[c];
    for side in Side::ALL {
        let [x, y, w, h] = rects[side as usize];
        if let Some(face) = &mut cube.faces[side as usize] {
            face.texture = name.clone();
            face.rotation = 0;
            face.rect = Some([x as f32, y as f32, w as f32, h as f32]);
            // A lap hátoldala ugyanazt a képet mutatja (tükrözve).
            if cube.size[2] == 0.0 && side == Side::North {
                let [sx, sy, sw, sh] = rects[Side::South as usize];
                face.rect = Some([sx as f32, sy as f32, sw as f32, sh as f32]);
            }
        }
    }
    app.status = format!("új doboz-textúra: {name} ({}×{}); a texed-ben festheted", size[0], size[1]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_layout_tiles_without_overlap() {
        let cube = Cube::new([0.0; 3], [8.0, 6.0, 4.0], "t");
        let (size, r) = box_layout(&cube, 1.0);
        assert_eq!(size, [24, 10]);
        assert_eq!(r[Side::South as usize], [4, 4, 8, 6]);
        assert_eq!(r[Side::North as usize], [16, 4, 8, 6]);
        for (i, a) in r.iter().enumerate() {
            assert!(a[0] + a[2] <= size[0] && a[1] + a[3] <= size[1]);
            for b in &r[i + 1..] {
                let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
                assert!(apart, "{a:?} {b:?}");
            }
        }
        let (plane, _) = box_layout(&Cube::plane([0.0; 3], [4.0, 4.0], "t"), 2.0);
        assert_eq!(plane, [16, 8]);
    }
}
