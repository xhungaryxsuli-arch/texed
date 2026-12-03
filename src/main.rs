//! Chunk demó: dombos terep 16x3x16 chunkból.
//! Nyilak, vagy bal/jobb egérgombbal húzás: nézelődés, WASD: mozgás, Space/Shift: fel/le, Ctrl: gyorsítás,
//! F: blokk kiütése, G: blokk lerakása, [ / ]: idő vissza / előre, P: idő megállítása, - / +: lassabb /
//! gyorsabb nap, N: a malacok bólintanak, WASD: mozgás, Shift: futás, Space: ugrás / úszás fel, Ctrl vagy C: úszás le, egér: kamera, görgő: zoom, Tab: egér elengedése, F2: szabad kamera. V: fröccsenés a nézett vízfelszínen, X: részecske-bemutató, B: árnyék ki/be, Esc: kilépés.

mod fps;
mod pigs;
mod player;
mod water;
mod worldgen;

use bevy_app::{App, AppExit, Startup, Update};
use bevy_ecs::prelude::*;
use bevy_input::mouse::{MouseButton, MouseMotion};
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::{IVec3, Mat4, Vec2, Vec3, proj, vec2, vec3, vec4};
use f::blocks;
use f::engine::*;

blocks! {
    pub enum Blocks { Grass, Gravel, Stone, Cobble, Water, Dirt, Sand, Snow, Log, Leaves }
}

/// B: az árnyékok ki/be.
#[derive(Resource)]
struct ShadowsOn(bool);

impl Default for ShadowsOn {
    fn default() -> Self {
        Self(true)
    }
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
        .insert_resource(WindowDesc { title: "chunks".into(), msaa: 1, ..default() })
        .insert_resource(FrameLimiter { fps: Some(120.0) }) // vsync adja a ritmust
        .insert_resource(Assets::default())
        .insert_resource(Camera { pos: vec3(0.0, 40.0, 0.0), yaw: 0.6, pitch: -0.35 })
        .insert_resource(DayCycle::default())
        .insert_resource(ShadowsOn::default())
        .add_plugins((GraphicsPlugin, FrameLimiterPlugin, ChunksPlugin, ChunkStreamPlugin, EntityPlugin, ParticlePlugin, PhysicsPlugin))
        .init_resource::<player::PlayerInput>()
        .init_resource::<player::Orbit>()
        .init_resource::<player::FreeCam>()
        .add_systems(PhysicsStep, (player::control, pigs::think).in_set(PhysicsSet::Control))
        .add_systems(Startup, (setup, fps::setup).chain())
        .add_systems(
            Update,
            (
                (quit_on_escape, toggle_shadows, player::stream_focus, player::spawn, pigs::spawn_around, pigs::despawn_far, player::input, player::resume_follow, fly_camera, player::events, player::animate, player::camera, water::sync_surfaces).chain(),
                (water::underwater, water::throw_splash, water::particle_showcase, water::ambient_particles, control_time, edit_blocks, pigs::interact, pigs::animate, report_loaded, fps::update, draw, fps::draw).chain(),
            )
                .chain(),
        )
        .run();
}

/// A világ magja és a betöltési sugár (chunkban).
const WORLD_SEED: u32 = 20_261_203;
const VIEW_RADIUS: i32 = 9;

fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>) {
    let table = assets.load_blocks::<Blocks>("blocks.txt").unwrap_or_else(|e| panic!("{e}"));
    let textures = BlockTextures::new(&gfx, &table);
    let mut blocks = ChunkRenderer::new(
        &gfx,
        &assets,
        &table,
        &textures,
        ChunkRendererDesc { ambient_occlusion: true, ..default() },
    );
    commands.insert_resource(ShadowRenderer::new(&gfx, ShadowDesc::default()));
    let props = match assets.load_entities() {
        Ok(library) => {
            blocks.register_prisms(&table, &library);
            let entities = EntityRenderer::new(&gfx, &assets, &library, default());
            let props = worldgen::Props::find(&blocks, &entities);
            commands.insert_resource(entities);
            props
        }
        Err(e) => {
            eprintln!("[entity] nincsenek entitások: {e}");
            None
        }
    };
    let mut physics = PhysicsWorld::new(&table);
    physics.set_prism_sizes(blocks.prism_sizes());
    physics.liquid_surface_drop = water::SURFACE_DROP;
    player::physics_materials(&mut physics);
    commands.insert_resource(physics);
    commands.insert_resource(blocks);
    commands.insert_resource(ParticleRenderer::new(&gfx, &assets, &textures, &table, default()));
    commands.insert_resource(SkyRenderer::new(&gfx, &assets));
    commands.insert_resource(water::DemoTiles { water: table.tile_id("water"), cobble: table.tile_id("cobble"), grass: table.tile_id("grass_top"), heart: table.tile_id("heart") });
    let mut water = WaterSurfaceRenderer::new(&gfx, &assets, &textures, &table, default());
    water.set_material(WaterMaterial { tile: table.tile_id("water"), ..default() });
    commands.insert_resource(water);
    let mut effects = EffectRenderer::default();
    effects.add(WaterEffect::new(&gfx, &assets));
    commands.insert_resource(effects);

    gfx.state(State { depth: Some(DepthState::default()), cull: Cull::Back, ..default() });

    // A világ: zajból generált, a játékos körül streamelt. A kezdő oszlop a szárazföldön van.
    let world = std::sync::Arc::new(worldgen::WorldGen::new(WORLD_SEED, props));
    let spawn = world.spawn();
    let (generator, columns) = (world.clone(), world.clone());
    let mut streamer = ChunkStreamer::new(VIEW_RADIUS, move |chunk| generator.generate(chunk), move |column| columns.column_chunks(column));
    streamer.focus = vec3(spawn.x as f32 + 0.5, world.height(spawn.x, spawn.y) as f32, spawn.y as f32 + 0.5);
    commands.insert_resource(streamer);
    commands.insert_resource(worldgen::WorldRes(world));
}

fn toggle_shadows(keys: Res<ButtonInput<KeyCode>>, mut on: ResMut<ShadowsOn>) {
    if keys.just_pressed(KeyCode::KeyB) {
        on.0 = !on.0;
        eprintln!("[árnyék] {}", if on.0 { "be" } else { "ki" });
    }
}

