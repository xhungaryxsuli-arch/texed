//! Entitások: kockákból és lapokból álló, animált modellek (állatok, szörnyek, tárgyak).
//!
//! ```ignore
//! fn setup(mut commands: Commands, gfx: Res<Graphics>, assets: Res<Assets>) {
//!     let library = assets.load_entities().unwrap();          // entities/*.ent + az atlasz
//!     let mut entities = EntityRenderer::new(&gfx, &assets, &library, default());
//!     let pig = entities.model("malac").unwrap();
//!     let handle = entities.spawn(pig, Mat4::from_translation(pos));
//!     commands.spawn((handle, Pig::default()));               // a komponens levétele törli
//!     commands.insert_resource(entities);
//! }
//!
//! fn think(mut entities: ResMut<EntityRenderer>, pigs: Query<(&EntityRenderHandle, &Pig)>) {
//!     for (handle, pig) in &pigs {
//!         let Some(mut e) = entities.get_mut(handle) else { continue };
//!         e.set_transform(pig.transform());
//!         e.crossfade(if pig.moving { "seta" } else { "all" }, Play::default());
//!         e.set_part("fej", PartPose { rotation: look, ..PartPose::REST });
//!     }
//! }
//!
//! fn draw(gfx: Res<Graphics>, entities: Res<EntityRenderer>) {
//!     entities.draw(&gfx, &EntityView { view_proj, camera, lighting, shadow });
//! }
//! ```
//!
//! **Rétegek:** `model.rs` a fájlformátum (a texed is ezt írja), `geometry.rs` az oldalak
//! kiszámítása, `animation.rs` a klipek és a kulcsok, `animator.rs` a lejátszás és keverés,
//! `pose.rs` a részek mátrixai, `renderer.rs` a GPU. A szerkesztő előnézete ugyanezt a kódot
//! futtatja, így a játékban ugyanaz látszik.
//!
//! **Animáció:** egy példányon egyszerre több klip futhat (`play`: rétegezve, `crossfade`: a többi
//! elhalványul, `Play::once`: egyszeri, a végén magától eltűnik); a keverés részenként történik
//! (lásd `animator`). A klipek fölé a játék részenkénti módosítást írhat (`set_part`). Egy új
//! „vezérlő” (állapotgép, IK, fizika) ugyanezt a két felületet használhatja.

mod animation;
mod animator;
mod geometry;
mod library;
mod model;
mod placed;
mod pose;
mod renderer;

pub use animation::{Channel, Clip, Ease, Key, Track, sample_keys};
pub use animator::{Animator, BoundClip, BoundTrack, Layer, Play, sample_clip};
pub use geometry::{FaceGeom, FaceUv, face_quad, face_uv, faces};
pub use library::{EntityLibrary, DIR as ENTITY_DIR, EXTENSION as ENTITY_EXTENSION, TILES as ENTITY_TILES};
pub use model::{Cube, EntityModel, FaceTex, ModelKind, Part, UNITS_PER_BLOCK};
pub use placed::ChunkModels;
pub use pose::{PartPose, Pose, Skeleton, euler};
pub use renderer::{EntityMut, EntityRenderHandle, EntityRenderer, EntityRendererDesc, EntityView, GpuEntityFace, ModelId, StaticGroupId};

use bevy_app::{App, Plugin, PostUpdate, PreUpdate};

/// Az animációk léptetése frame-enként (a `DeltaTime`-mal, `FrameLimiterPlugin`). Az
/// `EntityRenderer` resource-ot a játék teszi be, amikor betöltötte az entitásokat.
pub struct EntityPlugin;

impl Plugin for EntityPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<crate::engine::chunks::ChunkLoaded>()
            .add_message::<crate::engine::chunks::ChunkUnloaded>()
            .init_resource::<ChunkModels>()
            .add_systems(PreUpdate, renderer::animate_entities)
            .add_systems(PostUpdate, placed::sync_chunk_models);
    }
}
