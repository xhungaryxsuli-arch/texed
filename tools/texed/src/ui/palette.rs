//! Színválasztó palettákkal: a színgombra kattintva felugrik a színkör, alatta a globális
//! paletták (kattintás: használat, jobb katt.: eltávolítás), „＋ a palettához”, új paletta, és a
//! projektben már használt színek.

use super::App;
use crate::doc::palette::{Color, Palette};
use egui::color_picker::{Alpha, color_picker_color32};
use egui::{Color32, Popup, PopupCloseBehavior, Sense, Stroke, StrokeKind, vec2};

const SWATCH: f32 = 20.0;

#[derive(Default)]
pub struct State {
    /// Az aktív paletta indexe.
    pub active: usize,
}

/// Színgomb a palettás színválasztóval. Visszaadja az új színt, ha változott.
pub fn color_button(app: &mut App, ui: &mut egui::Ui, id: &str, color: Color) -> Option<Color> {
    let popup_id = ui.make_persistent_id(("color_popup", id));
    let fill = to_color32(color);
    let (rect, mut button) = ui.allocate_exact_size(vec2(40.0, 18.0), Sense::click());
    ui.painter().rect_filled(rect, 3.0, fill);
    let open = Popup::is_id_open(ui.ctx(), popup_id);
    let stroke = if open { ui.visuals().selection.stroke } else { ui.visuals().widgets.inactive.fg_stroke };
    ui.painter().rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
    button = button.on_hover_text("Kattints: színválasztó és paletták");

    let mut result = None;
    Popup::menu(&button).id(popup_id).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(290.0);
        ui.spacing_mut().slider_width = 260.0;
        let mut c32 = fill;
        if color_picker_color32(ui, &mut c32, Alpha::OnlyBlend) {
            result = Some(c32.to_srgba_unmultiplied());
        }
        ui.separator();
        let current = result.unwrap_or(color);
        if let Some(c) = palettes_ui(app, ui, current) {
            result = Some(c);
        }
    });
    if let Some(c) = result {
        app.paint = c;
    }
    result.filter(|c| *c != color)
}

/// A paletták a színválasztó alatt. Visszaadja a kiválasztott színt.
fn palettes_ui(app: &mut App, ui: &mut egui::Ui, current: Color) -> Option<Color> {
    let count = app.palettes.palettes.len();
    app.palette.active = app.palette.active.min(count.saturating_sub(1));
    let mut changed = false;
    let mut picked = None;

    // Palettaválasztó fülek (nem lenyíló, hogy ne nyíljon popup a popupban).
    ui.horizontal_wrapped(|ui| {
        for i in 0..count {
            let name = app.palettes.palettes[i].name.clone();
            ui.selectable_value(&mut app.palette.active, i, name);
        }
        if ui.small_button("＋").on_hover_text("Új, üres paletta").clicked() {
            app.palettes.palettes.push(Palette { name: format!("Paletta {}", count + 1), colors: Vec::new() });
            app.palette.active = count;
            changed = true;
        }
    });
    let active = app.palette.active;

    let mut remove = None;
    swatches(ui, &app.palettes.palettes[active].colors, current, "kattintás: használat · jobb katt.: eltávolítás", |i, c, r| {
        if r.clicked() {
            picked = Some(c);
        }
        if r.secondary_clicked() {
            remove = Some(i);
        }
    });
    if app.palettes.palettes[active].colors.is_empty() {
        ui.weak("Üres paletta: válassz színt, és „＋ a palettához”.");
    }

    ui.horizontal(|ui| {
        let colors = &app.palettes.palettes[active].colors;
        if ui.add_enabled(!colors.contains(&current), egui::Button::new("＋ a palettához")).clicked() {
            app.palettes.palettes[active].colors.push(current);
            changed = true;
        }
        changed |= ui.add(egui::TextEdit::singleline(&mut app.palettes.palettes[active].name).desired_width(100.0)).lost_focus();
        if count > 1 && ui.small_button("🗑").on_hover_text("A paletta törlése").clicked() {
            app.palettes.palettes.remove(active);
            app.palette.active = active.saturating_sub(1);
            changed = true;
        }
    });

    let used = used_colors(app);
    let mut add = None;
    egui::CollapsingHeader::new(format!("A projekt színei ({})", used.len())).id_salt("used_colors").show(ui, |ui| {
        swatches(ui, &used, current, "kattintás: használat · jobb katt.: a palettához", |_, c, r| {
            if r.clicked() {
                picked = Some(c);
            }
            if r.secondary_clicked() {
                add = Some(c);
            }
        });
    });

    let active = app.palette.active;
    if let Some(i) = remove {
        app.palettes.palettes[active].colors.remove(i);
        changed = true;
    }
    if let Some(c) = add.filter(|c| !app.palettes.palettes[active].colors.contains(c)) {
        app.palettes.palettes[active].colors.push(c);
        changed = true;
    }
    if changed && let Err(e) = app.palettes.save(&app.project.assets) {
        app.status = format!("a paletta mentése nem sikerült: {e}");
    }
    picked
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

fn to_color32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn swatches(ui: &mut egui::Ui, colors: &[Color], current: Color, help: &str, mut on: impl FnMut(usize, Color, &egui::Response)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for (i, &c) in colors.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::click());
            ui.painter().rect_filled(rect, 3.0, to_color32(c));
            let stroke = if c == current {
                Stroke::new(2.0, ui.visuals().selection.stroke.color)
            } else {
                Stroke::new(1.0, Color32::from_gray(20))
            };
            ui.painter().rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
            let response = response.on_hover_text(format!("#{:02x}{:02x}{:02x} · {help}", c[0], c[1], c[2]));
            on(i, c, &response);
        }
    });
}
