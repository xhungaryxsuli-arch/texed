use super::Result;
use super::device::{Dead, Device};
use super::resources::{Buffer, Texture};
use crate::engine::wgsl::analyze::{Analysis, Binding, BindingKind, Diagnostic, Diagnostics, Require, Severity, analyze};
use ash::vk;
use bytemuck::Pod;
use naga::ShaderStage;
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;

/// WGSL forrás.
#[derive(Clone, Debug)]
pub enum ShaderSource {
    /// A binárisba fordított forrás (`include_wgsl!`). `include` nem használható benne.
    Embedded { name: &'static str, wgsl: &'static str },
    /// Futásidőben olvasott fájl, az `include "x.wgsl";` a fájl mappájához képest oldódik fel.
    File(PathBuf),
}

impl ShaderSource {
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::File(path.into())
    }

    /// Beolvassa és elemzi (include, struct a structban, reflexió).
    fn analyze(&self) -> std::result::Result<Analysis, Diagnostics> {
        match self {
            Self::Embedded { name, wgsl } => analyze(
                name,
                wgsl,
                &mut |_| {
                    Err(std::io::Error::other("beágyazott forrásban nincs include, használd a ShaderSource::file-t"))
                },
                Require::Graphics,
            ),
            Self::File(path) => {
                let name = path.display().to_string();
                let text = std::fs::read_to_string(path).map_err(|e| {
                    Diagnostics(vec![Diagnostic {
                        file: name.clone(),
                        line: 1,
                        column: None,
                        severity: Severity::Error,
                        message: format!("nem olvasható: {e}"),
                        rendered: None,
                    }])
                })?;
                analyze(&name, &text, &mut |p| std::fs::read_to_string(p), Require::Graphics)
            }
        }
    }
}

/// Beágyazott WGSL (nincs include). Include-hoz: `ShaderSource::file("...")`.
#[macro_export]
macro_rules! include_wgsl {
    ($path:literal) => {
        $crate::engine::ShaderSource::Embedded { name: $path, wgsl: include_str!($path) }
    };
}

struct Member {
    block: usize,
    offset: u32,
    size: u32,
}

/// Egy descriptor set (WGSL `@group`) elrendezése.
pub(super) struct GroupLayout {
    pub group: u32,
    pub layout: vk::DescriptorSetLayout,
}

/// Egy lefordított változat. Újratöltéskor a `Shader` egy újat kap, a régi a GPU-munka végén szabadul.
pub(super) struct ShaderInner {
    pub id: u64,
    dev: Arc<Device>,
    pub vert: vk::ShaderModule,
    pub frag: vk::ShaderModule,
    pub vs_name: CString,
    pub fs_name: CString,
    pub groups: Vec<GroupLayout>,
    /// Az összes set layout (a lyukakat kitöltő üres layouttal), a törléshez.
    all_set_layouts: Vec<vk::DescriptorSetLayout>,
    pub pipeline_layout: vk::PipelineLayout,
    pub bindings: Vec<Binding>,
    members: HashMap<String, Member>,
    block_sizes: Vec<u32>,
}

/// A shader állapota. Név szerint tárolja az értékeket, hogy egy újratöltés után is érvényesek legyenek.
pub(super) struct ShaderState {
    pub inner: Arc<ShaderInner>,
    /// Uniform blokkonként a CPU-oldali másolat az aktuális változat elrendezésében.
    pub blocks: Vec<Vec<u8>>,
    /// Utoljára beállított uniform értékek név szerint.
    values: HashMap<String, Vec<u8>>,
    /// Textúra-változó neve → textúra.
    pub textures: HashMap<String, Texture>,
    /// Buffer-változó (storage vagy uniform) neve → buffer.
    pub buffers: HashMap<String, Buffer>,
    /// Hányszor töltődött újra (0: még az eredeti).
    generation: u32,
}

pub(super) struct ShaderShared {
    dev: Arc<Device>,
    source: ShaderSource,
    pub state: Mutex<ShaderState>,
    /// A forrásfájlok (a gyökér és az include-ok) és az utolsó ismert módosítási idejük.
    watch: Mutex<Vec<(PathBuf, Option<SystemTime>)>>,
}

