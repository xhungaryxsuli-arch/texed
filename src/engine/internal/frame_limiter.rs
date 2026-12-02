use bevy_app::{App, First, Last, Plugin};
use bevy_ecs::prelude::*;
use std::ops::Deref;
use std::time::{Duration, Instant};

/// Cél-FPS. `None` esetén nincs várakozás, csak a `DeltaTime` frissül.
/// Konfiguráció: `app.insert_resource(FrameLimiter { fps: Some(144.0) })` a plugin hozzáadása előtt.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct FrameLimiter {
    pub fps: Option<f32>,
}

/// Az előző frame eleje óta eltelt idő.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct DeltaTime(pub Duration);

/// Az indulás óta eltelt idő. Lekérdezés: `fn sys(time: Res<Time>)`, majd `time.elapsed_secs()`.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Time {
    pub elapsed: Duration,
}

impl Time {
    pub fn elapsed_secs(&self) -> f32 {
        self.elapsed.as_secs_f32()
    }
}

impl Deref for DeltaTime {
    type Target = Duration;
    fn deref(&self) -> &Duration {
        &self.0
    }
}

/// A plugin belső óráját resource tárolja, nem a plugin struct.
#[derive(Resource)]
struct FrameClock {
    frame_start: Instant,
}

pub struct FrameLimiterPlugin;

impl Plugin for FrameLimiterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FrameLimiter>()
            .init_resource::<DeltaTime>()
            .init_resource::<Time>()
            .insert_resource(FrameClock { frame_start: Instant::now() })
            .add_systems(First, update_delta_time)
            .add_systems(Last, limit_frame_rate);
    }
}

fn update_delta_time(mut clock: ResMut<FrameClock>, mut delta: ResMut<DeltaTime>, mut time: ResMut<Time>) {
    let now = Instant::now();
    delta.0 = now - clock.frame_start;
    clock.frame_start = now;
    time.elapsed += delta.0;
}

fn limit_frame_rate(clock: Res<FrameClock>, limiter: Res<FrameLimiter>) {
    let Some(fps) = limiter.fps.filter(|f| *f > 0.0) else { return };
    let target = Duration::from_secs_f32(1.0 / fps);
    let deadline = clock.frame_start + target;

    // Durván alvás, a maradék ~1 ms-ra spin a pontosságért.
    let spin_margin = Duration::from_millis(1);
    if let Some(sleep) = deadline.checked_duration_since(Instant::now() + spin_margin) {
        std::thread::sleep(sleep);
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}
