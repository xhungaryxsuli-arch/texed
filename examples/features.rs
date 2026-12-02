//! Kézi GPU-teszt az új draw-funkciókhoz: instancing, storage buffer, több group,
//! vertex pulling, indirect multi-draw. Futtatás: `cargo run --example features`.

use bevy_app::{App, AppExit, Startup, Update};
use bevy_ecs::prelude::*;
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::{Vec2, vec2, vec4};
use bytemuck::{Pod, Zeroable};
use f::engine::*;
use f::impl_vertex;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct V {
    pos: Vec2,
}
impl_vertex!(V { pos: F32x2 });

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    // [f32; N], mert a glam Vec4 16 bájtra igazított, és a Pod nem enged paddinget.
    offset: [f32; 2],
    color: [f32; 4],
}
impl_vertex!(Instance { offset: F32x2, color: F32x4 });

#[derive(Resource)]
struct Scene {
    instanced: Shader,
    pulled: Shader,
    quad: Buffer,
    quad_indices: Buffer,
    tri: Buffer,
    grid: Buffer,
    pair: Buffer,
    indirect: Buffer,
    palette: Buffer,
    corners: Buffer,
}

fn main() {
    App::new()
        .insert_resource(WindowDesc { title: "features".into(), ..default() })
        .insert_resource(Assets::default())
        .add_plugins((GraphicsPlugin, FrameLimiterPlugin))
        .add_systems(Startup, setup)
        .add_systems(Update, (quit_on_escape, draw))
        .run();
}

fn setup(mut commands: Commands, gfx: Res<Graphics>) {
    let instanced = gfx.shader(ShaderSource::file("assets/shaders/instanced.wgsl"));
    let pulled = gfx.shader(ShaderSource::file("assets/shaders/pulled.wgsl"));

    let quad = gfx.buffer(
        &[V { pos: vec2(-1.0, -1.0) }, V { pos: vec2(1.0, -1.0) }, V { pos: vec2(1.0, 1.0) }, V { pos: vec2(-1.0, 1.0) }],
        BufferDesc::vertex::<V>(),
    );
    let quad_indices = gfx.buffer(&[0u32, 1, 2, 2, 3, 0], BufferDesc::index());
    let tri = gfx.buffer(
        &[V { pos: vec2(-1.0, -1.0) }, V { pos: vec2(1.0, -1.0) }, V { pos: vec2(0.0, 1.0) }],
        BufferDesc::vertex::<V>(),
    );

    // 4x4-es rács példányonként: offset és szín.
    let grid: Vec<Instance> = (0..16)
        .map(|i| Instance {
            offset: [((i % 4) as f32 - 1.5) * 0.18, ((i / 4) as f32 - 1.5) * 0.18],
            color: [1.0, 1.0, 1.0, 1.0],
        })
        .collect();
    let grid = gfx.buffer(&grid, BufferDesc::instance::<Instance>());

    let pair = gfx.buffer(
        &[
            Instance { offset: [-0.2, 0.0], color: [1.0, 1.0, 1.0, 1.0] },
            Instance { offset: [0.2, 0.0], color: [0.6, 0.6, 0.6, 1.0] },
        ],
        BufferDesc::instance::<Instance>(),
    );

    // Két indirect parancs: ugyanaz a háromszög, de a második a 2. példánytól (first_instance = 1).
    let indirect = gfx.buffer(
        &[
            DrawIndirectCommand { vertex_count: 3, instance_count: 1, first_vertex: 0, first_instance: 0 },
            DrawIndirectCommand { vertex_count: 3, instance_count: 1, first_vertex: 0, first_instance: 1 },
        ],
        BufferDesc::indirect(),
    );

    let palette = gfx.buffer(
        &[vec4(1.0, 0.3, 0.3, 1.0), vec4(0.3, 1.0, 0.3, 1.0), vec4(0.3, 0.3, 1.0, 1.0), vec4(1.0, 1.0, 0.3, 1.0)],
        BufferDesc::storage(),
    );
    let corners = gfx.buffer(
        &[vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0), vec2(-1.0, -1.0)],
        BufferDesc::storage(),
    );

    instanced.buffer("palette", &palette);
    pulled.buffer("corners", &corners);

    commands.insert_resource(Scene { instanced, pulled, quad, quad_indices, tri, grid, pair, indirect, palette, corners });
}

fn quit_on_escape(keys: Res<ButtonInput<KeyCode>>, mut exit: MessageWriter<AppExit>) {
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

fn draw(gfx: Res<Graphics>, s: Res<Scene>) {
    gfx.clear(Clear { color: Some(vec4(0.04, 0.04, 0.06, 1.0)), ..default() });

    // A) instancing: indexelt négyzet, 16 példány, példányonkénti vertex buffer + paletta (storage, 1. group)
    s.instanced.uniform("origin", vec2(-0.55, 0.35));
    s.instanced.uniform("scale", 0.07f32);
    gfx.draw_indexed_instanced(&s.instanced, &[&s.quad, &s.grid], &s.quad_indices, 6, 16);

    // C) indirect multi-draw: 2 parancs, a másodiknak first_instance = 1
    s.instanced.uniform("origin", vec2(-0.55, -0.5));
    s.instanced.uniform("scale", 0.18f32);
    gfx.draw_arrays_indirect(&s.instanced, &[&s.tri, &s.pair], &s.indirect, 0, 2);

    gfx.memory_barrier(); // nem csinál semmit, csak a pass lezárás/újranyitás működését teszteli

    // B) vertex pulling: nincs vertex buffer, 6 csúcs x 9 példány, uniform a 2. group-ban
    s.pulled.uniform("origin", vec2(0.2, -0.3));
    s.pulled.uniform("cell", 0.3f32);
    gfx.draw_arrays_instanced(&s.pulled, &[], 6, 9);
}
