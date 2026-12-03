//! Az entitások rajzolása. Minden modell oldalai egyszer kerülnek a GPU-ra (`faces` storage
//! buffer); frame-enként csak a részek mátrixai (`bones`) mennek fel. Modellenként egyetlen
//! instancolt draw rajzolja az összes példányt: instance = példány * oldalak száma + oldal.

use super::animator::{Animator, BoundClip, Play};
use super::geometry::faces;
use super::library::EntityLibrary;
use super::model::UNITS_PER_BLOCK;
use super::pose::{PartPose, Pose, Skeleton};
use crate::engine::assets::Assets;
use crate::engine::chunk_renderer::{ChunkView, Frustum, GpuTile};
use crate::engine::internal::{Buffer, BufferDesc, Filter, Format, Graphics, Mips, Shader, ShaderSource, Texture, TextureDesc, Wrap};
use crate::engine::shadow_renderer::{CASCADES, ShadowPass};
use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::prelude::*;
use bevy_ecs::world::DeferredWorld;
use bevy_math::{Mat4, UVec2, Vec3, Vec4};
use bytemuck::{Pod, Zeroable};
use std::sync::Mutex;

const SHADOW_MAPS: [&str; CASCADES] = ["shadow_map0", "shadow_map1", "shadow_map2"];

/// Az entitások nézete ugyanaz, mint a chunkoké: kamera, fények, árnyék.
pub type EntityView<'a> = ChunkView<'a>;

#[derive(Clone, Debug, Default)]
pub struct EntityRendererDesc {
    /// Saját shader. `None`: `assets/engine/shaders/entity.wgsl`.
    pub shader: Option<ShaderSource>,
}

/// A shader `EntityFace` structja (`entity_face.wgsl`), 80 bájt.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq, Debug)]
pub struct GpuEntityFace {
    pub origin: [f32; 3],
    pub part: u32,
    pub edge_u: [f32; 3],
    /// `GpuTile::NORMAL`, `GpuTile::EMISSIVE`.
    pub flags: u32,
    pub edge_v: [f32; 3],
    pub _pad0: u32,
    pub uv0: [f32; 2],
    pub uv_u: [f32; 2],
    pub uv_v: [f32; 2],
    pub _pad1: [f32; 2],
}

/// Egy betöltött modell azonosítója (`EntityRenderer::model`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelId(pub u32);

struct ModelData {
    name: String,
    skeleton: Skeleton,
    part_names: Vec<String>,
    clips: Vec<BoundClip>,
    first_face: u32,
    face_count: u32,
}

/// A kirajzolt entitás azonosítója. Bevy-komponensként egy entitásra téve: amikor a komponens
/// lekerül (vagy az entitás törlődik), a példány magától eltűnik a rendererből. Nem klónozható,
/// hogy egy példánynak egy gazdája legyen.
#[derive(Component, Debug, PartialEq, Eq, Hash)]
#[component(on_remove = release_handle)]
pub struct EntityRenderHandle {
    slot: u32,
    generation: u32,
}

fn release_handle(mut world: DeferredWorld, ctx: HookContext) {
    let Some(&EntityRenderHandle { slot, generation }) = world.get::<EntityRenderHandle>(ctx.entity) else { return };
    if let Some(mut renderer) = world.get_resource_mut::<EntityRenderer>() {
        renderer.release(slot, generation);
    }
}

/// Egy példány állapota.
struct Instance {
    model: ModelId,
    transform: Mat4,
    visible: bool,
    /// Az utolsó változás időpontja (`EntityRenderer::tick`): az árnyék ebből tudja, kell-e újra.
    tick: u64,
    animator: Animator,
    /// A játék saját módosításai részenként, az animáció fölött (fejfordítás, célzás).
    overrides: Vec<PartPose>,
}

struct Slot {
    generation: u32,
    instance: Option<Instance>,
}

/// Egy modell példányai a frame-ben: ennyi példány, a csontjaik itt kezdődnek.
struct Batch {
    model: usize,
    count: u32,
    bone_base: u32,
}

struct Frame {
    revision: u64,
    bones: Option<Buffer>,
    batches: Vec<Batch>,
    /// A frame mátrixai és példányai (helyükkel), hogy az árnyék csak a közeliekkel dolgozhasson.
    cpu: Vec<Mat4>,
    items: Vec<Item>,
}

