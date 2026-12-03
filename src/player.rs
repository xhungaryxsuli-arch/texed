//! A játékos (játéklogika, nem az engine része): egy testtel (`Body`) és egy animált modellel
//! rendelkező karakter, külső nézetű kamerával. A vezérlő a fizikai fix lépésben fut
//! (`PhysicsSet::Control`): a kamerához képest értelmezi a WASD-t, ugrik (coyote-idő, pufferelt
//! gomb, változó magasság), úszik, és a karakter a mozgás irányába fordul. A megjelenítés a két
//! fizikai lépés között interpolál; az animáció a test állapotából (földön, levegőben, vízben,
//! sebesség) választ klipet, a földet érés és a vízbe lépés porral / fröccsenéssel jár.

use crate::worldgen::WorldRes;
use crate::{Blocks, Camera, water};
use bevy_ecs::prelude::*;
use bevy_input::mouse::{MouseMotion, MouseWheel};
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::{Mat4, Vec2, Vec3, Vec4, ivec3, vec2, vec3};
use f::engine::*;

/// A karakter doboza: szélesség, magasság, mélység (blokk). A modell 2 blokk magas, ennyire kicsinyítve.
const BODY_SIZE: Vec3 = Vec3::new(0.6, 1.8, 0.6);
const MODEL_SCALE: f32 = 0.9;

/// Mozgás (blokk / s).
const WALK_SPEED: f32 = 4.4;
const RUN_SPEED: f32 = 7.6;
const JUMP_SPEED: f32 = 9.2;
/// A földről lelépés után még ennyi ideig (s) lehet ugrani, és ennyivel előbb (s) is eltárolódik az ugrás.
const COYOTE: f32 = 0.12;
const JUMP_BUFFER: f32 = 0.14;
/// Úszás: felfelé és lefelé (blokk / s).
const SWIM_UP: f32 = 3.6;
const SWIM_DOWN: f32 = 3.2;
/// A kamera célpontja a talppont fölött (a fej magassága).
const CAMERA_HEIGHT: f32 = 1.65;
const MOUSE_SENSITIVITY: f32 = 0.0025;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anim {
    Idle,
    Walk,
    Run,
    Jump,
    Fall,
    Swim,
}

impl Anim {
    fn clip(self) -> &'static str {
        match self {
            Anim::Idle => "idle",
            Anim::Walk => "walk",
            Anim::Run => "run",
            Anim::Jump => "jump",
            Anim::Fall => "fall",
            Anim::Swim => "swim",
        }
    }
}

#[derive(Component)]
pub struct Player {
    /// Merre néz a karakter (radián; 0: +z, a modell eleje).
    facing: f32,
    /// A földről lelépés óta eltelt idő.
    since_ground: f32,
    /// Az ugrás nyomva volt-e az előző fizikai lépésben (a magasság-levágáshoz).
    jumping: bool,
    anim: Anim,
    /// Hány másodperc a földet érés animációjából hátra van (nem váltunk át közben fallra).
    landing: f32,
}

impl Default for Player {
    fn default() -> Self {
        Self { facing: 0.0, since_ground: 0.0, jumping: false, anim: Anim::Idle, landing: 0.0 }
    }
}

/// A bemenet, frame-enként gyűjtve; a fizikai lépések ebből olvasnak.
#[derive(Resource, Default)]
pub struct PlayerInput {
    /// x: jobbra, y: előre (−1..1).
    axis: Vec2,
    sprint: bool,
    jump_held: bool,
    /// Hátralévő idő, amíg egy lenyomott ugrás érvényes.
    jump_buffer: f32,
    dive: bool,
}

/// A külső nézetű kamera.
#[derive(Resource, Default)]
pub struct Orbit(pub OrbitCamera);

/// Szabad (repülő) kamera hibakereséshez: F2. Ilyenkor a karakter áll, az egér elengedett.
#[derive(Resource, Default)]
pub struct FreeCam(pub bool);

