//! A vászon: a raszterizált textúra (pixelesen vagy 8x-os „vektor” nézetben), rács, nagyítás,
//! mozgatás; az egeret az eszközök (`tools`) kezelik.

use super::App;
use super::tools;
use crate::doc::raster::{Maps, rasterize};
use crate::preview::{linear_to_srgb, srgb_to_linear};
use egui::{Color32, ColorImage, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewMode {
    Color,
    Depth,
    Normal,
    Lit,
}

impl ViewMode {
    pub const ALL: [ViewMode; 4] = [ViewMode::Color, ViewMode::Depth, ViewMode::Normal, ViewMode::Lit];

    pub fn icon(self) -> &'static str {
        match self {
            ViewMode::Color => "🖼",
            ViewMode::Depth => "🔳",
            ViewMode::Normal => "🌐",
            ViewMode::Lit => "💡",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ViewMode::Color => "Szín",
            ViewMode::Depth => "Mélység",
            ViewMode::Normal => "Normál",
            ViewMode::Lit => "Megvilágítva",
        }
    }
}

/// Dokumentum (texel) ↔ képernyő.
#[derive(Clone, Copy, Debug)]
pub struct Xform {
    pub origin: Pos2,
    pub zoom: f32,
}

impl Xform {
    pub fn to_screen(self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.zoom
    }

    pub fn to_doc(self, s: Pos2) -> Pos2 {
        ((s - self.origin) / self.zoom).to_pos2()
    }
}

type CacheKey = (usize, u64, ViewMode, bool, Option<u32>);

pub struct Canvas {
    pub mode: ViewMode,
    /// 8x felbontású raszter (a vektor „tiszta” képe); kikapcsolva a játék pixelei.
    pub smooth: bool,
    pub grid: bool,
    /// A szomszédos csempék halványan (ismétlődés ellenőrzése).
    pub tiled: bool,
    zoom: f32,
    /// A dokumentum bal felső sarka a vászon bal felső sarkához képest.
    offset: Vec2,
    fit: bool,
    cache: Option<(CacheKey, TextureHandle)>,
    /// Az utolsó képkocka dokumentum ↔ képernyő átváltása.
    pub last: Option<Xform>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self { mode: ViewMode::Color, smooth: false, grid: true, tiled: false, zoom: 8.0, offset: Vec2::ZERO, fit: true, cache: None, last: None }
    }
}

impl Canvas {
    pub fn fit_next_frame(&mut self) {
        self.fit = true;
    }

    pub fn pan(&mut self, delta: Vec2) {
        self.offset += delta;
    }
}

const SMOOTH_SCALE: u32 = 8;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let rect = response.rect;
    painter.rect_filled(rect, 0.0, Color32::from_gray(28));
    let Some(index) = app.current else {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Nincs textúra: hozz létre egyet balra.", egui::FontId::proportional(16.0), Color32::GRAY);
        return;
    };
    let size = {
        let s = app.project.content.textures[index].tex.size;
        vec2(s[0] as f32, s[1] as f32)
    };

    let canvas = &mut app.canvas;
    if canvas.fit {
        canvas.zoom = (rect.size() * 0.85 / size).min_elem().max(1.0);
        canvas.offset = (rect.size() - size * canvas.zoom) / 2.0;
        canvas.fit = false;
    }
    if let Some(hover) = response.hover_pos() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let factor = zoom * (scroll * 0.0015).exp();
        if factor != 1.0 {
            let new_zoom = (canvas.zoom * factor).clamp(1.0, 64.0);
            let anchor = hover - rect.min;
            canvas.offset = anchor - (anchor - canvas.offset) * (new_zoom / canvas.zoom);
            canvas.zoom = new_zoom;
        }
    }
    let x = Xform { origin: rect.min + canvas.offset, zoom: canvas.zoom };
    canvas.last = Some(x);

    let texture = cached_texture(app, ui.ctx(), index);
    let doc_rect = Rect::from_min_size(x.origin, size * x.zoom);
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let painter = painter.with_clip_rect(rect);
    checker(&painter, doc_rect);
    if app.canvas.tiled {
        for dy in -1..=1 {
            for dx in -1..=1 {
                if (dx, dy) != (0, 0) {
                    let r = doc_rect.translate(vec2(dx as f32, dy as f32) * doc_rect.size());
                    painter.image(texture.id(), r, uv, Color32::from_white_alpha(110));
                }
            }
        }
    }
    painter.image(texture.id(), doc_rect, uv, Color32::WHITE);
    if app.canvas.grid && x.zoom >= 6.0 {
        grid(&painter, doc_rect, x.zoom);
    }
    painter.rect_stroke(doc_rect, 0.0, Stroke::new(1.0, Color32::from_gray(140)), egui::StrokeKind::Outside);

    let previewing = app.anim.preview && app.project.content.textures[index].tex.animation.is_some();
    if previewing {
        painter.text(rect.left_top() + vec2(8.0, 8.0), egui::Align2::LEFT_TOP, format!("animáció előnézet · {:.2} s (csak olvasható)", app.anim.time), egui::FontId::proportional(13.0), Color32::from_rgb(255, 170, 100));
    } else {
        tools::interact(app, &response, x);
        tools::paint_overlay(app, &painter, x, response.hover_pos());
    }

    if let Some(hover) = response.hover_pos() {
        let p = x.to_doc(hover);
        painter.text(rect.left_bottom() + vec2(8.0, -8.0), egui::Align2::LEFT_BOTTOM, format!("{:.1}, {:.1}  ·  {:.0}x", p.x, p.y, x.zoom), egui::FontId::monospace(12.0), Color32::GRAY);
    }
}