/// Egy példány a frame-ben: melyik batch, hol kezdődnek a csontjai, és hol van a világban.
struct Item {
    batch: usize,
    start: usize,
    pos: Vec3,
}

/// A mozgó vetők árnyéka ennyivel a kaszkád sugarán túlról is számít (a modell mérete miatt).
const DYNAMIC_MARGIN: f32 = 4.0;

#[derive(Resource)]
pub struct EntityRenderer {
    shader: Shader,
    shadow_shader: Shader,
    no_shadow: Texture,
    faces: Buffer,
    models: Vec<ModelData>,
    slots: Vec<Slot>,
    free: Vec<u32>,
    /// Minden változással nő (példány, animáció); az árnyék és a feltöltés ebből tudja, kell-e újra.
    revision: u64,
    /// Az `update`-ek száma.
    tick: u64,
    frame: Mutex<Frame>,
    /// Mozdulatlan csoportok (chunkonként); csak a saját változásukkor nő a revíziójuk.
    groups: Vec<Option<Group>>,
    free_groups: Vec<u32>,
    static_revision: u64,
}

/// Mozdulatlan példányok egy csoportja (egy chunk Prismjei és BlockEntityi): a mátrixaik egyszer
/// számolódnak, egy GPU-bufferben vannak, és a csoport egy téglatesttel kerül a látótér-vágásra.
struct Group {
    min: Vec3,
    max: Vec3,
    bones: Vec<Mat4>,
    batches: Vec<Batch>,
    buffer: Mutex<Option<Buffer>>,
}

/// Egy mozdulatlan csoport azonosítója (`EntityRenderer::add_static_group`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StaticGroupId(u32);