/// A streamer fókusza a karakter (különben a kezdőpont): ez körül töltődik be a világ.
pub fn stream_focus(players: Query<&Body, With<Player>>, mut streamer: ResMut<ChunkStreamer>) {
    if let Ok(body) = players.single() {
        streamer.focus = body.pos;
    }
}

/// A karaktert csak akkor tesszük le, ha alatta már betöltött a világ.
pub fn spawn(
    mut commands: Commands,
    chunks: Res<Chunks>,
    entities: Option<ResMut<EntityRenderer>>,
    existing: Query<(), With<Player>>,
    mut orbit: ResMut<Orbit>,
    mut cursor: ResMut<Cursor>,
    world: Res<WorldRes>,
) {
    if !existing.is_empty() {
        return;
    }
    let Some(mut entities) = entities else { return };
    let Some(model) = entities.model("player") else { return };
    // A kezdőpont: a világ szárazföldi kezdőoszlopa vagy a legközelebbi szabad oszlop (nem fa, nem sziklaé).
    let spawn = world.0.spawn();
    let loaded = |x: i32, z: i32| {
        let (chunk, _) = world_to_chunk(ivec3(x, world.0.height(x, z) + 1, z));
        chunks.at(chunk).is_some_and(|h| chunks.is_loaded(h))
    };
    let free = |x: i32, z: i32| {
        let g = world.0.height(x, z);
        loaded(x, z) && chunks.block(ivec3(x, g + 1, z)).is_air() && chunks.block(ivec3(x, g + 2, z)).is_air() && !chunks.block(ivec3(x, g, z)).is_air()
    };
    let Some((x, z)) = (0..6i32).find_map(|r| {
        (-r..=r)
            .flat_map(move |dx| (-r..=r).map(move |dz| (dx, dz)))
            .map(|(dx, dz)| (spawn.x + dx, spawn.y + dz))
            .find(|&(x, z)| free(x, z))
    }) else {
        return;
    };
    let pos = vec3(x as f32 + 0.5, world.0.height(x, z) as f32 + 1.1, z as f32 + 0.5);
    let handle = entities.spawn(model, Mat4::from_translation(pos));
    let mut body = Body::new(pos, BODY_SIZE);
    // Nehezebb a malacoknál: ő tolja őket.
    body.mass = 2.5;
    commands.spawn((Player::default(), body, handle));
    // A kamera a karakter mögött kezd, és az egér rögzül.
    orbit.0.snap();
    cursor.grabbed = true;
}

/// Billentyűk és egér (frame-enként): mozgás-tengelyek, ugrás-puffer, kamera-forgatás és zoom.
pub fn input(
    keys: Res<ButtonInput<KeyCode>>,
    mut motion: MessageReader<MouseMotion>,
    mut wheel: MessageReader<MouseWheel>,
    mut input: ResMut<PlayerInput>,
    mut orbit: ResMut<Orbit>,
    mut cursor: ResMut<Cursor>,
    mut free: ResMut<FreeCam>,
    dt: Res<DeltaTime>,
) {
    if keys.just_pressed(KeyCode::Tab) {
        cursor.grabbed = !cursor.grabbed;
    }
    if keys.just_pressed(KeyCode::F2) {
        free.0 = !free.0;
        cursor.grabbed = !free.0;
    }
    let axis = |plus: KeyCode, minus: KeyCode| keys.pressed(plus) as i32 as f32 - keys.pressed(minus) as i32 as f32;
    input.axis = vec2(axis(KeyCode::KeyD, KeyCode::KeyA), axis(KeyCode::KeyW, KeyCode::KeyS));
    input.sprint = keys.pressed(KeyCode::ShiftLeft);
    input.dive = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::KeyC);
    input.jump_held = keys.pressed(KeyCode::Space);
    if keys.just_pressed(KeyCode::Space) {
        input.jump_buffer = JUMP_BUFFER;
    }
    input.jump_buffer = (input.jump_buffer - dt.as_secs_f32()).max(0.0);

    let mut look = Vec2::ZERO;
    for m in motion.read() {
        look += m.delta;
    }
    if cursor.grabbed && !free.0 {
        orbit.0.look(look * MOUSE_SENSITIVITY);
    }
    for w in wheel.read() {
        if !free.0 {
            orbit.0.zoom(-w.y * 0.8);
        }
    }
}

