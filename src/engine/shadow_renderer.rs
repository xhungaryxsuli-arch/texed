//! Napárnyék: egy irányított fény (nap, hold) árnyéktérképe, kaszkádokban. Minden kaszkád egy
//! R32Float target, amibe a fény felől nézve a legközelebbi felület mélysége kerül. A kamera körül
//! egyre nagyobb területet fednek le egyre durvább felbontással: közel éles, messze is van árnyék.
//!
//! Az árnyékot vetők (chunkok, később entitások) maguk rajzolnak bele a `render` closure-jében a
//! kapott `ShadowPass` mátrixával (kaszkádonként egyszer): a `ShadowRenderer` nem tudja, mit rajzol.
//!
//! ```ignore
//! fn draw(gfx: Res<Graphics>, mut shadows: ResMut<ShadowRenderer>, chunks: Res<ChunkRenderer>) {
//!     let revision = ShadowRevision { world: chunks.revision(), dynamic: entities.revision() };
//!     shadows.render(&gfx, sun_dir, camera_pos, revision, |gfx, pass| {
//!         chunks.draw_shadow(gfx, pass);
//!         entities.draw_shadow(gfx, pass); // csak a `pass.dynamic` kaszkádokba rajzol
//!     });
//!     chunks.draw(&gfx, &ChunkView { shadow: shadows.map(), .. });
//! }
//! ```
//!
//! **Csak ha kell:** egy kaszkád csak akkor rajzolódik újra, ha a fény iránya annyit fordult, hogy egy
//! 16 blokk magas vető árnyéka egy texelnyit mozdul (legalább `min_angle`; a durva kaszkád ritkábban), a kamera átlépett a kaszkád egy rácsvonalán (a terület negyede), vagy a vetők
//! `revision`-je változott. A középpont a térkép texeleihez igazodik, így a kamera mozgásától nem
//! remeg az árnyék.
//!
//! **Mozgó vetők** (entitások): a `ShadowRevision::dynamic` minden frame-ben változhat, ezért csak az
//! első `ShadowDesc::dynamic_cascades` kaszkádot rajzoltatja újra; ezekben a `ShadowPass::dynamic` igaz,
//! a mozgó vetők csak ide rajzolnak (a távoli kaszkádokban nincs árnyékuk, de nem is ragad be régi).

use super::internal::{Clear, Cull, DepthState, Filter, Format, Graphics, RenderTarget, RenderTargetDesc, State, Texture, Wrap};
use bevy_ecs::prelude::*;
use bevy_math::{Mat4, UVec2, Vec3, proj, vec4};

/// A kaszkádok száma (a shader is ennyivel számol: `chunk.wgsl`).
pub const CASCADES: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct ShadowDesc {
    /// Egy kaszkád térképének oldalhossza pixelben.
    pub size: u32,
    /// A kaszkádok sugara (blokk) a kamera körül, növekvő sorrendben.
    pub radii: [f32; CASCADES],
    /// A terület fölött ennyire (blokk) gyűjti még a vetőket a fény irányában.
    pub reach: f32,
    /// Ennyi fordulás (fok) alatt biztosan nem rajzol újra. Kaszkádonként ennél nagyobb küszöb is
    /// érvényes: addig vár, amíg egy `CASTER_HEIGHT` magas vető árnyéka egy texelnyit nem mozdul.
    pub min_angle: f32,
    /// Az első ennyi kaszkád követi a mozgó vetőket (`ShadowRevision::dynamic`).
    pub dynamic_cascades: usize,
}

impl Default for ShadowDesc {
    fn default() -> Self {
        Self { size: 1024, radii: [24.0, 96.0, 384.0], reach: 128.0, min_angle: 0.1, dynamic_cascades: 1 }
    }
}

/// Egy kaszkád a rajzoláshoz.
#[derive(Clone)]
pub struct Cascade {
    /// R32Float, `textureLoad`-dal olvasandó.
    pub texture: Texture,
    /// Világ → a térkép clip-tere (z: 0..1 mélység).
    pub view_proj: Mat4,
    /// Javasolt mélységi eltolás a hasonlításhoz (a térkép mélységében).
    pub bias: f32,
    /// Javasolt eltolás a felület normálja mentén (blokk): egy texelnyi.
    pub normal_offset: f32,
}

/// A kész árnyéktérkép: a kaszkádok a legkisebbtől (legélesebbtől) a legnagyobbig.
#[derive(Clone)]
pub struct ShadowMap {
    pub cascades: [Cascade; CASCADES],
}

/// Amit a vetők a rajzoláshoz kapnak.
#[derive(Clone, Copy, Debug)]
pub struct ShadowPass {
    pub view_proj: Mat4,
    /// A terület közepe és sugara (blokk), a távoli vetők kihagyásához.
    pub center: Vec3,
    pub radius: f32,
    /// A mozgó vetők (entitások) is rajzoljanak-e ide.
    pub dynamic: bool,
}

