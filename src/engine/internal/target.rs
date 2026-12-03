use super::Result;
use super::attachment::Attachment;
use super::device::Device;
use super::resources::{Filter, Format, Mips, Texture, TextureDesc, Wrap};
use bevy_math::UVec2;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Render target beállításai.
#[derive(Clone, Copy, Debug)]
pub struct RenderTargetDesc {
    pub size: UVec2,
    pub format: Format,
    /// Saját mélységi buffer. `false`: a target mélységi teszt nélkül rajzol.
    pub depth: bool,
    /// A mélységi buffer mintavételezhető is (`RenderTarget::depth()`), pl. utófeldolgozáshoz.
    /// Csak `depth: true`-val van értelme.
    pub sample_depth: bool,
    pub filter: Filter,
    pub wrap: Wrap,
}

impl Default for RenderTargetDesc {
    fn default() -> Self {
        Self {
            size: UVec2::ONE,
            format: Format::default(),
            depth: true,
            sample_depth: false,
            filter: Filter::Linear,
            wrap: Wrap::Clamp,
        }
    }
}

pub(super) struct RenderTargetInner {
    pub color: Texture,
    pub depth: Option<Attachment>,
    /// Mintavételezhető mélység (`RenderTargetDesc::sample_depth`); ilyenkor `depth` üres.
    pub depth_tex: Option<Texture>,
    /// Volt-e már használatban a mélységi kép (az első használat UNDEFINED layoutból indul).
    pub depth_used: AtomicBool,
}

/// Textúrába rajzolás célpontja (a GL framebuffer objektum megfelelője). Olcsón klónozható.
/// A színe `color()`-ral textúraként használható, a `Graphics::render_to` rajzol bele.
#[derive(Clone)]
pub struct RenderTarget(pub(super) Arc<RenderTargetInner>);

impl RenderTarget {
    pub(super) fn create(dev: &Arc<Device>, desc: RenderTargetDesc) -> Result<Self> {
        let size = UVec2::new(desc.size.x.max(1), desc.size.y.max(1));
        let color = Texture::create_target(
            dev,
            TextureDesc {
                size,
                format: desc.format,
                data: None,
                mips: Mips::None,
                filter: desc.filter,
                wrap: desc.wrap,
            },
        )?;
        let depth_tex = if desc.depth && desc.sample_depth { Some(Texture::create_depth(dev, size)?) } else { None };
        let depth = if desc.depth && depth_tex.is_none() {
            let extent = ash::vk::Extent2D { width: size.x, height: size.y };
            Some(Attachment::depth(dev, extent, ash::vk::SampleCountFlags::TYPE_1)?)
        } else {
            None
        };
        Ok(Self(Arc::new(RenderTargetInner { color, depth, depth_tex, depth_used: AtomicBool::new(false) })))
    }

    /// A target színe textúraként (`shader.texture("albedo", target.color())`).
    pub fn color(&self) -> &Texture {
        &self.0.color
    }

    /// A mélység textúraként (`sample_depth` esetén); a rajzolás után olvasható.
    pub fn depth(&self) -> Option<&Texture> {
        self.0.depth_tex.as_ref()
    }

    pub fn size(&self) -> UVec2 {
        self.0.color.size()
    }
}