/// A vezérlő a fizikai fix lépésben: mozgás a kamerához képest, ugrás, úszás.
pub fn control(
    mut players: Query<(&mut Player, &mut Body)>,
    mut input: ResMut<PlayerInput>,
    orbit: Res<Orbit>,
    free: Res<FreeCam>,
    cfg: Res<PhysicsConfig>,
) {
    let Ok((mut player, mut body)) = players.single_mut() else { return };
    let dt = cfg.step;
    if free.0 {
        body.wish = Vec2::ZERO;
        return;
    }
    // A mozgás iránya: a kamera vízszintes irányához képest.
    let yaw = orbit.0.yaw;
    let forward = vec2(yaw.cos(), yaw.sin());
    let right = vec2(-yaw.sin(), yaw.cos());
    let wish_dir = (forward * input.axis.y + right * input.axis.x).normalize_or_zero();
    let speed = if input.sprint { RUN_SPEED } else { WALK_SPEED };
    body.wish = wish_dir * speed;
    if wish_dir != Vec2::ZERO {
        let target = wish_dir.x.atan2(wish_dir.y);
        let diff = (target - player.facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        // Gyorsabban fordul, mint amennyire a kamera mozog.
        player.facing += diff * (1.0 - (-14.0 * dt).exp());
    }

    // Ugrás: coyote-idő + pufferelt gomb.
    if body.on_ground {
        player.since_ground = 0.0;
    } else {
        player.since_ground += dt;
    }
    let can_jump = body.on_ground || player.since_ground < COYOTE;
    if body.in_liquid {
        // Úszás: ugrás = fel, Ctrl / C = le; a felszínen az ugrás kiemel a vízből.
        let target = if input.jump_held {
            SWIM_UP
        } else if input.dive {
            -SWIM_DOWN
        } else {
            body.vel.y
        };
        if input.jump_held || input.dive {
            body.vel.y += (target - body.vel.y) * (1.0 - (-8.0 * dt).exp());
        }
        if !body.head_underwater && input.jump_buffer > 0.0 {
            body.vel.y = JUMP_SPEED * 0.85;
            input.jump_buffer = 0.0;
            player.jumping = true;
        }
    } else if input.jump_buffer > 0.0 && can_jump {
        body.vel.y = JUMP_SPEED;
        body.on_ground = false;
        player.since_ground = COYOTE;
        player.jumping = true;
        input.jump_buffer = 0.0;
    } else if player.jumping && !input.jump_held && body.vel.y > 0.0 {
        // A gomb elengedése levágja az ugrás magasságát.
        body.vel.y *= 0.55;
        player.jumping = false;
    }
    if body.on_ground && body.vel.y <= 0.0 {
        player.jumping = false;
    }
}

/// A test eseményei (földet érés, vízbe lépés) → por, fröccsenés, animáció.
pub fn events(
    mut players: Query<(&mut Player, &mut Body, &EntityRenderHandle)>,
    mut entities: Option<ResMut<EntityRenderer>>,
    mut particles: ResMut<ParticleRenderer>,
    chunks: Res<Chunks>,
    mut seed: Local<u32>,
) {
    let Ok((mut player, mut body, handle)) = players.single_mut() else { return };
    let events = body.take_events();
    if *seed == 0 {
        *seed = 0x51ed_270b;
    }
    if let Some(impact) = events.landed {
        if impact > 7.0 {
            player.landing = 0.35;
            if let Some(mut e) = entities.as_mut().and_then(|e| e.get_mut(handle)) {
                e.play("land", Play::once().fade(0.05));
            }
        }
        dust(&mut particles, body.pos, (impact / 12.0).min(1.5), &mut seed);
    }
    let surface = |pos: Vec3| {
        // A felszín magassága a test alatt / körül: felfelé a víz tetejéig.
        let mut cell = pos.floor().as_ivec3();
        for _ in 0..4 {
            if water::is_water(&chunks, cell + glam_up()) {
                cell += glam_up();
            }
        }
        vec3(pos.x, water::surface_y(cell), pos.z)
    };
    if let Some(speed) = events.entered_liquid
        && speed > 2.0
    {
        water::splash(&mut particles, surface(body.pos), (speed / 9.0).clamp(0.3, 2.0), &mut seed);
    }
    if let Some(speed) = events.exited_liquid
        && speed > 3.0
    {
        water::splash(&mut particles, surface(body.pos), 0.5, &mut seed);
    }
}

fn glam_up() -> bevy_math::IVec3 {
    bevy_math::IVec3::Y
}

/// Egy kis porfelhő a lábnál (földet érés).
fn dust(particles: &mut ParticleRenderer, pos: Vec3, strength: f32, seed: &mut u32) {
    let mut rand = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed % 10_000) as f32 / 10_000.0
    };
    for _ in 0..(8.0 * strength) as u32 + 4 {
        let angle = rand() * std::f32::consts::TAU;
        particles.spawn(ParticleDesc {
            pos: pos + vec3(0.0, 0.1, 0.0),
            vel: vec3(angle.cos(), 0.3 + rand() * 0.6, angle.sin()) * (0.8 + rand() * 1.4 * strength),
            drag: 3.0,
            life: 0.45 + rand() * 0.25,
            size: [0.16 + rand() * 0.1, 0.34],
            color: [Vec4::new(0.72, 0.68, 0.6, 0.55), Vec4::new(0.72, 0.68, 0.6, 0.0)],
            shape: ParticleShape::Soft,
            ..Default::default()
        });
    }
}

