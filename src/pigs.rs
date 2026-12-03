//! Malacok a demóban (játéklogika, nem az engine része): körbe sétálnak, néha megállnak
//! (áttűnés a „seta” és az „all” klip között), a fejük a kamera felé fordul (`set_part`), N-re
//! bólintanak (egyszeri klip a többi fölé rétegezve).

use crate::{Camera, terrain_height};
use bevy_ecs::prelude::*;
use bevy_input::{ButtonInput, keyboard::KeyCode};
use bevy_math::{Mat4, Vec2, Vec3, vec2, vec3};
use f::engine::{DeltaTime, EntityRenderHandle, EntityRenderer, PartPose, Play};

#[derive(Component)]
pub struct Pig {
    center: Vec2,
    radius: f32,
    angle: f32,
    /// Szögsebesség (radián / s), az előjele a kör iránya.
    turn: f32,
    walking: bool,
    /// Ennyi idő múlva vált állapotot.
    timer: f32,
    /// A fej jelenlegi fordulata (fok: pitch, yaw), a cél felé simítva.
    head: Vec2,
    seed: u32,
}

/// A demó malacai a kamera kezdőhelye elé.
pub fn spawn(mut commands: Commands, entities: Option<ResMut<EntityRenderer>>) {
    let Some(mut entities) = entities else { return };
    let Some(model) = entities.model("malac") else {
        eprintln!("[malac] nincs `malac` modell (assets/entities/malac.ent)");
        return;
    };
    for i in 0..1000u32 {
        let center = vec2(16.0, 10.0) + vec2((i % 30) as f32 * 7.0, (i / 30) as f32 * 7.0);
        let seed = i.wrapping_mul(2_654_435_761).rotate_left(7) ^ 0x9e37_79b9;
        let pig = Pig {
            center,
            radius: 1.5 + (seed % 100) as f32 * 0.02,
            angle: (seed % 628) as f32 * 0.01,
            turn: if i % 2 == 0 { 0.6 } else { -0.5 },
            walking: i % 3 != 0,
            timer: 1.0 + (seed % 50) as f32 * 0.1,
            head: Vec2::ZERO,
            seed,
        };
        let handle = entities.spawn(model, pig.transform());
        if let Some(mut e) = entities.get_mut(&handle) {
            e.play(if pig.walking { "seta" } else { "all" }, Play::default().fade(0.0));
        }
        commands.spawn((handle, pig));
    }
}

impl Pig {
    fn position(&self) -> Vec3 {
        let p = self.center + Vec2::from_angle(self.angle) * self.radius;
        vec3(p.x, terrain_height(p.x.floor(), p.y.floor()) as f32 + 1.0, p.y)
    }

    /// Modell → világ: a modell eleje (+Z) a mozgás irányába néz.
    fn transform(&self) -> Mat4 {
        let tangent = Vec2::from_angle(self.angle).perp() * self.turn.signum();
        Mat4::from_translation(self.position()) * Mat4::from_rotation_y(tangent.x.atan2(tangent.y))
    }

    fn next_random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 1000) as f32 / 1000.0
    }
}

pub fn update(
    mut entities: Option<ResMut<EntityRenderer>>,
    mut pigs: Query<(&EntityRenderHandle, &mut Pig)>,
    cam: Res<Camera>,
    keys: Res<ButtonInput<KeyCode>>,
    dt: Res<DeltaTime>,
) {
    let Some(entities) = entities.as_deref_mut() else { return };
    let dt = dt.as_secs_f32().min(0.1);
    let nod = keys.just_pressed(KeyCode::KeyN);
    for (handle, mut pig) in &mut pigs {
        pig.timer -= dt;
        let mut switched = false;
        if pig.timer <= 0.0 {
            pig.walking = !pig.walking;
            pig.timer = if pig.walking { 3.0 + 4.0 * pig.next_random() } else { 1.5 + 2.5 * pig.next_random() };
            switched = true;
        }
        if pig.walking {
            pig.angle += pig.turn * dt;
        }

        // A fej a kamera felé, ha közel van és elöl; különben vissza egyenesbe.
        let transform = pig.transform();
        let head_pos = transform.transform_point3(vec3(0.0, 12.0, 8.0) / 16.0);
        let local = transform.inverse().transform_vector3(cam.pos - head_pos);
        let mut target = Vec2::ZERO;
        if local.length() < 12.0 && local.z > 0.0 {
            let yaw = local.x.atan2(local.z).to_degrees().clamp(-60.0, 60.0);
            let pitch = (-local.y.atan2(vec2(local.x, local.z).length())).to_degrees().clamp(-35.0, 35.0);
            target = vec2(pitch, yaw);
        }
        pig.head = pig.head.lerp(target, (dt * 6.0).min(1.0));

        let Some(mut e) = entities.get_mut(handle) else { continue };
        e.set_transform(transform);
        if switched {
            e.crossfade(if pig.walking { "seta" } else { "all" }, Play::default().fade(0.35));
        }
        e.set_part("fej", PartPose { rotation: vec3(pig.head.x, pig.head.y, 0.0), ..PartPose::REST });
        if nod {
            e.play("biccent", Play::once());
        }
    }
}
