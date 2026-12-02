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

const VERTS: [V; 4] = [
    V { pos: vec2(-0.5, -0.5), uv: vec2(0.0, 1.0) },
    V { pos: vec2(0.5, -0.5), uv: vec2(1.0, 1.0) },
    V { pos: vec2(0.5, 0.5), uv: vec2(1.0, 0.0) },
    V { pos: vec2(-0.5, 0.5), uv: vec2(0.0, 0.0) },
];
const INDICES: [u32; 6] = [0, 1, 2, 2, 3, 0];

/// A quad rajzolásához szükséges erőforrások.
#[derive(Resource)]
struct Quad {
    shader: Shader,
    vbo: Buffer,
    ibo: Buffer,
    atlas: Texture,
    /// Ebbe rajzoljuk a jelenetet, majd textúraként kirakjuk a képernyőre.
    target: RenderTarget,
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
    let shader_path = assets.path("shaders/quad.wgsl").unwrap();
    let shader = gfx.shader(ShaderSource::file(shader_path));

    let image = assets.load_image("textures/atlas.png").unwrap_or_else(|e| panic!("{e}"));
    let texture = gfx.texture(TextureDesc {
        filter: Filter::Nearest,
        wrap: Wrap::Clamp,
        mips: Mips::None,
        ..TextureDesc::from_image(&image)
    });

    gfx.state(State {
        blend: Some(Blend::alpha()),
        depth: Some(DepthState::default()), // Less teszt, mélységírással
        ..default()
    });

    let target = gfx.render_target(RenderTargetDesc { size: bevy_math::uvec2(256, 256), ..default() });

    commands.insert_resource(Quad {
        shader,
        atlas: texture,
        target,
        vbo: gfx.buffer(&VERTS, BufferDesc::vertex::<V>()),
        ibo: gfx.buffer(&INDICES, BufferDesc::index()),
    });
}

fn quit_on_escape(keys: Res<ButtonInput<KeyCode>>, mut exit: MessageWriter<AppExit>) {
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

fn draw_quad(gfx: Res<Graphics>, quad: Res<Quad>, dt: Res<DeltaTime>, mut t: Local<f32>) {
    *t += dt.as_secs_f32();
    let shader = &quad.shader;
    let draw = |gfx: &Graphics| gfx.draw_indexed(shader, &quad.vbo, &quad.ibo, INDICES.len() as u32);

    // 1. menet: a jelenet (két mélységi sorrendű quad) a 256x256-os targetbe.
    gfx.render_to(&quad.target, |gfx| {
        let proj = bevy_math::proj::orthographic(-1.0, 1.0, -1.0, 1.0, -10.0, 10.0);
        gfx.clear(Clear { color: Some(vec4(0.10, 0.12, 0.25, 1.0)), ..default() });
        shader.texture("albedo", &quad.atlas);

        let near = proj * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.5)) * Mat4::from_rotation_z(*t)
            * Mat4::from_scale(Vec3::splat(0.8));
        shader.uniform("mvp", near);
        shader.uniform("tint", Vec4::ONE);
        draw(gfx);

        let far = proj * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.5)) * Mat4::from_scale(Vec3::splat(1.6));
        shader.uniform("mvp", far);
        shader.uniform("tint", vec4(0.4, 0.9, 0.5, 1.0));
        draw(gfx);
    });

    // 2. menet: a swapchainre három quad, amelyek a target színét textúraként mintavételezik.
    let size = gfx.size();
    let aspect = size.x as f32 / size.y as f32;
    let proj = bevy_math::proj::orthographic(-aspect, aspect, -1.0, 1.0, -10.0, 10.0);
    gfx.clear(Clear { color: Some(vec4(0.05, 0.05, 0.05, 1.0)), ..default() });
    shader.texture("albedo", quad.target.color());
    shader.uniform("tint", Vec4::ONE);
    for (i, x) in [-1.1f32, 0.0, 1.1].into_iter().enumerate() {
        let angle = if i == 1 { -*t * 0.5 } else { 0.0 };
        let mvp = proj * Mat4::from_translation(Vec3::new(x * 0.8, 0.0, 0.0)) * Mat4::from_rotation_z(angle)
            * Mat4::from_scale(Vec3::splat(0.7));
        shader.uniform("mvp", mvp);
        draw(&gfx);
    }
}
