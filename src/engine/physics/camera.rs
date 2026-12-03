//! Külső nézetű (harmadik személyű) kamera: a cél körül kering (yaw, pitch), a távolsága állítható,
//! a cél követése enyhén késik (rugó), és a világ falai nem lógnak a képbe: a kamera a falig
//! behúzódik (sugárkövetéssel), onnan lassan tér vissza. Az engine adja a mechanizmust; a bemenet
//! hozzárendelése (egér, gomb) és a hangolás a játéké.

use super::world::PhysicsWorld;
use crate::engine::chunks::Chunks;
use bevy_math::{Vec2, Vec3};

/// A kamera állása a rajzoláshoz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub position: Vec3,
    /// A nézés iránya (egységvektor).
    pub forward: Vec3,
}

#[derive(Clone, Debug)]
pub struct OrbitCamera {
    /// Vízszintes szög (radián): 0 = +x felé néz, a növekedés a +z felé fordít.
    pub yaw: f32,
    /// Függőleges szög (radián): negatív = lefelé néz.
    pub pitch: f32,
    /// A kívánt távolság a céltól és a határai.
    pub distance: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub pitch_limits: [f32; 2],
    /// A kamera nem jön közelebb a falhoz ennél (blokk).
    pub collision_margin: f32,
    /// A cél követésének sebessége (1 / s): kisebb = lustább kamera.
    pub follow_speed: f32,
    /// Ilyen gyorsan tér vissza a kívánt távolságra, ha a fal már nem takar (blokk / s).
    pub recover_speed: f32,

    /// Az aktuális (rugózott) cél és távolság.
    smoothed_target: Option<Vec3>,
    current_distance: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw: 0.6,
            pitch: -0.3,
            distance: 6.0,
            min_distance: 1.5,
            max_distance: 14.0,
            pitch_limits: [-1.45, 1.2],
            collision_margin: 0.3,
            follow_speed: 14.0,
            recover_speed: 8.0,
            smoothed_target: None,
            current_distance: 6.0,
        }
    }
}

impl OrbitCamera {
    /// Forgatás (a `delta` egérmozgás radiánban: x → yaw, y → pitch lefelé nő).
    pub fn look(&mut self, delta: Vec2) {
        self.yaw += delta.x;
        self.pitch = (self.pitch - delta.y).clamp(self.pitch_limits[0], self.pitch_limits[1]);
    }

    /// Távolság változtatása (pozitív: távolabb).
    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance + delta).clamp(self.min_distance, self.max_distance);
    }

    /// A nézés iránya a szögekből.
    pub fn forward(&self) -> Vec3 {
        Vec3::new(self.yaw.cos() * self.pitch.cos(), self.pitch.sin(), self.yaw.sin() * self.pitch.cos())
    }

    /// A kamera helyzetének frissítése: `target` a követett pont (pl. a karakter feje), `dt` a frame ideje.
    pub fn update(&mut self, world: &PhysicsWorld, chunks: &Chunks, target: Vec3, dt: f32) -> CameraPose {
        // A cél követése: exponenciális simítás (a kezdőpont azonnal ott van).
        let smoothed = match self.smoothed_target {
            Some(prev) => prev.lerp(target, 1.0 - (-self.follow_speed * dt).exp()),
            None => target,
        };
        self.smoothed_target = Some(smoothed);

        let forward = self.forward();
        let back = -forward;
        // A fal: sugár a céltól a kívánt pont felé; a kamera a találat előtt áll meg.
        let free = match world.raycast(chunks, smoothed, back, self.distance + self.collision_margin) {
            Some(hit) => (hit.t - self.collision_margin).max(0.0),
            None => self.distance,
        };
        // Befelé azonnal, kifelé lassan.
        if free < self.current_distance {
            self.current_distance = free;
        } else {
            self.current_distance = (self.current_distance + self.recover_speed * dt).min(free);
        }
        let _ = self.min_distance;
        CameraPose { position: smoothed + back * self.current_distance, forward }
    }

    /// A kamera a következő frissítéskor ugorjon a célra (pl. teleport után).
    pub fn snap(&mut self) {
        self.smoothed_target = None;
        self.current_distance = self.distance;
    }
}
