use bevy_app::{App, AppExit, Startup, Update};
use bevy_ecs::prelude::*;
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::{Mat4, Vec2, Vec3, Vec4, vec2, vec4};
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

const VERTS: [V; 3] = [
    V { pos: vec2(-0.5, -0.5), uv: vec2(0.0, 1.0) },
    V { pos: vec2(0.5, -0.5), uv: vec2(1.0, 1.0) },
    V { pos: vec2(0.5, 0.5), uv: vec2(1.0, 0.0) },
];

/// A quad rajzolásához szükséges erőforrások.
#[derive(Resource)]
struct AppState {
    shader: Shader,
    vbo: Buffer,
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
        ..default()
    });

    commands.insert_resource(AppState {
        shader,
        vbo: gfx.buffer(&VERTS, BufferDesc::vertex::<V>()),
    });
}

fn quit_on_escape(keys: Res<ButtonInput<KeyCode>>, mut exit: MessageWriter<AppExit>) {
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

fn draw_quad(gfx: Res<Graphics>, state: Res<AppState>, dt: Res<DeltaTime>) {
    gfx.draw_arrays(&state.shader, &state.vbo, 3);
}
