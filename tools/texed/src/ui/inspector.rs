//! Jobb oldal, felül: a textúra beállításai, a rétegek (alakzatok) és a kijelölt alakzat csatornái.

use super::App;
use crate::doc::Texture;
use crate::doc::raster::{MAX_LEVELS, rasterize};
use crate::doc::shape::{NormalMode, Shape};
use egui::{DragValue, Slider};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(index) = app.current else {
        ui.label("Nincs kiválasztott textúra.");
        return;
    };
    texture_settings(app, ui, index);
    ui.separator();
    super::anim::show(app, ui, index);
    ui.separator();
    layers(app, ui);
    ui.separator();
    if let Some(sel) = app.selected {
        ui.heading("Alakzat");
        let shape = &mut app.project.content.textures[index].tex.shapes[sel];
        ui.horizontal(|ui| {
            ui.label("Név");
            ui.text_edit_singleline(&mut shape.name);
        });
        color_row(app, ui, index, sel);
        shape_settings(ui, &mut app.project.content.textures[index].tex.shapes[sel]);
    } else {
        ui.weak("Nincs kijelölt alakzat.");
    }
}

/// Szín ki/be, és a színgomb (kattintásra színválasztó palettákkal).
fn color_row(app: &mut App, ui: &mut egui::Ui, index: usize, sel: usize) {
    ui.horizontal(|ui| {
        let color = app.project.content.textures[index].tex.shapes[sel].color;
        let mut on = color.is_some();
        if ui.checkbox(&mut on, "Szín").changed() {
            app.project.content.textures[index].tex.shapes[sel].color = on.then_some(app.paint);
        }
        if let Some(c) = color.filter(|_| on)
            && let Some(new) = super::palette::color_button(app, ui, "shape", c)
        {
            app.project.content.textures[index].tex.shapes[sel].color = Some(new);
        }
    });
}

fn texture_settings(app: &mut App, ui: &mut egui::Ui, index: usize) {
    ui.heading("Textúra");
    let mut name = app.project.content.textures[index].name.clone();
    ui.horizontal(|ui| {
        ui.label("Név");
        let edit = ui.text_edit_singleline(&mut name);
        if edit.lost_focus() && name != app.project.content.textures[index].name {
            match app.project.rename_texture(index, &name) {
                Ok(new_index) => app.current = Some(new_index),
                Err(e) => app.status = e,
            }
        }
    });
    let Some(index) = app.current else { return };
    let stretch = &mut app.resize_stretch;
    let tex = &mut app.project.content.textures[index].tex;
    let mut size = tex.size;
    ui.horizontal(|ui| {
        ui.label("Export méret");
        ui.add(DragValue::new(&mut size[0]).range(1..=Texture::MAX_SIDE).speed(0.2).prefix("szél. "));
        ui.label("×");
        ui.add(DragValue::new(&mut size[1]).range(1..=Texture::MAX_SIDE).speed(0.2).prefix("mag. "));
    });
    ui.horizontal(|ui| {
        for s in Texture::SIZES {
            if ui.selectable_label(size == [s, s], format!("{s}²")).clicked() {
                size = [s, s];
            }
        }
        if ui.small_button("×2").on_hover_text("Kétszeres felbontás").clicked() {
            size = size.map(|v| v * 2);
        }
        if ui.small_button("÷2").on_hover_text("Fél felbontás").clicked() {
            size = size.map(|v| (v / 2).max(1));
        }
    });
    ui.horizontal(|ui| {
        ui.label("Méretezéskor");
        ui.selectable_value(stretch, true, "nyújt").on_hover_text("Az alakzatok arányosan követik (ugyanaz a kép, más felbontás)");
        ui.selectable_value(stretch, false, "vászon").on_hover_text("Az alakzatok a helyükön maradnak: a vászon jobbra és lefelé bővül vagy vágódik");
    });
    if size != tex.size {
        tex.resize(size, *stretch);
    }
    if !tex.is_square() {
        ui.weak("Nem négyzetes: blokkhoz nem, entitáshoz jó.");
    }
    ui.horizontal(|ui| {
        ui.label("Szintmélység");
        ui.add(DragValue::new(&mut tex.depth).speed(0.05).range(0.25..=8.0).suffix(" texel"))
            .on_hover_text("Egy mélységi szint (POM) hány texel mély a játékban");
    });
    let maps = rasterize(tex, 1);
    let levels = maps.levels();
    let pom = if levels > 0 { format!("POM: {levels} szint ({} lépés)", levels) } else { "POM: nincs (nincs mélység)".into() };
    let yes = |b: bool| if b { "van" } else { "nincs" };
    ui.weak(format!("{pom} · normal map: {} · világítás: {}", yes(maps.has_normals()), yes(maps.has_emissive())));
}

