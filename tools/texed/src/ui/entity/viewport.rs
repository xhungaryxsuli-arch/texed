//! A 3D nézet: a modell textúrázva, a jelenlegi pózban. Az oldalak hátulról előre rajzolódnak
//! (festő-algoritmus, egui mesh), egyszerű fénnyel.
//!
//! Egér: bal húzás az üres részen vagy jobb húzás: keringés · középső vagy Shift + bal húzás:
//! eltolás · görgő: közelítés · kattintás: kijelölés (rész, kocka, oldal) · a gizmó nyilai és
//! gyűrűi: mozgatás / forgatás (modellben a kockát vagy a részt, animációban kulcsot ír).

use super::view3d::{Camera, distance_to_segment, inside};
use super::{Gizmo, State, atlas, clip_value, current_pose, parent_matrix, part_matrices, set_key, tidy};
use crate::doc::project::Entry;
use crate::ui::App;
use bevy_math::{Mat4, Vec2, Vec3};
use egui::{Color32, Pos2, Sense, Shape, Stroke, vec2};
use f::engine::{Channel, EntityModel, Side, faces};

/// Mit csinál a húzás.
#[derive(Clone, Copy, Debug)]
pub enum Drag {
    Orbit,
    Pan,
    Gizmo { handle: Handle, target: Target, start: Pos2, original: Vec3, angle: f32, total: f32 },
}

/// A gizmó egy fogója: tengely (0..3) és fajta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    pub axis: usize,
    pub rotate: bool,
}

/// Amit a gizmó módosít.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    PartPivot(usize),
    PartRotation(usize),
    CubeFrom(usize, usize),
    CubeRotation(usize, usize),
    /// Animáció: a rész kulcsa ebben a csatornában.
    Key(usize, Channel),
}

const AXIS_COLORS: [Color32; 3] = [Color32::from_rgb(230, 80, 80), Color32::from_rgb(110, 200, 90), Color32::from_rgb(80, 140, 240)];
const ACCENT: Color32 = Color32::from_rgb(255, 200, 60);

/// Egy kirajzolt oldal a kijelöléshez.
struct Drawn {
    quad: [Pos2; 4],
    depth: f32,
    part: usize,
    cube: usize,
    side: Side,
}

/// A gizmó helye és tengelyei (modell térben, a módosított érték terében).
struct GizmoFrame {
    origin: Vec3,
    axes: [Vec3; 3],
    move_target: Target,
    rotate_target: Target,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let rect = response.rect;
    let painter = painter.with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(38, 41, 46));
    let Some(ei) = app.entity.current else {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Nincs entitás: hozz létre egyet balra.", egui::FontId::proportional(16.0), Color32::GRAY);
        return;
    };
    let model = app.project.content.entities[ei].model.clone();
    let pose = current_pose(&app.entity, &model);
    let Some(matrices) = part_matrices(&model, &pose) else {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Hibás hierarchia (kör vagy hiányzó szülő).", egui::FontId::proportional(16.0), Color32::LIGHT_RED);
        return;
    };

    // Kamera.
    let cam0 = app.entity.view.camera(rect);
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            app.entity.view.zoom(scroll);
        }
    }
    let cam = app.entity.view.camera(rect);

    // Textúrák.
    let used: Vec<Entry> = model.textures().iter().filter_map(|t| app.project.texture_index(t)).map(|i| app.project.content.textures[i].clone()).collect();
    let sizes: Vec<(String, Vec2)> = used.iter().map(|e| (e.name.clone(), Vec2::new(e.tex.size[0] as f32, e.tex.size[1] as f32))).collect();
    let atlas = atlas::update(&mut app.entity.atlas, ui.ctx(), used);

    ground(&painter, &cam);
    let drawn = draw_faces(&painter, &cam, &model, &matrices, &sizes, atlas);
    overlays(app, &painter, &cam, &model, &matrices, &drawn);
    let gizmo = gizmo_frame(&app.entity, &model, &matrices);
    let hover_handle = response.hover_pos().and_then(|p| gizmo.as_ref().and_then(|g| pick_handle(&app.entity, &cam, g, p)));
    if let Some(g) = &gizmo {
        draw_gizmo(&painter, &cam, g, app.entity.gizmo, hover_handle.or(match app.entity.drag {
            Some(Drag::Gizmo { handle, .. }) => Some(handle),
            _ => None,
        }));
    }

    interact(app, ui, &response, &cam0, &cam, &model, gizmo.as_ref(), &drawn);
    hud(app, &painter, rect, &model);
}

