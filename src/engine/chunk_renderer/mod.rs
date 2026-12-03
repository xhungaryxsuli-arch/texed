//! Chunkok rajzolása. Minden látható blokk-oldal egy `Face`: egy instancolt quad (8 bájt), a
//! shader bontja ki 6 vertexszé. A face csak a pozícióját, az oldalát és a csempéjét viszi; a
//! csempe adatait (hely az atlaszban, anyag) a shader a `tiles` storage bufferből olvassa.
//!
//! ```ignore
//! fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>) {
//!     let table = assets.load_blocks::<Blocks>("blocks.txt").unwrap();
//!     let textures = BlockTextures::new(&gfx, &table);          // atlaszok + csempék a GPU-n
//!     commands.insert_resource(ChunkRenderer::new(&gfx, &assets, &table, &textures, default()));
//! }
//!
//! fn draw(gfx: Res<Graphics>, renderer: Res<ChunkRenderer>) {
//!     renderer.draw(&gfx, &ChunkView { view_proj, camera, lighting, shadow: None });
//! }
//! ```
//!
//! Újraépítés: a `ChunksPlugin` magától újraépíti a betöltött chunkot és a szomszédait (a határon
//! lévő oldalak és az AO miatt), kitöltéskor eldobja a mesh-t. Szerkesztés után: `set_dirty(handle)`,
//! vagy egy blokk átírása után `set_dirty_around(&chunks, világpozíció)` (a szomszéd chunkokat is,
//! ha a blokk a határon van).
//!
//! **Voxel Ambient Occlusion** (`ChunkRendererDesc::ambient_occlusion`): a quad minden sarka
//! annyira sötétebb, ahány tömör blokk veszi körül (0–3 szint), a shader a sarkok között átmenetet
//! számol. Költsége a meshelésnél van (sarkonként 3 blokk lekérdezése), a rajzolás ugyanannyi.
//! A piszkos chunkok a `PostUpdate`-ben, párhuzamosan épülnek újra.
//!
//! **Anyagok** (`blocks.txt`: `normal`, `pom N`, `emissive`): a normal map a fényt, a parallax
//! occlusion mapping (POM) a csempe mélységét adja. A POM lépcsős (legfeljebb 5 szint), és a
//! sugár texelről texelre halad: a gödrök falai valódi, éles falak a perem színével, és a csempe
//! saját domborzata árnyékot vet a napfényben. Csak ott fut, ahol a csempének van mélysége; a
//! távolság szerint kikapcsol (`pom_distance`, `normal_distance`), a határ előtt elhalványul.
//! Minden árnyalás (fény, AO, árnyék) texelenként állandó, így a kép pixeles marad.
//!
//! **Árnyék** (`ChunkView::shadow`): a `ShadowRenderer` térképe; a chunkok a `draw_shadow`-val
//! rajzolnak bele, a `revision` jelzi, ha változtak.

mod mesh;
mod textures;

pub use mesh::{CORNERS, Face, build_faces};
pub use textures::{BlockTextures, GpuTile};

use super::assets::Assets;
use super::blocks::{BlockId, BlockTable, TileId};
use super::chunks::{CHUNK_SIZE, Chunk, ChunkHandle, ChunkLoaded, ChunkUnloaded, Chunks};
use super::internal::{Buffer, BufferDesc, Filter, Format, Graphics, Mips, Shader, ShaderSource, Texture, TextureDesc};
use super::shadow_renderer::{CASCADES, ShadowMap, ShadowPass};
use bevy_ecs::prelude::*;
use bevy_math::{IVec3, Mat4, Vec3, Vec4};
use std::collections::{HashMap, HashSet};

/// Az árnyék-kaszkádok textúrái a shaderben.
const SHADOW_MAPS: [&str; CASCADES] = ["shadow_map0", "shadow_map1", "shadow_map2"];

