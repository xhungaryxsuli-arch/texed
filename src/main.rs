//! Chunk demó: dombos terep 16x3x16 chunkból.
//! Nyilak, vagy bal/jobb egérgombbal húzás: nézelődés, WASD: mozgás, Space/Shift: fel/le, Ctrl: gyorsítás,
//! F: blokk kiütése, G: blokk lerakása, [ / ]: idő vissza / előre, P: idő megállítása, - / +: lassabb /
//! gyorsabb nap, N: a malacok bólintanak, Esc: kilépés.

mod pigs;

use bevy_app::{App, AppExit, Startup, Update};
use bevy_ecs::prelude::*;
use bevy_input::mouse::{MouseButton, MouseMotion};
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::{IVec3, Mat4, Vec2, Vec3, ivec3, proj, vec2, vec3, vec4};
use f::blocks;
use f::engine::*;

blocks! {
    pub enum Blocks { Grass, Gravel, Stone, Cobble }
}

#[derive(Resource)]
struct Camera {
    pos: Vec3,
    yaw: f32,
    pitch: f32,
}

impl Camera {
    fn forward(&self) -> Vec3 {
        vec3(self.yaw.cos() * self.pitch.cos(), self.pitch.sin(), self.yaw.sin() * self.pitch.cos())
    }
}

fn main() {
    App::new()
        .insert_resource(WindowDesc { title: "chunks".into(), ..default() })
        .insert_resource(FrameLimiter { fps: None }) // vsync adja a ritmust
        .insert_resource(Assets::default())
        .insert_resource(Camera { pos: vec3(0.0, 40.0, 0.0), yaw: 0.6, pitch: -0.35 })
        .insert_resource(DayCycle::default())
        .add_plugins((GraphicsPlugin, FrameLimiterPlugin, ChunksPlugin, EntityPlugin))
        .add_systems(Startup, (setup, pigs::spawn).chain())
        .add_systems(
            Update,
            (quit_on_escape, fly_camera, control_time, edit_blocks, pigs::update, report_loaded, draw).chain(),
        )
        .run();
}

/// Domborzat: fű a tetején, alatta kavics, mélyebben kő.
fn terrain(chunk: &mut Chunk) {
    let origin = chunk.origin();
    for x in 0..CHUNK_SIZE {
        for z in 0..CHUNK_SIZE {
            let wx = (origin.x + x as i32) as f32;
            let wz = (origin.z + z as i32) as f32;
            let height = terrain_height(wx, wz);
            for y in 0..CHUNK_SIZE {
                let wy = origin.y + y as i32;
                let block = if wy > height {
                    continue;
                } else if wy == height {
                    Blocks::Grass
                } else if wy > height - 4 {
                    Blocks::Gravel
                } else {
                    Blocks::Stone
                };
                chunk.set(bevy_math::uvec3(x, y, z), block);
            }
        }
    }
}

/// A domborzat magassága (a legfelső tömör blokk y-ja) egy oszlopban.
fn terrain_height(wx: f32, wz: f32) -> i32 {
    (12.0 + 9.0 * (wx * 0.045).sin() * (wz * 0.038).cos() + 4.0 * (wx * 0.11 + wz * 0.07).sin()) as i32
}

fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>, mut chunks: ResMut<Chunks>) {
    let table = assets.load_blocks::<Blocks>("blocks.txt").unwrap_or_else(|e| panic!("{e}"));
    let textures = BlockTextures::new(&gfx, &table);
    commands.insert_resource(ChunkRenderer::new(
        &gfx,
        &assets,
        &table,
        &textures,
        ChunkRendererDesc { ambient_occlusion: true, ..default() },
    ));
    commands.insert_resource(ShadowRenderer::new(&gfx, ShadowDesc::default()));
    match assets.load_entities() {
        Ok(library) => commands.insert_resource(EntityRenderer::new(&gfx, &assets, &library, default())),
        Err(e) => eprintln!("[entity] nincsenek entitások: {e}"),
    }

    gfx.state(State { depth: Some(DepthState::default()), cull: Cull::Back, ..default() });

    for x in -8..8 {
        for y in -1..2 {
            for z in -8..8 {
                chunks.load(ivec3(x, y, z), terrain);
            }
        }
    }
}