/// Lefordított shader program a saját uniform-, textúra- és buffer-értékeivel. Olcsón klónozható,
/// a klónok **közös** állapotot látnak (mint a GL-ben egy program). Fájlból betöltött shader
/// újratölthető (`Graphics::reload_shaders`, debug buildben magától).
#[derive(Clone)]
pub struct Shader(pub(super) Arc<ShaderShared>);

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl ShaderInner {
    fn compile(dev: &Arc<Device>, source: &ShaderSource) -> Result<(Self, Vec<PathBuf>)> {
        let analysis = source.analyze()?;
        let (Some(vs), Some(fs)) = (analysis.vertex_entry.clone(), analysis.fragment_entry.clone()) else {
            return Err("nincs @vertex vagy @fragment entry point".into());
        };

        let compile = |stage: ShaderStage, entry: &str| -> Result<vk::ShaderModule> {
            let words = analysis.spirv(stage, entry)?;
            Ok(unsafe {
                dev.device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)?
            })
        };
        let vert = compile(ShaderStage::Vertex, &vs)?;
        let frag = compile(ShaderStage::Fragment, &fs)?;

        // --- Descriptor set layoutok (group-onként egy) -----------------------------
        let max_group = analysis.bindings.iter().map(|b| b.group).max();
        let mut groups = Vec::new();
        let mut all_set_layouts = Vec::new();
        let mut layouts_by_index = Vec::new();
        let stages = vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;

        if let Some(max_group) = max_group {
            let mut empty = None;
            for g in 0..=max_group {
                let bindings: Vec<_> = analysis
                    .bindings
                    .iter()
                    .filter(|b| b.group == g)
                    .map(|b| {
                        vk::DescriptorSetLayoutBinding::default()
                            .binding(b.binding)
                            .descriptor_count(1)
                            .stage_flags(stages)
                            .descriptor_type(match b.kind {
                                BindingKind::Uniform { .. } => vk::DescriptorType::UNIFORM_BUFFER,
                                BindingKind::Storage { .. } => vk::DescriptorType::STORAGE_BUFFER,
                                BindingKind::Texture => vk::DescriptorType::SAMPLED_IMAGE,
                                BindingKind::Sampler => vk::DescriptorType::SAMPLER,
                            })
                    })
                    .collect();
                if bindings.is_empty() {
                    // Lyuk a group-sorban: a pipeline layoutnak ide is kell (üres) layout.
                    let layout = *empty.get_or_insert_with(|| {
                        let l = unsafe {
                            dev.device
                                .create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default(), None)
                                .expect("üres descriptor set layout")
                        };
                        all_set_layouts.push(l);
                        l
                    });
                    layouts_by_index.push(layout);
                } else {
                    let layout = unsafe {
                        dev.device.create_descriptor_set_layout(
                            &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                            None,
                        )?
                    };
                    all_set_layouts.push(layout);
                    layouts_by_index.push(layout);
                    groups.push(GroupLayout { group: g, layout });
                }
            }
        }
        let pipeline_layout = unsafe {
            dev.device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&layouts_by_index),
                None,
            )?
        };

        let mut members = HashMap::new();
        for b in &analysis.bindings {
            if let BindingKind::Uniform { block } = b.kind {
                for m in &analysis.uniform_blocks[block].members {
                    members.insert(m.name.clone(), Member { block, offset: m.offset, size: m.size });
                }
            }
        }

        Ok((
            Self {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                dev: dev.clone(),
                vert,
                frag,
                vs_name: CString::new(vs)?,
                fs_name: CString::new(fs)?,
                groups,
                all_set_layouts,
                pipeline_layout,
                bindings: analysis.bindings.clone(),
                members,
                block_sizes: analysis.uniform_blocks.iter().map(|b| b.size).collect(),
            },
            analysis.files.clone(),
        ))
    }

    fn zero_blocks(&self) -> Vec<Vec<u8>> {
        self.block_sizes.iter().map(|&n| vec![0u8; n as usize]).collect()
    }

    pub(super) fn uniform_block_size(&self, block: usize) -> u32 {
        self.block_sizes[block]
    }
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Shader {
    pub(super) fn create(dev: &Arc<Device>, source: ShaderSource) -> Result<Self> {
        let (inner, deps) = ShaderInner::compile(dev, &source)?;
        let blocks = inner.zero_blocks();
        let watch = match &source {
            ShaderSource::File(_) => deps
                .into_iter()
                .map(|p| {
                    let t = mtime(&p);
                    (p, t)
                })
                .collect(),
            ShaderSource::Embedded { .. } => Vec::new(),
        };
        Ok(Self(Arc::new(ShaderShared {
            dev: dev.clone(),
            source,
            state: Mutex::new(ShaderState {
                inner: Arc::new(inner),
                blocks,
                values: HashMap::new(),
                textures: HashMap::new(),
                buffers: HashMap::new(),
                generation: 0,
            }),
            watch: Mutex::new(watch),
        })))
    }

    /// Újrafordítja a shadert, ha a forrása (vagy egy include-ja) megváltozott.
    /// `None`: nincs változás. `Some(Err)`: a fordítás elbukott, az előző változat marad érvényben.
    pub(super) fn reload_if_changed(&self) -> Option<Result<()>> {
        self.0.reload_if_changed()
    }

    pub(super) fn downgrade(&self) -> Weak<ShaderShared> {
        Arc::downgrade(&self.0)
    }

    /// Uniform beállítása név szerint (a WGSL uniform struct mezőjének, vagy a nem-struct uniform nevének).
    /// Bármilyen `Pod` típus jó (`f32`, `Vec2/3/4`, `Mat4`, tömb...), a mérete a mezőhöz kell illeszkedjen.
    /// Debug buildben ismeretlen név vagy méretelírás panic, release-ben figyelmen kívül marad.
    /// Újratöltés után az eltűnt uniformok hívásait csendben eldobja (különben a szerkesztés megölné az appot).
    pub fn uniform<T: Pod>(&self, name: &str, value: T) {
        let bytes = bytemuck::bytes_of(&value);
        let mut state = self.0.state.lock().unwrap();
        state.values.insert(name.to_owned(), bytes.to_vec());

        let inner = state.inner.clone();
        let Some(member) = inner.members.get(name) else {
            #[cfg(debug_assertions)]
            if state.generation == 0 {
                panic!("nincs `{name}` uniform a shaderben (van: {:?})", inner.members.keys().collect::<Vec<_>>());
            }
            return;
        };
        if bytes.len() > member.size as usize {
            #[cfg(debug_assertions)]
            if state.generation == 0 {
                panic!("a `{name}` uniform {} bájtos, de a {} bájtos mezőbe írnád", bytes.len(), member.size);
            }
            return;
        }
        let block = &mut state.blocks[member.block];
        block[member.offset as usize..member.offset as usize + bytes.len()].copy_from_slice(bytes);
    }

    /// Textúra bekötése a shader `name` nevű textúra-változójára. A hozzá tartozó
    /// `<name>_sampler` a textúra saját samplere lesz.
    pub fn texture(&self, name: &str, texture: &Texture) {
        let mut state = self.0.state.lock().unwrap();
        let known = state.inner.bindings.iter().any(|b| b.kind == BindingKind::Texture && b.name == name);
        if !known {
            #[cfg(debug_assertions)]
            if state.generation == 0 {
                panic!("nincs `{name}` textúra a shaderben");
            }
        }
        state.textures.insert(name.to_owned(), texture.clone());
    }

    /// Buffer bekötése a shader `name` nevű `var<storage>` változójára (a GL `glBindBufferBase` megfelelője).
    /// `var<uniform>` változóra is köthető: ekkor a laza `uniform(..)` értékek helyett ez a buffer kerül
    /// használatba (több shader közös uniform buffere). A buffernek a megfelelő `BufferUsage` kell
    /// (`STORAGE` vagy `UNIFORM`).
    pub fn buffer(&self, name: &str, buffer: &Buffer) {
        let mut state = self.0.state.lock().unwrap();
        let known = state
            .inner
            .bindings
            .iter()
            .any(|b| matches!(b.kind, BindingKind::Storage { .. } | BindingKind::Uniform { .. }) && b.name == name);
        if !known {
            #[cfg(debug_assertions)]
            if state.generation == 0 {
                panic!("nincs `{name}` storage vagy uniform változó a shaderben");
            }
        }
        state.buffers.insert(name.to_owned(), buffer.clone());
    }
}