fn ground(painter: &egui::Painter, cam: &Camera) {
    let line = |a: Vec3, b: Vec3, stroke: Stroke| {
        if let (Some((pa, _)), Some((pb, _))) = (cam.project(a), cam.project(b)) {
            painter.line_segment([pa, pb], stroke);
        }
    };
    for i in -8..=8 {
        let v = i as f32 * 4.0;
        let stroke = Stroke::new(1.0, if i % 4 == 0 { Color32::from_white_alpha(40) } else { Color32::from_white_alpha(14) });
        line(Vec3::new(v, 0.0, -32.0), Vec3::new(v, 0.0, 32.0), stroke);
        line(Vec3::new(-32.0, 0.0, v), Vec3::new(32.0, 0.0, v), stroke);
    }
    // Az entitás eleje (+Z).
    line(Vec3::new(0.0, 0.0, 16.0), Vec3::new(0.0, 0.0, 24.0), Stroke::new(2.0, AXIS_COLORS[2]));
    if let Some((p, _)) = cam.project(Vec3::new(0.0, 0.0, 26.0)) {
        painter.text(p, egui::Align2::CENTER_CENTER, "elöl", egui::FontId::proportional(12.0), AXIS_COLORS[2]);
    }
}

/// Az oldalak egy egui-hálóban, hátulról előre. Nincs mélységpuffer, ezért az oldalak kis (legfeljebb
/// `TILE` egységes) csempékre bomlanak, és a csempék rendeződnek: így a nagy oldalak (törzs) nem
/// takarják ki a kisebb, előttük álló részeket (fej). A csempék a kijelöléshez is ezek.
fn draw_faces(painter: &egui::Painter, cam: &Camera, model: &EntityModel, matrices: &[Mat4], sizes: &[(String, Vec2)], atlas: &atlas::Atlas) -> Vec<Drawn> {
    const TILE: f32 = 2.0;
    let size_of = |name: &str| sizes.iter().find(|(n, _)| n == name).map(|(_, s)| *s);
    let light = Vec3::new(0.35, 0.85, 0.45).normalize();
    let mut quads = Vec::new();
    for face in faces(model, size_of) {
        let m = matrices[face.part];
        let normal = m.transform_vector3(face.normal()).normalize_or_zero();
        let center = m.transform_point3(face.origin + (face.edge_u + face.edge_v) * 0.5);
        if normal.dot(cam.eye - center) <= 0.0 {
            continue; // hátoldal
        }
        let shade = 0.55 + 0.45 * normal.dot(light).max(0.0);
        let nu = (face.edge_u.length() / TILE).ceil().clamp(1.0, 16.0) as usize;
        let nv = (face.edge_v.length() / TILE).ceil().clamp(1.0, 16.0) as usize;
        for j in 0..nv {
            for i in 0..nu {
                let st = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(a, b)| (a as f32 / nu as f32, b as f32 / nv as f32));
                let projected: Option<Vec<(Pos2, f32)>> =
                    st.iter().map(|&(s, t)| cam.project(m.transform_point3(face.origin + face.edge_u * s + face.edge_v * t))).collect();
                let Some(projected) = projected else { continue };
                let uvs = st.map(|(s, t)| atlas.uv(&face.texture, face.uv.at(s, t)));
                let depth = projected.iter().map(|p| p.1).sum::<f32>() / 4.0;
                let drawn = Drawn { quad: std::array::from_fn(|k| projected[k].0), depth, part: face.part, cube: face.cube, side: face.side };
                quads.push((drawn, uvs, shade));
            }
        }
    }
    quads.sort_by(|a, b| b.0.depth.total_cmp(&a.0.depth));
    let mut mesh = egui::Mesh::with_texture(atlas.texture.id());
    for (d, uvs, shade) in &quads {
        let base = mesh.vertices.len() as u32;
        let g = (shade * 255.0) as u8;
        for (p, uv) in d.quad.iter().zip(uvs) {
            mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv: uv.unwrap_or(Pos2::ZERO), color: Color32::from_rgb(g, g, g) });
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    painter.add(Shape::mesh(mesh));
    quads.into_iter().map(|q| q.0).collect()
}