/// A vetők állapota: ha változik, újra kell rajzolni. `world`: az álló vetők (chunkok), minden kaszkádot
/// érint; `dynamic`: a mozgó vetők (entitások), csak a `ShadowDesc::dynamic_cascades` kaszkádokat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShadowRevision {
    pub world: u64,
    pub dynamic: u64,
}

impl From<u64> for ShadowRevision {
    fn from(world: u64) -> Self {
        Self { world, dynamic: 0 }
    }
}

impl ShadowPass {
    /// Benne van-e egy `center` körüli, `radius` sugarú gömb a térkép területében.
    pub fn sees(&self, center: Vec3, radius: f32) -> bool {
        let p = self.view_proj.project_point3(center);
        let margin = radius / self.radius;
        p.x.abs() <= 1.0 + margin && p.y.abs() <= 1.0 + margin && (-margin..=1.0 + margin).contains(&p.z)
    }
}

/// Egy tipikus vető magassága (blokk): ennyi magas dolog árnyékának mozgásából jön a kaszkádok
/// újrarajzolási küszöbe (a durva kaszkádnak ritkábban kell frissülnie).
const CASTER_HEIGHT: f32 = 16.0;

struct Slot {
    target: RenderTarget,
    radius: f32,
    view_proj: Mat4,
    /// Követi-e a mozgó vetőket.
    dynamic: bool,
    /// Az utolsó rajzolás: fényirány, a rácsra igazított középpont (a fény terében), a vetők revíziója.
    last: Option<(Vec3, Vec3, ShadowRevision)>,
}

#[derive(Resource)]
pub struct ShadowRenderer {
    desc: ShadowDesc,
    slots: Vec<Slot>,
    /// Van-e érvényes térkép (minden kaszkád rajzolva, a fény a horizont fölött).
    ready: bool,
    map: Option<ShadowMap>,
}

impl ShadowRenderer {
    pub fn new(gfx: &Graphics, desc: ShadowDesc) -> Self {
        let slots = desc
            .radii
            .iter()
            .enumerate()
            .map(|(i, &radius)| Slot {
                target: gfx.render_target(RenderTargetDesc {
                    size: UVec2::splat(desc.size),
                    format: Format::R32Float,
                    depth: true,
                    sample_depth: false,
                    filter: Filter::Nearest,
                    wrap: Wrap::Clamp,
                }),
                radius,
                view_proj: Mat4::IDENTITY,
                dynamic: i < desc.dynamic_cascades,
                last: None,
            })
            .collect();
        Self { desc, slots, ready: false, map: None }
    }

    /// A mozgó vetőket követő kaszkádok legnagyobb sugara (blokk): a `ShadowRevision::dynamic`-ot
    /// ezen a területen kell számolni (`EntityRenderer::dynamic_revision_near`). 0: nincs ilyen.
    pub fn dynamic_radius(&self) -> f32 {
        self.slots.iter().filter(|s| s.dynamic).map(|s| s.radius).fold(0.0, f32::max)
    }

    /// A térkép, ha van (különben árnyék nélkül kell rajzolni).
    pub fn map(&self) -> Option<&ShadowMap> {
        self.map.as_ref().filter(|_| self.ready)
    }

    /// Kényszerített újrarajzolás a következő `render`-nél.
    pub fn invalidate(&mut self) {
        for slot in &mut self.slots {
            slot.last = None;
        }
    }

    /// A kaszkádok frissítése, ha kell (lásd a modul leírását). `to_light`: a fény felé mutató irány,
    /// `focus`: a terület közepe (általában a kamera), `revision`: a vetők állapota (`ShadowRevision`, vagy
    /// csak a világé `u64`-ként). Igaz, ha rajzolt. Ha a fény a horizont alatt van, nincs árnyék.
    pub fn render(
        &mut self,
        gfx: &Graphics,
        to_light: Vec3,
        focus: Vec3,
        revision: impl Into<ShadowRevision>,
        mut draw: impl FnMut(&Graphics, &ShadowPass),
    ) -> bool {
        let dir = to_light.normalize_or_zero();
        if dir.y <= 0.0 {
            self.ready = false;
            self.invalidate();
            return false;
        }
        let revision = revision.into();
        let previous = gfx.current_state();
        let mut drew = false;
        for slot in &mut self.slots {
            drew |= render_slot(gfx, slot, &self.desc, dir, focus, revision, &mut draw);
        }
        gfx.state(previous);

        if drew || self.map.is_none() {
            self.map = Some(ShadowMap { cascades: std::array::from_fn(|i| self.cascade(i)) });
        }
        self.ready = true;
        drew
    }

    fn cascade(&self, i: usize) -> Cascade {
        let slot = &self.slots[i];
        let texel = 2.0 * slot.radius / self.desc.size as f32;
        Cascade {
            texture: slot.target.color().clone(),
            view_proj: slot.view_proj,
            bias: 1.5 * texel / depth_of(slot.radius, self.desc.reach),
            normal_offset: texel,
        }
    }
}

