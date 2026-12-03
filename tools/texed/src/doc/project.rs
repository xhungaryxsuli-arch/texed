//! A projekt a lemezen: `<assets>/textures/src/*.vtex` (vektoros források), `<assets>/blocks.txt`
//! (blokkok), és az export: `<assets>/textures/blocks.png` + `blocks_mat.png` (atlaszok).
//! A `blocks.txt`-t a szerkesztő írja újra minden exportnál.

use super::raster::{Maps, rasterize};
use super::{Texture, pack};
use f::engine::{BlockDef, BlockFile, Pom, TileDef, TileMaterial, TileRect};
use std::path::{Path, PathBuf};

pub const ATLAS: &str = "blocks";
pub const MATERIAL: &str = "blocks_mat";
const HEADER: &str = "A texed generálja (cargo run -p texed); a kézi módosítás a következő exportnál elveszik.\nFormátum: src/engine/blocks/mod.rs";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub tex: Texture,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub name: String,
    /// Oldalanként a textúra neve, `Side` sorrendben (t b n s e w).
    pub sides: [String; 6],
}

/// Ami szerkeszthető (és visszavonható).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    /// Név szerint rendezve.
    pub textures: Vec<Entry>,
    pub blocks: Vec<Block>,
}

pub struct Project {
    pub assets: PathBuf,
    pub content: Content,
    /// A játék `blocks!` enumjának nevei (a forráskódból), ha megtalálható.
    pub enum_names: Vec<String>,
    /// A legutóbb a lemezen lévő textúrák neve (a törölt fájlokhoz).
    saved_names: Vec<String>,
}

