//! Az engine nyilvános felülete. A Vulkan-wrapper az `internal` alatt él,
//! ide csak az kerül, amit a játék (és az engine többi része) használ.

mod assets;
pub(crate) mod internal;

pub use assets::{AssetConfig, AssetError, Assets, AssetsPlugin, Image};

#[allow(unused_imports)]
pub use internal::{
    AttribFormat, Blend, BlendFactor, BlendOp, Buffer, BufferDesc, BufferUsage, Clear, Compare, Cull, Cursor,
    DeltaTime, DepthState, DrawDesc, Filter, Format, FrameLimiter, FrameLimiterPlugin, FrontFace, Graphics,
    GraphicsPlugin, IndexType, Mips, RenderTarget, RenderTargetDesc, Shader, ShaderSource, State, TextInput, Texture, TextureDesc,
    Topology, Vertex, VertexAttrib, VertexLayout, WindowDesc, WindowFocused, WindowResized, Wrap,
    default,
};