/// A szerkesztett textúra képe a nézet szerint; csak változáskor számolódik újra.
fn cached_texture(app: &mut App, ctx: &egui::Context, index: usize) -> TextureHandle {
    let animated = app.project.content.textures[index].tex.animation.is_some();
    let key = (index, app.revision, app.canvas.mode, app.canvas.smooth, app.anim.cache_key(animated));
    if let Some((cached, texture)) = &app.canvas.cache
        && *cached == key
    {
        return texture.clone();
    }
    let scale = if app.canvas.smooth { SMOOTH_SCALE } else { 1 };
    let tex = &app.project.content.textures[index].tex;
    let maps = if key.4.is_some() { rasterize(&tex.posed(app.anim.time), scale) } else { rasterize(tex, scale) };
    let image = ColorImage::from_rgba_unmultiplied([maps.width as usize, maps.height as usize], &view_pixels(&maps, app.canvas.mode));
    let texture = ctx.load_texture("canvas", image, TextureOptions::NEAREST);
    app.canvas.cache = Some((key, texture.clone()));
    texture
}

fn view_pixels(maps: &Maps, mode: ViewMode) -> Vec<u8> {
    match mode {
        ViewMode::Color => maps.color_rgba(),
        ViewMode::Depth => maps.depth.iter().flat_map(|&d| {
            let g = 255 - d * 42;
            [g, g, g, 255]
        }).collect(),
        ViewMode::Normal => maps.normal.iter().flat_map(|n| {
            let c = |v: f32| ((v * 0.5 + 0.5) * 255.0) as u8;
            [c(n[0]), c(n[1]), c(n[2]), 255]
        }).collect(),
        ViewMode::Lit => {
            // Fény balról fentről, érintőtérben (y lefelé).
            let l = crate::doc::raster::normalize([-0.5, -0.6, 0.62]);
            (0..maps.color.len()).flat_map(|i| {
                let (c, n) = (maps.color[i], maps.normal[i]);
                let light = 0.4 + 0.85 * (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]).max(0.0);
                // A világító rész a saját színét mutatja, fénytől függetlenül.
                let light = light + (1.0 - light) * maps.emissive[i] as f32 / 255.0;
                let ch = |v: u8| (linear_to_srgb(srgb_to_linear(v as f32 / 255.0) * light) * 255.0) as u8;
                [ch(c[0]), ch(c[1]), ch(c[2]), c[3]]
            }).collect()
        }
    }
}

fn checker(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, Color32::from_gray(60));
    let cell = (rect.width().min(rect.height()) / 8.0).max(4.0);
    let (cols, rows) = ((rect.width() / cell).ceil() as usize, (rect.height() / cell).ceil() as usize);
    for j in 0..rows {
        for i in (j % 2..cols).step_by(2) {
            let r = Rect::from_min_size(rect.min + vec2(i as f32, j as f32) * cell, Vec2::splat(cell)).intersect(rect);
            painter.rect_filled(r, 0.0, Color32::from_gray(75));
        }
    }
}

fn grid(painter: &egui::Painter, rect: Rect, zoom: f32) {
    let color = Color32::from_white_alpha(if zoom >= 12.0 { 28 } else { 16 });
    let stroke = |i: u32| Stroke::new(1.0, if i % 8 == 0 { Color32::from_white_alpha(45) } else { color });
    let (cols, rows) = ((rect.width() / zoom).round() as u32, (rect.height() / zoom).round() as u32);
    for i in 1..cols {
        let o = i as f32 * zoom;
        painter.line_segment([pos2(rect.left() + o, rect.top()), pos2(rect.left() + o, rect.bottom())], stroke(i));
    }
    for i in 1..rows {
        let o = i as f32 * zoom;
        painter.line_segment([pos2(rect.left(), rect.top() + o), pos2(rect.right(), rect.top() + o)], stroke(i));
    }
}
