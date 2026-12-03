//! Fizika: tengelyhez igazított dobozok ütközése a voxel-világgal, gravitáció, lépcsőlépés,
//! folyadék (felhajtás, közegellenállás, lassabb esés), talaj-anyagok (súrlódás, sebesség, pattanás),
//! sugárkövetés és külső nézetű kamera. A világot a `Chunks`-ból olvassa (blokkok, Prismek,
//! BlockEntityk); a be nem töltött rész tömör.
//!
//! ```ignore
//! // Beállítás: a folyadék-jelzők és a Prismek méretei az asset-táblákból.
//! let mut world = PhysicsWorld::new(&table);
//! world.set_prism_sizes(blocks.prism_sizes());
//! world.set_block_physics(Blocks::Gravel, BlockPhysics { friction: 0.8, speed: 0.9, bounce: 0.0 });
//! commands.insert_resource(world);
//!
//! // Test: egy komponens; a vezérlő a `PhysicsSet::Control`-ban állítja a `wish`-t és a `vel`-t.
//! commands.spawn(Body::new(spawn, vec3(0.6, 1.8, 0.6)));
//!
//! app.add_plugins(PhysicsPlugin)
//!    .add_systems(PhysicsStep, my_controller.in_set(PhysicsSet::Control));
//! ```
//!
//! **Fix lépés:** a `PhysicsStep` ütemezés 1/60 s-onként fut (a frame idejétől függetlenül, frame-enként
//! legfeljebb 5-ször); a játék vezérlője is ebben fut, így a mozgás determinisztikus. A megjelenítés a
//! `Body::render_pos(PhysicsTime::alpha)`-val a két lépés között interpolál, így magas FPS-nél is sima.

mod aabb;
mod body;
mod camera;
mod world;

pub use aabb::Aabb;
pub use body::{Body, BodyEvents, BodyParams, push_apart};
pub use camera::{CameraPose, OrbitCamera};
pub use world::{BlockPhysics, CellKind, PhysicsWorld, RayHit};

use super::internal::DeltaTime;
use bevy_app::{App, Plugin, PreUpdate};
use bevy_ecs::prelude::*;
use bevy_ecs::schedule::ScheduleLabel;

/// A fix fizikai lépés ütemezése.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PhysicsStep;

/// A fizikai lépés rendszerkészletei: előbb a vezérlők (`Control`), utána a testek léptetése (`Step`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum PhysicsSet {
    Control,
    Step,
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct PhysicsConfig {
    /// A gravitáció (blokk / s²).
    pub gravity: f32,
    /// A fix lépés hossza (s).
    pub step: f32,
    /// Frame-enként legfeljebb ennyi lépés (különben a szimuláció lassabban fut, nem fagy le).
    pub max_steps: u32,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self { gravity: 26.0, step: 1.0 / 60.0, max_steps: 5 }
    }
}

/// A fix lépések időzítése.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct PhysicsTime {
    accumulator: f32,
    /// Hányadánál tart a frame a két lépés között (0..1), az interpolációhoz.
    pub alpha: f32,
    /// Az utolsó frame-ben lefutott lépések száma.
    pub steps: u32,
}

fn run_physics_steps(world: &mut World) {
    let cfg = *world.resource::<PhysicsConfig>();
    let dt = world.get_resource::<DeltaTime>().map_or(1.0 / 60.0, |d| d.as_secs_f32()).min(0.1);
    let mut time = *world.resource::<PhysicsTime>();
    time.accumulator += dt;
    let mut steps = 0;
    while time.accumulator >= cfg.step && steps < cfg.max_steps {
        world.run_schedule(PhysicsStep);
        time.accumulator -= cfg.step;
        steps += 1;
    }
    if steps == cfg.max_steps {
        time.accumulator = time.accumulator.min(cfg.step);
    }
    time.steps = steps;
    time.alpha = time.accumulator / cfg.step;
    *world.resource_mut::<PhysicsTime>() = time;
}

fn step_bodies(world: Option<Res<PhysicsWorld>>, chunks: Res<super::chunks::Chunks>, cfg: Res<PhysicsConfig>, mut bodies: Query<&mut Body>) {
    let Some(world) = world else { return };
    for mut body in &mut bodies {
        world.step_body(&chunks, &mut body, cfg.step, cfg.gravity);
    }
    // A testek tolják egymást (páronként; néhány száz testig olcsó).
    let mut pairs = bodies.iter_combinations_mut();
    while let Some([mut a, mut b]) = pairs.fetch_next() {
        push_apart(&mut a, &mut b);
    }
}

pub struct PhysicsPlugin;