fn pixel_exact(desc: TextureDesc<'_>) -> TextureDesc<'_> {
    TextureDesc { filter: Filter::Nearest, mips: Mips::None, wrap: Wrap::Clamp, ..desc }
}

impl EntityRenderer {
    /// A modellek oldalai és az atlasz a GPU-ra. A `gfx` és az `assets` csak itt kell.
    pub fn new(gfx: &Graphics, assets: &Assets, library: &EntityLibrary, desc: EntityRendererDesc) -> Self {
        let engine_shader = |name: &str| ShaderSource::file(assets.path(format!("engine/shaders/{name}")).expect("engine shader útvonal"));
        let shader = gfx.shader(desc.shader.unwrap_or_else(|| engine_shader("entity.wgsl")));
        let shadow_shader = gfx.shader(engine_shader("entity_shadow.wgsl"));

        let atlas = gfx.texture(pixel_exact(TextureDesc::from_image(&library.atlas)));
        let flat: [u8; 4] = [128, 128, 0, 0];
        let material_desc = match &library.material {
            Some(image) => TextureDesc::from_image(image),
            None => TextureDesc { size: UVec2::ONE, data: Some(&flat[..]), ..Default::default() },
        };
        let material = gfx.texture(pixel_exact(TextureDesc { format: Format::Rgba8Unorm, ..material_desc }));
        let far = 1.0f32.to_ne_bytes();
        let no_shadow = gfx.texture(TextureDesc {
            format: Format::R32Float,
            data: Some(&far),
            mips: Mips::None,
            filter: Filter::Nearest,
            ..Default::default()
        });
        shader.texture("atlas", &atlas);
        shader.texture("material", &material);

        let mut gpu_faces = Vec::new();
        let mut models = Vec::new();
        for (name, model) in &library.models {
            // A Prismek a chunk mesh-be sülnek (`ChunkRenderer::register_prisms`).
            if model.kind == super::model::ModelKind::Prism {
                continue;
            }
            let skeleton = match Skeleton::new(model) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("[entity] `{name}` kimarad: {e}");
                    continue;
                }
            };
            let first_face = gpu_faces.len() as u32;
            let tile_size = |tex: &str| library.tiles.get(tex).map(|(rect, _)| rect.size().as_vec2());
            for face in faces(model, tile_size) {
                let (rect, material) = library.tiles[&face.texture];
                let flags = GpuTile::new(rect, material).flags & (GpuTile::NORMAL | GpuTile::EMISSIVE);
                let min = rect.min.as_vec2();
                gpu_faces.push(GpuEntityFace {
                    origin: face.origin.to_array(),
                    part: face.part as u32,
                    edge_u: face.edge_u.to_array(),
                    flags,
                    edge_v: face.edge_v.to_array(),
                    _pad0: 0,
                    uv0: (min + face.uv.origin).to_array(),
                    uv_u: face.uv.u.to_array(),
                    uv_v: face.uv.v.to_array(),
                    _pad1: [0.0; 2],
                });
            }
            for missing in model.textures().iter().filter(|t| !library.tiles.contains_key(*t)) {
                eprintln!("[entity] `{name}`: nincs `{missing}` textúra az atlaszban (texed: mentés + export)");
            }
            models.push(ModelData {
                name: name.clone(),
                part_names: model.parts.iter().map(|p| p.name.clone()).collect(),
                clips: BoundClip::bind_all(model),
                skeleton,
                first_face,
                face_count: gpu_faces.len() as u32 - first_face,
            });
        }
        // Üres storage buffer nem lehet.
        if gpu_faces.is_empty() {
            gpu_faces.push(GpuEntityFace::zeroed());
        }
        let faces = gfx.buffer(&gpu_faces, BufferDesc::storage());
        shader.buffer("faces", &faces);
        shadow_shader.buffer("faces", &faces);

        Self {
            shader,
            shadow_shader,
            no_shadow,
            faces,
            models,
            slots: Vec::new(),
            free: Vec::new(),
            revision: 0,
            tick: 0,
            frame: Mutex::new(Frame { revision: u64::MAX, bones: None, batches: Vec::new(), cpu: Vec::new(), items: Vec::new() }),
            groups: Vec::new(),
            free_groups: Vec::new(),
            static_revision: 0,
        }
    }

    /// A modell azonosítója név szerint (a fájlnév kiterjesztés nélkül).
    pub fn model(&self, name: &str) -> Option<ModelId> {
        self.models.iter().position(|m| m.name == name).map(|i| ModelId(i as u32))
    }

    /// A modell animációinak nevei.
    pub fn clips(&self, model: ModelId) -> impl Iterator<Item = &str> {
        self.models[model.0 as usize].clips.iter().map(|c| c.name.as_str())
    }

    /// Új példány nyugalmi pózban. A handle-t érdemes egy Bevy-entitásra tenni komponensként.
    pub fn spawn(&mut self, model: ModelId, transform: Mat4) -> EntityRenderHandle {
        let parts = self.models[model.0 as usize].part_names.len();
        let instance = Instance { model, transform, visible: true, tick: self.tick, animator: Animator::default(), overrides: vec![PartPose::REST; parts] };
        self.revision += 1;
        match self.free.pop() {
            Some(slot) => {
                let s = &mut self.slots[slot as usize];
                s.instance = Some(instance);
                EntityRenderHandle { slot, generation: s.generation }
            }
            None => {
                self.slots.push(Slot { generation: 0, instance: Some(instance) });
                EntityRenderHandle { slot: self.slots.len() as u32 - 1, generation: 0 }
            }
        }
    }

    /// Példány törlése (ha a handle nem komponens; különben a komponens levétele is törli).
    pub fn despawn(&mut self, handle: EntityRenderHandle) {
        self.release(handle.slot, handle.generation);
    }

    fn release(&mut self, slot: u32, generation: u32) {
        if let Some(s) = self.slots.get_mut(slot as usize)
            && s.generation == generation
            && s.instance.take().is_some()
        {
            s.generation = s.generation.wrapping_add(1);
            self.free.push(slot);
            self.revision += 1;
        }
    }

    /// A példány módosítása (helyzet, animációk, részek). `None`, ha már törölték.
    pub fn get_mut(&mut self, handle: &EntityRenderHandle) -> Option<EntityMut<'_>> {
        let slot = self.slots.get_mut(handle.slot as usize).filter(|s| s.generation == handle.generation)?;
        let instance = slot.instance.as_mut()?;
        instance.tick = self.tick;
        self.revision += 1;
        Some(EntityMut { model: &self.models[instance.model.0 as usize], instance })
    }

    /// Élő példányok száma.
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|s| s.instance.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Minden változással nő (pl. `ShadowRenderer::render` dinamikus revíziójának).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// A `center` körüli, `radius` sugarú területen levő példányok változásainak jele: csak akkor
    /// változik, ha a közelben mozog, animálódik, jön vagy megy valami. Ezt kell a
    /// `ShadowRevision::dynamic`-ba adni (a `ShadowRenderer::dynamic_radius` sugárral), hogy a távoli
    /// mozgás ne rajzoltassa újra a mozgó vetők kaszkádját.
    pub fn dynamic_revision_near(&self, center: Vec3, radius: f32) -> u64 {
        let reach = radius + DYNAMIC_MARGIN;
        self.slots
            .iter()
            .filter_map(|s| s.instance.as_ref())
            .filter(|i| i.visible && i.transform.w_axis.truncate().distance(center) <= reach)
            .fold(0u64, |sum, i| sum.wrapping_add(i.tick + 1))
    }

    /// A mozdulatlan csoportok változásaival nő. Ezek az árnyék minden kaszkádjába rajzolódnak,
    /// ezért a `ShadowRevision::world`-be kell számítani.
    pub fn static_revision(&self) -> u64 {
        self.static_revision
    }

    /// Mozdulatlan példányok egy csoportja (modell, modell → világ mátrix). A mátrixok egyszer
    /// számolódnak, a csoport egy bufferben van, és `min`..`max` téglatesttel vágódik a látótérre:
    /// egy chunk Prismjei és BlockEntityi egy csoport. Egy modell példányai egy draw hívásban.
    pub fn add_static_group(&mut self, instances: &[(ModelId, Mat4)], min: Vec3, max: Vec3) -> StaticGroupId {
        let mut order: Vec<usize> = (0..instances.len()).collect();
        order.sort_by_key(|&i| instances[i].0.0);
        let units = Mat4::from_scale(Vec3::splat(1.0 / UNITS_PER_BLOCK));
        let (mut bones, mut batches): (Vec<Mat4>, Vec<Batch>) = (Vec::new(), Vec::new());
        for i in order {
            let (model, transform) = instances[i];
            let data = &self.models[model.0 as usize];
            let parts = data.skeleton.len();
            match batches.last_mut() {
                Some(b) if b.model == model.0 as usize => b.count += 1,
                _ => batches.push(Batch { model: model.0 as usize, count: 1, bone_base: bones.len() as u32 }),
            }
            let start = bones.len();
            bones.resize(start + parts, Mat4::IDENTITY);
            data.skeleton.matrices(&Pose::rest(parts), transform * units, &mut bones[start..]);
        }
        let group = Group { min, max, bones, batches, buffer: Mutex::new(None) };
        self.static_revision += 1;
        match self.free_groups.pop() {
            Some(slot) => {
                self.groups[slot as usize] = Some(group);
                StaticGroupId(slot)
            }
            None => {
                self.groups.push(Some(group));
                StaticGroupId(self.groups.len() as u32 - 1)
            }
        }
    }

    pub fn remove_static_group(&mut self, id: StaticGroupId) {
        if self.groups.get_mut(id.0 as usize).and_then(Option::take).is_some() {
            self.free_groups.push(id.0);
            self.static_revision += 1;
        }
    }

    /// Hány mozdulatlan csoport és példány él.
    pub fn static_stats(&self) -> (usize, usize) {
        let live = self.groups.iter().flatten();
        (live.clone().count(), live.map(|g| g.batches.iter().map(|b| b.count as usize).sum::<usize>()).sum())
    }

    /// A látható csoportok rajzolása `shader`-rel.
    fn draw_groups(&self, gfx: &Graphics, shader: &Shader, view_proj: Mat4, sphere: Option<(Vec3, f32)>) {
        let frustum = Frustum::new(view_proj);
        let near = |g: &Group| sphere.is_none_or(|(c, r)| c.clamp(g.min, g.max).distance_squared(c) <= r * r);
        for group in self.groups.iter().flatten().filter(|g| frustum.sees(g.min, g.max) && near(g)) {
            let mut slot = group.buffer.lock().unwrap();
            let buffer = slot.get_or_insert_with(|| gfx.buffer(&group.bones, BufferDesc::storage()));
            shader.buffer("bones", buffer);
            self.draw_batches(gfx, shader, &group.batches);
        }
    }

    pub fn shader(&self) -> &Shader {
        &self.shader
    }

    /// Az animációk léptetése (az `EntityPlugin` hívja frame-enként).
    pub fn update(&mut self, dt: f32) {
        let mut animating = false;
        self.tick += 1;
        for instance in self.slots.iter_mut().filter_map(|s| s.instance.as_mut()) {
            if instance.animator.update(dt, &self.models[instance.model.0 as usize].clips) {
                instance.tick = self.tick;
                animating = true;
            }
        }
        if animating {
            self.revision += 1;
        }
    }

    /// A példányok kirajzolása, modellenként egy draw hívással. A mélységi tesztet és a cullingot a
    /// hívó állítja (`gfx.state`), mint a chunkoknál.
    pub fn draw(&self, gfx: &Graphics, view: &EntityView) {
        let light = view.lighting;
        let s = &self.shader;
        s.uniform("view_proj", view.view_proj);
        s.uniform("sun_dir", light.sun_dir.normalize_or_zero());
        s.uniform("sun_color", light.sun_color);
        s.uniform("ambient", light.ambient);
        match view.shadow {
            Some(map) => {
                for (i, c) in map.cascades.iter().enumerate() {
                    s.texture(SHADOW_MAPS[i], &c.texture);
                }
                s.uniform("shadow_view_proj", map.cascades.each_ref().map(|c| c.view_proj));
                s.uniform("shadow_params", map.cascades.each_ref().map(|c| Vec4::new(c.bias, c.normal_offset, 0.0, 0.0)));
                s.uniform("shadows", 1u32);
            }
            None => {
                for name in SHADOW_MAPS {
                    s.texture(name, &self.no_shadow);
                }
                s.uniform("shadows", 0u32);
            }
        }
        self.draw_groups(gfx, s, view.view_proj, None);
        let frame = self.prepare(gfx);
        if let Some(bones) = &frame.bones {
            s.buffer("bones", bones);
            self.draw_batches(gfx, s, &frame.batches);
        }
    }

    /// Rajzolás az árnyéktérképbe (`ShadowRenderer::render` closure-jéből). Csak a dinamikus
    /// kaszkádokba rajzol (`ShadowPass::dynamic`), mert a példányok frame-enként mozognak.
    pub fn draw_shadow(&self, gfx: &Graphics, pass: &ShadowPass) {
        // A mozdulatlanok minden kaszkádba (a `static_revision` a világ revíziójába számít).
        self.shadow_shader.uniform("view_proj", pass.view_proj);
        self.draw_groups(gfx, &self.shadow_shader, pass.view_proj, Some((pass.center, pass.radius)));
        if !pass.dynamic {
            return;
        }
        // Csak a kaszkád területén levő példányok: a távoliak árnyéka úgysem látszik.
        let frame = self.prepare(gfx);
        let reach = pass.radius + DYNAMIC_MARGIN;
        let (mut bones, mut batches): (Vec<Mat4>, Vec<Batch>) = (Vec::new(), Vec::new());
        for (bi, b) in frame.batches.iter().enumerate() {
            let parts = self.models[b.model].skeleton.len();
            let base = bones.len() as u32;
            let mut count = 0;
            for item in frame.items.iter().filter(|it| it.batch == bi && it.pos.distance(pass.center) <= reach) {
                bones.extend_from_slice(&frame.cpu[item.start..item.start + parts]);
                count += 1;
            }
            if count > 0 {
                batches.push(Batch { model: b.model, count, bone_base: base });
            }
        }
        if bones.is_empty() {
            return;
        }
        let buffer = gfx.dynamic_buffer(&bones, BufferDesc::storage());
        self.shadow_shader.buffer("bones", &buffer);
        self.draw_batches(gfx, &self.shadow_shader, &batches);
    }

    fn draw_batches(&self, gfx: &Graphics, shader: &Shader, batches: &[Batch]) {
        for b in batches {
            let model = &self.models[b.model];
            if model.face_count == 0 {
                continue;
            }
            shader.uniform("first_face", model.first_face);
            shader.uniform("face_count", model.face_count);
            shader.uniform("part_count", model.skeleton.len() as u32);
            shader.uniform("bone_base", b.bone_base);
            gfx.draw_arrays_instanced(shader, &[], 6, model.face_count * b.count);
        }
    }

    /// A részek mátrixai a GPU-ra, ha a legutóbbi óta változott valami.
    fn prepare(&self, gfx: &Graphics) -> std::sync::MutexGuard<'_, Frame> {
        let mut frame = self.frame.lock().unwrap();
        if frame.revision == self.revision {
            return frame;
        }
        let mut bones: Vec<Mat4> = Vec::new();
        let mut batches = Vec::new();
        let mut items = Vec::new();
        let mut pose = Pose::default();
        let units = Mat4::from_scale(Vec3::splat(1.0 / UNITS_PER_BLOCK));
        for (mi, model) in self.models.iter().enumerate() {
            let parts = model.skeleton.len();
            let bone_base = bones.len() as u32;
            let mut count = 0;
            for instance in self.slots.iter().filter_map(|s| s.instance.as_ref()) {
                if instance.model.0 as usize != mi || !instance.visible {
                    continue;
                }
                instance.animator.sample(&model.clips, parts, &mut pose);
                for (p, o) in pose.parts.iter_mut().zip(&instance.overrides) {
                    *p = p.then(*o);
                }
                let start = bones.len();
                bones.resize(start + parts, Mat4::IDENTITY);
                model.skeleton.matrices(&pose, instance.transform * units, &mut bones[start..]);
                items.push(Item { batch: batches.len(), start, pos: instance.transform.w_axis.truncate() });
                count += 1;
            }
            if count > 0 {
                batches.push(Batch { model: mi, count, bone_base });
            }
        }
        frame.bones = (!bones.is_empty()).then(|| gfx.dynamic_buffer(&bones, BufferDesc::storage()));
        frame.cpu = bones;
        frame.items = items;
        frame.batches = batches;
        frame.revision = self.revision;
        frame
    }
}