/// A kijelölt kocka körvonala, a kijelölt oldal, a részek forgáspontjai.
fn overlays(app: &App, painter: &egui::Painter, cam: &Camera, model: &EntityModel, matrices: &[Mat4], drawn: &[Drawn]) {
    let s = &app.entity;
    for (i, m) in matrices.iter().enumerate() {
        if let Some((p, _)) = cam.project(m.transform_point3(Vec3::ZERO)) {
            let selected = s.part == Some(i);
            painter.circle(p, if selected { 4.5 } else { 3.0 }, if selected { ACCENT } else { Color32::from_gray(200) }, Stroke::new(1.0, Color32::BLACK));
        }
    }
    let Some(part) = s.part else { return };
    let outline = |cube: usize, stroke: Stroke| {
        let c = &model.parts[part].cubes[cube];
        let from = Vec3::from_array(c.from);
        let size = Vec3::from_array(c.size);
        let rot = f::engine::euler(Vec3::from_array(c.rotation));
        let center = from + size * 0.5;
        let corner = |i: usize| {
            let p = from + size * Vec3::new((i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32);
            matrices[part].transform_point3(center + rot * (p - center))
        };
        for (a, b) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
            if let (Some((pa, _)), Some((pb, _))) = (cam.project(corner(a)), cam.project(corner(b))) {
                painter.line_segment([pa, pb], stroke);
            }
        }
    };
    for ci in 0..model.parts[part].cubes.len() {
        if s.cube != Some(ci) {
            outline(ci, Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 200, 60, 70)));
        }
    }
    if let Some(ci) = s.cube.filter(|&c| c < model.parts[part].cubes.len()) {
        outline(ci, Stroke::new(1.5, ACCENT));
        if let Some(side) = s.face {
            for d in drawn.iter().filter(|d| d.part == part && d.cube == ci && d.side == side) {
                painter.add(Shape::convex_polygon(d.quad.to_vec(), Color32::from_rgba_unmultiplied(255, 200, 60, 50), Stroke::NONE));
            }
        }
    }
}

/// Mit mozgat a gizmó a jelenlegi kijelölésnél.
fn gizmo_frame(s: &State, model: &EntityModel, matrices: &[Mat4]) -> Option<GizmoFrame> {
    let part = s.part?;
    let parent = parent_matrix(model, matrices, part);
    let axes_of = |m: Mat4| [m.x_axis.truncate(), m.y_axis.truncate(), m.z_axis.truncate()];
    if s.clip.is_some() {
        // Animáció: a rész mozog a szülője terében; a forgatás is ott értelmezett.
        return Some(GizmoFrame {
            origin: matrices[part].transform_point3(Vec3::ZERO),
            axes: axes_of(parent),
            move_target: Target::Key(part, Channel::Position),
            rotate_target: Target::Key(part, Channel::Rotation),
        });
    }
    if let Some(ci) = s.cube.filter(|&c| c < model.parts[part].cubes.len()) {
        let c = &model.parts[part].cubes[ci];
        let center = Vec3::from_array(c.from) + Vec3::from_array(c.size) * 0.5;
        return Some(GizmoFrame {
            origin: matrices[part].transform_point3(center),
            axes: axes_of(matrices[part]),
            move_target: Target::CubeFrom(part, ci),
            rotate_target: Target::CubeRotation(part, ci),
        });
    }
    Some(GizmoFrame {
        origin: matrices[part].transform_point3(Vec3::ZERO),
        axes: axes_of(parent),
        move_target: Target::PartPivot(part),
        rotate_target: Target::PartRotation(part),
    })
}

/// A gizmó mérete: ennyi pixel a képernyőn, bármilyen távolságból.
fn gizmo_units(cam: &Camera, origin: Vec3, pixels: f32) -> f32 {
    let ppu = cam.screen_dir(origin, cam.right).map_or(1.0, |d| d.length().max(1e-3));
    pixels / ppu
}

fn ring(cam: &Camera, g: &GizmoFrame, axis: usize) -> Vec<Pos2> {
    let a = g.axes[axis].normalize_or_zero();
    let u = a.any_orthonormal_vector();
    let v = a.cross(u);
    let r = gizmo_units(cam, g.origin, 62.0);
    (0..=48)
        .filter_map(|i| {
            let t = i as f32 / 48.0 * std::f32::consts::TAU;
            cam.project(g.origin + (u * t.cos() + v * t.sin()) * r).map(|p| p.0)
        })
        .collect()
}