/// A modell helye, iránya és animációja a test állapotából; a fej a kamera felé fordul.
pub fn animate(
    mut players: Query<(&mut Player, &Body, &EntityRenderHandle)>,
    mut entities: Option<ResMut<EntityRenderer>>,
    orbit: Res<Orbit>,
    time: Res<PhysicsTime>,
    dt: Res<DeltaTime>,
    mut particles: ResMut<ParticleRenderer>,
    mut carry: Local<f32>,
    mut seed: Local<u32>,
) {
    let Ok((mut player, body, handle)) = players.single_mut() else { return };
    let Some(entities) = entities.as_mut() else { return };
    let dt = dt.as_secs_f32();
    player.landing = (player.landing - dt).max(0.0);

    let horizontal = body.horizontal_speed();
    let anim = if body.in_liquid {
        Anim::Swim
    } else if !body.on_ground {
        if body.vel.y > 0.5 { Anim::Jump } else { Anim::Fall }
    } else if horizontal > WALK_SPEED + 0.8 {
        Anim::Run
    } else if horizontal > 0.4 {
        Anim::Walk
    } else {
        Anim::Idle
    };

    let pos = body.render_pos(time.alpha);
    let transform = Mat4::from_translation(pos) * Mat4::from_rotation_y(player.facing) * Mat4::from_scale(Vec3::splat(MODEL_SCALE));
    let Some(mut e) = entities.get_mut(handle) else { return };
    e.set_transform(transform);
    // A földet érés animáció közben nem szakítjuk meg az álló / járó állapotok közt (ő rétegezett).
    if anim != player.anim {
        let fade = match anim {
            Anim::Jump => 0.06,
            Anim::Fall => 0.15,
            _ => 0.18,
        };
        e.crossfade(anim.clip(), Play { restart: anim == Anim::Jump, ..Play::default().fade(fade) });
        player.anim = anim;
    }
    match anim {
        Anim::Walk => e.set_speed("walk", (horizontal / WALK_SPEED).clamp(0.5, 1.5)),
        Anim::Run => e.set_speed("run", (horizontal / RUN_SPEED).clamp(0.7, 1.4)),
        Anim::Swim => e.set_speed("swim", 0.6 + horizontal * 0.25),
        _ => {}
    }
    // A fej a kamera irányába néz (korlátozott szögben).
    let cam_dir = vec2(orbit.0.yaw.cos(), orbit.0.yaw.sin());
    let target = cam_dir.x.atan2(cam_dir.y);
    let rel = (target - player.facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let yaw_deg = rel.to_degrees().clamp(-55.0, 55.0);
    let pitch_deg = (-orbit.0.pitch.to_degrees() * 0.5).clamp(-30.0, 30.0);
    e.set_part("head", PartPose { rotation: vec3(pitch_deg, yaw_deg, 0.0), ..PartPose::REST });

    // Futás közben apró por a lábnál.
    if *seed == 0 {
        *seed = 0x2f6b_41d3;
    }
    if anim == Anim::Run && body.on_ground {
        *carry += dt * 9.0;
        while *carry >= 1.0 {
            *carry -= 1.0;
            *seed ^= *seed << 13;
            *seed ^= *seed >> 17;
            *seed ^= *seed << 5;
            let r = (*seed % 1000) as f32 / 1000.0;
            particles.spawn(ParticleDesc {
                pos: pos + vec3(0.0, 0.08, 0.0),
                vel: vec3((r - 0.5) * 0.6, 0.5, (0.5 - r) * 0.6),
                drag: 2.5,
                life: 0.4,
                size: [0.1, 0.22],
                color: [Vec4::new(0.7, 0.66, 0.58, 0.4), Vec4::new(0.7, 0.66, 0.58, 0.0)],
                shape: ParticleShape::Soft,
                ..Default::default()
            });
        }
    }
}

/// A külső nézetű kamera: a karakter feje körül kering, a fal elől behúzódik; a `Camera` resource-ot
/// (a rajzolás, a víz alatti állapot, a malacok fej-követése ezt olvassák) a kamera állása szerint tölti.
pub fn camera(
    players: Query<&Body, With<Player>>,
    mut orbit: ResMut<Orbit>,
    mut cam: ResMut<Camera>,
    physics: Option<Res<PhysicsWorld>>,
    chunks: Res<Chunks>,
    time: Res<PhysicsTime>,
    dt: Res<DeltaTime>,
    free: Res<FreeCam>,
) {
    if free.0 {
        return;
    }
    let (Ok(body), Some(physics)) = (players.single(), physics) else { return };
    let target = body.render_pos(time.alpha) + Vec3::Y * CAMERA_HEIGHT;
    let pose = orbit.0.update(&physics, &chunks, target, dt.as_secs_f32());
    cam.pos = pose.position;
    cam.yaw = orbit.0.yaw;
    cam.pitch = orbit.0.pitch;
}

/// A szabad kamerából visszaváltva a külső kamera a karakter mellé ugrik.
pub fn resume_follow(free: Res<FreeCam>, mut orbit: ResMut<Orbit>, mut was: Local<bool>) {
    if *was && !free.0 {
        orbit.0.snap();
    }
    *was = free.0;
}

/// A karakter feje (a blokk-szerkesztés sugarának kezdőpontja); ha nincs karakter, a kamera.
pub fn aim_origin(players: &Query<&Body, With<Player>>, cam: &Camera) -> Vec3 {
    players.single().map_or(cam.pos, |b| b.eye())
}

/// A játék blokk-fizikai anyagai: a kavics lassabb, csúszósabb.
pub fn physics_materials(world: &mut PhysicsWorld) {
    world.set_block_physics(Blocks::Gravel, BlockPhysics { friction: 0.8, speed: 0.9, bounce: 0.0 });
}