/// Egy példány módosítása (`EntityRenderer::get_mut`).
pub struct EntityMut<'a> {
    instance: &'a mut Instance,
    model: &'a ModelData,
}

impl EntityMut<'_> {
    /// Modell → világ (blokkban). A modell origója a talpa közepe, az eleje +Z felé néz.
    pub fn set_transform(&mut self, transform: Mat4) {
        self.instance.transform = transform;
    }

    pub fn transform(&self) -> Mat4 {
        self.instance.transform
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.instance.visible = visible;
    }

    /// Klip indítása név szerint, a többi mellett (rétegezve). Hamis, ha nincs ilyen klip.
    pub fn play(&mut self, clip: &str, play: Play) -> bool {
        self.clip(clip).map(|c| self.instance.animator.play(c, &self.model.clips, play)).is_some()
    }

    /// Klip indítása, a többi elhalványul. Hamis, ha nincs ilyen klip.
    pub fn crossfade(&mut self, clip: &str, play: Play) -> bool {
        self.clip(clip).map(|c| self.instance.animator.crossfade(c, &self.model.clips, play)).is_some()
    }

    pub fn stop(&mut self, clip: &str, fade: f32) {
        if let Some(c) = self.clip(clip) {
            self.instance.animator.stop(c, fade);
        }
    }

    pub fn is_playing(&self, clip: &str) -> bool {
        self.clip(clip).is_some_and(|c| self.instance.animator.is_playing(c))
    }

    /// A futó klip sebessége (pl. a mozgás sebességéhez igazítva).
    pub fn set_speed(&mut self, clip: &str, speed: f32) {
        if let Some(layer) = self.clip(clip).and_then(|c| self.instance.animator.layer_mut(c)) {
            layer.speed = speed;
        }
    }

    /// Közvetlen hozzáférés a keveréshez (súlyok, idők).
    pub fn animator(&mut self) -> &mut Animator {
        &mut self.instance.animator
    }

    /// Egy rész saját módosítása az animáció fölött (pl. a fej a játékos felé fordul). Megmarad,
    /// amíg felül nem írod (`PartPose::REST`: nincs módosítás). Hamis, ha nincs ilyen rész.
    pub fn set_part(&mut self, part: &str, pose: PartPose) -> bool {
        match self.model.part_names.iter().position(|p| p == part) {
            Some(i) => {
                self.instance.overrides[i] = pose;
                true
            }
            None => false,
        }
    }

    fn clip(&self, name: &str) -> Option<usize> {
        self.model.clips.iter().position(|c| c.name == name)
    }
}

/// Az animációk léptetése frame-enként.
pub(super) fn animate_entities(dt: Option<Res<crate::engine::internal::DeltaTime>>, renderer: Option<ResMut<EntityRenderer>>) {
    if let (Some(dt), Some(mut renderer)) = (dt, renderer) {
        renderer.update(dt.as_secs_f32());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_face_layout() {
        assert_eq!(std::mem::size_of::<GpuEntityFace>(), 80);
        assert_eq!(std::mem::offset_of!(GpuEntityFace, uv0), 48);
    }
}
