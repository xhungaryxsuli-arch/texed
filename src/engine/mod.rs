//! Az engine nyilvános felülete. A Vulkan-wrapper az `internal` alatt él,
//! ide csak az kerül, amit a játék (és az engine többi része) használ.

// Az engine API szélesebb, mint amit a demó használ (pl. `Blend::additive`, `BufferDesc::storage`).
// Bináris crate-ben ezeket a fordító halott kódnak jelezné, és az editor szürkítené.
#![allow(dead_code)]

mod assets;
mod blocks;
mod chunk_renderer;
mod chunk_stream;
mod chunks;
mod effects;
mod entity;
mod noise;
mod particles;
mod physics;
pub(crate) mod internal;
mod shadow_renderer;
mod sky;
mod water;
pub mod wgsl;

#[allow(unused_imports)]
pub use assets::{AssetError, Assets, Image};
#[allow(unused_imports)]
pub use blocks::{BlockDef, BlockFile, BlockId, BlockKind, BlockTable, Pom, Side, TileDef, TileId, TileMaterial, TileRect};
#[allow(unused_imports)]
pub use chunk_renderer::{
    BlockTextures, CORNERS, ChunkMeshLoaded, ChunkMeshUnloaded, ChunkRenderer, ChunkRendererDesc, ChunkView, Face, GpuTile,
    Lighting, PrismDef, PrismFace, PrismFaceDef, PrismId, build_faces, build_prism_faces, face_map, facing_rotation, placed_size,
};
#[allow(unused_imports)]
pub use chunk_stream::{ChunkStreamPlugin, ChunkStreamer};
#[allow(unused_imports)]
pub use chunks::{CHUNK_SIZE, CHUNK_VOLUME, BlockEntityPlacement, Chunk, ChunkHandle, ChunkLoaded, ChunkUnloaded, Chunks, ChunksPlugin, PrismPlacement, world_to_chunk};
#[allow(unused_imports)]
#[allow(unused_imports)]
pub use entity::*;
#[allow(unused_imports)]
pub use effects::{Effect, EffectInput, EffectRenderer, EffectView, WaterEffect, draw_fullscreen};
#[allow(unused_imports)]
pub use physics::{Aabb, BlockPhysics, Body, BodyEvents, BodyParams, CameraPose, CellKind, OrbitCamera, PhysicsConfig, PhysicsPlugin, PhysicsSet, PhysicsStep, PhysicsTime, PhysicsWorld, RayHit};
#[allow(unused_imports)]
pub use noise::{Noise, hash2, hash3, unit};
#[allow(unused_imports)]
pub use particles::{ParticleDesc, ParticleFacing, ParticlePlugin, ParticleRenderer, ParticleRendererDesc, ParticleShape, ParticleView};
#[allow(unused_imports)]
pub use water::{WaterMaterial, WaterQuad, WaterSurfaceDesc, WaterSurfaceRenderer};
#[allow(unused_imports)]
pub use sky::{Sky, SkyRenderer};
#[allow(unused_imports)]
pub use shadow_renderer::{CASCADES, Cascade, ShadowDesc, ShadowMap, ShadowPass, ShadowRenderer, ShadowRevision};

#[allow(unused_imports)]
pub use internal::{
    AttribFormat, Blend, BlendFactor, BlendOp, Buffer, BufferDesc, BufferUsage, Clear, Compare, Cull, Cursor,
    DeltaTime, DepthState, DrawDesc, DrawIndexedIndirectCommand, DrawIndirectCommand, Indirect, Filter, Format, FrameLimiter, FrameLimiterPlugin, FrontFace, Graphics,
    GraphicsPlugin, IndexType, Mips, RenderTarget, RenderTargetDesc, Shader, ShaderSource, State, TextInput, Texture, TextureDesc,
    Time, Topology, Vertex, VertexAttrib, VertexLayout, VertexRate, WindowDesc, WindowFocused, WindowResized, Wrap,
    default,
};