impl Project {
    /// Betöltés. A hibás fájlokat kihagyja, és figyelmeztetésként visszaadja.
    pub fn load(assets: &Path, code: &Path) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut textures = Vec::new();
        let src = assets.join("textures/src");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&src)
            .map(|dir| dir.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        files.sort();
        for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "vtex")) {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| Texture::from_ron(&t)) {
                Ok(tex) => textures.push(Entry { name, tex }),
                Err(e) => warnings.push(format!("{}: {e}", path.display())),
            }
        }

        let mut blocks = Vec::new();
        if let Ok(text) = std::fs::read_to_string(assets.join("blocks.txt")) {
            match BlockFile::parse(&text) {
                Ok(file) => {
                    blocks = file.blocks.into_iter().map(|b| Block { name: b.name, sides: b.sides }).collect();
                }
                Err(errors) => warnings.push(format!("blocks.txt:\n  {}", errors.join("\n  "))),
            }
        }

        let saved_names = textures.iter().map(|e| e.name.clone()).collect();
        let project = Self {
            assets: assets.to_owned(),
            content: Content { textures, blocks },
            enum_names: scan_block_enum(code),
            saved_names,
        };
        (project, warnings)
    }

    pub fn texture_index(&self, name: &str) -> Option<usize> {
        self.content.textures.iter().position(|e| e.name == name)
    }

    /// Új textúra; a név egyedivé tétele után a rendezett helyére kerül. Visszaadja az indexét.
    pub fn add_texture(&mut self, name: &str, tex: Texture) -> usize {
        let name = self.unique_name(name);
        self.content.textures.push(Entry { name: name.clone(), tex });
        self.content.textures.sort_by(|a, b| a.name.cmp(&b.name));
        self.texture_index(&name).unwrap()
    }

    /// Átnevezés, a blokkok hivatkozásaival együtt. Visszaadja az új indexet.
    pub fn rename_texture(&mut self, index: usize, new_name: &str) -> Result<usize, String> {
        let new_name = sanitize(new_name);
        if new_name.is_empty() {
            return Err("üres név".into());
        }
        if self.texture_index(&new_name).is_some() {
            return Err(format!("már van `{new_name}` textúra"));
        }
        let old = std::mem::replace(&mut self.content.textures[index].name, new_name.clone());
        for side in self.content.blocks.iter_mut().flat_map(|b| b.sides.iter_mut()) {
            if *side == old {
                *side = new_name.clone();
            }
        }
        self.content.textures.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(self.texture_index(&new_name).unwrap())
    }

    pub fn unique_name(&self, base: &str) -> String {
        let base = sanitize(base);
        let base = if base.is_empty() { "textura".to_string() } else { base };
        (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}_{i}") }).find(|n| self.texture_index(n).is_none()).unwrap()
    }

    /// Hibák, amelyek miatt az export nem menne át (ismeretlen textúra, hiányzó blokk).
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for b in &self.content.blocks {
            for side in b.sides.iter().filter(|s| self.texture_index(s).is_none()) {
                out.push(format!("`{}`: nincs `{side}` textúra", b.name));
            }
            if !self.enum_names.is_empty() && !self.enum_names.contains(&b.name) {
                out.push(format!("`{}` nincs a játék `blocks!` enumjában", b.name));
            }
        }
        for name in &self.enum_names {
            if !self.content.blocks.iter().any(|b| b.name == *name) {
                out.push(format!("`{name}` blokk (enum) nincs regisztrálva"));
            }
        }
        out
    }

    /// Források mentése és export a játéknak. Visszaadja, mit írt.
    pub fn save(&mut self) -> Result<String, String> {
        let src = self.assets.join("textures/src");
        std::fs::create_dir_all(&src).map_err(|e| format!("{}: {e}", src.display()))?;
        for e in &self.content.textures {
            write(&src.join(format!("{}.vtex", e.name)), e.tex.to_ron().as_bytes())?;
        }
        for old in &self.saved_names {
            if self.texture_index(old).is_none() {
                let path = src.join(format!("{old}.vtex"));
                std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        self.saved_names = self.content.textures.iter().map(|e| e.name.clone()).collect();
        self.export()
    }

    /// Atlaszok és `blocks.txt` a játéknak.
    fn export(&self) -> Result<String, String> {
        let problems: Vec<String> = self.problems().into_iter().filter(|p| p.contains("nincs `")).collect();
        if !problems.is_empty() {
            return Err(format!("az export nem ment át:\n{}", problems.join("\n")));
        }
        let baked = bake(&self.content);
        let textures = self.assets.join("textures");
        write_png(&textures.join(format!("{ATLAS}.png")), baked.size, &baked.color)?;
        write_png(&textures.join(format!("{MATERIAL}.png")), baked.size, &baked.material)?;
        write(&self.assets.join("blocks.txt"), baked.file.write(HEADER).as_bytes())?;
        Ok(format!(
            "mentve: {} textúra, {} blokk, atlasz {}x{}",
            self.content.textures.len(),
            self.content.blocks.len(),
            baked.size[0],
            baked.size[1]
        ))
    }
}

/// A kész export memóriában.
pub struct Baked {
    pub size: [u32; 2],
    pub color: Vec<u8>,
    pub material: Vec<u8>,
    pub file: BlockFile,
}

pub fn bake(content: &Content) -> Baked {
    let maps: Vec<Maps> = content.textures.iter().map(|e| rasterize(&e.tex, 1)).collect();
    let packing = pack::pack(&maps.iter().map(|m| [m.size, m.size]).collect::<Vec<_>>());
    let [w, h] = packing.size;
    let mut color = vec![0u8; (w * h * 4) as usize];
    let mut material: Vec<u8> = [128, 128, 0, 0].repeat((w * h) as usize);
    let mut tiles = Vec::new();

    for ((entry, m), [x0, y0]) in content.textures.iter().zip(&maps).zip(&packing.positions) {
        let (src_color, src_material) = (m.color_rgba(), m.material_rgba());
        for row in 0..m.size {
            let src = (row * m.size * 4) as usize..((row + 1) * m.size * 4) as usize;
            let dst = (((y0 + row) * w + x0) * 4) as usize;
            color[dst..dst + src.len()].copy_from_slice(&src_color[src.clone()]);
            material[dst..dst + src.len()].copy_from_slice(&src_material[src]);
        }
        let levels = m.levels();
        let rect = TileRect { min: [*x0, *y0].into(), max: [x0 + m.size - 1, y0 + m.size - 1].into() };
        let pom = (levels > 0).then_some(Pom { levels, depth: entry.tex.depth });
        let material = TileMaterial { normal: m.has_normals(), pom, emissive: m.has_emissive() };
        tiles.push(TileDef { name: entry.name.clone(), rect, material, line: 0 });
    }

    let blocks = content.blocks.iter().map(|b| BlockDef { name: b.name.clone(), sides: b.sides.clone(), line: 0 }).collect();
    let file = BlockFile { atlas: ATLAS.into(), material: Some(MATERIAL.into()), tiles, blocks };
    Baked { size: packing.size, color, material, file }
}

/// A `blocks!` makró enumjának változatai a forráskódban (`.rs` fájlok, rekurzívan).
pub fn scan_block_enum(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return names };
    for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
        if path.is_dir() {
            names.extend(scan_block_enum(&path));
        } else if path.extension().is_some_and(|e| e == "rs")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            names.extend(enum_in_macro(&text));
        }
    }
    names
}

