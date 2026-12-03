//! Az animációk lejátszása és keverése. Egy entitáson egyszerre több klip is futhat, mindegyik a
//! saját idejével, sebességével és súlyával; a súly áttűnéssel (`fade`) változik.
//!
//! **Keverés részenként:** minden rész minden csatornájára csak azok a klipek hatnak, amelyeknek
//! van rá sávja. Ha ezek súlyainak összege 1 fölött van, normalizálódik (átlag); alatta a nyugalmi
//! póz felé keveredik. Ettől lesz természetes a rétegezés: a „séta” a lábakat mozgatja, közben az
//! „integet” a kart, és egyik sem rontja el a másikat; két klip között pedig sima az áttűnés.
//!
//! A klipek fölé a játék kódja még a `Pose`-ba írhat (fejfordítás, célzás): ez a lánc vége.

use super::animation::{Channel, Clip, Key, sample_keys};
use super::model::EntityModel;
use super::pose::{PartPose, Pose};
use bevy_math::Vec3;

/// Egy klip feloldva egy modellhez: a sávok részindexszel.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundClip {
    pub name: String,
    pub length: f32,
    pub looping: bool,
    pub tracks: Vec<BoundTrack>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoundTrack {
    pub part: usize,
    pub channel: Channel,
    pub keys: Vec<Key>,
}

impl BoundClip {
    /// Az ismeretlen részre mutató sávokat kihagyja.
    pub fn bind(clip: &Clip, model: &EntityModel) -> Self {
        let mut tracks: Vec<BoundTrack> = clip
            .tracks
            .iter()
            .filter_map(|t| {
                let mut keys = t.keys.clone();
                keys.sort_by(|a, b| a.time.total_cmp(&b.time));
                Some(BoundTrack { part: model.part_index(&t.part)?, channel: t.channel, keys })
            })
            .collect();
        tracks.retain(|t| !t.keys.is_empty());
        Self { name: clip.name.clone(), length: clip.length, looping: clip.looping, tracks }
    }

    pub fn bind_all(model: &EntityModel) -> Vec<Self> {
        model.animations.iter().map(|c| Self::bind(c, model)).collect()
    }
}

/// Hogyan induljon egy klip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    /// Áttűnés ideje másodpercben (0: azonnal teljes súly).
    pub fade: f32,
    pub speed: f32,
    /// A cél-súly.
    pub weight: f32,
    /// Ha már fut: elölről kezdje-e.
    pub restart: bool,
    /// `None`: a klip saját beállítása.
    pub looping: Option<bool>,
}

impl Default for Play {
    fn default() -> Self {
        Self { fade: 0.2, speed: 1.0, weight: 1.0, restart: false, looping: None }
    }
}

impl Play {
    /// Egyszeri lejátszás elölről (pl. ütés, bólintás), a végén magától elhalványul.
    pub fn once() -> Self {
        Self { restart: true, looping: Some(false), fade: 0.1, ..Self::default() }
    }

    pub fn fade(self, fade: f32) -> Self {
        Self { fade, ..self }
    }

    pub fn speed(self, speed: f32) -> Self {
        Self { speed, ..self }
    }

    pub fn weight(self, weight: f32) -> Self {
        Self { weight, ..self }
    }
}

/// Egy futó klip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub clip: usize,
    pub time: f32,
    pub speed: f32,
    pub weight: f32,
    pub target: f32,
    /// Súlyváltozás másodpercenként (a `target` felé).
    pub fade_rate: f32,
    pub looping: bool,
    /// Egyszeri klip: a végén ennyi idő alatt halványul el.
    pub fade_out: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Animator {
    layers: Vec<Layer>,
}

impl Animator {
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub fn layer(&self, clip: usize) -> Option<&Layer> {
        self.layers.iter().find(|l| l.clip == clip)
    }