/// A doboz mélysége a fény irányában: a terület átmérője és fölötte a `reach`.
fn depth_of(radius: f32, reach: f32) -> f32 {
    2.0 * (radius + reach)
}

fn render_slot(
    gfx: &Graphics,
    slot: &mut Slot,
    desc: &ShadowDesc,
    dir: Vec3,
    focus: Vec3,
    revision: ShadowRevision,
    draw: &mut impl FnMut(&Graphics, &ShadowPass),
) -> bool {
    let rotation = light_rotation(dir);
    let texel = 2.0 * slot.radius / desc.size as f32;
    // A rács a terület negyede, texelnyi pontossággal: a kamera mozgása csak ritkán rajzol újra.
    let grid = (slot.radius * 0.25 / texel).round().max(1.0) * texel;
    let snapped = (rotation.transform_point3(focus) / grid).round() * grid;
    if let Some((last_dir, last_center, last_revision)) = slot.last {
        let turned = last_dir.dot(dir).clamp(-1.0, 1.0).acos().to_degrees();
        let changed = last_revision.world != revision.world || (slot.dynamic && last_revision.dynamic != revision.dynamic);
        // Addig nem érdemes újrarajzolni, amíg egy `CASTER_HEIGHT` magas vető árnyéka kisebbet mozdul egy texelnél.
        let threshold = desc.min_angle.max((texel / CASTER_HEIGHT).atan().to_degrees());
        if turned < threshold && last_center == snapped && !changed {
            return false;
        }
    }

    let center = rotation.inverse().transform_point3(snapped);
    let view_proj = light_view_proj(dir, center, slot.radius, depth_of(slot.radius, desc.reach));
    let pass = ShadowPass { view_proj, center, radius: slot.radius, dynamic: slot.dynamic };
    gfx.render_to(&slot.target, |gfx| {
        gfx.clear(Clear { color: Some(vec4(1.0, 0.0, 0.0, 0.0)), depth: Some(1.0) });
        gfx.state(State { depth: Some(DepthState::default()), cull: Cull::None, ..Default::default() });
        draw(gfx, &pass);
    });
    slot.view_proj = view_proj;
    slot.last = Some((dir, snapped, revision));
    true
}

/// Világ → a térkép clip-tere: `center` körül `radius` sugarú, a fény irányában `depth` mély doboz,
/// a közepe félmélységen.
fn light_view_proj(to_light: Vec3, center: Vec3, radius: f32, depth: f32) -> Mat4 {
    let eye = center + to_light * depth * 0.5;
    proj::orthographic(-radius, radius, -radius, radius, 0.0, depth) * light_rotation(to_light) * Mat4::from_translation(-eye)
}

/// A fény terének tengelyei világban: x, y a térkép síkja, z a fény felé.
fn rotation_mat3(to_light: Vec3) -> bevy_math::Mat3 {
    let up = if to_light.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    let x = up.cross(to_light).normalize();
    let y = to_light.cross(x);
    bevy_math::Mat3::from_cols(x, y, to_light)
}

/// Világ → a fény forgatott tere (eltolás nélkül).
fn light_rotation(to_light: Vec3) -> Mat4 {
    Mat4::from_mat3(rotation_mat3(to_light)).inverse()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_space_axes() {
        let dir = Vec3::new(0.3, 0.8, -0.2).normalize();
        let m = rotation_mat3(dir);
        assert!((m.x_axis.dot(m.y_axis)).abs() < 1e-5 && (m.x_axis.dot(dir)).abs() < 1e-5);
        assert!((m.determinant() - 1.0).abs() < 1e-5, "jobbkezes");
        let p = light_rotation(dir).transform_point3(dir * 5.0);
        assert!((p - Vec3::new(0.0, 0.0, 5.0)).length() < 1e-4);
    }

    #[test]
    fn closer_to_the_light_is_shallower() {
        let dir = Vec3::new(0.4, 0.8, 0.3).normalize();
        let center = Vec3::new(10.0, 20.0, -5.0);
        let m = light_view_proj(dir, center, 32.0, 256.0);
        let c = m.project_point3(center);
        assert!(c.truncate().length() < 1e-4 && (c.z - 0.5).abs() < 1e-4, "{c}");
        let above = m.project_point3(center + dir * 10.0);
        assert!(above.z < c.z && above.truncate().length() < 1e-4, "ugyanazon a fénysugáron");
        let pass = ShadowPass { view_proj: m, center, radius: 32.0, dynamic: false };
        assert!(pass.sees(center + Vec3::X * 20.0, 1.0));
        assert!(!pass.sees(center + Vec3::new(-dir.z, 0.0, dir.x).normalize() * 60.0, 1.0));
    }

    #[test]
    fn default_cascades_cover_the_demo_world() {
        let d = ShadowDesc::default();
        assert!(d.radii.windows(2).all(|w| w[0] < w[1]), "növekvő sugarak");
        assert!(d.radii[CASCADES - 1] >= 256.0, "a 512 blokkos demó-világ fele");
    }
}