fn layers(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Rétegek");
        let Some(sel) = app.selected else { return };
        let count = app.shapes().map_or(0, Vec::len);
        let shapes = app.shapes_mut().unwrap();
        if ui.small_button("⏶").on_hover_text("Feljebb").clicked() && sel + 1 < count {
            shapes.swap(sel, sel + 1);
            app.selected = Some(sel + 1);
        } else if ui.small_button("⏷").on_hover_text("Lejjebb").clicked() && sel > 0 {
            shapes.swap(sel, sel - 1);
            app.selected = Some(sel - 1);
        } else if ui.small_button("🗐").on_hover_text("Másolat (Ctrl+D)").clicked() {
            let copy = Shape { name: format!("{} másolat", shapes[sel].name), ..shapes[sel].clone() };
            shapes.insert(sel + 1, copy);
            app.selected = Some(sel + 1);
        } else if ui.small_button("🗑").on_hover_text("Törlés (Del)").clicked() {
            shapes.remove(sel);
            app.selected = None;
        }
    });
    let mut clicked = None;
    let mut action: Option<(usize, u8)> = None;
    let selected = app.selected;
    if let Some(shapes) = app.shapes_mut() {
        egui::ScrollArea::vertical().id_salt("layers").max_height(220.0).show(ui, |ui| {
            // Felül a legfelső réteg, mint a rajzprogramokban.
            for (i, shape) in shapes.iter_mut().enumerate().rev() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut shape.visible, "");
                    if let Some(c) = shape.color {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
                    }
                    let mut label = shape.name.clone();
                    if let Some(d) = shape.depth {
                        label += &format!("  ↓{d}");
                    }
                    let r = ui.selectable_label(selected == Some(i), label);
                    if r.clicked() {
                        clicked = Some(i);
                    }
                    r.context_menu(|ui| {
                        for (n, text) in ["Feljebb", "Lejjebb", "🗐 Másolat", "🗑 Törlés"].into_iter().enumerate() {
                            if ui.button(text).clicked() {
                                action = Some((i, n as u8));
                                ui.close();
                            }
                        }
                    });
                });
            }
        });
    }
    if clicked.is_some() {
        app.selected = clicked;
        app.tools.reset();
    }
    if let Some((i, n)) = action {
        if let Some(shapes) = app.shapes_mut() {
            match n {
                0 if i + 1 < shapes.len() => {
                    shapes.swap(i, i + 1);
                    app.selected = Some(i + 1);
                }
                1 if i > 0 => {
                    shapes.swap(i, i - 1);
                    app.selected = Some(i - 1);
                }
                2 => {
                    let copy = Shape { name: format!("{} másolat", shapes[i].name), ..shapes[i].clone() };
                    shapes.insert(i + 1, copy);
                    app.selected = Some(i + 1);
                }
                3 => {
                    shapes.remove(i);
                    app.selected = None;
                }
                _ => {}
            }
        }
    }
}

/// Az alakzat mélysége, világítása és normálja; mindegyik külön ki-be kapcsolható (a szín: `color_row`).
fn shape_settings(ui: &mut egui::Ui, shape: &mut Shape) {
    ui.horizontal(|ui| {
        let mut on = shape.depth.is_some();
        if ui.checkbox(&mut on, "Mélység").on_hover_text("0 = felszín, 5 = legmélyebb (POM)").changed() {
            shape.depth = on.then_some(0);
        }
        if let Some(depth) = &mut shape.depth {
            ui.add(Slider::new(depth, 0..=MAX_LEVELS));
        }
    });

    ui.horizontal(|ui| {
        let mut on = shape.emissive.is_some();
        if ui.checkbox(&mut on, "Világítás").on_hover_text("A saját színével világít, fénytől és árnyéktól függetlenül").changed() {
            shape.emissive = on.then_some(100);
        }
        if let Some(e) = &mut shape.emissive {
            ui.add(Slider::new(e, 0..=100).suffix(" %"));
        }
    });

    ui.horizontal(|ui| {
        ui.label("Normál");
        let mut index = shape.normal.index();
        egui::ComboBox::from_id_salt("normal_mode").selected_text(NormalMode::NAMES[index]).show_ui(ui, |ui| {
            for (i, name) in NormalMode::NAMES.iter().enumerate() {
                ui.selectable_value(&mut index, i, *name);
            }
        });
        if index != shape.normal.index() {
            shape.normal = NormalMode::from_index(index);
        }
    });
    match &mut shape.normal {
        NormalMode::Tilt { direction, slope } => {
            ui.add(Slider::new(direction, 0.0..=360.0).text("irány (°)"));
            ui.add(Slider::new(slope, 0.0..=80.0).text("dőlés (°)"));
        }
        NormalMode::Dome { strength } => {
            ui.add(Slider::new(strength, 0.0..=3.0).text("erősség"));
        }
        NormalMode::Auto => {
            ui.weak("Az alatta lévő normál marad (alapból lapos); a mélység falait a POM rajzolja.");
        }
        NormalMode::Flat => {}
    }
    ui.weak(format!("{} kontúr, {} pont", shape.contours.len(), shape.contours.iter().map(Vec::len).sum::<usize>()));
}