/// `blocks! { pub enum X { A, B, C } }` → A, B, C. A makró definícióját (`macro_rules!`) és a
/// megjegyzésekben lévő példákat kihagyja.
fn enum_in_macro(text: &str) -> Vec<String> {
    let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| format!("{l}\n")).collect();
    let text = code.as_str();
    let mut names = Vec::new();
    for (start, _) in text.match_indices("blocks!") {
        let rest = &text[start + "blocks!".len()..];
        let Some(open) = rest.trim_start().strip_prefix('{') else { continue };
        let Some(body) = open.split_once("enum").map(|(_, b)| b) else { continue };
        let (Some(a), Some(b)) = (body.find('{'), body.find('}')) else { continue };
        if a < b {
            names.extend(body[a + 1..b].split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
        }
    }
    names
}

/// Fájlnévnek és `blocks.txt`-névnek is jó: betű, szám, aláhúzás.
pub fn sanitize(name: &str) -> String {
    name.trim().chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_png(path: &Path, [w, h]: [u32; 2], rgba: &[u8]) -> Result<(), String> {
    image::save_buffer(path, rgba, w, h, image::ColorType::Rgba8).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_enum_in_blocks_macro() {
        let text = "use f::blocks;\nblocks! {\n    pub enum Blocks { Grass, Gravel,\n Stone }\n}\nmacro_rules! blocks { () => {} }";
        assert_eq!(enum_in_macro(text), ["Grass", "Gravel", "Stone"]);
    }

    #[test]
    fn bake_writes_tiles_and_materials() {
        let mut flat = Texture::with_background(32, [1, 2, 3, 255]);
        flat.shapes[0].depth = None;
        let mut deep = Texture::with_background(64, [9, 9, 9, 255]);
        let mut pit = super::super::shape::Shape::rect("pit", egui::Rect::from_min_max(egui::pos2(8.0, 8.0), egui::pos2(16.0, 16.0)));
        pit.depth = Some(2);
        deep.shapes.push(pit);
        let content = Content {
            textures: vec![Entry { name: "deep".into(), tex: deep }, Entry { name: "flat".into(), tex: flat }],
            blocks: vec![Block { name: "Stone".into(), sides: std::array::from_fn(|i| if i == 0 { "deep" } else { "flat" }.into()) }],
        };
        let baked = bake(&content);
        assert_eq!(baked.file.tiles[0].material.pom, Some(Pom { levels: 2, depth: 2.0 }));
        assert!(!baked.file.tiles[0].material.normal, "a mélység magában nem ad normal mapet");
        assert_eq!(baked.file.tiles[1].material, TileMaterial::default());
        let text = baked.file.write(HEADER);
        let parsed = BlockFile::parse(&text).unwrap();
        assert_eq!(parsed.blocks[0].sides[0], "deep");
        // A második csempe első pixele a színatlaszban.
        let r = baked.file.tiles[1].rect;
        let i = ((r.min.y * baked.size[0] + r.min.x) * 4) as usize;
        assert_eq!(&baked.color[i..i + 4], &[1, 2, 3, 255]);
    }
}