fn quit_on_escape(keys: Res<ButtonInput<KeyCode>>, mut exit: MessageWriter<AppExit>) {
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

fn fly_camera(
    mut cam: ResMut<Camera>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut motion: MessageReader<MouseMotion>,
    dt: Res<DeltaTime>,
) {
    let dt = dt.0.as_secs_f32();
    let dragging = mouse.any_pressed([MouseButton::Left, MouseButton::Right]);
    let mut look = Vec2::ZERO;
    for m in motion.read() {
        if dragging {
            look += m.delta * 0.004;
        }
    }
    // Nyilak: 2 radián másodpercenként.
    for (key, d) in [
        (KeyCode::ArrowLeft, vec2(-1.0, 0.0)),
        (KeyCode::ArrowRight, vec2(1.0, 0.0)),
        (KeyCode::ArrowUp, vec2(0.0, -1.0)),
        (KeyCode::ArrowDown, vec2(0.0, 1.0)),
    ] {
        if keys.pressed(key) {
            look += d * 2.0 * dt;
        }
    }
    cam.yaw += look.x;
    cam.pitch = (cam.pitch - look.y).clamp(-1.5, 1.5);
    let forward = cam.forward();
    let flat = vec3(forward.x, 0.0, forward.z).normalize_or_zero();
    let right = flat.cross(Vec3::Y);
    let mut dir = Vec3::ZERO;
    for (key, d) in [
        (KeyCode::KeyW, flat),
        (KeyCode::KeyS, -flat),
        (KeyCode::KeyD, right),
        (KeyCode::KeyA, -right),
        (KeyCode::Space, Vec3::Y),
        (KeyCode::ShiftLeft, -Vec3::Y),
    ] {
        if keys.pressed(key) {
            dir += d;
        }
    }
    let speed = if keys.pressed(KeyCode::ControlLeft) { 60.0 } else { 15.0 };
    cam.pos += dir.normalize_or_zero() * speed * dt;
}

/// F: a nézett blokk kiütése, G: blokk lerakása elé. Egyszerű sugárléptetés, 8 blokkig.
fn edit_blocks(
    keys: Res<ButtonInput<KeyCode>>,
    cam: Res<Camera>,
    mut chunks: ResMut<Chunks>,
    mut renderer: ResMut<ChunkRenderer>,
) {
    let (breaking, placing) = (keys.just_pressed(KeyCode::KeyF), keys.just_pressed(KeyCode::KeyG));
    if !breaking && !placing {
        return;
    }
    let forward = cam.forward();
    let mut last_air = None;
    let mut hit = None;
    for i in 0..160 {
        let p = (cam.pos + forward * (i as f32 * 0.05)).floor().as_ivec3();
        if chunks.block(p).is_air() {
            last_air = Some(p);
        } else {
            hit = Some(p);
            break;
        }
    }
    let target = match (breaking, hit, last_air) {
        (true, Some(h), _) => Some((h, BlockId::AIR)),
        (false, Some(_), Some(a)) => Some((a, Blocks::Cobble.into())),
        _ => None,
    };
    if let Some((world, block)) = target {
        set_block(&mut chunks, &mut renderer, world, block);
    }
}

/// Egy blokk átírása: chunk megkeresése, módosítás, újraépítés (a határon a szomszédoké is).
fn set_block(chunks: &mut Chunks, renderer: &mut ChunkRenderer, world: IVec3, block: BlockId) {
    let (pos, local) = world_to_chunk(world);
    let Some(handle) = chunks.at(pos) else { return };
    let Some(chunk) = chunks.get_mut(handle) else { return };
    chunk.set(local, block);
    renderer.set_dirty_around(chunks, world);
}

fn report_loaded(mut meshed: MessageReader<ChunkMeshLoaded>, chunks: Res<Chunks>, renderer: Res<ChunkRenderer>) {
    if meshed.read().count() > 0 {
        let (meshes, faces) = renderer.stats();
        eprintln!("[chunks] betöltve: {}, mesh: {meshes}, face: {faces}", chunks.loaded());
    }
}

fn draw(
    gfx: Res<Graphics>,
    cam: Res<Camera>,
    day: Res<DayCycle>,
    renderer: Res<ChunkRenderer>,
    entities: Option<Res<EntityRenderer>>,
    mut shadows: ResMut<ShadowRenderer>,
) {
    let sky = day.sky();
    let lighting = day.lighting();
    let entities = entities.as_deref();
    let revision = ShadowRevision { world: renderer.revision(), dynamic: entities.map_or(0, EntityRenderer::revision) };
    shadows.render(&gfx, lighting.sun_dir, cam.pos, revision, |gfx, pass| {
        renderer.draw_shadow(gfx, pass);
        if let Some(e) = entities {
            e.draw_shadow(gfx, pass);
        }
    });

    gfx.clear(Clear { color: Some(sky.extend(1.0)), ..default() });
    let size = gfx.size().as_vec2();
    let projection = proj::perspective(70f32.to_radians(), size.x / size.y.max(1.0), 0.1, 1000.0);
    let view = ChunkView {
        view_proj: projection * look_to(cam.pos, cam.forward(), Vec3::Y),
        camera: cam.pos,
        lighting,
        shadow: shadows.map(),
    };
    renderer.draw(&gfx, &view);
    if let Some(e) = entities {
        e.draw(&gfx, &view);
    }
}

/// Napszak: a játék dolga, az engine csak a kész fényeket és az árnyék irányát kapja.
#[derive(Resource)]
struct DayCycle {
    /// Óra, 0..24.
    hour: f32,
    /// Játékóra valódi másodpercenként.
    speed: f32,
    paused: bool,
}

impl Default for DayCycle {
    fn default() -> Self {
        // Egy nap 8 perc.
        Self { hour: 9.0, speed: 24.0 / 480.0, paused: false }
    }
}

impl DayCycle {
    /// A nap felé mutató irány: keleten (+x) kel, délen (+z) delel 55 fok magasan, nyugaton nyugszik.
    fn sun_dir(&self) -> Vec3 {
        let angle = (self.hour - 6.0) / 24.0 * std::f32::consts::TAU;
        let tilt = 35f32.to_radians();
        vec3(angle.cos(), angle.sin() * tilt.cos(), angle.sin() * tilt.sin())
    }

    /// Nappal a nap, éjjel a hold világít (és vet árnyékot); szürkületkor egyik sem.
    fn lighting(&self) -> Lighting {
        let sun = self.sun_dir();
        let day = smoothstep(-0.05, 0.2, sun.y);
        if sun.y > 0.0 {
            let warm = vec3(1.0, 0.55, 0.3).lerp(vec3(1.0, 0.93, 0.82), smoothstep(0.0, 0.5, sun.y));
            Lighting { sun_dir: sun, sun_color: warm * 0.95 * smoothstep(0.0, 0.08, sun.y), ambient: ambient(day) }
        } else {
            let moon = -sun;
            Lighting { sun_dir: moon, sun_color: vec3(0.16, 0.2, 0.32) * smoothstep(0.0, 0.15, moon.y), ambient: ambient(day) }
        }
    }

    fn sky(&self) -> Vec3 {
        let sun = self.sun_dir();
        let night = vec3(0.02, 0.03, 0.07);
        let dusk = vec3(0.85, 0.5, 0.35);
        let day = vec3(0.55, 0.72, 0.9);
        let low = night.lerp(dusk, smoothstep(-0.2, 0.0, sun.y));
        low.lerp(day, smoothstep(0.0, 0.3, sun.y))
    }
}

/// Semleges szórt fény nappal, kékes, sötét éjjel.
fn ambient(day: f32) -> Vec3 {
    vec3(0.04, 0.05, 0.09).lerp(vec3(0.34, 0.34, 0.35), day)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// [ / ]: idő vissza / előre (lenyomva tartva 3 óra másodpercenként), P: megállítás,
/// - / +: lassabban / gyorsabban.
fn control_time(mut day: ResMut<DayCycle>, keys: Res<ButtonInput<KeyCode>>, dt: Res<DeltaTime>) {
    let dt = dt.0.as_secs_f32();
    let before = (day.paused, day.speed);
    if keys.just_pressed(KeyCode::KeyP) {
        day.paused = !day.paused;
    }
    if keys.just_pressed(KeyCode::Minus) || keys.just_pressed(KeyCode::NumpadSubtract) {
        day.speed /= 2.0;
    }
    if keys.just_pressed(KeyCode::Equal) || keys.just_pressed(KeyCode::NumpadAdd) {
        day.speed *= 2.0;
    }
    let mut step = if day.paused { 0.0 } else { day.speed * dt };
    if keys.pressed(KeyCode::BracketRight) {
        step += 3.0 * dt;
    }
    if keys.pressed(KeyCode::BracketLeft) {
        step -= 3.0 * dt;
    }
    day.hour = (day.hour + step).rem_euclid(24.0);
    let scrubbed = keys.any_just_released([KeyCode::BracketLeft, KeyCode::BracketRight]);
    if before != (day.paused, day.speed) || scrubbed {
        let (h, m) = (day.hour as u32, (day.hour.fract() * 60.0) as u32);
        let state = if day.paused { "megállítva" } else { "megy" };
        eprintln!("[idő] {h:02}:{m:02}, {state}, egy nap {:.0} s", 24.0 / day.speed);
    }
}

/// Jobbkezes nézetmátrix (a bevy_math nem exportálja a glam `look_to_mat4`-et).
fn look_to(eye: Vec3, dir: Vec3, up: Vec3) -> Mat4 {
    let f = dir.normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        vec4(s.x, u.x, -f.x, 0.0),
        vec4(s.y, u.y, -f.y, 0.0),
        vec4(s.z, u.z, -f.z, 0.0),
        vec4(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}