#[derive(Clone, Debug)]
pub struct ChunkRendererDesc {
    /// Saját shader. `None`: `assets/engine/shaders/chunk.wgsl`.
    pub shader: Option<ShaderSource>,
    /// Voxel Ambient Occlusion: sötétebb sarkok és illesztések. Alapból ki.
    pub ambient_occlusion: bool,
    /// Eddig a távolságig (blokk) fut a POM; az utolsó 20%-ban elhalványul.
    pub pom_distance: f32,
    /// Eddig a távolságig (blokk) olvassa a normal mapet; azon túl a face saját normálja.
    pub normal_distance: f32,
}

impl Default for ChunkRendererDesc {
    fn default() -> Self {
        Self { shader: None, ambient_occlusion: false, pom_distance: 24.0, normal_distance: 64.0 }
    }
}

/// Fények. A játék számolja ki (napszak, időjárás), az engine csak alkalmazza.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// A nap felé mutató egységvektor.
    pub sun_dir: Vec3,
    /// A napfény színe és ereje (lineáris RGB).
    pub sun_color: Vec3,
    /// Mindenhol jelenlévő szórt fény (lineáris RGB).
    pub ambient: Vec3,
}

/// Egy rajzolás nézete: kamera, fények, árnyék.
#[derive(Clone, Copy)]
pub struct ChunkView<'a> {
    pub view_proj: Mat4,
    /// A kamera világpozíciója (POM, távolsági kapcsolók).
    pub camera: Vec3,
    pub lighting: Lighting,
    /// A napfény árnyéktérképe (`ShadowRenderer::map`); `None`: nincs árnyék.
    pub shadow: Option<&'a ShadowMap>,
}

/// A chunk mesh-e (újra)épült.
#[derive(Message, Clone, Copy, Debug)]
pub struct ChunkMeshLoaded {
    pub handle: ChunkHandle,
}

/// A chunk mesh-e eldobódott.
#[derive(Message, Clone, Copy, Debug)]
pub struct ChunkMeshUnloaded {
    pub handle: ChunkHandle,
}

struct Mesh {
    /// `None`: nincs látható oldal (pl. csupa levegő).
    faces: Option<Buffer>,
    count: u32,
    origin: IVec3,
}

#[derive(Resource)]
pub struct ChunkRenderer {
    shader: Shader,
    shadow_shader: Shader,
    /// 1x1-es „nincs árnyék” térkép, hogy a shader kötése mindig érvényes legyen.
    no_shadow: Texture,
    /// Minden mesh-változással nő (az árnyéktérkép ebből tudja, hogy újra kell rajzolni).
    revision: u64,
    textures: BlockTextures,
    /// `BlockId` szerint: a 6 oldal csempéje (a `BlockTable`-ből másolva).
    block_tiles: Vec<[TileId; 6]>,
    ambient_occlusion: bool,
    meshes: HashMap<ChunkHandle, Mesh>,
    dirty: HashSet<ChunkHandle>,
    events: Vec<(ChunkHandle, bool)>,
}

impl ChunkRenderer {
    /// A `gfx` és az `assets` csak itt kell (shader betöltése, textúrák bekötése), nem tárolja őket.
    pub fn new(
        gfx: &Graphics,
        assets: &Assets,
        table: &BlockTable,
        textures: &BlockTextures,
        desc: ChunkRendererDesc,
    ) -> Self {
        let source = desc.shader.unwrap_or_else(|| {
            ShaderSource::file(assets.path("engine/shaders/chunk.wgsl").expect("engine shader útvonal"))
        });
        let shader = gfx.shader(source);
        shader.texture("atlas", &textures.atlas);
        shader.texture("material", &textures.material);
        shader.buffer("tiles", &textures.tiles);
        shader.uniform("pom_distance", desc.pom_distance);
        shader.uniform("normal_distance", desc.normal_distance);
        let far = 1.0f32.to_ne_bytes();
        let no_shadow = gfx.texture(TextureDesc {
            format: Format::R32Float,
            data: Some(&far),
            mips: Mips::None,
            filter: Filter::Nearest,
            ..Default::default()
        });
        for name in SHADOW_MAPS {
            shader.texture(name, &no_shadow);
        }
        let shadow_shader = gfx.shader(ShaderSource::file(
            assets.path("engine/shaders/chunk_shadow.wgsl").expect("engine shader útvonal"),
        ));

        let block_tiles = (0..table.block_count())
            .map(|i| table.block(BlockId(i as u16)).unwrap_or([TileId(0); 6]))
            .collect();

        Self {
            shader,
            shadow_shader,
            no_shadow,
            revision: 0,
            textures: textures.clone(),
            block_tiles,
            ambient_occlusion: desc.ambient_occlusion,
            meshes: HashMap::new(),
            dirty: HashSet::new(),
            events: Vec::new(),
        }
    }

