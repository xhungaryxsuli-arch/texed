use ash::vk;
use bytemuck::Pod;

/// Egy vertex-attribútum formátuma.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AttribFormat {
    F32,
    F32x2,
    F32x3,
    F32x4,
    U32,
    U32x2,
    U32x3,
    U32x4,
    I32,
    I32x2,
    I32x3,
    I32x4,
    /// 4 db u8, 0..1-re normalizálva (színekhez).
    U8x4Norm,
}

impl AttribFormat {
    pub(super) fn vk(self) -> vk::Format {
        match self {
            Self::F32 => vk::Format::R32_SFLOAT,
            Self::F32x2 => vk::Format::R32G32_SFLOAT,
            Self::F32x3 => vk::Format::R32G32B32_SFLOAT,
            Self::F32x4 => vk::Format::R32G32B32A32_SFLOAT,
            Self::U32 => vk::Format::R32_UINT,
            Self::U32x2 => vk::Format::R32G32_UINT,
            Self::U32x3 => vk::Format::R32G32B32_UINT,
            Self::U32x4 => vk::Format::R32G32B32A32_UINT,
            Self::I32 => vk::Format::R32_SINT,
            Self::I32x2 => vk::Format::R32G32_SINT,
            Self::I32x3 => vk::Format::R32G32B32_SINT,
            Self::I32x4 => vk::Format::R32G32B32A32_SINT,
            Self::U8x4Norm => vk::Format::R8G8B8A8_UNORM,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct VertexAttrib {
    pub location: u32,
    pub format: AttribFormat,
    pub offset: u32,
}

/// Hányadik elemenként lép a vertex buffer olvasása.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum VertexRate {
    /// Vertexenként (alapértelmezett).
    #[default]
    Vertex,
    /// Példányonként (instancing).
    Instance,
}

impl VertexRate {
    pub(super) fn vk(self) -> vk::VertexInputRate {
        match self {
            Self::Vertex => vk::VertexInputRate::VERTEX,
            Self::Instance => vk::VertexInputRate::INSTANCE,
        }
    }
}

/// Egy vertex buffer felépítése. A pipeline kulcsának része.
///
/// Több vertex buffer esetén a shader `@location`-jei **folyamatosan** számozódnak a buffereken át,
/// a draw-nak átadott sorrendben: az első buffer attribútumai 0-tól, a másodikéi ott folytatva.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct VertexLayout {
    pub stride: u32,
    pub attribs: Vec<VertexAttrib>,
    pub rate: VertexRate,
}

/// Vertex típus. A layoutot az `impl_vertex!` makró generálja a mezőkből.
pub trait Vertex: Pod {
    fn layout() -> VertexLayout;
}

/// ```ignore
/// #[repr(C)]
/// #[derive(Clone, Copy, Pod, Zeroable)]
/// struct V { pos: Vec2, uv: Vec2 }
/// impl_vertex!(V { pos: F32x2, uv: F32x2 });   // location 0, 1, offset és stride automatikus
/// ```
#[macro_export]
macro_rules! impl_vertex {
    ($ty:ty { $($field:ident : $format:ident),+ $(,)? }) => {
        impl $crate::engine::Vertex for $ty {
            fn layout() -> $crate::engine::VertexLayout {
                let mut attribs = ::std::vec::Vec::new();
                let mut location = 0u32;
                $(
                    attribs.push($crate::engine::VertexAttrib {
                        location,
                        format: $crate::engine::AttribFormat::$format,
                        offset: ::std::mem::offset_of!($ty, $field) as u32,
                    });
                    location += 1;
                )+
                let _ = location;
                $crate::engine::VertexLayout {
                    stride: ::std::mem::size_of::<$ty>() as u32,
                    attribs,
                    rate: $crate::engine::VertexRate::Vertex,
                }
            }
        }
    };
}
