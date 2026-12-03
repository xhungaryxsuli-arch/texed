//! Animációs klipek: részenként és csatornánként (forgatás, eltolás, méret) kulcskockák. A klip a
//! nyugalmi pózhoz képesti eltérést írja le, így több klip összeadható / keverhető (`Animator`).
//!
//! Egy kulcs `ease`-e a tőle a következő kulcsig tartó szakaszt írja le. Hurkos klipnél az utolsó
//! kulcs után az első jön (a klip hosszánál), így a hurok varrat nélküli.

use bevy_math::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub name: String,
    /// Hossz másodpercben.
    pub length: f32,
    #[serde(default = "yes")]
    pub looping: bool,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Channel {
    /// Fok, a nyugalmi forgatáshoz adva.
    Rotation,
    /// Modell-egység, a forgásponthoz adva (a szülő terében).
    Position,
    /// Szorzó tengelyenként (1 = nincs változás; a keverés az 1-től való eltérést keveri).
    Scale,
}

impl Channel {
    pub const ALL: [Channel; 3] = [Channel::Rotation, Channel::Position, Channel::Scale];

    /// A „nincs hatás” érték.
    pub fn rest(self) -> Vec3 {
        if self == Channel::Scale { Vec3::ONE } else { Vec3::ZERO }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ease {
    #[default]
    Linear,
    /// Lassan indul, lassan áll meg.
    Smooth,
    /// A következő kulcsig tartja az értéket.
    Step,
    /// Catmull-Rom görbe a szomszéd kulcsokon át (folyamatos sebesség).
    Spline,
}

impl Ease {
    pub const ALL: [Ease; 4] = [Ease::Linear, Ease::Smooth, Ease::Step, Ease::Spline];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub time: f32,
    pub value: [f32; 3],
    #[serde(default, skip_serializing_if = "is_linear")]
    pub ease: Ease,
}

fn is_linear(e: &Ease) -> bool {
    *e == Ease::Linear
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub part: String,
    pub channel: Channel,
    /// Idő szerint rendezve (a `Clip::sort` rendezi).
    pub keys: Vec<Key>,
}

impl Track {
    /// Az érték `time`-kor. `length`, `looping`: a klipé.
    pub fn sample(&self, time: f32, length: f32, looping: bool) -> Vec3 {
        sample_keys(&self.keys, time, length, looping)
    }

    /// A `time`-hoz (`eps`-en belül) tartozó kulcs indexe.
    pub fn key_at(&self, time: f32, eps: f32) -> Option<usize> {
        self.keys.iter().position(|k| (k.time - time).abs() <= eps)
    }

    /// Kulcs beírása (a meglévő felülírása ugyanott), rendezve.
    pub fn set_key(&mut self, time: f32, value: Vec3, ease: Ease, eps: f32) {
        match self.key_at(time, eps) {
            Some(i) => self.keys[i].value = value.to_array(),
            None => {
                self.keys.push(Key { time, value: value.to_array(), ease });
                self.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
            }
        }
    }
}

impl Clip {
    pub fn new(name: impl Into<String>, length: f32) -> Self {
        Self { name: name.into(), length, looping: true, tracks: Vec::new() }
    }

    pub fn track(&self, part: &str, channel: Channel) -> Option<&Track> {
        self.tracks.iter().find(|t| t.part == part && t.channel == channel)
    }

    /// A sáv, létrehozva, ha nincs.
    pub fn track_mut(&mut self, part: &str, channel: Channel) -> &mut Track {
        let i = match self.tracks.iter().position(|t| t.part == part && t.channel == channel) {
            Some(i) => i,
            None => {
                self.tracks.push(Track { part: part.to_string(), channel, keys: Vec::new() });
                self.tracks.len() - 1
            }
        };
        &mut self.tracks[i]
    }

    /// A kulcsok idő szerinti rendezése, az üres sávok törlése.
    pub fn sort(&mut self) {
        self.tracks.retain(|t| !t.keys.is_empty());
        for t in &mut self.tracks {
            t.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        }
    }

    /// Az idő a klipben: hurkosnál körbeér, különben a végén megáll.
    pub fn wrap(&self, time: f32) -> f32 {
        if self.length <= 0.0 {
            0.0
        } else if self.looping {
            time.rem_euclid(self.length)
        } else {
            time.clamp(0.0, self.length)
        }
    }
}

/// Kulcsok mintavételezése (rendezett `keys`).
pub fn sample_keys(keys: &[Key], time: f32, length: f32, looping: bool) -> Vec3 {
    let v = |k: &Key| Vec3::from_array(k.value);
    match keys {
        [] => Vec3::ZERO,
        [only] => v(only),
        _ => {
            let n = keys.len();
            // Az első kulcs, amelyik `time` után van.
            let next = keys.partition_point(|k| k.time <= time);
            let (i, j, t0, t1, t) = if next == 0 || next == n {
                if !looping || length <= 0.0 {
                    return v(if next == 0 { &keys[0] } else { &keys[n - 1] });
                }
                // A hurok varrata: az utolsó kulcstól az első kulcsig (+ hossz).
                let t = if next == 0 { time + length } else { time };
                (n - 1, 0, keys[n - 1].time, keys[0].time + length, t)
            } else {
                (next - 1, next, keys[next - 1].time, keys[next].time, time)
            };
            let f = ((t - t0) / (t1 - t0).max(1e-6)).clamp(0.0, 1.0);
            let (a, b) = (v(&keys[i]), v(&keys[j]));
            match keys[i].ease {
                Ease::Linear => a.lerp(b, f),
                Ease::Step => a,
                Ease::Smooth => a.lerp(b, f * f * (3.0 - 2.0 * f)),
                Ease::Spline => {
                    let wrap = |k: isize| -> Vec3 {
                        if looping { v(&keys[k.rem_euclid(n as isize) as usize]) } else { v(&keys[k.clamp(0, n as isize - 1) as usize]) }
                    };
                    let p0 = wrap(i as isize - 1);
                    let p3 = wrap(j as isize + 1);
                    catmull_rom(p0, a, b, p3, f)
                }
            }
        }
    }
}

fn catmull_rom(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let (t2, t3) = (t * t, t * t * t);
    0.5 * ((2.0 * p1) + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(time: f32, x: f32, ease: Ease) -> Key {
        Key { time, value: [x, 0.0, 0.0], ease }
    }

    #[test]
    fn linear_step_and_smooth() {
        let keys = [key(0.0, 0.0, Ease::Linear), key(1.0, 10.0, Ease::Step), key(2.0, 20.0, Ease::Linear)];
        assert_eq!(sample_keys(&keys, 0.5, 2.0, false).x, 5.0);
        assert_eq!(sample_keys(&keys, 1.5, 2.0, false).x, 10.0, "step: tartja");
        assert_eq!(sample_keys(&keys, 5.0, 2.0, false).x, 20.0, "a végén megáll");
        let smooth = [key(0.0, 0.0, Ease::Smooth), key(1.0, 10.0, Ease::Linear)];
        let s = sample_keys(&smooth, 0.25, 1.0, false).x;
        assert!(s < 2.5 && s > 0.0, "{s}");
    }

    #[test]
    fn looping_wraps_from_last_to_first_key() {
        // 0.2-kor 0, 0.6-kor 10; a hossz 0.8: 0.6 → 1.0 (= 0.2 + 0.8) visszamegy 0-ra.
        let keys = [key(0.2, 0.0, Ease::Linear), key(0.6, 10.0, Ease::Linear)];
        assert!((sample_keys(&keys, 0.8, 0.8, true).x - 5.0).abs() < 1e-4);
        assert!((sample_keys(&keys, 0.1, 0.8, true).x - 2.5).abs() < 1e-4, "az első kulcs előtt is a varrat");
    }

    #[test]
    fn spline_passes_through_keys() {
        let keys = [key(0.0, 0.0, Ease::Spline), key(1.0, 10.0, Ease::Spline), key(2.0, 0.0, Ease::Spline)];
        assert!((sample_keys(&keys, 1.0, 2.0, false).x - 10.0).abs() < 1e-4);
        assert!(sample_keys(&keys, 0.9, 2.0, false).x > 9.0);
    }

    #[test]
    fn set_key_overwrites_and_sorts() {
        let mut clip = Clip::new("a", 1.0);
        clip.track_mut("fej", Channel::Rotation).set_key(0.5, Vec3::X, Ease::Smooth, 0.01);
        clip.track_mut("fej", Channel::Rotation).set_key(0.1, Vec3::Y, Ease::Smooth, 0.01);
        clip.track_mut("fej", Channel::Rotation).set_key(0.505, Vec3::Z, Ease::Smooth, 0.01);
        let t = clip.track("fej", Channel::Rotation).unwrap();
        assert_eq!(t.keys.len(), 2);
        assert_eq!(t.keys[1].value, [0.0, 0.0, 1.0]);
        assert_eq!(clip.wrap(1.25), 0.25);
    }
}