    /// A chunk a `PostUpdate`-ben újraépül (pl. szerkesztés után).
    pub fn set_dirty(&mut self, handle: ChunkHandle) {
        self.dirty.insert(handle);
    }

    /// Egy blokk átírása után: a blokk chunkja, és ha a blokk a chunk szélén van, az összes
    /// szomszéd chunk, amelyiket érinti (az oldalak és az AO miatt, átlósan is).
    pub fn set_dirty_around(&mut self, chunks: &Chunks, world: IVec3) {
        let (pos, local) = super::chunks::world_to_chunk(world);
        let last = CHUNK_SIZE - 1;
        let range = |v: u32| (if v == 0 { -1 } else { 0 })..=(if v == last { 1 } else { 0 });
        for dy in range(local.y) {
            for dz in range(local.z) {
                for dx in range(local.x) {
                    if let Some(h) = chunks.at(pos + IVec3::new(dx, dy, dz)) {
                        self.set_dirty(h);
                    }
                }
            }
        }
    }

    /// Eldobja a chunk mesh-ét. Kitöltéskor magától megtörténik.
    pub fn remove(&mut self, handle: ChunkHandle) {
        self.dirty.remove(&handle);
        if self.meshes.remove(&handle).is_some() {
            self.events.push((handle, false));
            self.revision += 1;
        }
    }

