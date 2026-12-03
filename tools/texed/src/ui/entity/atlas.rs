//! A 3D nézet textúrája: az entitás textúrái egy egui-atlaszban, 1 pixeles szegéllyel (a széleken
//! ne szivárogjon át a szomszéd). Csak akkor épül újra, ha a használt textúrák változtak.

use crate::doc::pack;
use crate::doc::project::Entry;
use crate::doc::raster::rasterize;
use bevy_math::Vec2;
use egui::{ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;

pub struct Atlas {
    pub texture: TextureHandle,
    pub size: Vec2,
    /// Textúra neve → bal felső pixel az atlaszban.
    pub tiles: HashMap<String, Vec2>,
    /// Amiből épült (az összevetéshez).
    source: Vec<Entry>,
}

impl Atlas {
    /// A textúrapont (a textúra pixeleiben) egui-UV-ként.
    pub fn uv(&self, texture: &str, p: Vec2) -> Option<egui::Pos2> {
        let min = self.tiles.get(texture)?;
        let q = (*min + p) / self.size;
        Some(egui::pos2(q.x, q.y))
    }
}

/// Az atlasz a `used` textúrákból; a régi marad, ha ugyanazokból épülne.
pub fn update<'a>(cache: &'a mut Option<Atlas>, ctx: &egui::Context, used: Vec<Entry>) -> &'a Atlas {
    if cache.as_ref().is_some_and(|a| a.source == used) {
        return cache.as_ref().unwrap();
    }
    let maps: Vec<_> = used.iter().map(|e| rasterize(&e.tex, 1)).collect();
    let packing = pack::pack(&maps.iter().map(|m| [m.width + 2, m.height + 2]).collect::<Vec<_>>());
    let [w, h] = packing.size;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let mut tiles = HashMap::new();
    for ((entry, m), [x0, y0]) in used.iter().zip(&maps).zip(&packing.positions) {
        let rgba = m.color_rgba();
        // A szegély a szélső pixelek ismétlése.
        for y in 0..m.height + 2 {
            for x in 0..m.width + 2 {
                let sx = x.saturating_sub(1).min(m.width - 1);
                let sy = y.saturating_sub(1).min(m.height - 1);
                let src = ((sy * m.width + sx) * 4) as usize;
                let dst = (((y0 + y) * w + x0 + x) * 4) as usize;
                pixels[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
            }
        }
        tiles.insert(entry.name.clone(), Vec2::new(*x0 as f32 + 1.0, *y0 as f32 + 1.0));
    }
    let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels);
    let texture = ctx.load_texture("entity_atlas", image, TextureOptions::NEAREST);
    *cache = Some(Atlas { texture, size: Vec2::new(w as f32, h as f32), tiles, source: used });
    cache.as_ref().unwrap()
}