fn arrow(cam: &Camera, g: &GizmoFrame, axis: usize) -> Option<(Pos2, Pos2)> {
    let tip = g.origin + g.axes[axis].normalize_or_zero() * gizmo_units(cam, g.origin, 70.0);
    Some((cam.project(g.origin)?.0, cam.project(tip)?.0))
}

fn draw_gizmo(painter: &egui::Painter, cam: &Camera, g: &GizmoFrame, mode: Gizmo, active: Option<Handle>) {
    for axis in 0..3 {
        let hot = active.is_some_and(|h| h.axis == axis);
        let color = if hot { ACCENT } else { AXIS_COLORS[axis] };
        let width = if hot { 3.0 } else { 2.0 };
        match mode {
            Gizmo::Move => {
                if let Some((a, b)) = arrow(cam, g, axis) {
                    painter.arrow(a, b - a, Stroke::new(width, color));
                }
            }
            Gizmo::Rotate => {
                painter.add(Shape::line(ring(cam, g, axis), Stroke::new(width, color)));
            }
        }
    }
}

fn pick_handle(s: &State, cam: &Camera, g: &GizmoFrame, p: Pos2) -> Option<Handle> {
    let mut best: Option<(f32, Handle)> = None;
    for axis in 0..3 {
        let d = match s.gizmo {
            Gizmo::Move => arrow(cam, g, axis).map_or(f32::MAX, |(a, b)| distance_to_segment(p, a, b)),
            Gizmo::Rotate => {
                let pts = ring(cam, g, axis);
                pts.windows(2).map(|w| distance_to_segment(p, w[0], w[1])).fold(f32::MAX, f32::min)
            }
        };
        if d < 8.0 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, Handle { axis, rotate: s.gizmo == Gizmo::Rotate }));
        }
    }
    best.map(|b| b.1)
}

#[allow(clippy::too_many_arguments)]
fn interact(
    app: &mut App,
    ui: &egui::Ui,
    response: &egui::Response,
    cam0: &Camera,
    cam: &Camera,
    model: &EntityModel,
    gizmo: Option<&GizmoFrame>,
    drawn: &[Drawn],
) {
    let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
    let press = ui.input(|i| i.pointer.press_origin());
    if response.drag_started() {
        let primary = response.drag_started_by(egui::PointerButton::Primary);
        let handle = press.and_then(|p| gizmo.and_then(|g| pick_handle(&app.entity, cam, g, p)));
        app.entity.drag = if response.drag_started_by(egui::PointerButton::Middle) || (primary && shift) {
            Some(Drag::Pan)
        } else if let (true, Some(handle), Some(g), Some(start)) = (primary, handle, gizmo, press) {
            let target = if handle.rotate { g.rotate_target } else { g.move_target };
            let original = read_target(&app.entity, model, target);
            let center = cam.project(g.origin).map_or(start, |p| p.0);
            Some(Drag::Gizmo { handle, target, start, original, angle: (start - center).angle(), total: 0.0 })
        } else {
            Some(Drag::Orbit)
        };
    }
    match app.entity.drag {
        Some(Drag::Orbit) => app.entity.view.orbit(response.drag_delta()),
        Some(Drag::Pan) => {
            let delta = response.drag_delta();
            app.entity.view.pan(cam0, delta);
        }
        Some(Drag::Gizmo { handle, target, start, original, angle, total }) => {
            if let (Some(g), Some(p)) = (gizmo, response.interact_pointer_pos()) {
                let axis = g.axes[handle.axis];
                let value = if handle.rotate {
                    let center = cam.project(g.origin).map_or(start, |c| c.0);
                    let now = (p - center).angle();
                    let mut d = now - angle;
                    d = (d + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                    let total = total + d;
                    // A felénk néző tengely körüli pozitív forgás a képernyőn az óramutatóval ellentétes.
                    let facing = axis.dot(cam.eye - g.origin) > 0.0;
                    let mut deg = total.to_degrees() * if facing { -1.0 } else { 1.0 };
                    if !ctrl && app.entity.angle_snap > 0.0 {
                        deg = (deg / app.entity.angle_snap).round() * app.entity.angle_snap;
                    }
                    app.entity.drag = Some(Drag::Gizmo { handle, target, start, original, angle: now, total });
                    let mut v = original;
                    v[handle.axis] += deg;
                    v
                } else {
                    let sdir = cam.screen_dir(g.origin, axis).unwrap_or(Vec2::X);
                    let delta = p - start;
                    let mut amount = Vec2::new(delta.x, delta.y).dot(sdir) / sdir.length_squared().max(1e-6);
                    if !ctrl && app.entity.snap > 0.0 {
                        amount = (amount / app.entity.snap).round() * app.entity.snap;
                    }
                    let mut v = original;
                    v[handle.axis] += amount;
                    v
                };
                write_target(app, target, tidy(value));
            }
        }
        None => {}
    }
    if response.drag_stopped() {
        app.entity.drag = None;
    }

    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        let hit = drawn.iter().filter(|d| inside(&d.quad, p)).min_by(|a, b| a.depth.total_cmp(&b.depth));
        match hit {
            Some(d) => {
                let e = &mut app.entity;
                e.part = Some(d.part);
                // Animációban a részt választjuk (a kockák nem animálódnak).
                if e.clip.is_none() {
                    e.cube = Some(d.cube);
                    e.face = Some(d.side);
                } else {
                    e.cube = None;
                    e.face = None;
                }
            }
            None => {
                app.entity.cube = None;
                app.entity.face = None;
            }
        }
    }
    if response.hovered() && !ui.ctx().egui_wants_keyboard_input() {
        keys(app, ui, gizmo);
    }
}

