//! Az engine nyilvános felülete. A Vulkan-wrapper az `internal` alatt él,
//! ide csak az kerül, amit a játék (és az engine többi része) használ.

// Az engine API szélesebb, mint amit a demó használ (pl. `Blend::additive`, `BufferDesc::storage`).
// Bináris crate-ben ezeket a fordító halott kódnak jelezné, és az editor szürkítené.
#![allow(dead_code)]

mod assets;
mod blocks;
mod chunk_renderer;
mod chunks;
mod entity;
pub(crate) mod internal;
mod shadow_renderer;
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
pub use chunks::{CHUNK_SIZE, CHUNK_VOLUME, BlockEntityPlacement, Chunk, ChunkHandle, ChunkLoaded, ChunkUnloaded, Chunks, ChunksPlugin, PrismPlacement, world_to_chunk};
#[allow(unused_imports)]
#[allow(unused_imports)]
pub use entity::*;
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