impl ShaderShared {
    fn reload_if_changed(&self) -> Option<Result<()>> {
        let ShaderSource::File(_) = &self.source else { return None };

        let mut watch = self.watch.lock().unwrap();
        let mut changed = false;
        for (path, last) in watch.iter_mut() {
            let now = mtime(path);
            if now != *last {
                *last = now;
                changed = true;
            }
        }
        if !changed {
            return None;
        }

        match ShaderInner::compile(&self.dev, &self.source) {
            Err(e) => Some(Err(e)),
            Ok((inner, deps)) => {
                *watch = deps
                    .into_iter()
                    .map(|p| {
                        let t = mtime(&p);
                        (p, t)
                    })
                    .collect();
                let mut state = self.state.lock().unwrap();
                let mut blocks = inner.zero_blocks();
                // A korábbi értékeket név szerint átvisszük az új elrendezésbe.
                for (name, bytes) in &state.values {
                    if let Some(m) = inner.members.get(name) {
                        if bytes.len() <= m.size as usize {
                            blocks[m.block][m.offset as usize..m.offset as usize + bytes.len()].copy_from_slice(bytes);
                        }
                    }
                }
                state.inner = Arc::new(inner);
                state.blocks = blocks;
                state.generation += 1;
                Some(Ok(()))
            }
        }
    }
}

impl Drop for ShaderInner {
    fn drop(&mut self) {
        // A renderer a következő frame elején kiüríti a hozzá tartozó pipeline-okat.
        self.dev.retired_shaders.lock().unwrap().push(self.id);
        self.dev.defer(Dead::Shader {
            vert: self.vert,
            frag: self.frag,
            set_layouts: std::mem::take(&mut self.all_set_layouts),
            pipeline_layout: self.pipeline_layout,
        });
    }
}
