use super::Result;
use super::device::Device;
use super::shader::ShaderInner;
use super::vertex::VertexLayout;
use ash::vk;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    OneMinusSrcColor,
    DstColor,
    OneMinusDstColor,
    SrcAlpha,
    OneMinusSrcAlpha,
    DstAlpha,
    OneMinusDstAlpha,
}

impl BlendFactor {
    fn vk(self) -> vk::BlendFactor {
        match self {
            Self::Zero => vk::BlendFactor::ZERO,
            Self::One => vk::BlendFactor::ONE,
            Self::SrcColor => vk::BlendFactor::SRC_COLOR,
            Self::OneMinusSrcColor => vk::BlendFactor::ONE_MINUS_SRC_COLOR,
            Self::DstColor => vk::BlendFactor::DST_COLOR,
            Self::OneMinusDstColor => vk::BlendFactor::ONE_MINUS_DST_COLOR,
            Self::SrcAlpha => vk::BlendFactor::SRC_ALPHA,
            Self::OneMinusSrcAlpha => vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
            Self::DstAlpha => vk::BlendFactor::DST_ALPHA,
            Self::OneMinusDstAlpha => vk::BlendFactor::ONE_MINUS_DST_ALPHA,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BlendOp {
    Add,
    Subtract,
    ReverseSubtract,
    Min,
    Max,
}

impl BlendOp {
    fn vk(self) -> vk::BlendOp {
        match self {
            Self::Add => vk::BlendOp::ADD,
            Self::Subtract => vk::BlendOp::SUBTRACT,
            Self::ReverseSubtract => vk::BlendOp::REVERSE_SUBTRACT,
            Self::Min => vk::BlendOp::MIN,
            Self::Max => vk::BlendOp::MAX,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Blend {
    pub src: BlendFactor,
    pub dst: BlendFactor,
    pub op: BlendOp,
    pub src_alpha: BlendFactor,
    pub dst_alpha: BlendFactor,
    pub op_alpha: BlendOp,
}

impl Blend {
    /// Klasszikus alpha-blending: `src * a + dst * (1 - a)`.
    pub fn alpha() -> Self {
        Self {
            src: BlendFactor::SrcAlpha,
            dst: BlendFactor::OneMinusSrcAlpha,
            op: BlendOp::Add,
            src_alpha: BlendFactor::One,
            dst_alpha: BlendFactor::OneMinusSrcAlpha,
            op_alpha: BlendOp::Add,
        }
    }

    /// Additív keverés (részecskék, fények).
    pub fn additive() -> Self {
        Self {
            src: BlendFactor::SrcAlpha,
            dst: BlendFactor::One,
            op: BlendOp::Add,
            src_alpha: BlendFactor::One,
            dst_alpha: BlendFactor::One,
            op_alpha: BlendOp::Add,
        }
    }

    /// Premultiplied alpha: `src + dst * (1 - a)`.
    pub fn premultiplied() -> Self {
        Self {
            src: BlendFactor::One,
            dst: BlendFactor::OneMinusSrcAlpha,
            op: BlendOp::Add,
            src_alpha: BlendFactor::One,
            dst_alpha: BlendFactor::OneMinusSrcAlpha,
            op_alpha: BlendOp::Add,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Cull {
    #[default]
    None,
    Front,
    Back,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum FrontFace {
    #[default]
    CounterClockwise,
    Clockwise,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Topology {
    #[default]
    Triangles,
    TriangleStrip,
    Lines,
    LineStrip,
    Points,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Compare {
    Never,
    #[default]
    Less,
    Equal,
    LessOrEqual,
    Greater,
    NotEqual,
    GreaterOrEqual,
    Always,
}

impl Compare {
    fn vk(self) -> vk::CompareOp {
        match self {
            Self::Never => vk::CompareOp::NEVER,
            Self::Less => vk::CompareOp::LESS,
            Self::Equal => vk::CompareOp::EQUAL,
            Self::LessOrEqual => vk::CompareOp::LESS_OR_EQUAL,
            Self::Greater => vk::CompareOp::GREATER,
            Self::NotEqual => vk::CompareOp::NOT_EQUAL,
            Self::GreaterOrEqual => vk::CompareOp::GREATER_OR_EQUAL,
            Self::Always => vk::CompareOp::ALWAYS,
        }
    }
}

/// Mélységi teszt beállításai. A mélység 0 (közel) és 1 (távol) közötti; a törlés alapértéke 1.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DepthState {
    pub compare: Compare,
    /// Írja-e a mélységi buffert (átlátszó objektumokhoz általában `false`).
    pub write: bool,
}

impl Default for DepthState {
    fn default() -> Self {
        Self { compare: Compare::Less, write: true }
    }
}

/// A rajzolási állapot (a GL `glEnable`/`glBlendFunc`/... megfelelője). A pipeline kulcsának része,
/// ezért a váltás olcsó, az új kombináció első használata viszont pipeline-t fordít.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct State {
    pub blend: Option<Blend>,
    /// `None`: nincs mélységi teszt. `Some(DepthState::default())`: klasszikus `Less` teszt írással.
    pub depth: Option<DepthState>,
    pub cull: Cull,
    pub front_face: FrontFace,
    pub topology: Topology,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn create_pipeline(
    dev: &Device,
    shader: &ShaderInner,
    layouts: &[&VertexLayout],
    state: &State,
    color_format: vk::Format,
    depth_format: vk::Format,
    samples: vk::SampleCountFlags,
) -> Result<vk::Pipeline> {
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(shader.vert)
            .name(&shader.vs_name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(shader.frag)
            .name(&shader.fs_name),
    ];

    // Minden vertex buffer külön binding; a shader location-jei folyamatosan számozódnak a buffereken át.
    let mut binding_descs = Vec::new();
    let mut attrib_descs = Vec::new();
    let mut base_location = 0u32;
    for (binding, layout) in layouts.iter().enumerate() {
        binding_descs.push(vk::VertexInputBindingDescription {
            binding: binding as u32,
            stride: layout.stride,
            input_rate: layout.rate.vk(),
        });
        for a in &layout.attribs {
            attrib_descs.push(vk::VertexInputAttributeDescription {
                location: base_location + a.location,
                binding: binding as u32,
                format: a.format.vk(),
                offset: a.offset,
            });
        }
        base_location += layout.attribs.len() as u32;
    }
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&binding_descs)
        .vertex_attribute_descriptions(&attrib_descs);

    let topology = match state.topology {
        Topology::Triangles => vk::PrimitiveTopology::TRIANGLE_LIST,
        Topology::TriangleStrip => vk::PrimitiveTopology::TRIANGLE_STRIP,
        Topology::Lines => vk::PrimitiveTopology::LINE_LIST,
        Topology::LineStrip => vk::PrimitiveTopology::LINE_STRIP,
        Topology::Points => vk::PrimitiveTopology::POINT_LIST,
    };
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(topology);

    let viewport = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);

    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(match state.cull {
            Cull::None => vk::CullModeFlags::NONE,
            Cull::Front => vk::CullModeFlags::FRONT,
            Cull::Back => vk::CullModeFlags::BACK,
        })
        .front_face(match state.front_face {
            FrontFace::CounterClockwise => vk::FrontFace::COUNTER_CLOCKWISE,
            FrontFace::Clockwise => vk::FrontFace::CLOCKWISE,
        })
        .line_width(1.0);

    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(samples);

    let mut attachment = vk::PipelineColorBlendAttachmentState::default().color_write_mask(
        vk::ColorComponentFlags::R
            | vk::ColorComponentFlags::G
            | vk::ColorComponentFlags::B
            | vk::ColorComponentFlags::A,
    );
    if let Some(b) = state.blend {
        attachment = attachment
            .blend_enable(true)
            .src_color_blend_factor(b.src.vk())
            .dst_color_blend_factor(b.dst.vk())
            .color_blend_op(b.op.vk())
            .src_alpha_blend_factor(b.src_alpha.vk())
            .dst_alpha_blend_factor(b.dst_alpha.vk())
            .alpha_blend_op(b.op_alpha.vk());
    }
    let attachments = [attachment];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);

    let depth_stencil = match state.depth {
        Some(d) => vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(d.write)
            .depth_compare_op(d.compare.vk()),
        None => vk::PipelineDepthStencilStateCreateInfo::default(),
    };

    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

    let color_formats = [color_format];
    let mut rendering =
        vk::PipelineRenderingCreateInfo::default()
            .color_attachment_formats(&color_formats)
            .depth_attachment_format(depth_format);

    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .depth_stencil_state(&depth_stencil)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(shader.pipeline_layout)
        .push_next(&mut rendering);

    let pipelines = unsafe {
        dev.device
            .create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
            .map_err(|(_, e)| e)?
    };
    Ok(pipelines[0])
}