    pub fn layer_mut(&mut self, clip: usize) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.clip == clip)
    }

    /// Fut-e (és nem épp eltűnőben van).
    pub fn is_playing(&self, clip: usize) -> bool {
        self.layer(clip).is_some_and(|l| l.target > 0.0)
    }

    /// Indítás vagy a futó klip új célja. Más klipeket nem érint (rétegezés).
    pub fn play(&mut self, clip: usize, clips: &[BoundClip], play: Play) {
        let Some(c) = clips.get(clip) else { return };
        let looping = play.looping.unwrap_or(c.looping);
        let rate = if play.fade > 0.0 { 1.0 / play.fade } else { f32::INFINITY };
        match self.layer_mut(clip) {
            Some(layer) => {
                if play.restart {
                    layer.time = 0.0;
                }
                layer.speed = play.speed;
                layer.target = play.weight;
                layer.fade_rate = rate;
                layer.looping = looping;
            }
            None => self.layers.push(Layer {
                clip,
                time: 0.0,
                speed: play.speed,
                weight: if play.fade > 0.0 { 0.0 } else { play.weight },
                target: play.weight,
                fade_rate: rate,
                looping,
                fade_out: play.fade,
            }),
        }
    }

    /// Indítás, a többi klip közben elhalványul (állapotváltás: áll → sétál → fut).
    pub fn crossfade(&mut self, clip: usize, clips: &[BoundClip], play: Play) {
        for layer in self.layers.iter_mut().filter(|l| l.clip != clip) {
            layer.target = 0.0;
            layer.fade_rate = if play.fade > 0.0 { 1.0 / play.fade } else { f32::INFINITY };
        }
        self.play(clip, clips, play);
    }

    /// Elhalványítás `fade` másodperc alatt, utána törlődik.
    pub fn stop(&mut self, clip: usize, fade: f32) {
        if let Some(layer) = self.layer_mut(clip) {
            layer.target = 0.0;
            layer.fade_rate = if fade > 0.0 { 1.0 / fade } else { f32::INFINITY };
        }
    }

    pub fn stop_all(&mut self, fade: f32) {
        for clip in self.layers.iter().map(|l| l.clip).collect::<Vec<_>>() {
            self.stop(clip, fade);
        }
    }

    /// Az idő léptetése és a súlyok áttűnése. Igaz, ha bármi fut (a póz változhatott).
    pub fn update(&mut self, dt: f32, clips: &[BoundClip]) -> bool {
        for layer in &mut self.layers {
            let length = clips.get(layer.clip).map_or(0.0, |c| c.length);
            layer.time += dt * layer.speed;
            if !layer.looping && layer.time >= length - layer.fade_out && layer.target > 0.0 {
                // Egyszeri klip vége: elhalványul, amíg az utolsó kocka áll.
                layer.target = 0.0;
                layer.fade_rate = if layer.fade_out > 0.0 { 1.0 / layer.fade_out } else { f32::INFINITY };
            }
            let step = layer.fade_rate * dt;
            layer.weight = if layer.weight < layer.target {
                (layer.weight + step).min(layer.target)
            } else {
                (layer.weight - step).max(layer.target)
            };
        }
        self.layers.retain(|l| l.weight > 0.0 || l.target > 0.0);
        !self.layers.is_empty()
    }

    /// A póz a klipekből (a `pose` részeit felülírja; a részek száma a `parts`).
    pub fn sample(&self, clips: &[BoundClip], parts: usize, pose: &mut Pose) {
        pose.reset(parts);
        if self.layers.is_empty() {
            return;
        }
        // Részenként és csatornánként: súlyozott összeg és a súlyok összege.
        let mut sum = vec![[(Vec3::ZERO, 0.0f32); 3]; parts];
        for layer in &self.layers {
            let Some(clip) = clips.get(layer.clip) else { continue };
            let time = if clip.length <= 0.0 {
                0.0
            } else if layer.looping {
                layer.time.rem_euclid(clip.length)
            } else {
                layer.time.clamp(0.0, clip.length)
            };
            for track in &clip.tracks {
                let Some(slot) = sum.get_mut(track.part) else { continue };
                let rest = track.channel.rest();
                let value = sample_keys(&track.keys, time, clip.length, layer.looping) - rest;
                let s = &mut slot[track.channel as usize];
                s.0 += value * layer.weight;
                s.1 += layer.weight;
            }
        }
        for (part, slots) in pose.parts.iter_mut().zip(sum) {
            let mix = |(v, w): (Vec3, f32)| if w > 1.0 { v / w } else { v };
            part.rotation = mix(slots[Channel::Rotation as usize]);
            part.position = mix(slots[Channel::Position as usize]);
            part.scale = Vec3::ONE + mix(slots[Channel::Scale as usize]);
        }
    }
}