    /// Minden mesh-változással nő (pl. `ShadowRenderer::render`-nek).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn textures(&self) -> &BlockTextures {
        &self.textures
    }

    /// A shader, pl. saját uniformok beállításához.
    pub fn shader(&self) -> &Shader {
        &self.shader
    }

    /// Hány chunknak van mesh-e, és összesen hány face-e.
    pub fn stats(&self) -> (usize, u64) {
        (self.meshes.len(), self.meshes.values().map(|m| m.count as u64).sum())
    }

    /// Az összes chunk kirajzolása chunkonként egy draw hívással. A mélységi tesztet és a
    /// cullingot a hívó állítja (`gfx.state`).
    pub fn draw(&self, gfx: &Graphics, view: &ChunkView) {
        let light = view.lighting;
        self.shader.uniform("view_proj", view.view_proj);
        self.shader.uniform("camera", view.camera);
        self.shader.uniform("sun_dir", light.sun_dir.normalize_or_zero());
        self.shader.uniform("sun_color", light.sun_color);
        self.shader.uniform("ambient", light.ambient);
        match view.shadow {
            Some(map) => {
                for (i, c) in map.cascades.iter().enumerate() {
                    self.shader.texture(SHADOW_MAPS[i], &c.texture);
                }
                self.shader.uniform("shadow_view_proj", map.cascades.each_ref().map(|c| c.view_proj));
                self.shader.uniform("shadow_params", map.cascades.each_ref().map(|c| Vec4::new(c.bias, c.normal_offset, 0.0, 0.0)));
                self.shader.uniform("shadows", 1u32);
            }
            None => {
                for name in SHADOW_MAPS {
                    self.shader.texture(name, &self.no_shadow);
                }
                self.shader.uniform("shadows", 0u32);
            }
        }
        for mesh in self.meshes.values() {
            let Some(faces) = &mesh.faces else { continue };
            self.shader.uniform("chunk_origin", mesh.origin.as_vec3());
            gfx.draw_arrays_instanced(&self.shader, &[faces], 6, mesh.count);
        }
    }

    /// A chunkok rajzolása az árnyéktérképbe (`ShadowRenderer::render` closure-jéből). A terület
    /// melletti chunkokat kihagyja.
    pub fn draw_shadow(&self, gfx: &Graphics, pass: &ShadowPass) {
        let half = CHUNK_SIZE as f32 * 0.5;
        self.shadow_shader.uniform("view_proj", pass.view_proj);
        for mesh in self.meshes.values() {
            let Some(faces) = &mesh.faces else { continue };
            let origin = mesh.origin.as_vec3();
            if !pass.sees(origin + half, half * 3f32.sqrt()) {
                continue;
            }
            self.shadow_shader.uniform("chunk_origin", origin);
            gfx.draw_arrays_instanced(&self.shadow_shader, &[faces], 6, mesh.count);
        }
    }

    /// A piszkos chunkok újraépítése: a face-ek párhuzamosan, a feltöltés utána egyben.
    fn rebuild(&mut self, gfx: &Graphics, chunks: &Chunks) {
        if self.dirty.is_empty() {
            return;
        }
        let dirty: Vec<(ChunkHandle, &Chunk)> =
            self.dirty.drain().filter_map(|h| chunks.get(h).map(|c| (h, c))).collect();

        let mut built: Vec<Vec<Face>> = vec![Vec::new(); dirty.len()];
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let per_thread = dirty.len().div_ceil(threads).max(1);
        let block_tiles = &self.block_tiles;
        let ao = self.ambient_occlusion;
        std::thread::scope(|scope| {
            for (jobs, out) in dirty.chunks(per_thread).zip(built.chunks_mut(per_thread)) {
                scope.spawn(move || {
                    for ((_, chunk), faces) in jobs.iter().zip(out) {
                        *faces = build_faces(chunks, chunk, block_tiles, ao);
                    }
                });
            }
        });

        for ((handle, chunk), faces) in dirty.into_iter().zip(built) {
            let buffer = (!faces.is_empty()).then(|| gfx.buffer(&faces, BufferDesc::instance::<Face>()));
            self.meshes.insert(handle, Mesh { faces: buffer, count: faces.len() as u32, origin: chunk.origin() });
            self.events.push((handle, true));
        }
        self.revision += 1;
    }
}

/// A `ChunksPlugin` rendszere: chunk-üzenetek → piszkos jelölés, újraépítés, mesh-üzenetek.
pub(super) fn sync_chunk_renderer(
    gfx: Res<Graphics>,
    chunks: Res<Chunks>,
    renderer: Option<ResMut<ChunkRenderer>>,
    mut loaded: MessageReader<ChunkLoaded>,
    mut unloaded: MessageReader<ChunkUnloaded>,
    mut mesh_loaded: MessageWriter<ChunkMeshLoaded>,
    mut mesh_unloaded: MessageWriter<ChunkMeshUnloaded>,
) {
    let Some(mut renderer) = renderer else {
        loaded.clear();
        unloaded.clear();
        return;
    };
    // Az átlós szomszédok is, mert az AO a sarkokon át is néz.
    let touch_neighbors = |renderer: &mut ChunkRenderer, pos: IVec3| {
        for i in 0..27 {
            let d = IVec3::new(i % 3, i / 3 % 3, i / 9) - 1;
            if d != IVec3::ZERO
                && let Some(h) = chunks.at(pos + d)
                && chunks.is_loaded(h)
            {
                renderer.set_dirty(h);
            }
        }
    };
    for e in unloaded.read() {
        renderer.remove(e.handle);
        touch_neighbors(&mut renderer, e.pos);
    }
    for e in loaded.read() {
        renderer.set_dirty(e.handle);
        touch_neighbors(&mut renderer, e.pos);
    }

    renderer.rebuild(&gfx, &chunks);
    for (handle, built) in renderer.events.drain(..) {
        if built {
            mesh_loaded.write(ChunkMeshLoaded { handle });
        } else {
            mesh_unloaded.write(ChunkMeshUnloaded { handle });
        }
    }
}

