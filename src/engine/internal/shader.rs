use super::Result;
use super::device::{Dead, Device};
use super::preprocess::{Preprocessed, preprocess};
use super::resources::Texture;
use ash::vk;
use bytemuck::Pod;
use naga::back::spv;
use naga::valid::{Capabilities, ValidationFlags, Validator};
use naga::{AddressSpace, ShaderStage, TypeInner};
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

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

    fn name(&self) -> String {
        match self {
            Self::Embedded { name, .. } => (*name).to_owned(),
            Self::File(path) => path.display().to_string(),
        }
    }

    /// Beolvassa és előfeldolgozza (include, struct a structban).
    fn load(&self) -> Result<Preprocessed> {
        match self {
            Self::Embedded { name, wgsl } => {
                preprocess(name, wgsl, &mut |_| {
                    Err(std::io::Error::other("beágyazott forrásban nincs include, használd a ShaderSource::file-t"))
                })
                .map_err(Into::into)
            }
            Self::File(path) => {
                let source = std::fs::read_to_string(path)
                    .map_err(|e| format!("{}: nem olvasható: {e}", path.display()))?;
                preprocess(&path.display().to_string(), &source, &mut |p| std::fs::read_to_string(p))
                    .map_err(Into::into)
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

pub(super) enum BindingKind {
    Uniform { block: usize, size: u32 },
    Texture,
    Sampler,
}

pub(super) struct BindingInfo {
    pub binding: u32,
    pub name: String,
    pub kind: BindingKind,
}

struct Member {
    block: usize,
    offset: u32,
    size: u32,
}

/// Egy lefordított változat. Újratöltéskor a `Shader` egy újat kap, a régi a GPU-munka végén szabadul.
pub(super) struct ShaderInner {
    pub id: u64,
    dev: Arc<Device>,
    pub vert: vk::ShaderModule,
    pub frag: vk::ShaderModule,
    pub vs_name: CString,
    pub fs_name: CString,
    pub set_layout: vk::DescriptorSetLayout,
    pub pipeline_layout: vk::PipelineLayout,
    pub bindings: Vec<BindingInfo>,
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

/// Lefordított shader program a saját uniform- és textúra-értékeivel. Olcsón klónozható,
/// a klónok **közös** állapotot látnak (mint a GL-ben egy program). Fájlból betöltött shader
/// újratölthető (`Graphics::reload_shaders`, debug buildben magától).
#[derive(Clone)]
pub struct Shader(pub(super) Arc<ShaderShared>);

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl ShaderInner {
    fn compile(dev: &Arc<Device>, source: &ShaderSource) -> Result<(Self, Vec<PathBuf>)> {
        let name = source.name();
        let pre = source.load()?;
        let wgsl = pre.text.as_str();

        // A naga a generált kód sorszámait használja, ezeket képezzük vissza az eredeti fájlra.
        let locate = |line: Option<u32>| -> String {
            line.and_then(|l| pre.origin(l)).map_or(name.clone(), |(file, line)| format!("{file}:{line}"))
        };
        let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| {
            format!(
                "{}: {}\n{}",
                locate(e.location(wgsl).map(|l| l.line_number)),
                e.message(),
                e.emit_to_string(wgsl)
            )
        })?;
        let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .map_err(|e| {
                format!(
                    "{}: {}\n{}",
                    locate(e.location(wgsl).map(|l| l.line_number)),
                    e.as_inner(),
                    e.emit_to_string(wgsl)
                )
            })?;
        let source = &name;

        let entry = |stage: ShaderStage, what: &str| -> Result<String> {
            module
                .entry_points
                .iter()
                .find(|e| e.stage == stage)
                .map(|e| e.name.clone())
                .ok_or_else(|| format!("{}: nincs {what} entry point", source).into())
        };
        let vs = entry(ShaderStage::Vertex, "@vertex")?;
        let fs = entry(ShaderStage::Fragment, "@fragment")?;

        // --- Reflexió ---------------------------------------------------------------
        let mut bindings = Vec::new();
        let mut members = HashMap::new();
        let mut blocks: Vec<Vec<u8>> = Vec::new();

        for (_, var) in module.global_variables.iter() {
            let Some(rb) = &var.binding else { continue };
            let name = var.name.clone().unwrap_or_default();
            if rb.group != 0 {
                return Err(format!(
                    "{}: a(z) `{name}` @group({}) – egyelőre csak @group(0) támogatott",
                    source, rb.group
                )
                .into());
            }
            match (&var.space, &module.types[var.ty].inner) {
                (AddressSpace::Uniform, TypeInner::Struct { members: fields, span }) => {
                    let block = blocks.len();
                    blocks.push(vec![0u8; *span as usize]);
                    for (i, field) in fields.iter().enumerate() {
                        let end = fields.get(i + 1).map_or(*span, |next| next.offset);
                        if let Some(field_name) = &field.name {
                            members.insert(
                                field_name.clone(),
                                Member { block, offset: field.offset, size: end - field.offset },
                            );
                        }
                    }
                    bindings.push(BindingInfo {
                        binding: rb.binding,
                        name,
                        kind: BindingKind::Uniform { block, size: *span },
                    });
                }
                (AddressSpace::Handle, TypeInner::Image { .. }) => {
                    bindings.push(BindingInfo { binding: rb.binding, name, kind: BindingKind::Texture });
                }
                (AddressSpace::Handle, TypeInner::Sampler { .. }) => {
                    bindings.push(BindingInfo { binding: rb.binding, name, kind: BindingKind::Sampler });
                }
                _ => {
                    return Err(format!(
                        "{}: a(z) `{name}` erőforrás típusa egyelőre nem támogatott (uniform struct, textúra, sampler mehet)",
                        source
                    )
                    .into());
                }
            }
        }

        // A sampler neve `<textúra>_sampler` kell legyen, így tudja a wrapper, melyik textúráé.
        for b in bindings.iter().filter(|b| matches!(b.kind, BindingKind::Sampler)) {
            let ok = b.name.strip_suffix("_sampler").is_some_and(|tex| {
                bindings.iter().any(|t| matches!(t.kind, BindingKind::Texture) && t.name == tex)
            });
            if !ok {
                return Err(format!(
                    "{}: a(z) `{}` sampler neve `<textúranév>_sampler` legyen (pl. albedo + albedo_sampler)",
                    source, b.name
                )
                .into());
            }
        }

        // --- SPIR-V ---------------------------------------------------------------
        // A Y-tengelyt a renderer negatív viewportja fordítja, ezért itt nem kell koordináta-igazítás.
        let mut options = spv::Options::default();
        options.flags.remove(spv::WriterFlags::ADJUST_COORDINATE_SPACE);
        let compile = |stage: ShaderStage, entry_point: &str| -> Result<vk::ShaderModule> {
            let words = spv::write_vec(
                &module,
                &info,
                &options,
                Some(&spv::PipelineOptions { shader_stage: stage, entry_point: entry_point.to_owned() }),
            )
            .map_err(|e| format!("{}: SPIR-V generálás: {e}", source))?;
            Ok(unsafe {
                dev.device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)?
            })
        };
        let vert = compile(ShaderStage::Vertex, &vs)?;
        let frag = compile(ShaderStage::Fragment, &fs)?;

        // --- Descriptor layout + pipeline layout -------------------------------------
        let layout_bindings: Vec<_> = bindings
            .iter()
            .map(|b| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(b.binding)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
                    .descriptor_type(match b.kind {
                        BindingKind::Uniform { .. } => vk::DescriptorType::UNIFORM_BUFFER,
                        BindingKind::Texture => vk::DescriptorType::SAMPLED_IMAGE,
                        BindingKind::Sampler => vk::DescriptorType::SAMPLER,
                    })
            })
            .collect();
        let set_layout = unsafe {
            dev.device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&layout_bindings),
                None,
            )?
        };
        let set_layouts = [set_layout];
        let pipeline_layout = unsafe {
            dev.device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts),
                None,
            )?
        };

        let block_sizes = blocks.iter().map(|b| b.len() as u32).collect();
        let deps = pre.files.iter().map(PathBuf::from).collect();
        Ok((
            Self {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                dev: dev.clone(),
                vert,
                frag,
                vs_name: CString::new(vs)?,
                fs_name: CString::new(fs)?,
                set_layout,
                pipeline_layout,
                bindings,
                members,
                block_sizes,
            },
            deps,
        ))
    }

    fn zero_blocks(&self) -> Vec<Vec<u8>> {
        self.block_sizes.iter().map(|&n| vec![0u8; n as usize]).collect()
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
            ShaderSource::File(_) => deps.into_iter().map(|p| { let t = mtime(&p); (p, t) }).collect(),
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

    /// Uniform beállítása név szerint (a WGSL uniform struct mezőjének neve).
    /// Bármilyen `Pod` típus jó (`f32`, `Vec2/3/4`, `Mat4`, ...), a mérete a mezőhöz kell illeszkedjen.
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
        let known = state
            .inner
            .bindings
            .iter()
            .any(|b| matches!(b.kind, BindingKind::Texture) && b.name == name);
        if !known {
            #[cfg(debug_assertions)]
            if state.generation == 0 {
                panic!("nincs `{name}` textúra a shaderben");
            }
        }
        state.textures.insert(name.to_owned(), texture.clone());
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
                *watch = deps.into_iter().map(|p| { let t = mtime(&p); (p, t) }).collect();
                let mut state = self.state.lock().unwrap();
                let mut blocks = inner.zero_blocks();
                // A korábbi értékeket név szerint átvisszük az új elrendezésbe.
                for (name, bytes) in &state.values {
                    if let Some(m) = inner.members.get(name) {
                        if bytes.len() <= m.size as usize {
                            blocks[m.block][m.offset as usize..m.offset as usize + bytes.len()]
                                .copy_from_slice(bytes);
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
            set_layout: self.set_layout,
            pipeline_layout: self.pipeline_layout,
        });
    }
}