fn quit_on_escape(keys: Res<ButtonInput<KeyCode>>, mut exit: MessageWriter<AppExit>) {
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

fn fly_camera(
    free: Res<player::FreeCam>,
    mut cam: ResMut<Camera>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut motion: MessageReader<MouseMotion>,
    dt: Res<DeltaTime>,
) {
    if !free.0 {
        return;
    }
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

/// F: a nézett blokk kiütése, G: blokk lerakása elé. Egyszerű sugárléptetés, 8 blokkig; a víz nem akadály
/// (belelerakva fröccsen).
fn edit_blocks(
    keys: Res<ButtonInput<KeyCode>>,
    cam: Res<Camera>,
    gfx: Res<Graphics>,
    mut chunks: ResMut<Chunks>,
    mut renderer: ResMut<ChunkRenderer>,
    mut water: ResMut<WaterSurfaceRenderer>,
    mut particles: ResMut<ParticleRenderer>,
    players: Query<&Body, With<player::Player>>,
    mut seed: Local<u32>,
) {
    let (breaking, placing) = (keys.just_pressed(KeyCode::KeyF), keys.just_pressed(KeyCode::KeyG));
    if !breaking && !placing {
        return;
    }
    // A sugár a karakter fejéből indul, a kamera nézési irányába.
    let forward = cam.forward();
    let origin = player::aim_origin(&players, &cam);
    let mut last_air = None;
    let mut hit = None;
    for i in 0..160 {
        let p = (origin + forward * (i as f32 * 0.05)).floor().as_ivec3();
        let block = chunks.block(p);
        if block.is_air() || block == Blocks::Water.into() {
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
        let into_water = water::is_water(&chunks, world);
        set_block(&mut chunks, &mut renderer, world, block);
        // A víz felszíne a blokk chunkjától és az alatta lévőtől függ.
        let (pos, _) = world_to_chunk(world);
        for p in [pos, pos - IVec3::Y] {
            if let Some(h) = chunks.at(p) {
                water::refresh_chunk(&gfx, &chunks, &mut water, h);
            }
        }
        if into_water && !block.is_air() {
            if *seed == 0 {
                *seed = 0x1234_5679;
            }
            let top = world.as_vec3() + Vec3::new(0.5, 0.875, 0.5);
            water::splash(&mut particles, top, 1.0, &mut seed);
        }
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

/// Ötmásodpercenként egy összefoglaló a világ állapotáról (chunkok, mesh, malacok, játékos).
fn report_loaded(
    chunks: Res<Chunks>,
    renderer: Res<ChunkRenderer>,
    pigs: Query<(), With<pigs::Pig>>,
    players: Query<&Body, With<player::Player>>,
    dt: Res<DeltaTime>,
    mut since: Local<(f32, u32)>,
) {
    since.0 += dt.as_secs_f32();
    since.1 += 1;
    if since.0 < 5.0 {
        return;
    }
    let fps = since.1 as f32 / since.0;
    *since = (0.0, 0);
    let (meshes, faces) = renderer.stats();
    let (pos, vel) = players.single().map_or((Vec3::ZERO, Vec3::ZERO), |b| (b.pos, b.vel));
    eprintln!(
        "[világ] {fps:.0} fps, chunk: {} (sorban {}), mesh: {meshes}, face: {faces}, malac: {}, játékos: {:.1} {:.1} {:.1} (sebesség {:.2} {:.2} {:.2})",
        chunks.loaded(),
        chunks.pending(),
        pigs.iter().count(),
        pos.x,
        pos.y,
        pos.z,
        vel.x,
        vel.y,
        vel.z
    );
}

fn draw(
    gfx: Res<Graphics>,
    cam: Res<Camera>,
    day: Res<DayCycle>,
    renderer: Res<ChunkRenderer>,
    entities: Option<Res<EntityRenderer>>,
    sky_renderer: Res<SkyRenderer>,
    water: Res<WaterSurfaceRenderer>,
    particles: Res<ParticleRenderer>,
    mut effects: ResMut<EffectRenderer>,
    mut shadows: ResMut<ShadowRenderer>,
    shadows_on: Res<ShadowsOn>,
    time: Res<Time>,
    dt: Res<DeltaTime>,
) {
    let sky = day.sky();
    let lighting = day.lighting();
    let entities = entities.as_deref();
    let revision = ShadowRevision { world: renderer.revision() + entities.map_or(0, EntityRenderer::static_revision), dynamic: entities.map_or(0, |e| e.dynamic_revision_near(cam.pos, shadows.dynamic_radius())) };
    if shadows_on.0 {
        shadows.render(&gfx, lighting.sun_dir, cam.pos, revision, |gfx, pass| {
            renderer.draw_shadow(gfx, pass);
            if let Some(e) = entities {
                e.draw_shadow(gfx, pass);
            }
        });
    }

    let size = gfx.size().as_vec2();
    let projection = proj::perspective(70f32.to_radians(), size.x / size.y.max(1.0), 0.1, 1000.0);
    let view_proj = projection * look_to(cam.pos, cam.forward(), Vec3::Y);
    let view = ChunkView {
        view_proj,
        camera: cam.pos,
        lighting,
        shadow: if shadows_on.0 { shadows.map() } else { None },
        time: time.elapsed_secs(),
    };
    // A jelenet: ha van aktív effekt (víz alatt), offscreen, különben közvetlenül a képernyőre.
    effects.scene(&gfx, |gfx| {
        gfx.clear(Clear { color: Some(sky.extend(1.0)), ..default() });
        sky_renderer.draw(gfx, view_proj, cam.pos, &day.sky_params(), time.elapsed_secs());
        renderer.draw(gfx, &view);
        if let Some(e) = entities {
            e.draw(gfx, &view);
        }
        // Az átlátszók a végén: előbb a víz, utána a részecskék.
        water.draw(gfx, &view, time.elapsed_secs());
        particles.draw(gfx, &ParticleView::new(view_proj, cam.forward()).lit(lighting));
    });
    effects.finish(&gfx, &EffectView { view_proj, camera: cam.pos, near: 0.1, far: 1000.0 }, dt.as_secs_f32());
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

    /// Az égbolt paraméterei a napszakból: a horizont színe a régi egyszínű égé, a zenit mélyebb,
    /// éjjel csillagok és a hold, nappal felhők.
    fn sky_params(&self) -> Sky {
        let horizon = self.sky();
        let sun = self.sun_dir();
        let day = smoothstep(-0.1, 0.25, sun.y);
        let zenith = vec3(0.01, 0.015, 0.05).lerp(vec3(0.18, 0.38, 0.8), day).lerp(horizon * 0.8, 0.0);
        let sun_color = vec3(1.0, 0.55, 0.3).lerp(vec3(1.0, 0.95, 0.8), smoothstep(0.0, 0.4, sun.y));
        Sky {
            zenith,
            horizon,
            ground: horizon * 0.7,
            sun_dir: sun,
            sun_color: sun_color * smoothstep(-0.12, 0.0, sun.y),
            moon_dir: -sun,
            moon_color: vec3(0.8, 0.85, 1.0) * smoothstep(-0.12, 0.0, -sun.y),
            stars: 1.0 - smoothstep(-0.15, 0.1, sun.y),
            cloud_color: vec3(0.35, 0.37, 0.45).lerp(vec3(1.0, 0.98, 0.95), day).lerp(vec3(1.0, 0.7, 0.55), smoothstep(0.0, 0.3, 0.3 - sun.y.abs()) * day),
            ..default()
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
