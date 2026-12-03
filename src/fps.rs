//! FPS-számláló a bal felső sarokban. Saját 3x5-ös bitmap betűkkel rajzol, a `hud.wgsl` shaderrel,
//! a demó képkockáján, a scene után, alfa-blendinggel.

use bevy_ecs::prelude::*;
use bevy_math::UVec2;
use bytemuck::{Pod, Zeroable};
use f::engine::*;
use f::impl_vertex;

/// Ennyi másodpercenként frissül a kijelzett érték (így nem villog).
const WINDOW: f32 = 0.5;
/// Egy glyph-cella mérete pixelben.
const SCALE: f32 = 3.0;
/// Távolság a képernyő bal felső sarkától, pixelben.
const MARGIN: f32 = 8.0;
/// Háttértábla belső margója, pixelben.
const PAD: f32 = 4.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vert {
    // [f32; N], mert a glam Vec4 16 bájtra igazított, és a Pod nem enged paddinget.
    pos: [f32; 2],
    color: [f32; 4],
}
impl_vertex!(Vert { pos: F32x2, color: F32x4 });

#[derive(Resource)]
pub struct Fps {
    shader: Shader,
    frames: u32,
    elapsed: f32,
    value: u32,
    /// Az utoljára felépített geometria kulcsa (érték, képernyőméret); ha változik, újraépítjük.
    built: Option<(u32, UVec2)>,
    buffer: Option<(Buffer, u32)>,
}

pub fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>) {
    let path = assets.path("shaders/hud.wgsl").unwrap_or_else(|e| panic!("{e}"));
    let shader = gfx.shader(ShaderSource::file(path));
    commands.insert_resource(Fps { shader, frames: 0, elapsed: 0.0, value: 0, built: None, buffer: None });
}

/// Másodpercenkénti (WINDOW-nként) átlag, és ha kell, a geometria újraépítése.
pub fn update(mut fps: ResMut<Fps>, gfx: Res<Graphics>, dt: Res<DeltaTime>) {
    fps.frames += 1;
    fps.elapsed += dt.0.as_secs_f32();
    if fps.elapsed >= WINDOW {
        fps.value = (fps.frames as f32 / fps.elapsed).round() as u32;
        fps.frames = 0;
        fps.elapsed = 0.0;
    }

    let key = (fps.value, gfx.size());
    if fps.built != Some(key) {
        let verts = build(key.0, key.1);
        fps.buffer = Some((gfx.dynamic_buffer(&verts, BufferDesc::vertex::<Vert>()), verts.len() as u32));
        fps.built = Some(key);
    }
}

/// Kirajzolás: a jelenet után, a meglévő state megtartásával, csak a blend-et kapcsolva be.
pub fn draw(gfx: Res<Graphics>, fps: Res<Fps>) {
    let Some((buffer, count)) = &fps.buffer else { return };
    let prev = gfx.current_state();
    gfx.state(State { blend: Some(Blend::alpha()), depth: None, cull: Cull::None, ..prev });
    gfx.draw_arrays(&fps.shader, buffer, *count);
    gfx.state(prev);
}

/// A háttértábla és a szöveg háromszöglistája, pixelkoordinátából NDC-be számolva.
fn build(value: u32, size: UVec2) -> Vec<Vert> {
    let mut out = Vec::new();
    let text = format!("FPS {value}");
    let chars = text.chars().count() as f32;
    // Glyph: 3 cella + 1 cella rés; az utolsó rést nem számoljuk.
    let width = chars * 4.0 * SCALE - SCALE;
    let height = 5.0 * SCALE;

    let (x0, y0) = (MARGIN, MARGIN);
    push_rect(&mut out, size, x0 - PAD, y0 - PAD, width + 2.0 * PAD, height + 2.0 * PAD, [0.0, 0.0, 0.0, 0.5]);
    for (i, ch) in text.chars().enumerate() {
        let gx = x0 + i as f32 * 4.0 * SCALE;
        for (row, bits) in glyph(ch).iter().enumerate() {
            for col in 0..3 {
                if bits & (0b100 >> col) != 0 {
                    let x = gx + col as f32 * SCALE;
                    let y = y0 + row as f32 * SCALE;
                    push_rect(&mut out, size, x, y, SCALE, SCALE, [1.0, 1.0, 1.0, 1.0]);
                }
            }
        }
    }
    out
}

/// Téglalap két háromszögként; a pixelkoordináta bal felső sarokból indul (y lefelé).
fn push_rect(out: &mut Vec<Vert>, size: UVec2, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
    let (sw, sh) = (size.x.max(1) as f32, size.y.max(1) as f32);
    // A viewport GL-szerű (Y felfelé), így a képernyő teteje NDC y = +1.
    let ndc = |px: f32, py: f32| [px / sw * 2.0 - 1.0, 1.0 - py / sh * 2.0];
    let (a, b, c, d) = (ndc(x, y), ndc(x + w, y), ndc(x + w, y + h), ndc(x, y + h));
    for pos in [a, b, c, a, c, d] {
        out.push(Vert { pos, color });
    }
}

/// 3x5-ös bitmap betűk: soronként 3 bit, a legbaloldalibb a legmagasabb.
fn glyph(c: char) -> [u8; 5] {
    match c {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'S' => [0b111, 0b100, 0b111, 0b001, 0b111],
        _ => [0; 5],
    }
}
