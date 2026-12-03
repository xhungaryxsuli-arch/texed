//! Jobb oldal, felül: fent a kijelölés gyorsgombjai (szín, rétegsorrend, forgatás, törlés), alatta a
//! rétegek, a kijelölt alakzat csatornái, végül lenyithatóan a textúra beállításai és az animáció.

use super::App;
use super::actions::{Order, Turn};
use crate::doc::Texture;
use crate::doc::raster::{MAX_LEVELS, rasterize};
use crate::doc::shape::{NormalMode, Shape};
use egui::{Button, Color32, CollapsingHeader, DragValue, RichText, Slider};

/// A textúra összegző sora (POM szintek, normal map, világítás). Raszterizálni kell hozzá, ezért csak
/// változáskor számolódik újra (régen minden képkockában: ez volt az egyik akadás oka).
#[derive(Default)]
pub struct Stats {
    key: Option<(usize, u64)>,
    text: String,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(index) = app.current else {
        ui.label("Nincs kiválasztott textúra.");
        return;
    };
    selection_bar(app, ui);
    ui.separator();
    CollapsingHeader::new(RichText::new("☰ Rétegek").strong()).id_salt("layers_header").default_open(true).show(ui, |ui| layers(app, ui));
    let title = match (app.selection.len(), app.selected()) {
        (0, _) | (_, None) => "✏ Alakzat".to_string(),
        (1, Some(sel)) => format!("✏ Alakzat: {}", app.project.content.textures[index].tex.shapes[sel].name),
        (n, Some(_)) => format!("✏ Alakzat ({n} kijelölve)"),
    };
    CollapsingHeader::new(RichText::new(title).strong()).id_salt("shape_header").default_open(true).show(ui, |ui| shape_panel(app, ui, index));
    let size = app.project.content.textures[index].tex.size;
    CollapsingHeader::new(RichText::new(format!("🖼 Textúra  {}×{}", size[0], size[1])).strong())
        .id_salt("texture_header")
        .default_open(false)
        .show(ui, |ui| texture_settings(app, ui, index));
    let Some(index) = app.current else { return };
    let animated = app.project.content.textures[index].tex.animation.is_some();
    CollapsingHeader::new(RichText::new(if animated { "▶ Animáció (be)" } else { "▶ Animáció" }).strong())
        .id_salt("anim_header")
        .default_open(animated)
        .show(ui, |ui| super::anim::show(app, ui, index));
}

/// A kijelölésre ható gyorsgombok egy sorban.
fn selection_bar(app: &mut App, ui: &mut egui::Ui) {
    let any = !app.selection.is_empty();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        // A szín: a kijelöltek (az elsődleges) színe, vagy ha nincs kijelölés, az új alakzatoké.
        let shown = app.selected().and_then(|i| app.shapes().and_then(|s| s[i].color)).unwrap_or(app.paint);
        if let Some(c) = super::palette::color_button(app, ui, "selection", shown)
            && any
        {
            app.recolor_selected(c);
        }
        ui.separator();
        let mut order = None;
        for (icon, help, o) in [
            ("⏫", "Legfelülre (Ctrl+Shift+])", Order::Top),
            ("⏶", "Feljebb (Ctrl+])", Order::Up),
            ("⏷", "Lejjebb (Ctrl+[)", Order::Down),
            ("⏬", "Legalulra (Ctrl+Shift+[)", Order::Bottom),
        ] {
            if ui.add_enabled(any, Button::new(icon)).on_hover_text(help).clicked() {
                order = Some(o);
            }
        }
        ui.separator();
        let mut turn = None;
        for (icon, t) in [("⟲", Turn::Rotate(3)), ("⟳", Turn::Rotate(1)), ("⬌", Turn::FlipH), ("⬍", Turn::FlipV)] {
            if ui.add_enabled(any, Button::new(icon)).on_hover_text(t.name()).clicked() {
                turn = Some(t);
            }
        }
        ui.separator();
        if ui.add_enabled(any, Button::new("⊞")).on_hover_text("Megkettőzés (Ctrl+D)").clicked() {
            app.duplicate_selected(egui::Vec2::splat(app.tools.step()));
        }
        if ui.add_enabled(any, Button::new("🗑")).on_hover_text("Törlés (Del)").clicked() {
            app.delete_selected();
        }
        if let Some(o) = order {
            app.reorder_selected(o);
        }
        if let Some(t) = turn {
            app.turn_selected(t);
        }
    });
}

