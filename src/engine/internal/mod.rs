mod attachment;
mod device;
mod frame_limiter;
mod graphics;
mod input;
mod pipeline;
mod renderer;
mod resources;
mod shader;
mod swapchain;
mod target;
mod vertex;
mod window;

pub use frame_limiter::{DeltaTime, FrameLimiter, FrameLimiterPlugin, Time};
pub use graphics::{Graphics, GraphicsPlugin};
pub use input::{Cursor, TextInput, WindowFocused, WindowResized};
pub use pipeline::{Blend, BlendFactor, BlendOp, Compare, Cull, DepthState, FrontFace, State, Topology};
pub use graphics::Clear;
pub use renderer::{DrawDesc, DrawIndexedIndirectCommand, DrawIndirectCommand, Indirect};
pub use resources::{
    Buffer, BufferDesc, BufferUsage, Filter, Format, IndexType, Mips, Texture, TextureDesc, Wrap,
};
pub use shader::{Shader, ShaderSource};
pub use target::{RenderTarget, RenderTargetDesc};
pub use vertex::{AttribFormat, Vertex, VertexAttrib, VertexLayout, VertexRate};
pub use window::WindowDesc;

pub type Result<T, E = Box<dyn std::error::Error + Send + Sync>> = std::result::Result<T, E>;

/// `..default()` a struct-update szintaxishoz (a std-ben `Default::default()` van csak).
pub fn default<T: Default>() -> T {
    T::default()
}