fn keys(app: &mut App, ui: &egui::Ui, gizmo: Option<&GizmoFrame>) {
    use egui::Key;
    let pressed = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
    if pressed(Key::G) || pressed(Key::W) {
        app.entity.gizmo = Gizmo::Move;
    }
    if pressed(Key::R) || pressed(Key::E) {
        app.entity.gizmo = Gizmo::Rotate;
    }
    if pressed(Key::F)
        && let Some(g) = gizmo
    {
        app.entity.view.target = g.origin;
    }
}

/// A célérték jelenleg (a húzás kezdetén).
fn read_target(s: &State, model: &EntityModel, target: Target) -> Vec3 {
    match target {
        Target::PartPivot(p) => Vec3::from_array(model.parts[p].pivot),
        Target::PartRotation(p) => Vec3::from_array(model.parts[p].rotation),
        Target::CubeFrom(p, c) => Vec3::from_array(model.parts[p].cubes[c].from),
        Target::CubeRotation(p, c) => Vec3::from_array(model.parts[p].cubes[c].rotation),
        Target::Key(p, channel) => clip_value(s, model, p, channel),
    }
}

fn write_target(app: &mut App, target: Target, value: Vec3) {
    let state = &app.entity;
    if let Some(model) = state.current.map(|i| &mut app.project.content.entities[i].model) {
        match target {
            Target::PartPivot(p) => model.parts[p].pivot = value.to_array(),
            Target::PartRotation(p) => model.parts[p].rotation = value.to_array(),
            Target::CubeFrom(p, c) => model.parts[p].cubes[c].from = value.to_array(),
            Target::CubeRotation(p, c) => model.parts[p].cubes[c].rotation = value.to_array(),
            Target::Key(p, channel) => set_key(state, model, p, channel, value),
        }
    }
}

fn hud(app: &App, painter: &egui::Painter, rect: egui::Rect, model: &EntityModel) {
    let s = &app.entity;
    let mode = match s.clip.and_then(|c| model.animations.get(c)) {
        Some(clip) => format!("ANIMÁCIÓ: {}  ·  {:.2} / {:.2} s  ·  a mozgatás kulcsot ír", clip.name, s.time, clip.length),
        None => "MODELL: nyugalmi póz".to_string(),
    };
    let color = if s.clip.is_some() { Color32::from_rgb(255, 150, 90) } else { Color32::from_gray(170) };
    painter.text(rect.left_top() + vec2(10.0, 8.0), egui::Align2::LEFT_TOP, mode, egui::FontId::proportional(14.0), color);
    let tool = match s.gizmo {
        Gizmo::Move => "mozgatás (G)",
        Gizmo::Rotate => "forgatás (R)",
    };
    painter.text(
        rect.left_bottom() + vec2(10.0, -8.0),
        egui::Align2::LEFT_BOTTOM,
        format!("gizmó: {tool} · bal/jobb húzás: keringés · Shift/középső: eltolás · görgő: zoom · F: ráközelít · Ctrl: illesztés nélkül"),
        egui::FontId::proportional(12.0),
        Color32::GRAY,
    );
}
