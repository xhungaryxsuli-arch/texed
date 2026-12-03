//! Malacok (játéklogika, nem az engine része): a játékos körül maguktól megjelennek a rétek és erdők
//! füvén csoportokban, és eltűnnek, ha messze kerülnek. Testük van (`Body`): járnak, ugranak az akadály
//! előtt, úsznak, a játékos és egymás tolja őket. Kószálnak, megállnak; megsimogatva (E) örülnek (szívek),
//! megütve (bal egérgomb) elszaladnak; N-re bólintanak; a fejük a kamera felé fordul.

use crate::player::{self, Player};
use crate::water::DemoTiles;
use crate::worldgen::{Biome, WorldRes};
use crate::Camera;
use bevy_ecs::prelude::*;
use bevy_input::mouse::MouseButton;
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::{Mat4, Vec2, Vec3, Vec4, vec2, vec3};
use f::engine::*;

/// Legfeljebb ennyi malac él egyszerre; megjelenési és eltűnési távolság (blokk).
const MAX_PIGS: usize = 36;
const SPAWN_MIN: f32 = 22.0;
const SPAWN_MAX: f32 = 70.0;
const DESPAWN_DISTANCE: f32 = 105.0;
/// Interakció hatótávolsága a játékos fejétől (blokk).
const PET_REACH: f32 = 4.5;
const HIT_REACH: f32 = 3.6;
const PIG_SIZE: Vec3 = Vec3::new(0.8, 0.85, 0.8);

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    Wander,
    /// Elszalad a megadott irányba (vízszintes egységvektor).
    Flee(Vec2),
    /// Örül: áll, ugrál.
    Happy,
}

#[derive(Component)]
pub struct Pig {
    state: State,
    /// A következő állapotváltásig hátralévő idő.
    timer: f32,
    /// Merre néz (radián; 0: +z).
    heading: f32,
    /// A kószálás iránya és sebessége.
    wander: Vec2,
    seed: u32,
    /// A fej jelenlegi fordulata (pitch, yaw fok).
    head: Vec2,
    nod: bool,
    /// Hátralévő idő a következő örömugrásig.
    hop: f32,
}

impl Pig {
    fn new(seed: u32) -> Self {
        Self { state: State::Idle, timer: 1.0, heading: 0.0, wander: Vec2::ZERO, seed, head: Vec2::ZERO, nod: false, hop: 0.0 }
    }

    fn rand(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 10_000) as f32 / 10_000.0
    }
}

/// A malacok megjelenése: ritkán próbál újat, ha kevés van, csoportokban a játékos körüli gyűrűben.
pub fn spawn_around(
    mut commands: Commands,
    players: Query<&Body, With<Player>>,
    pigs: Query<&Body, With<Pig>>,
    chunks: Res<Chunks>,
    world: Res<WorldRes>,
    entities: Option<ResMut<EntityRenderer>>,
    dt: Res<DeltaTime>,
    mut timer: Local<f32>,
    mut seed: Local<u32>,
) {
    let (Ok(player), Some(mut entities)) = (players.single(), entities) else { return };
    *timer -= dt.as_secs_f32();
    if *timer > 0.0 || pigs.iter().count() >= MAX_PIGS {
        return;
    }
    *timer = 0.35;
    if *seed == 0 {
        *seed = 0x9e37_79b9;
    }
    let Some(model) = entities.model("malac") else { return };
    let mut rand = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed % 100_000) as f32 / 100_000.0
    };
    let angle = rand() * std::f32::consts::TAU;
    let distance = SPAWN_MIN + rand() * (SPAWN_MAX - SPAWN_MIN);
    let center = player.pos + vec3(angle.cos(), 0.0, angle.sin()) * distance;
    // Rét vagy erdő füvén, betöltött területen.
    let (cx, cz) = (center.x.floor() as i32, center.z.floor() as i32);
    if !matches!(world.0.column(cx, cz).biome, Biome::Plains | Biome::Forest) {
        return;
    }
    let group = 1 + (rand() * 3.0) as u32;
    for i in 0..group {
        let (x, z) = (cx + (rand() * 5.0) as i32 - 2 * (i > 0) as i32, cz + (rand() * 5.0) as i32 - 2 * (i > 0) as i32);
        let ground = world.0.height(x, z);
        let cell = bevy_math::ivec3(x, ground, z);
        let (chunk, _) = world_to_chunk(cell + bevy_math::IVec3::Y);
        if !chunks.at(chunk).is_some_and(|h| chunks.is_loaded(h)) {
            continue;
        }
        if !chunks.block(cell + bevy_math::IVec3::Y).is_air() || !chunks.block(cell + bevy_math::IVec3::Y * 2).is_air() || chunks.block(cell).is_air() {
            continue;
        }
        let pos = vec3(x as f32 + 0.5, ground as f32 + 1.05, z as f32 + 0.5);
        let handle = entities.spawn(model, Mat4::from_translation(pos));
        let mut body = Body::new(pos, PIG_SIZE);
        body.mass = 1.0;
        body.params.step_height = 0.55;
        body.params.ground_accel = 30.0;
        let mut pig = Pig::new((rand() * 1e6) as u32 | 1);
        pig.heading = rand() * std::f32::consts::TAU;
        commands.spawn((pig, body, handle));
    }
}