impl Plugin for PhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PhysicsConfig>()
            .init_resource::<PhysicsTime>()
            .add_schedule(Schedule::new(PhysicsStep))
            .configure_sets(PhysicsStep, (PhysicsSet::Control, PhysicsSet::Step).chain())
            .add_systems(PhysicsStep, step_bodies.in_set(PhysicsSet::Step))
            .add_systems(PreUpdate, run_physics_steps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::blocks::{BlockId, Side};
    use crate::engine::chunk_renderer::PrismId;
    use crate::engine::chunks::Chunks;
    use bevy_math::{IVec3, UVec3, Vec2, Vec3, vec3};

    const STONE: BlockId = BlockId(1);
    const WATER: BlockId = BlockId(2);

    /// Egy chunk: kő padló y 0..=4, a `build` további dolgokat tesz bele.
    fn world(build: impl Fn(&mut crate::engine::chunks::Chunk) + Send + Sync + 'static) -> (PhysicsWorld, Chunks) {
        let mut chunks = Chunks::default();
        chunks.load(IVec3::ZERO, move |c| {
            for y in 0..5 {
                for z in 0..32 {
                    for x in 0..32 {
                        c.set(UVec3::new(x, y, z), STONE);
                    }
                }
            }
            build(c);
        });
        chunks.generate_pending();
        let mut w = PhysicsWorld::from_flags(&[false, false, true]);
        w.set_prism_sizes(vec![vec3(1.0, 0.5, 1.0)]);
        (w, chunks)
    }

    fn run(w: &PhysicsWorld, chunks: &Chunks, b: &mut Body, seconds: f32) {
        let dt = 1.0 / 60.0;
        for _ in 0..(seconds / dt) as u32 {
            w.step_body(chunks, b, dt, 26.0);
        }
    }

    fn player(pos: Vec3) -> Body {
        Body::new(pos, vec3(0.6, 1.8, 0.6))
    }

    #[test]
    fn falls_and_lands_on_the_floor_with_an_impact_event() {
        let (w, chunks) = world(|_| {});
        let mut b = player(vec3(16.5, 12.0, 16.5));
        run(&w, &chunks, &mut b, 2.0);
        assert!(b.on_ground && (b.pos.y - 5.0).abs() < 0.01, "{:?}", b.pos);
        assert_eq!(b.vel.y, 0.0);
        assert!(b.take_events().landed.unwrap() > 10.0);
    }

    #[test]
    fn a_wall_stops_walking() {
        let (w, chunks) = world(|c| {
            for y in 5..9 {
                for z in 0..32 {
                    c.set(UVec3::new(20, y, z), STONE);
                }
            }
        });
        let mut b = player(vec3(16.5, 5.0, 16.5));
        b.wish = Vec2::new(4.0, 0.0);
        run(&w, &chunks, &mut b, 3.0);
        assert!(b.hit_wall && b.pos.x < 20.0 - 0.3 + 0.01 && b.pos.x > 19.5, "{:?}", b.pos);
        assert_eq!(b.vel.x, 0.0);
    }

    #[test]
    fn a_half_block_prism_is_stepped_onto_but_a_full_block_is_not() {
        // Fél blokk magas Prism (PrismId(0) mérete 1x0.5x1) az x=20 cellában, egész blokk az x=24-ben.
        let (w, chunks) = world(|c| {
            c.add_prism(PrismId(0), vec3(20.0, 5.0, 16.0), Side::Top);
            c.set(UVec3::new(24, 5, 16), STONE);
        });
        let mut b = player(vec3(18.5, 5.0, 16.5));
        b.wish = Vec2::new(3.0, 0.0);
        run(&w, &chunks, &mut b, 1.2);
        assert!(b.pos.x > 21.0, "felment a félblokkra és tovább: {:?}", b.pos);
        run(&w, &chunks, &mut b, 3.0);
        assert!(b.pos.x < 24.0 - 0.3 + 0.01, "az egész blokk megállítja: {:?}", b.pos);
        assert!(b.hit_wall);
    }

    #[test]
    fn water_slows_the_fall_and_floats_the_body() {
        let (w, chunks) = world(|c| {
            for y in 5..13 {
                for z in 8..24 {
                    for x in 8..24 {
                        c.set(UVec3::new(x, y, z), WATER);
                    }
                }
            }
        });
        // Levegőben esve nagy a sebesség, a vízben lassul.
        let mut b = player(vec3(16.5, 30.0, 16.5));
        let mut entry_speed = 0.0;
        let mut min_vy: f32 = 0.0;
        for _ in 0..(12.0 * 60.0) as u32 {
            w.step_body(&chunks, &mut b, 1.0 / 60.0, 26.0);
            if let Some(v) = b.take_events().entered_liquid {
                entry_speed = v;
            }
            min_vy = min_vy.min(b.vel.y);
        }
        assert!(entry_speed > 15.0, "{entry_speed}");
        assert!(b.in_liquid && b.submerged > 0.6 && b.submerged < 1.0, "{}", b.submerged);
        assert!(b.vel.y.abs() < 0.5, "lebeg: {}", b.vel.y);
        // A felszín (y = 13 - 0.125) körül úszik: a feje kilóg.
        assert!(b.pos.y + 1.8 > 12.5 && b.pos.y < 12.9, "{}", b.pos.y);
        // A víz lassítja az esést: a terminális sebesség a vízben jóval kisebb, mint a levegőben.
        let mut deep = player(vec3(16.5, 12.6, 16.5));
        deep.vel.y = -30.0;
        run(&w, &chunks, &mut deep, 0.4);
        assert!(deep.vel.y > -10.0, "{}", deep.vel.y);
        assert!(min_vy < -20.0);
    }

    #[test]
    fn walking_speed_depends_on_the_ground_material() {
        let (mut w, chunks) = world(|_| {});
        w.set_block_physics(STONE, BlockPhysics { speed: 0.5, ..Default::default() });
        let mut slow = player(vec3(10.5, 5.0, 16.5));
        slow.wish = Vec2::new(6.0, 0.0);
        run(&w, &chunks, &mut slow, 1.5);
        let mut normal_world = world(|_| {});
        let mut fast = player(vec3(10.5, 5.0, 16.5));
        fast.wish = Vec2::new(6.0, 0.0);
        run(&normal_world.0, &normal_world.1, &mut fast, 1.5);
        assert!(slow.pos.x - 10.5 < (fast.pos.x - 10.5) * 0.7, "{} vs {}", slow.pos.x, fast.pos.x);
        normal_world.0.unloaded_solid = false;
    }

    #[test]
    fn bodies_push_each_other_by_mass() {
        let mut light = player(vec3(10.0, 5.0, 10.0));
        let mut heavy = player(vec3(10.4, 5.0, 10.0));
        light.mass = 1.0;
        heavy.mass = 3.0;
        push_apart(&mut light, &mut heavy);
        assert!(light.vel.x < 0.0 && heavy.vel.x > 0.0, "széttolja");
        assert!(light.vel.x.abs() > heavy.vel.x.abs() * 2.5, "a könnyebb jobban mozdul: {} {}", light.vel.x, heavy.vel.x);
        // Nem átfedők nem hatnak egymásra.
        let mut far = player(vec3(14.0, 5.0, 10.0));
        let before = far.vel;
        push_apart(&mut light, &mut far);
        assert_eq!(far.vel, before);
    }

    #[test]
    fn raycast_hits_the_floor_and_a_prism() {
        let (w, chunks) = world(|c| c.add_prism(PrismId(0), vec3(10.0, 5.0, 10.0), Side::Top));
        let hit = w.raycast(&chunks, vec3(16.5, 9.0, 16.5), -Vec3::Y, 20.0).unwrap();
        assert!((hit.t - 4.0).abs() < 1e-4 && hit.normal == Vec3::Y, "{hit:?}");
        let hit = w.raycast(&chunks, vec3(10.5, 9.0, 10.5), -Vec3::Y, 20.0).unwrap();
        assert!((hit.t - 3.5).abs() < 1e-4, "a Prism teteje (5.5): {hit:?}");
        assert!(w.raycast(&chunks, vec3(16.5, 9.0, 16.5), Vec3::Y, 5.0).is_none());
    }

    #[test]
    fn orbit_camera_stops_at_walls_and_recovers() {
        let (w, chunks) = world(|c| {
            for y in 5..30 {
                for x in 0..32 {
                    c.set(UVec3::new(x, y, 8), STONE);
                }
            }
        });
        let mut cam = OrbitCamera::default();
        // +z felé néz, így a kamera a cél mögött, a −z oldalon áll; ott a z=8 fal takar.
        (cam.yaw, cam.pitch, cam.distance) = (std::f32::consts::FRAC_PI_2, 0.0, 8.0);
        cam.snap();
        let target = vec3(16.0, 8.0, 12.0);
        let pose = cam.update(&w, &chunks, target, 1.0 / 60.0);
        assert!(pose.position.z >= 9.0 - 1e-3, "a fal mögé nem mehet: {:?}", pose.position);
        // Fal nélkül a kívánt távolság.
        let (w2, chunks2) = world(|_| {});
        let mut cam2 = OrbitCamera::default();
        (cam2.yaw, cam2.pitch, cam2.distance) = (0.0, 0.0, 5.0);
        cam2.snap();
        let pose2 = cam2.update(&w2, &chunks2, vec3(16.0, 8.0, 16.0), 1.0 / 60.0);
        assert!((pose2.position - vec3(11.0, 8.0, 16.0)).length() < 1e-3, "{:?}", pose2.position);
    }
}
