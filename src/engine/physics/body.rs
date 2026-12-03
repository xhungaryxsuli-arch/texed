//! A test (`Body`): egy tengelyhez igazított doboz sebességgel, amely ütközik a világgal, esik,
//! lépcsőt lép, folyadékban úszik / lassabban süllyed, és a talaj anyaga (súrlódás, sebesség,
//! pattanás) hat rá. A játékos, a mobok és a tárgyak ugyanezt használják: a vezérlő (játék) csak a
//! `wish` célsebességet és a `vel`-t állítja, az engine lépteti.

use super::aabb::{Aabb, EPS, clip_axis};
use super::world::PhysicsWorld;
use crate::engine::chunks::Chunks;
use bevy_ecs::prelude::*;
use bevy_math::{Vec2, Vec3};

/// A test mozgásának hangolása. Egység: blokk, másodperc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyParams {
    /// A gravitáció szorzója (0: lebeg).
    pub gravity_scale: f32,
    /// Ekkora lépcsőt (blokk) lép fel magától.
    pub step_height: f32,
    /// Gyorsulás a talajon a célsebesség felé.
    pub ground_accel: f32,
    /// Lassulás a talajon, ha nincs célsebesség (a talaj súrlódásával szorozva).
    pub ground_friction: f32,
    /// Gyorsulás a levegőben (légi irányítás).
    pub air_accel: f32,
    /// Gyorsulás folyadékban.
    pub water_accel: f32,
    /// Légellenállás (1 / s).
    pub air_drag: f32,
    /// Folyadék ellenállása vízszintesen és függőlegesen (1 / s, teljes elmerüléskor).
    pub water_drag: f32,
    pub water_drag_y: f32,
    /// A folyadékban a célsebesség szorzója.
    pub water_speed: f32,
    /// Felhajtóerő: 1 = pontosan a gravitáció ellensúlya teljes elmerüléskor; fölötte felfelé úszik,
    /// és a felszínen lebeg (az elmerülés `1 / buoyancy`-ra áll be).
    pub buoyancy: f32,
    /// A legnagyobb esési sebesség a levegőben.
    pub max_fall: f32,
    /// Ennél nagyobb becsapódási sebességnél (blokk / s) jelez `landed` eseményt.
    pub land_event_speed: f32,
}

impl Default for BodyParams {
    fn default() -> Self {
        Self {
            gravity_scale: 1.0,
            step_height: 0.6,
            ground_accel: 70.0,
            ground_friction: 60.0,
            air_accel: 22.0,
            water_accel: 18.0,
            air_drag: 0.05,
            water_drag: 2.5,
            water_drag_y: 4.0,
            water_speed: 0.55,
            buoyancy: 1.2,
            max_fall: 55.0,
            land_event_speed: 4.0,
        }
    }
}

/// A legutóbbi lépések eseményei; a játék olvassa és törli (`Body::take_events`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BodyEvents {
    /// A földre érkezés becsapódási sebessége (blokk / s).
    pub landed: Option<f32>,
    /// Folyadékba lépés: a belépési sebesség (blokk / s).
    pub entered_liquid: Option<f32>,
    /// Kilépés a folyadékból: a sebesség.
    pub exited_liquid: Option<f32>,
    /// Fejre ütközés (felfelé haladva).
    pub bumped_head: bool,
}

#[derive(Component, Clone, Debug)]
pub struct Body {
    /// A talppont (az alsó lap közepe).
    pub pos: Vec3,
    pub vel: Vec3,
    /// A doboz mérete: szélesség, magasság, mélység.
    pub size: Vec3,
    pub params: BodyParams,
    /// A cél vízszintes sebesség (x, z): a vezérlő állítja; a test a gyorsulása szerint felé tart.
    pub wish: Vec2,
    /// A tömeg: ütköző testek ebben az arányban tolják egymást (a nehezebbet kevésbé).
    pub mass: f32,
    /// Tolják-e egymást a testek (játékos, malacok): `false`: átlépnek rajta.
    pub pushes_bodies: bool,

    // A legutóbbi lépés eredménye (az engine írja).
    pub on_ground: bool,
    /// A talajt adó blokk anyaga (ha áll).
    pub ground: super::world::BlockPhysics,
    pub hit_wall: bool,
    /// A térfogat hányada folyadékban (0..1).
    pub submerged: f32,
    /// Folyadékban van-e (az elmerülés elég nagy).
    pub in_liquid: bool,
    /// A szeme/feje folyadék alatt van-e.
    pub head_underwater: bool,
    pub events: BodyEvents,
    /// Az előző lépés helye (a megjelenítés interpolálásához).
    pub prev_pos: Vec3,
}