/// A messzire került malacok eltűnnek.
pub fn despawn_far(mut commands: Commands, players: Query<&Body, With<Player>>, pigs: Query<(Entity, &Body), With<Pig>>) {
    let Ok(player) = players.single() else { return };
    for (entity, body) in &pigs {
        if body.pos.distance(player.pos) > DESPAWN_DISTANCE || body.pos.y < -20.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// A malacok döntései a fizikai fix lépésben: kószálás, megállás, menekülés, ugrás az akadály előtt.
pub fn think(mut pigs: Query<(&mut Pig, &mut Body)>, players: Query<&Body, (With<Player>, Without<Pig>)>, cfg: Res<PhysicsConfig>) {
    let dt = cfg.step;
    let player = players.single().ok().map(|b| b.pos);
    for (mut pig, mut body) in &mut pigs {
        pig.timer -= dt;
        pig.hop -= dt;
        match pig.state {
            State::Idle => {
                body.wish = Vec2::ZERO;
                if pig.timer <= 0.0 {
                    let angle = pig.rand() * std::f32::consts::TAU;
                    let speed = 0.9 + pig.rand() * 0.7;
                    pig.wander = vec2(angle.sin(), angle.cos()) * speed;
                    pig.state = State::Wander;
                    pig.timer = 2.0 + pig.rand() * 4.0;
                }
            }
            State::Wander => {
                body.wish = pig.wander;
                if pig.timer <= 0.0 {
                    pig.state = State::Idle;
                    pig.timer = 1.0 + pig.rand() * 4.0;
                }
            }
            State::Flee(away) => {
                body.wish = away * 4.8;
                if pig.timer <= 0.0 {
                    pig.state = State::Idle;
                    pig.timer = 1.5;
                }
            }
            State::Happy => {
                body.wish = Vec2::ZERO;
                // A játékos felé fordul, és időnként örömében ugrik.
                if let Some(p) = player {
                    let to = vec2(p.x - body.pos.x, p.z - body.pos.z);
                    if to != Vec2::ZERO {
                        pig.wander = to.normalize() * 0.01;
                    }
                }
                if pig.hop <= 0.0 && body.on_ground {
                    body.vel.y = 4.4;
                    pig.hop = 0.55;
                }
                if pig.timer <= 0.0 {
                    pig.state = State::Idle;
                    pig.timer = 2.0;
                }
            }
        }
        // Akadály előtt átugrik; vízben fel-fel úszik.
        let moving = body.wish != Vec2::ZERO;
        if moving && body.hit_wall && body.on_ground {
            body.vel.y = 6.4;
        }
        if body.in_liquid && moving {
            body.vel.y += (2.5 - body.vel.y).max(0.0) * 0.2;
        }
        // Irány: a mozgás felé, vagy (örömben) a játékos felé fordul.
        let facing = if body.wish != Vec2::ZERO { Some(body.wish) } else if pig.state == State::Happy { Some(pig.wander) } else { None };
        if let Some(dir) = facing.filter(|d| d.length_squared() > 1e-6) {
            let target = dir.x.atan2(dir.y);
            let diff = (target - pig.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            pig.heading += diff * (1.0 - (-10.0 * dt).exp());
        }
    }
}

/// A malacok kirajzolása: hely (interpolálva), irány, animáció (seta / all), fej a kamera felé, N: bólintás.
pub fn animate(
    mut pigs: Query<(&mut Pig, &Body, &EntityRenderHandle)>,
    mut entities: Option<ResMut<EntityRenderer>>,
    cam: Res<Camera>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<PhysicsTime>,
    dt: Res<DeltaTime>,
) {
    let Some(entities) = entities.as_mut() else { return };
    let dt = dt.as_secs_f32();
    let nod = keys.just_pressed(KeyCode::KeyN);
    for (mut pig, body, handle) in &mut pigs {
        let Some(mut e) = entities.get_mut(handle) else { continue };
        let pos = body.render_pos(time.alpha);
        e.set_transform(Mat4::from_translation(pos) * Mat4::from_rotation_y(pig.heading));
        let walking = body.horizontal_speed() > 0.35 && body.on_ground || body.in_liquid && body.horizontal_speed() > 0.3;
        let clip = if walking { "seta" } else { "all" };
        if !e.is_playing(clip) {
            e.crossfade(clip, Play::default().fade(0.25));
        }
        if walking {
            e.set_speed("seta", (body.horizontal_speed() / 1.2).clamp(0.6, 3.2));
        }
        if nod {
            e.play("biccent", Play::once());
        }
        // A fej a kamera felé fordul (közelről), egyébként előre néz.
        let to = cam.pos - (pos + Vec3::Y * 0.6);
        let wants = if to.length() < 9.0 {
            let yaw = to.x.atan2(to.z) - pig.heading;
            let yaw = (yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            vec2((to.y / vec2(to.x, to.z).length().max(0.1)).atan().to_degrees().clamp(-25.0, 25.0) * -1.0, yaw.to_degrees().clamp(-55.0, 55.0))
        } else {
            Vec2::ZERO
        };
        let head = pig.head;
        pig.head += (wants - head) * (1.0 - (-6.0 * dt).exp());
        pig.nod = nod;
        e.set_part("fej", PartPose { rotation: vec3(pig.head.x, pig.head.y, 0.0), ..PartPose::REST });
    }
}

/// E: simogatás, bal egérgomb: ütés. A céltárgy az, amit a nézési sugár a fej magasságától eltalál.
pub fn interact(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Res<Cursor>,
    cam: Res<Camera>,
    players: Query<&Body, With<Player>>,
    mut pigs: Query<(&mut Pig, &mut Body), Without<Player>>,
    tiles: Res<DemoTiles>,
    mut particles: ResMut<ParticleRenderer>,
    mut seed: Local<u32>,
) {
    let pet = keys.just_pressed(KeyCode::KeyE);
    let hit = cursor.grabbed && mouse.just_pressed(MouseButton::Left);
    if !pet && !hit {
        return;
    }
    let origin = player::aim_origin(&players, &cam);
    let dir = cam.forward();
    let reach = if hit { HIT_REACH } else { PET_REACH };
    // A legközelebbi malac, amelyet a sugár eltalál (kissé kövér dobozzal, hogy könnyű célozni).
    let target = pigs
        .iter_mut()
        .filter_map(|(pig, body)| body.aabb().grow(Vec3::splat(0.25)).ray(origin, dir, reach).map(|(t, _)| (t, pig, body)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, mut pig, mut body)) = target else { return };
    if *seed == 0 {
        *seed = 0x5bd1_e995;
    }
    let player_pos = players.single().map_or(origin, |b| b.pos);
    if hit {
        let away = vec2(body.pos.x - player_pos.x, body.pos.z - player_pos.z).normalize_or(vec2(dir.x, dir.z));
        pig.state = State::Flee(away);
        pig.timer = 3.0;
        body.vel += vec3(away.x * 5.5, 5.0, away.y * 5.5);
        body.on_ground = false;
        poof(&mut particles, body.pos + Vec3::Y * 0.5, &mut seed);
    } else {
        pig.state = State::Happy;
        pig.timer = 2.4;
        pig.hop = 0.1;
        hearts(&mut particles, body.pos + Vec3::Y * 1.0, tiles.heart, &mut seed);
    }
}

/// Szívek a malac fölött (textúrázott, világító, lassan felszálló részecskék).
fn hearts(particles: &mut ParticleRenderer, pos: Vec3, tile: Option<TileId>, seed: &mut u32) {
    let mut rand = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed % 10_000) as f32 / 10_000.0
    };
    for _ in 0..5 {
        particles.spawn(ParticleDesc {
            pos: pos + vec3(rand() - 0.5, rand() * 0.3, rand() - 0.5) * 0.7,
            vel: vec3((rand() - 0.5) * 0.4, 0.7 + rand() * 0.5, (rand() - 0.5) * 0.4),
            drag: 0.6,
            life: 1.3 + rand() * 0.4,
            size: [0.05, 0.32 + rand() * 0.12],
            color: [Vec4::ONE, Vec4::new(1.0, 1.0, 1.0, 0.0)],
            tile,
            emission: 0.85,
            fade_in: 0.15,
            ..Default::default()
        });
    }
}

/// Kis porfelhő ütéskor.
fn poof(particles: &mut ParticleRenderer, pos: Vec3, seed: &mut u32) {
    for i in 0..8 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        let a = i as f32 / 8.0 * std::f32::consts::TAU;
        particles.spawn(ParticleDesc {
            pos,
            vel: vec3(a.cos(), 0.4, a.sin()) * (1.0 + (*seed % 100) as f32 / 100.0),
            drag: 3.0,
            life: 0.45,
            size: [0.18, 0.38],
            color: [Vec4::new(0.95, 0.85, 0.85, 0.6), Vec4::new(0.95, 0.85, 0.85, 0.0)],
            shape: ParticleShape::Soft,
            ..Default::default()
        });
    }
}