/// Egy klip egyetlen időpontban, egyedül (a szerkesztő előnézete).
pub fn sample_clip(clip: &BoundClip, time: f32, parts: usize, pose: &mut Pose) {
    let animator = Animator {
        layers: vec![Layer {
            clip: 0,
            time,
            speed: 0.0,
            weight: 1.0,
            target: 1.0,
            fade_rate: 0.0,
            looping: clip.looping,
            fade_out: 0.0,
        }],
    };
    animator.sample(std::slice::from_ref(clip), parts, pose);
}

impl PartPose {
    /// Csak a megadott csatorna értéke (a szerkesztőnek).
    pub fn channel(&self, channel: Channel) -> Vec3 {
        match channel {
            Channel::Rotation => self.rotation,
            Channel::Position => self.position,
            Channel::Scale => self.scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::entity::animation::{Ease, Track};
    use crate::engine::entity::model::Part;

    fn setup() -> (EntityModel, Vec<BoundClip>) {
        let key = |time, x| Key { time, value: [x, 0.0, 0.0], ease: Ease::Linear };
        let walk = Clip {
            name: "seta".into(),
            length: 1.0,
            looping: true,
            tracks: vec![Track { part: "lab".into(), channel: Channel::Rotation, keys: vec![key(0.0, 40.0), key(0.5, 40.0)] }],
        };
        let wave = Clip {
            name: "integet".into(),
            length: 1.0,
            looping: false,
            tracks: vec![
                Track { part: "kar".into(), channel: Channel::Rotation, keys: vec![key(0.0, 90.0)] },
                Track { part: "lab".into(), channel: Channel::Rotation, keys: vec![key(0.0, 0.0)] },
            ],
        };
        let model = EntityModel {
            parts: vec![Part::new("lab", None, [0.0; 3]), Part::new("kar", None, [0.0; 3])],
            animations: vec![walk, wave],
            ..Default::default()
        };
        let clips = BoundClip::bind_all(&model);
        (model, clips)
    }

    #[test]
    fn fades_in_and_out() {
        let (_, clips) = setup();
        let mut a = Animator::default();
        a.play(0, &clips, Play::default().fade(0.5));
        a.update(0.25, &clips);
        assert!((a.layer(0).unwrap().weight - 0.5).abs() < 1e-5);
        let mut pose = Pose::default();
        a.sample(&clips, 2, &mut pose);
        assert!((pose.parts[0].rotation.x - 20.0).abs() < 1e-3, "fél súly: félúton a nyugalmi póz felé");
        a.stop(0, 0.5);
        a.update(0.3, &clips);
        assert!(a.update(0.3, &clips) == false && a.layers().is_empty());
    }

    #[test]
    fn layers_blend_per_part() {
        let (_, clips) = setup();
        let mut a = Animator::default();
        a.play(0, &clips, Play::default().fade(0.0));
        a.play(1, &clips, Play::once().fade(0.0));
        let mut pose = Pose::default();
        a.sample(&clips, 2, &mut pose);
        // A láb két klip átlaga, a kar csak az integetésé.
        assert!((pose.parts[0].rotation.x - 20.0).abs() < 1e-3);
        assert!((pose.parts[1].rotation.x - 90.0).abs() < 1e-3);
        assert_eq!(pose.parts[1].scale, Vec3::ONE);
    }

    #[test]
    fn one_shot_ends_by_itself() {
        let (_, clips) = setup();
        let mut a = Animator::default();
        a.play(1, &clips, Play::once());
        for _ in 0..20 {
            a.update(0.1, &clips);
        }
        assert!(!a.is_playing(1) && a.layers().is_empty());
    }

    #[test]
    fn crossfade_replaces_others() {
        let (_, clips) = setup();
        let mut a = Animator::default();
        a.play(0, &clips, Play::default().fade(0.0));
        a.crossfade(1, &clips, Play::default().fade(0.2));
        a.update(0.2, &clips);
        assert!(!a.is_playing(0) && a.is_playing(1));
    }
}

/// A játék játékos-modelljének ellenőrzése: a klipek léteznek, és a pózok a várt irányba mutatnak
/// (a modell eleje +Z, a Y fent). Ugyanazt a kódot használja, mint a játék.
#[cfg(test)]
mod player_model_tests {
    use super::*;
    use crate::engine::entity::model::EntityModel;
    use crate::engine::entity::pose::{Pose, Skeleton};
    use bevy_math::{Mat4, Vec3};

    fn model() -> EntityModel {
        EntityModel::from_ron(include_str!("../../../assets/entities/player.ent")).expect("player.ent érvényes")
    }

    /// Egy rész egy pontja a modell terében, a klip `time` idejében.
    fn point(model: &EntityModel, clip: &str, time: f32, part: &str, local: Vec3) -> Vec3 {
        let clips = BoundClip::bind_all(model);
        let ci = model.clip_index(clip).unwrap_or_else(|| panic!("nincs `{clip}` klip"));
        let mut animator = Animator::default();
        animator.play(ci, &clips, Play { fade: 0.0, weight: 1.0, speed: 0.0, restart: true, looping: None });
        animator.layer_mut(ci).unwrap().time = time;
        let mut pose = Pose::rest(model.parts.len());
        animator.sample(&clips, model.parts.len(), &mut pose);
        let skeleton = Skeleton::new(model).unwrap();
        let mut out = vec![Mat4::IDENTITY; skeleton.len()];
        skeleton.matrices(&pose, Mat4::IDENTITY, &mut out);
        out[model.part_index(part).unwrap()].transform_point3(local)
    }

    const FOOT: Vec3 = Vec3::new(0.0, -12.0, 0.0);
    const HAND: Vec3 = Vec3::new(0.0, -10.0, 0.0);

    #[test]
    fn all_clips_exist() {
        let m = model();
        for name in ["idle", "walk", "run", "jump", "fall", "swim", "land"] {
            assert!(m.clip_index(name).is_some(), "{name}");
        }
    }

    #[test]
    fn rest_pose_stands_32_units_tall_on_the_ground() {
        let m = model();
        let foot = point(&m, "idle", 0.0, "leg_l", FOOT);
        assert!(foot.y.abs() < 0.2, "a láb a talajon: {foot}");
        let head_top = point(&m, "idle", 0.0, "head", Vec3::new(0.0, 8.0, 0.0));
        assert!((head_top.y - 32.0).abs() < 0.6, "{head_top}");
    }

    #[test]
    fn walk_swings_opposite_legs_and_arms_forward_and_back() {
        let m = model();
        // t = 0: a bal láb előre (+z), a jobb hátra; a karok ellentétesen.
        let (ll, lr) = (point(&m, "walk", 0.0, "leg_l", FOOT), point(&m, "walk", 0.0, "leg_r", FOOT));
        assert!(ll.z > 3.0 && lr.z < -3.0, "{ll} {lr}");
        let (al, ar) = (point(&m, "walk", 0.0, "arm_l", HAND), point(&m, "walk", 0.0, "arm_r", HAND));
        assert!(al.z < -2.0 && ar.z > 2.0, "{al} {ar}");
        // Fél periódussal később fordítva.
        let ll2 = point(&m, "walk", 0.45, "leg_l", FOOT);
        assert!(ll2.z < -3.0, "{ll2}");
    }

    #[test]
    fn jump_raises_the_arms_and_swim_lies_forward() {
        let m = model();
        let shoulder_y = point(&m, "jump", 0.25, "arm_l", Vec3::ZERO).y;
        let hand = point(&m, "jump", 0.25, "arm_l", HAND);
        assert!(hand.y > shoulder_y + 3.0, "kéz a váll fölött: {hand} váll {shoulder_y}");
        // Úszáskor a fej előrébb van a lábánál (a test vízszintes közelében).
        let head = point(&m, "swim", 0.0, "head", Vec3::new(0.0, 4.0, 0.0));
        let foot = point(&m, "swim", 0.0, "leg_l", FOOT);
        assert!(head.z - foot.z > 20.0, "{head} {foot}");
    }

    #[test]
    fn landing_crouches_and_returns() {
        let m = model();
        let low = point(&m, "land", 0.12, "head", Vec3::ZERO).y;
        let rest = point(&m, "land", 0.0, "head", Vec3::ZERO).y;
        assert!(low < rest - 2.0, "{low} < {rest}");
        let end = point(&m, "land", 0.349, "head", Vec3::ZERO).y;
        assert!((end - rest).abs() < 0.8, "{end} vs {rest}");
    }
}