impl Body {
    pub fn new(pos: Vec3, size: Vec3) -> Self {
        Self {
            pos,
            vel: Vec3::ZERO,
            size,
            params: BodyParams::default(),
            wish: Vec2::ZERO,
            mass: 1.0,
            pushes_bodies: true,
            on_ground: false,
            ground: Default::default(),
            hit_wall: false,
            submerged: 0.0,
            in_liquid: false,
            head_underwater: false,
            events: BodyEvents::default(),
            prev_pos: pos,
        }
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::from_feet(self.pos, self.size)
    }

    /// A megjelenítés helye: a két lépés között interpolálva (`alpha`: `PhysicsTime::alpha`).
    pub fn render_pos(&self, alpha: f32) -> Vec3 {
        self.prev_pos.lerp(self.pos, alpha.clamp(0.0, 1.0))
    }

    /// A szem magassága a talpponttól.
    pub fn eye(&self) -> Vec3 {
        self.pos + Vec3::Y * (self.size.y * 0.9)
    }

    /// Az események kiolvasása és törlése.
    pub fn take_events(&mut self) -> BodyEvents {
        std::mem::take(&mut self.events)
    }

    /// Vízszintes sebesség (blokk / s).
    pub fn horizontal_speed(&self) -> f32 {
        Vec2::new(self.vel.x, self.vel.z).length()
    }
}

