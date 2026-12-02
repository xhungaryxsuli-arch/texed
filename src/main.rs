use bevy_app::{App, AppExit, Startup, Update};
use bevy_ecs::prelude::*;
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::Mat4;
use bevy_math::{Vec2, Vec3, proj, vec4, vec2, vec3};
use bytemuck::{Pod, Zeroable};
use f::engine::*;
use f::impl_vertex;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct V {
    pos: Vec2,
    uv: Vec2,
}
impl_vertex!(V { pos: F32x2, uv: F32x2 });

const VERTS: [V; 4] = [
    V { pos: vec2(-0.5, -0.5), uv: vec2(0.0, 1.0) },
    V { pos: vec2(0.5, -0.5), uv: vec2(1.0, 1.0) },
    V { pos: vec2(0.5, 0.5), uv: vec2(1.0, 0.0) },
    V { pos: vec2(-0.5, 0.5), uv: vec2(0.0, 0.0) },
];

const INDICES: [u16; 6] = [0, 1, 2, 2, 3, 0];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CubeV {
    pos: Vec3,
}
impl_vertex!(CubeV { pos: F32x3 });

const CUBE_VERTS: [CubeV; 8] = [
    CubeV { pos: vec3(-0.5, -0.5, -0.5) },
    CubeV { pos: vec3(0.5, -0.5, -0.5) },
    CubeV { pos: vec3(0.5, 0.5, -0.5) },
    CubeV { pos: vec3(-0.5, 0.5, -0.5) },
    CubeV { pos: vec3(-0.5, -0.5, 0.5) },
    CubeV { pos: vec3(0.5, -0.5, 0.5) },
    CubeV { pos: vec3(0.5, 0.5, 0.5) },
    CubeV { pos: vec3(-0.5, 0.5, 0.5) },
];

const CUBE_INDICES: [u16; 36] = [
    0, 3, 2, 2, 1, 0, // hátsó (z-)
    4, 5, 6, 6, 7, 4, // elülső (z+)
    0, 4, 7, 7, 3, 0, // bal (x-)
    1, 2, 6, 6, 5, 1, // jobb (x+)
    0, 1, 5, 5, 4, 0, // alsó (y-)
    3, 7, 6, 6, 2, 3, // felső (y+)
];

/// A quad rajzolásához szükséges erőforrások.
#[derive(Resource)]
struct AppState {
    shader: Shader,
    vbo: Buffer,
    ibo: Buffer,
}

fn main() {
    App::new()
        .insert_resource(WindowDesc { title: "quad".into(), ..default() })
        .insert_resource(FrameLimiter { fps: None }) // vsync adja a ritmust
        .insert_resource(Assets::default())
        .add_plugins((GraphicsPlugin, FrameLimiterPlugin))
        .add_systems(Startup, setup)
        .add_systems(Update, (quit_on_escape, draw_quad))
        .run();
}

fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>) {
    let shader_path = assets.path("shaders/triangle.wgsl").unwrap();
    let shader = gfx.shader(ShaderSource::file(shader_path));

    gfx.state(State {
        depth: Some(DepthState::default()),
        cull: Cull::Back,
        ..default()
    });

    commands.insert_resource(AppState {
        shader,
        vbo: gfx.buffer(&CUBE_VERTS, BufferDesc::vertex::<CubeV>()),
        ibo: gfx.buffer(&CUBE_INDICES, BufferDesc::index_u16()),
    });
}

fn quit_on_escape(keys: Res<ButtonInput<KeyCode>>, mut exit: MessageWriter<AppExit>) {
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

fn draw_quad(gfx: Res<Graphics>, state: Res<AppState>, t: Res<Time>) {
    let aspect = gfx.size().x as f32 / gfx.size().y as f32;
    let projection = proj::orthographic(-aspect, aspect, -1.0, 1.0, -1.0, 1.0);
    state.shader.uniform("projection", projection);
    state.shader.uniform("model", Mat4::from_euler(bevy_math::EulerRot::XYZ, 
        t.elapsed_secs(), 
        t.elapsed_secs() * 2.0, 
        t.elapsed_secs() / 2.0
    ));
    state.shader.uniform("time", t.elapsed_secs());

    gfx.draw_indexed(&state.shader, &state.vbo, &state.ibo, CUBE_INDICES.len() as u32);
}
  
