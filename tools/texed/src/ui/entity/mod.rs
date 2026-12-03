//! Entitás-szerkesztő: középen a 3D nézet (`viewport`), jobbra a részek, kockák és oldalak
//! (`parts`, `faces`), alul az animációs idővonal (`timeline`).
//!
//! Két üzemmód: **modell** (nincs kiválasztott klip; a nyugalmi pózt és a kockákat szerkeszted) és
//! **animáció** (egy klip kiválasztva; a részek mozgatása az aktuális időpontba kulcsot ír). A póz
//! a játék kódjával (`f::engine::Animator`, `Skeleton`, `faces`) számolódik, így ugyanaz látszik.

mod atlas;
mod faces;
mod parts;
mod timeline;
mod view3d;
mod viewport;

pub use parts::show as inspector;
pub use timeline::show as timeline;
pub use viewport::show as viewport;

use f::engine::{Animator, BoundClip, Channel, Ease, EntityModel, Play, Pose, Skeleton, Side};
use bevy_math::{Mat4, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gizmo {
    Move,
    Rotate,
}

pub struct State {
    /// A szerkesztett entitás indexe.
    pub current: Option<usize>,
    pub part: Option<usize>,
    /// Kocka a kijelölt részen belül.
    pub cube: Option<usize>,
    /// Kijelölt oldal (textúrázáshoz).
    pub face: Option<Side>,
    /// A szerkesztett klip; `None`: modell-üzemmód.
    pub clip: Option<usize>,
    pub time: f32,
    pub playing: bool,
    pub speed: f32,
    /// Előnézeti keverés: további klipek a szerkesztett mellett, súllyal (a játék keverőjével).
    pub mix: Vec<(usize, f32)>,
    /// Kijelölt kulcs: (sáv, kulcs) a klipben.
    pub key: Option<(usize, usize)>,
    pub gizmo: Gizmo,
    /// Illesztés modell-egységben (0: nincs) és fokban.
    pub snap: f32,
    pub angle_snap: f32,
    /// Új oldal-textúrák felbontása: texel / modell-egység.
    pub density: f32,
    pub view: view3d::Orbit,
    pub drag: Option<viewport::Drag>,
    pub atlas: Option<atlas::Atlas>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            current: None,
            part: None,
            cube: None,
            face: None,
            clip: None,
            time: 0.0,
            playing: false,
            speed: 1.0,
            mix: Vec::new(),
            key: None,
            gizmo: Gizmo::Move,
            snap: 1.0,
            angle_snap: 5.0,
            density: 1.0,
            view: view3d::Orbit::default(),
            drag: None,
            atlas: None,
        }
    }
}

impl State {
    pub fn select_entity(&mut self, index: Option<usize>) {
        if self.current != index {
            *self = Self { current: index, view: self.view, gizmo: self.gizmo, snap: self.snap, density: self.density, ..Self::default() };
        }
    }

    /// Visszavonás után: az érvénytelen kijelölések törlése.
    pub fn clamp(&mut self, model: Option<&EntityModel>) {
        let Some(model) = model else {
            self.select_entity(None);
            return;
        };
        self.part = self.part.filter(|&p| p < model.parts.len());
        self.cube = self.cube.filter(|&c| self.part.is_some_and(|p| c < model.parts[p].cubes.len()));
        self.clip = self.clip.filter(|&c| c < model.animations.len());
        self.mix.retain(|(c, _)| *c < model.animations.len());
        self.key = None;
    }

    pub fn select_part(&mut self, part: Option<usize>) {
        if self.part != part {
            self.part = part;
            self.cube = None;
            self.face = None;
        }
    }
}

/// A megjelenített póz: modell-üzemmódban nyugalmi, animációban a klip (és a keverés) az időpontban.
pub fn current_pose(state: &State, model: &EntityModel) -> Pose {
    let parts = model.parts.len();
    let mut pose = Pose::rest(parts);
    let Some(clip) = state.clip.filter(|&c| c < model.animations.len()) else { return pose };
    let clips = BoundClip::bind_all(model);
    let mut animator = Animator::default();
    let layers = std::iter::once((clip, 1.0)).chain(state.mix.iter().copied().filter(|(c, w)| *c != clip && *w > 0.0));
    for (c, weight) in layers {
        animator.play(c, &clips, Play { fade: 0.0, weight, speed: 0.0, restart: true, looping: None });
        if let Some(layer) = animator.layer_mut(c) {
            // A keverés klipjei a saját hosszukhoz képest ugyanott tartanak, mint a szerkesztett.
            let k = clips[c].length / clips[clip].length.max(1e-3);
            layer.time = state.time * if c == clip { 1.0 } else { k };
        }
    }
    animator.sample(&clips, parts, &mut pose);
    pose
}

/// Részenként a rész tere → modell tér, a pózzal.
pub fn part_matrices(model: &EntityModel, pose: &Pose) -> Option<Vec<Mat4>> {
    let skeleton = Skeleton::new(model).ok()?;
    let mut out = vec![Mat4::IDENTITY; skeleton.len()];
    skeleton.matrices(pose, Mat4::IDENTITY, &mut out);
    Some(out)
}

/// A rész szülőjének tere → modell tér (a gizmó tengelyeihez).
pub fn parent_matrix(model: &EntityModel, matrices: &[Mat4], part: usize) -> Mat4 {
    model.parts[part].parent.as_ref().and_then(|p| model.part_index(p)).map_or(Mat4::IDENTITY, |p| matrices[p])
}

/// Animáció-üzemmódban a szerkesztett klip egy csatornájának értéke most (a keverés nélkül).
pub fn clip_value(state: &State, model: &EntityModel, part: usize, channel: Channel) -> Vec3 {
    let Some(clip) = state.clip.and_then(|c| model.animations.get(c)) else { return channel.rest() };
    clip.track(&model.parts[part].name, channel)
        .map_or(channel.rest(), |t| t.sample(state.time, clip.length, clip.looping))
}

/// Kulcs írása a szerkesztett klipbe az aktuális időpontban.
pub fn set_key(state: &State, model: &mut EntityModel, part: usize, channel: Channel, value: Vec3) {
    let Some(clip_index) = state.clip else { return };
    let name = model.parts[part].name.clone();
    let Some(clip) = model.animations.get_mut(clip_index) else { return };
    let time = clip.wrap(state.time);
    clip.track_mut(&name, channel).set_key(time, value, Ease::Smooth, KEY_EPS);
}

/// Két kulcs ennél közelebb (s) ugyanannak számít.
pub const KEY_EPS: f32 = 0.01;

/// Egy rész és az összes leszármazottja.
pub fn descendants(model: &EntityModel, part: usize) -> Vec<usize> {
    let mut out = vec![part];
    let mut i = 0;
    while i < out.len() {
        let name = &model.parts[out[i]].name;
        for (j, p) in model.parts.iter().enumerate() {
            if p.parent.as_ref() == Some(name) && !out.contains(&j) {
                out.push(j);
            }
        }
        i += 1;
    }
    out
}

pub fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "teteje",
        Side::Bottom => "alja",
        Side::North => "észak (hátul)",
        Side::South => "dél (elöl)",
        Side::East => "kelet",
        Side::West => "nyugat",
    }
}

/// Egy kulcskockás érték kerekítése (a fájl ne legyen tele 0.30000001-gyel).
pub fn tidy(v: Vec3) -> Vec3 {
    (v * 1000.0).round() / 1000.0
}
