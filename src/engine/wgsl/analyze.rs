//! WGSL elemzés GPU nélkül: előfeldolgozás, naga-parse, validáció és reflexió, az engine saját
//! szabályaival együtt. Az engine (shader fordítás) és a `wgslint` linter ugyanezt használja,
//! így a szerkesztő pontosan azokat a hibákat mutatja, amelyeket az engine is adna.

use super::preprocess::{Preprocessed, Resolver, preprocess};
use naga::back::spv;
use naga::valid::{Capabilities, ValidationFlags, Validator};
use naga::{AddressSpace, ImageClass, ImageDimension, ShaderStage, TypeInner};
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

/// A Vulkan garantáltan legalább ennyi descriptor set-et ad (`maxBoundDescriptorSets`).
pub const MAX_GROUPS: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

/// Egy hiba vagy figyelmeztetés az eredeti forrásfájlra képezve.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub file: String,
    /// 1-től számolt sor.
    pub line: u32,
    /// 1-től számolt (oszlop, hossz), ha ismert.
    pub column: Option<(u32, u32)>,
    pub severity: Severity,
    pub message: String,
    /// A naga saját, kódrészletes megjelenítése (a generált kód sorszámaival), ha van.
    pub rendered: Option<String>,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}: {}", self.file, self.line, self.severity.as_str(), self.message)
    }
}

/// Diagnosztikák listája, hibaként is használható.
#[derive(Debug)]
pub struct Diagnostics(pub Vec<Diagnostic>);

impl fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, d) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{d}")?;
            if let Some(r) = &d.rendered {
                write!(f, "\n{r}")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostics {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindingKind {
    /// Uniform buffer; a `block` az `Analysis::uniform_blocks` indexe.
    Uniform { block: usize },
    Storage { read_only: bool },
    Texture,
    Sampler,
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub group: u32,
    pub binding: u32,
    pub name: String,
    pub kind: BindingKind,
}

#[derive(Clone, Debug)]
pub struct UniformMember {
    pub name: String,
    pub offset: u32,
    pub size: u32,
}

/// Egy uniform változó memóriaelrendezése.
#[derive(Clone, Debug)]
pub struct UniformBlock {
    pub size: u32,
    pub members: Vec<UniformMember>,
}

/// Mit követeljen meg az elemzés az entry pointokból.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Require {
    /// Se vertex, se fragment nem kötelező (könyvtár-fájlok, pl. közös típusok).
    Nothing,
    /// Egy `@vertex` és egy `@fragment` entry point kell (grafikus shader).
    Graphics,
}

pub struct Analysis {
    pub module: naga::Module,
    pub info: naga::valid::ModuleInfo,
    pub pre: Preprocessed,
    /// A gyökérfájl és az include-ok (a figyeléshez).
    pub files: Vec<PathBuf>,
    pub bindings: Vec<Binding>,
    pub uniform_blocks: Vec<UniformBlock>,
    pub vertex_entry: Option<String>,
    pub fragment_entry: Option<String>,
}

impl fmt::Debug for Analysis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Analysis")
            .field("files", &self.files)
            .field("bindings", &self.bindings)
            .field("vertex_entry", &self.vertex_entry)
            .field("fragment_entry", &self.fragment_entry)
            .finish_non_exhaustive()
    }
}

impl Analysis {
    /// SPIR-V az adott entry pointhoz. A Y-tengelyt a renderer negatív viewportja fordítja,
    /// ezért itt nincs koordinátatér-igazítás.
    pub fn spirv(&self, stage: ShaderStage, entry_point: &str) -> Result<Vec<u32>, String> {
        let mut options = spv::Options::default();
        options.flags.remove(spv::WriterFlags::ADJUST_COORDINATE_SPACE);
        spv::write_vec(
            &self.module,
            &self.info,
            &options,
            Some(&spv::PipelineOptions { shader_stage: stage, entry_point: entry_point.to_owned() }),
        )
        .map_err(|e| format!("SPIR-V generálás: {e}"))
    }
}