impl PhysicsWorld {
    /// Egy fix lépés a testtel: erők (gravitáció, felhajtás, közegellenállás, irányítás), majd
    /// ütköző mozgás tengelyenként (Y, X, Z) lépcsőlépéssel.
    pub fn step_body(&self, chunks: &Chunks, b: &mut Body, dt: f32, gravity: f32) {
        b.prev_pos = b.pos;
        let p = b.params;
        let mut events = b.events;

        // Környezet.
        let bb = b.aabb();
        let sub = self.submerged(chunks, &bb);
        // Hiszterézis: a felszínen ne villogjon a víz-állapot.
        let in_liquid = if b.in_liquid { sub > 0.12 } else { sub > 0.3 };
        match (b.in_liquid, in_liquid) {
            (false, true) => events.entered_liquid = Some(b.vel.length()),
            (true, false) => events.exited_liquid = Some(b.vel.length()),
            _ => {}
        }
        b.submerged = sub;
        b.in_liquid = in_liquid;
        b.head_underwater = self.liquid_at(chunks, b.eye());
        let ground = if b.on_ground {
            let under = (b.pos - Vec3::Y * 0.05).floor().as_ivec3();
            self.block_physics(chunks.block(under))
        } else {
            Default::default()
        };
        b.ground = ground;

        // Vízszintes irányítás: a célsebesség felé tartás.
        let water_mix = (sub * 2.0).clamp(0.0, 1.0);
        let speed_mul = ground.speed * (1.0 - (1.0 - p.water_speed) * water_mix);
        let target = b.wish * speed_mul;
        let accel = if in_liquid {
            p.water_accel
        } else if b.on_ground {
            p.ground_accel * ground.friction
        } else {
            p.air_accel
        };
        let accel = if target == Vec2::ZERO && b.on_ground { p.ground_friction * ground.friction } else { accel };
        let current = Vec2::new(b.vel.x, b.vel.z);
        let to_target = target - current;
        let max_change = accel * dt;
        let change = if to_target.length() <= max_change { to_target } else { to_target.normalize() * max_change };
        b.vel.x += change.x;
        b.vel.z += change.y;

        // Függőleges: gravitáció és felhajtóerő.
        b.vel.y -= gravity * p.gravity_scale * (1.0 - p.buoyancy * sub) * dt;
        // Közegellenállás.
        let drag_xz = (-(p.air_drag * (1.0 - sub) + p.water_drag * sub * 0.3) * dt).exp();
        let drag_y = (-(p.water_drag_y * sub) * dt).exp();
        b.vel.x *= drag_xz;
        b.vel.z *= drag_xz;
        b.vel.y *= drag_y;
        b.vel.y = b.vel.y.max(-p.max_fall);

        // Mozgás.
        let delta = b.vel * dt;
        let mut bb = b.aabb();
        let mut boxes = Vec::new();
        self.boxes_in(chunks, bb.swept(delta).grow(Vec3::new(0.0, p.step_height, 0.0)).grow(Vec3::splat(0.05)), &mut boxes);

        let was_ground = b.on_ground;
        // Y.
        let dy = clip_axis(&boxes, &bb, 1, delta.y);
        let blocked_y = (dy - delta.y).abs() > EPS;
        bb.translate(Vec3::new(0.0, dy, 0.0));
        let mut on_ground = false;
        if blocked_y {
            if delta.y < 0.0 {
                on_ground = true;
                let impact = -b.vel.y;
                if impact > p.land_event_speed {
                    events.landed = Some(impact);
                }
                let under = (bb.feet() - Vec3::Y * 0.05).floor().as_ivec3();
                let bounce = self.block_physics(chunks.block(under)).bounce;
                b.vel.y = if bounce > 0.0 && impact > 2.0 { impact * bounce } else { 0.0 };
                if b.vel.y > 0.0 {
                    on_ground = false;
                }
            } else {
                events.bumped_head = true;
                b.vel.y = 0.0;
            }
        }
        // X, Z, és ha akadályba ütközik a földön: lépcsőlépés.
        let before = bb;
        let dx = clip_axis(&boxes, &bb, 0, delta.x);
        bb.translate(Vec3::new(dx, 0.0, 0.0));
        let dz = clip_axis(&boxes, &bb, 2, delta.z);
        bb.translate(Vec3::new(0.0, 0.0, dz));
        let blocked_x = (dx - delta.x).abs() > EPS;
        let blocked_z = (dz - delta.z).abs() > EPS;
        let mut hit_wall = blocked_x || blocked_z;
        if hit_wall && (was_ground || on_ground) && p.step_height > 0.0 && delta.y <= 0.0 && b.vel.y <= 0.0 {
            // Felemel, előre, majd vissza a talajra.
            let mut s = before;
            let up = clip_axis(&boxes, &s, 1, p.step_height);
            s.translate(Vec3::new(0.0, up, 0.0));
            let sdx = clip_axis(&boxes, &s, 0, delta.x);
            s.translate(Vec3::new(sdx, 0.0, 0.0));
            let sdz = clip_axis(&boxes, &s, 2, delta.z);
            s.translate(Vec3::new(0.0, 0.0, sdz));
            let down = clip_axis(&boxes, &s, 1, -up);
            s.translate(Vec3::new(0.0, down, 0.0));
            let gained = sdx * sdx + sdz * sdz;
            let plain = dx * dx + dz * dz;
            // Elfogadjuk, ha többet haladt, és a talajra került (nem a levegőbe lépett).
            if gained > plain + EPS && down > -up + EPS {
                bb = s;
                hit_wall = (sdx - delta.x).abs() > EPS || (sdz - delta.z).abs() > EPS;
                on_ground = true;
                // A sebességet nem nullázzuk arra, amerre lépett.
                if (sdx - delta.x).abs() <= EPS {
                    b.vel.x = if blocked_x { delta.x / dt.max(1e-6) } else { b.vel.x };
                }
                if (sdz - delta.z).abs() <= EPS {
                    b.vel.z = if blocked_z { delta.z / dt.max(1e-6) } else { b.vel.z };
                }
            }
        }
        if blocked_x && hit_wall {
            b.vel.x = 0.0;
        }
        if blocked_z && hit_wall {
            b.vel.z = 0.0;
        }

        b.pos = bb.feet();
        b.on_ground = on_ground;
        b.hit_wall = hit_wall;
        b.events = events;
    }
}

/// Két test vízszintes szétlökése, ha átfedik egymást (a `PhysicsStep` hívja a léptetés után). A lökés
/// sebességként jön, a tömegek arányában; a falak ellen a következő lépés ütközése véd.
pub fn push_apart(a: &mut Body, b: &mut Body) {
    if !a.pushes_bodies || !b.pushes_bodies {
        return;
    }
    let (ba, bb) = (a.aabb(), b.aabb());
    if !ba.overlaps(&bb) {
        return;
    }
    let (ca, cb) = (ba.center(), bb.center());
    let overlap = |axis: usize| (ba.size()[axis] + bb.size()[axis]) * 0.5 - (ca[axis] - cb[axis]).abs();
    let (ox, oz) = (overlap(0), overlap(2));
    let axis = if ox < oz { 0 } else { 2 };
    let depth = ox.min(oz);
    if depth <= 0.0 {
        return;
    }
    let mut dir = Vec3::ZERO;
    dir[axis] = if ca[axis] >= cb[axis] { 1.0 } else { -1.0 };
    let total = a.mass + b.mass;
    let push = depth * 6.0;
    a.vel += dir * push * (b.mass / total);
    b.vel -= dir * push * (a.mass / total);
}
