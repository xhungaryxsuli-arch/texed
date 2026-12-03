//! Színpaletták panel: a globális palettákból választasz színt (az új alakzatok és a kijelölt
//! alakzat színe lesz), az aktuális színt hozzáadhatod a palettához, és új palettát nyithatsz.
//! Alatta a projektben már használt színek, hogy egy meglévő árnyalat könnyen újra elérhető legyen.

use super::App;
use crate::doc::palette::{Color, Palette};
use egui::{Color32, Sense, Stroke, StrokeKind, vec2};

const SWATCH: f32 = 22.0;

#[derive(Default)]
pub struct State {
    /// Az aktív paletta indexe.
    pub active: usize,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Színpaletta");
    let count = app.palettes.palettes.len();
    app.palette.active = app.palette.active.min(count.saturating_sub(1));
    let mut changed = false;

    ui.horizontal(|ui| {
        let active = app.palette.active;
        egui::ComboBox::from_id_salt("palette").selected_text(&app.palettes.palettes[active].name).show_ui(ui, |ui| {
            for (i, p) in app.palettes.palettes.iter().enumerate() {
                ui.selectable_value(&mut app.palette.active, i, &p.name);
            }
        });
        if ui.small_button("＋").on_hover_text("Új, üres paletta").clicked() {
            let name = format!("Paletta {}", count + 1);
            app.palettes.palettes.push(Palette { name, colors: Vec::new() });
            app.palette.active = count;
            changed = true;
        }
        if count > 1 && ui.small_button("🗑").on_hover_text("A paletta törlése").clicked() {
            app.palettes.palettes.remove(active);
            app.palette.active = active.saturating_sub(1);
            changed = true;
        }
    });
    let active = app.palette.active;
    ui.horizontal(|ui| {
        ui.label("Név");
        changed |= ui.text_edit_singleline(&mut app.palettes.palettes[active].name).lost_focus();
    });

    ui.horizontal(|ui| {
        ui.label("Aktuális");
        if ui.color_edit_button_srgba_unmultiplied(&mut app.paint).changed() {
            let paint = app.paint;
            apply(app, paint);
        }
        let colors = &mut app.palettes.palettes[active].colors;
        let present = colors.contains(&app.paint);
        if ui.add_enabled(!present, egui::Button::new("＋ a palettához")).on_hover_text("Az aktuális szín hozzáadása az aktív palettához").clicked() {
            colors.push(app.paint);
            changed = true;
        }
    });

    let mut picked = None;
    let mut remove = None;
    swatches(ui, "palette_colors", &app.palettes.palettes[active].colors, app.paint, |i, color, response| {
        if response.clicked() {
            picked = Some(color);
        }
        response.context_menu(|ui| {
            if ui.button("Eltávolítás a palettából").clicked() {
                remove = Some(i);
                ui.close();
            }
        });
    });
    if app.palettes.palettes[active].colors.is_empty() {
        ui.weak("Üres paletta: válassz színt, és „＋ a palettához”.");
    }

    let used = used_colors(app);
    let mut add = None;
    egui::CollapsingHeader::new(format!("A projekt színei ({})", used.len())).id_salt("used_colors").show(ui, |ui| {
        swatches(ui, "used_colors", &used, app.paint, |_, color, response| {
            if response.clicked() {
                picked = Some(color);
            }
            response.context_menu(|ui| {
                if ui.button("Hozzáadás a palettához").clicked() {
                    add = Some(color);
                    ui.close();
                }
            });
        });
    });

    if let Some(i) = remove {
        app.palettes.palettes[active].colors.remove(i);
        changed = true;
    }
    if let Some(c) = add.filter(|c| !app.palettes.palettes[active].colors.contains(c)) {
        app.palettes.palettes[active].colors.push(c);
        changed = true;
    }
    if let Some(c) = picked {
        apply(app, c);
    }
    if changed && let Err(e) = app.palettes.save(&app.project.assets) {
        app.status = format!("a paletta mentése nem sikerült: {e}");
    }
}

/// A szín legyen az aktuális, és ha van kijelölt alakzat, az is ezt kapja.
fn apply(app: &mut App, color: Color) {
    app.paint = color;
    if let (Some(t), Some(s)) = (app.current, app.selected) {
        app.project.content.textures[t].tex.shapes[s].color = Some(color);
    }
}

/// Az összes textúra összes alakzatának színe, ismétlés nélkül, világosság szerint.
fn used_colors(app: &App) -> Vec<Color> {
    let mut out: Vec<Color> = Vec::new();
    for c in app.project.content.textures.iter().flat_map(|e| &e.tex.shapes).filter_map(|s| s.color) {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out.sort_by_key(|c| c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32);
    out
}

fn swatches(ui: &mut egui::Ui, id: &str, colors: &[Color], current: Color, mut on: impl FnMut(usize, Color, &egui::Response)) {
    ui.push_id(id, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            for (i, &c) in colors.iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::click());
                let fill = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
                ui.painter().rect_filled(rect, 3.0, fill);
                let stroke = if c == current {
                    Stroke::new(2.0, ui.visuals().selection.stroke.color)
                } else {
                    Stroke::new(1.0, Color32::from_gray(20))
                };
                ui.painter().rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
                let response = response.on_hover_text(format!("#{:02x}{:02x}{:02x} · katt.: használat · jobb katt.: menü", c[0], c[1], c[2]));
                on(i, c, &response);
            }
        });
    });
}