/// A preprocesszor `A__B` neveit visszaírja a forrásban használt `A::B` alakra (az idézett azonosítókban).
fn unmangle(message: &str) -> String {
    message
        .split('`')
        .enumerate()
        .map(|(i, part)| {
            if i % 2 == 1 && part.contains("__") && !part.starts_with("__") {
                part.replace("__", "::")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("`")
}

fn error(file: &str, line: u32, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        file: file.to_owned(),
        line,
        column: None,
        severity: Severity::Error,
        message: message.into(),
        rendered: None,
    }
}

/// Elemzés. A `root_name` a gyökérfájl neve/útvonala (az include-ok ehhez képest oldódnak fel).
pub fn analyze(
    root_name: &str,
    root_source: &str,
    resolve: &mut Resolver,
    require: Require,
) -> Result<Analysis, Diagnostics> {
    let pre = preprocess(root_name, root_source, resolve).map_err(|e| {
        Diagnostics(vec![error(&e.file, e.line, e.message)])
    })?;

    // Naga-pozíció → eredeti fájl (a generált sorszámokból).
    let locate = |pre: &Preprocessed, span: naga::Span, message: String, rendered: Option<String>| {
        let message = unmangle(&message);
        let mut d = match (span.is_defined()).then(|| span.location(&pre.text)) {
            Some(loc) => match pre.locate(loc.line_number, loc.line_position, loc.length) {
                Some(l) => Diagnostic {
                    file: l.file,
                    line: l.line,
                    column: l.column,
                    severity: Severity::Error,
                    message: message.clone(),
                    rendered: None,
                },
                None => error(root_name, 1, message.clone()),
            },
            None => error(root_name, 1, message.clone()),
        };
        d.rendered = rendered;
        d
    };

    let module = match naga::front::wgsl::parse_str(&pre.text) {
        Ok(m) => m,
        Err(e) => {
            let span = e.labels().next().map(|(s, _)| s).unwrap_or_default();
            let mut message = e.message().to_owned();
            for note in e.notes() {
                message.push_str(&format!(" ({note})"));
            }
            return Err(Diagnostics(vec![locate(&pre, span, message, Some(e.emit_to_string(&pre.text)))]));
        }
    };

    let info = match Validator::new(ValidationFlags::all(), Capabilities::empty()).validate(&module) {
        Ok(i) => i,
        Err(e) => {
            let span = e.spans().next().map(|(s, _)| *s).unwrap_or_default();
            let message = e.as_inner().to_string();
            return Err(Diagnostics(vec![locate(&pre, span, message, Some(e.emit_to_string(&pre.text)))]));
        }
    };

    let mut diags = Vec::new();
    let mut bindings = Vec::new();
    let mut uniform_blocks = Vec::new();
    let mut names: HashMap<String, ()> = HashMap::new();

    for (handle, var) in module.global_variables.iter() {
        let Some(rb) = &var.binding else { continue };
        let name = var.name.clone().unwrap_or_default();
        let span = module.global_variables.get_span(handle);
        let mut report = |message: String| diags.push(locate(&pre, span, message, None));

        if rb.group >= MAX_GROUPS {
            report(format!("a(z) `{name}` @group({}): legfeljebb {MAX_GROUPS} group (0..{}) használható", rb.group, MAX_GROUPS - 1));
            continue;
        }
        if names.insert(name.clone(), ()).is_some() {
            report(format!("a(z) `{name}` név többször szerepel: az erőforrásokat név szerint kötöd be, ezért egyedi kell"));
            continue;
        }

        let ty = &module.types[var.ty].inner;
        let kind = match (&var.space, ty) {
            (AddressSpace::Uniform, TypeInner::Struct { members, span: struct_span }) => {
                let block = uniform_blocks.len();
                uniform_blocks.push(UniformBlock {
                    size: *struct_span,
                    members: members
                        .iter()
                        .enumerate()
                        .filter_map(|(i, m)| {
                            let end = members.get(i + 1).map_or(*struct_span, |next| next.offset);
                            m.name.clone().map(|name| UniformMember { name, offset: m.offset, size: end - m.offset })
                        })
                        .collect(),
                });
                BindingKind::Uniform { block }
            }
            (AddressSpace::Uniform, other) => {
                // Nem struct uniform (pl. `var<uniform> color: vec4<f32>`): egyetlen, a változó nevű tag.
                let size = other.size(module.to_ctx());
                let block = uniform_blocks.len();
                uniform_blocks.push(UniformBlock {
                    size,
                    members: vec![UniformMember { name: name.clone(), offset: 0, size }],
                });
                BindingKind::Uniform { block }
            }
            (AddressSpace::Storage { access }, _) => {
                BindingKind::Storage { read_only: !access.contains(naga::StorageAccess::STORE) }
            }
            (AddressSpace::Handle, TypeInner::Image { dim, arrayed, class }) => {
                match (dim, arrayed, class) {
                    (ImageDimension::D2, false, ImageClass::Sampled { multi: false, .. }) => BindingKind::Texture,
                    (_, _, ImageClass::Storage { .. }) => {
                        report(format!("a(z) `{name}` storage textúra egyelőre nem támogatott"));
                        continue;
                    }
                    (_, _, ImageClass::Depth { .. }) => {
                        report(format!("a(z) `{name}` mélységi textúra egyelőre nem támogatott"));
                        continue;
                    }
                    _ => {
                        report(format!("a(z) `{name}` textúra egyelőre csak sima, nem multisample `texture_2d` lehet"));
                        continue;
                    }
                }
            }
            (AddressSpace::Handle, TypeInner::Sampler { comparison }) => {
                if *comparison {
                    report(format!("a(z) `{name}` comparison sampler egyelőre nem támogatott"));
                    continue;
                }
                BindingKind::Sampler
            }
            _ => {
                report(format!(
                    "a(z) `{name}` erőforrás típusa nem támogatott (uniform, storage buffer, texture_2d, sampler mehet)"
                ));
                continue;
            }
        };
        bindings.push(Binding { group: rb.group, binding: rb.binding, name, kind });
    }

    // A sampler neve `<textúra>_sampler`, így tudja a wrapper, melyik textúráé.
    for b in bindings.iter().filter(|b| b.kind == BindingKind::Sampler) {
        let ok = b.name.strip_suffix("_sampler").is_some_and(|tex| {
            bindings.iter().any(|t| t.kind == BindingKind::Texture && t.name == tex)
        });
        if !ok {
            let span = module
                .global_variables
                .iter()
                .find(|(_, v)| v.name.as_deref() == Some(b.name.as_str()))
                .map(|(h, _)| module.global_variables.get_span(h))
                .unwrap_or_default();
            diags.push(locate(
                &pre,
                span,
                format!(
                    "a(z) `{}` sampler neve `<textúranév>_sampler` legyen, és kell hozzá a textúra (pl. albedo + albedo_sampler)",
                    b.name
                ),
                None,
            ));
        }
    }

    let entry = |stage: ShaderStage| module.entry_points.iter().find(|e| e.stage == stage).map(|e| e.name.clone());
    let vertex_entry = entry(ShaderStage::Vertex);
    let fragment_entry = entry(ShaderStage::Fragment);
    if require == Require::Graphics {
        if vertex_entry.is_none() {
            diags.push(error(root_name, 1, "nincs @vertex entry point"));
        }
        if fragment_entry.is_none() {
            diags.push(error(root_name, 1, "nincs @fragment entry point"));
        }
    }

    if !diags.is_empty() {
        return Err(Diagnostics(diags));
    }

    let files = pre.files.iter().map(PathBuf::from).collect();
    Ok(Analysis { module, info, pre, files, bindings, uniform_blocks, vertex_entry, fragment_entry })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str, require: Require) -> Result<Analysis, Diagnostics> {
        analyze("t.wgsl", src, &mut |_| Err(std::io::Error::other("nincs include")), require)
    }

    const GOOD: &str = "
        struct U { mvp: mat4x4<f32>, tint: vec4<f32> }
        @group(0) @binding(0) var<uniform> u: U;
        @group(0) @binding(1) var albedo: texture_2d<f32>;
        @group(0) @binding(2) var albedo_sampler: sampler;
        @group(1) @binding(0) var<storage, read> verts: array<vec4<f32>>;
        @vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> { return u.mvp * verts[i]; }
        @fragment fn fs() -> @location(0) vec4<f32> { return u.tint; }
    ";

    #[test]
    fn reflects_groups_storage_and_uniform_members() {
        let a = run(GOOD, Require::Graphics).unwrap();
        let by_name = |n: &str| a.bindings.iter().find(|b| b.name == n).unwrap();
        assert_eq!(by_name("verts").group, 1);
        assert_eq!(by_name("verts").kind, BindingKind::Storage { read_only: true });
        assert_eq!(by_name("albedo").kind, BindingKind::Texture);
        let BindingKind::Uniform { block } = by_name("u").kind else { panic!() };
        let members = &a.uniform_blocks[block].members;
        assert_eq!(members.iter().map(|m| (m.name.as_str(), m.offset, m.size)).collect::<Vec<_>>(),
            vec![("mvp", 0, 64), ("tint", 64, 16)]);
        assert_eq!(a.vertex_entry.as_deref(), Some("vs"));
        assert!(a.spirv(ShaderStage::Vertex, "vs").unwrap().len() > 10);
    }

    #[test]
    fn parse_errors_point_to_the_line_and_column() {
        let d = run("fn f() {\n    let x = vec2<f33>(1.0);\n}", Require::Nothing).unwrap_err().0;
        assert_eq!((d[0].file.as_str(), d[0].line), ("t.wgsl", 2));
        assert_eq!(d[0].column.map(|c| c.0), Some(18));
    }

    #[test]
    fn mangled_names_are_shown_as_written() {
        let d = run("struct A { struct B { x: f32 } }\nfn f() { let v = A::C(1.0); }", Require::Nothing).unwrap_err().0;
        assert!(d[0].message.contains("`A::C`"), "{}", d[0].message);
    }

    #[test]
    fn library_files_need_no_entry_points() {
        assert!(run("struct A { x: f32 }", Require::Nothing).is_ok());
        let d = run("struct A { x: f32 }", Require::Graphics).unwrap_err().0;
        assert_eq!(d.len(), 2);
    }

    #[test]
    fn rejects_bad_sampler_names_and_too_many_groups_and_duplicates() {
        let d = run(
            "@group(0) @binding(0) var a: texture_2d<f32>;
             @group(0) @binding(1) var smp: sampler;
             @group(7) @binding(0) var<uniform> b: vec4<f32>;",
            Require::Nothing,
        )
        .unwrap_err()
        .0;
        let all = d.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n");
        assert!(all.contains("_sampler"), "{all}");
        assert!(all.contains("@group(7)"), "{all}");
    }

    #[test]
    fn non_struct_uniform_becomes_a_single_member() {
        let a = run(
            "@group(0) @binding(0) var<uniform> color: vec4<f32>;
             @vertex fn vs() -> @builtin(position) vec4<f32> { return color; }
             @fragment fn fs() -> @location(0) vec4<f32> { return color; }",
            Require::Graphics,
        )
        .unwrap();
        assert_eq!(a.uniform_blocks[0].members[0].name, "color");
        assert_eq!(a.uniform_blocks[0].members[0].size, 16);
    }

    #[test]
    fn nested_struct_extension_is_analyzed_through_the_preprocessor() {
        let a = run(
            "struct S { struct I { x: vec4<f32> } i: I, y: f32 }
             @group(0) @binding(0) var<uniform> s: S;
             @vertex fn vs() -> @builtin(position) vec4<f32> { return vec4(s.i.x.x, s.y, 0.0, 1.0); }
             @fragment fn fs() -> @location(0) vec4<f32> { return vec4(1.0); }",
            Require::Graphics,
        )
        .unwrap();
        assert_eq!(a.uniform_blocks[0].members.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), vec!["i", "y"]);
    }
}