fn shape_panel(app: &mut App, ui: &mut egui::Ui, index: usize) {
    let Some(sel) = app.selected() else {
        ui.weak("Nincs kijelölt alakzat. Kattints egyre, vagy húzz keretet (Ctrl/Shift: hozzáad).");
        return;
    };
    if app.selection.len() > 1 {
        ui.weak("A beállítás minden kijelöltre vonatkozik (a megjelenített érték az utoljára kijelölté).");
    }
    let before = app.project.content.textures[index].tex.shapes[sel].clone();
    let shape = &mut app.project.content.textures[index].tex.shapes[sel];
    ui.horizontal(|ui| {
        ui.label("Név");
        ui.text_edit_singleline(&mut shape.name);
    });
    color_row(app, ui, index, sel);
    shape_settings(ui, &mut app.project.content.textures[index].tex.shapes[sel]);

    // Az elsődlegesen átállított csatornák a többi kijelöltre is.
    let after = app.project.content.textures[index].tex.shapes[sel].clone();
    if after != before {
        let others: Vec<usize> = app.selection.sorted().into_iter().filter(|&i| i != sel).collect();
        let shapes = &mut app.project.content.textures[index].tex.shapes;
        for i in others {
            let s = &mut shapes[i];
            if after.color != before.color {
                s.color = after.color;
            }
            if after.depth != before.depth {
                s.depth = after.depth;
            }
            if after.emissive != before.emissive {
                s.emissive = after.emissive;
            }
            if after.normal != before.normal {
                s.normal = after.normal;
            }
        }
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
        ui.selectable_value(stretch, true, "↔ nyújt").on_hover_text("Az alakzatok arányosan követik (ugyanaz a kép, más felbontás)");
        ui.selectable_value(stretch, false, "⛶ vászon").on_hover_text("Az alakzatok a helyükön maradnak: a vászon jobbra és lefelé bővül vagy vágódik");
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
    let key = (index, app.revision);
    if app.tex_stats.key != Some(key) {
        let maps = rasterize(&app.project.content.textures[index].tex, 1);
        let levels = maps.levels();
        let pom = if levels > 0 { format!("POM: {levels} szint ({levels} lépés)") } else { "POM: nincs (nincs mélység)".into() };
        let yes = |b: bool| if b { "van" } else { "nincs" };
        app.tex_stats = Stats { key: Some(key), text: format!("{pom} · normal map: {} · világítás: {}", yes(maps.has_normals()), yes(maps.has_emissive())) };
    }
    ui.weak(&app.tex_stats.text);
}

fn layers(app: &mut App, ui: &mut egui::Ui) {
    let mut clicked: Option<(usize, egui::Modifiers)> = None;
    let mut rows: Vec<(usize, egui::Response)> = Vec::new();
    let selection = app.selection.clone();
    let Some(shapes) = app.shapes_mut() else { return };
    let count = shapes.len();
    egui::ScrollArea::vertical().id_salt("layers").max_height(260.0).show(ui, |ui| {
        // Felül a legfelső réteg, mint a rajzprogramokban.
        for (i, shape) in shapes.iter_mut().enumerate().rev() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let eye = if shape.visible { "👁" } else { "➖" };
                if ui.add(Button::new(eye).frame(false)).on_hover_text(if shape.visible { "Elrejtés" } else { "Megjelenítés" }).clicked() {
                    shape.visible = !shape.visible;
                }
                let lock = if shape.locked { RichText::new("🔒") } else { RichText::new("🔓").weak() };
                if ui.add(Button::new(lock).frame(false)).on_hover_text(if shape.locked { "Zárolt: a vásznon nem fogható meg. Kattints a feloldáshoz." } else { "Zárolás (a vásznon nem jelölhető ki, nem mozdul)" }).clicked() {
                    shape.locked = !shape.locked;
                }
                let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                match shape.color {
                    Some(c) => ui.painter().rect_filled(rect, 2.0, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])),
                    None => ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(1.0, Color32::GRAY), egui::StrokeKind::Inside),
                };
                let mut label = RichText::new(&shape.name);
                if !shape.visible {
                    label = label.weak();
                }
                let r = ui.selectable_label(selection.contains(i), label);
                if let Some(d) = shape.depth {
                    ui.weak(format!("⬇{d}"));
                }
                if r.clicked() {
                    clicked = Some((i, ui.input(|inp| inp.modifiers)));
                }
                rows.push((i, r));
            });
        }
    });
    if count == 0 {
        ui.weak("Még nincs alakzat: rajzolj egyet a Téglalap (R), Ellipszis (E) vagy Toll (P) eszközzel.");
    }
    // Kattintás: csak ez; Ctrl: hozzáad/elvesz; Shift: tartomány az elsődlegestől.
    if let Some((i, m)) = clicked {
        if m.command {
            app.selection.toggle(i);
        } else if m.shift
            && let Some(from) = app.selected()
        {
            let (a, b) = (from.min(i), from.max(i));
            app.selection.set_many((a..=b).filter(|&k| k != i).chain([i]));
        } else {
            app.selection.set(Some(i));
        }
        app.tools.reset();
    }
    // Jobb klikk egy soron: ha nem volt kijelölve, csak az lesz; a menü ugyanaz, mint a vásznon.
    for (i, r) in rows {
        if r.secondary_clicked() && !app.selection.contains(i) {
            app.selection.set(Some(i));
        }
        r.context_menu(|ui| {
            ui.set_min_width(210.0);
            super::menu::selection_menu(app, ui);
        });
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
