//! A vászon jobb-klikkes menüje: gyors szín, vágólap, megkettőzés, törlés, rétegsorrend, forgatás,
//! tükrözés, zárolás. A jobb klikk a nem kijelölt alakzatot előbb kijelöli (mint a rajzprogramokban).

use super::App;
use super::actions::{Order, Turn};
use super::canvas::Xform;
use super::tools::clipboard::{self, PasteMode};
use crate::doc::raster::MAX_LEVELS;
use egui::color_picker::{Alpha, color_picker_color32};
use egui::{Button, Color32, Response, Sense, Stroke, StrokeKind, vec2};

pub fn canvas_menu(app: &mut App, response: &Response, x: Xform) {
    if response.secondary_clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let p = x.to_doc(pos);
        app.tools.menu_at = Some(p);
        let shapes = app.shapes().cloned().unwrap_or_default();
        let hit = super::tools::pick(&shapes, p, 4.0 / x.zoom);
        match hit {
            Some(i) if !app.selection.contains(i) => app.selection.set(Some(i)),
            None => app.selection.clear(),
            _ => {}
        }
    }
    response.context_menu(|ui| {
        ui.set_min_width(210.0);
        if app.selection.is_empty() {
            empty_menu(app, ui);
        } else {
            selection_menu(app, ui);
        }
    });
}

fn shortcut(ui: &mut egui::Ui, text: &str, keys: &str) -> bool {
    ui.add(Button::new(text).shortcut_text(keys)).clicked()
}

fn paste_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if shortcut(ui, "📋 Beillesztés", "Ctrl+V") {
        clipboard::request_paste(app, &ctx, PasteMode::Offset);
        ui.close();
    }
    ui.menu_button("📋 Beillesztés másképp", |ui| {
        let mut mode = None;
        if shortcut(ui, "⛶ Helyben", "Ctrl+Shift+V") {
            mode = Some(PasteMode::InPlace);
        }
        if let Some(p) = app.tools.menu_at
            && ui.button("⌖ Ide (az egér helyére)").clicked()
        {
            mode = Some(PasteMode::At(p));
        }
        ui.separator();
        for turn in Turn::ALL {
            if ui.button(turn.name()).clicked() {
                mode = Some(PasteMode::Turned(turn));
            }
        }
        if let Some(mode) = mode {
            clipboard::request_paste(app, &ctx, mode);
            ui.close();
        }
    });
}

fn empty_menu(app: &mut App, ui: &mut egui::Ui) {
    paste_menu(app, ui);
    ui.separator();
    if shortcut(ui, "▣ Összes kijelölése", "Ctrl+A") {
        let shapes = app.shapes().cloned().unwrap_or_default();
        app.selection.set_many((0..shapes.len()).filter(|&i| shapes[i].visible && !shapes[i].locked));
        ui.close();
    }
}

pub(super) fn selection_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let count = app.selection.len();
    let title = match (count, app.selected().and_then(|i| app.shapes().map(|s| s[i].name.clone()))) {
        (1, Some(name)) => name,
        _ => format!("{count} alakzat"),
    };
    ui.label(egui::RichText::new(title).strong());

    quick_colors(app, ui);
    ui.separator();

    if shortcut(ui, "✂ Kivágás", "Ctrl+X") {
        clipboard::copy(app, &ctx, true);
        ui.close();
    }
    if shortcut(ui, "🗐 Másolás", "Ctrl+C") {
        clipboard::copy(app, &ctx, false);
        ui.close();
    }
    paste_menu(app, ui);
    if shortcut(ui, "⊞ Megkettőzés", "Ctrl+D") {
        app.duplicate_selected(vec2(1.0, 1.0) * app.tools.step());
        ui.close();
    }
    if shortcut(ui, "🗑 Törlés", "Del") {
        app.delete_selected();
        ui.close();
    }
    ui.separator();

    ui.menu_button("☰ Rétegsorrend", |ui| {
        let items = [
            ("⏫ Legfelülre", "Ctrl+Shift+]", Order::Top),
            ("⏶ Feljebb", "Ctrl+]", Order::Up),
            ("⏷ Lejjebb", "Ctrl+[", Order::Down),
            ("⏬ Legalulra", "Ctrl+Shift+[", Order::Bottom),
        ];
        for (text, keys, order) in items {
            if shortcut(ui, text, keys) {
                app.reorder_selected(order);
                ui.close();
            }
        }
    });
    ui.menu_button("⟳ Forgatás, tükrözés", |ui| {
        for turn in Turn::ALL {
            if ui.button(turn.name()).clicked() {
                app.turn_selected(turn);
                ui.close();
            }
        }
    });
    ui.menu_button("⬇ Mélység", |ui| {
        let mut pick = None;
        if ui.button("✖ Nem írja").clicked() {
            pick = Some(None);
        }
        for d in 0..=MAX_LEVELS {
            let text = if d == 0 { "0 (felszín)".to_string() } else { d.to_string() };
            if ui.button(text).clicked() {
                pick = Some(Some(d));
            }
        }
        if let Some(depth) = pick {
            for i in app.selection.sorted() {
                if let Some(s) = app.shapes_mut() {
                    s[i].depth = depth;
                }
            }
            ui.close();
        }
    });
    ui.separator();
    if ui.button("🔒 Zárolás").on_hover_text("A vásznon nem jelölhető ki, nem mozdul; a Rétegek listájában feloldható").clicked() {
        for i in app.selection.sorted() {
            if let Some(s) = app.shapes_mut() {
                s[i].locked = true;
            }
        }
        app.selection.clear();
        ui.close();
    }
    if ui.button("👁 Elrejtés").clicked() {
        for i in app.selection.sorted() {
            if let Some(s) = app.shapes_mut() {
                s[i].visible = false;
            }
        }
        app.selection.clear();
        ui.close();
    }
}

/// Gyors szín: az aktív paletta színei egy kattintással, és egy teljes színválasztó almenüben.
fn quick_colors(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palettes.palettes.get(app.palette.active).map(|p| (p.name.clone(), p.colors.clone()));
    let current = app.selected().and_then(|i| app.shapes().and_then(|s| s[i].color)).unwrap_or(app.paint);
    let mut picked = None;
    if let Some((name, colors)) = palette.filter(|(_, c)| !c.is_empty()) {
        ui.weak(format!("🎨 {name}"));
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(210.0);
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            for c in colors {
                let (rect, r) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                ui.painter().rect_filled(rect, 3.0, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
                let stroke = if c == current { Stroke::new(2.0, ui.visuals().selection.stroke.color) } else { Stroke::new(1.0, Color32::from_gray(20)) };
                ui.painter().rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
                if r.on_hover_text(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])).clicked() {
                    picked = Some(c);
                }
            }
        });
    }
    ui.menu_button("🎨 Egyéni szín", |ui| {
        ui.spacing_mut().slider_width = 220.0;
        let mut c32 = Color32::from_rgba_unmultiplied(current[0], current[1], current[2], current[3]);
        if color_picker_color32(ui, &mut c32, Alpha::OnlyBlend) {
            picked = Some(c32.to_srgba_unmultiplied());
        }
    });
    if ui.button("💧 Az ecset színe").on_hover_text("Az eszköztár színe").clicked() {
        picked = Some(app.paint);
    }
    if let Some(c) = picked {
        app.recolor_selected(c);
        app.paint = c;
    }
}
