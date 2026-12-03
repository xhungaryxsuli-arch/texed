//! A projekt a lemezen: `<assets>/textures/src/*.vtex` (vektoros források), `<assets>/blocks.txt`
//! (blokkok), `<assets>/entities/*.ent` (entitás-modellek, animációk), és az export:
//! - `textures/blocks.png` + `blocks_mat.png`: a blokkok atlaszai (a `blocks.txt`-t újraírja),
//! - `textures/entities.png` + `entities_mat.png` és `entities/tiles.txt`: az entitásoké.

use super::raster::{Maps, rasterize};
use super::{Texture, pack};
use f::engine::{BlockDef, BlockFile, ENTITY_DIR, ENTITY_EXTENSION, ENTITY_TILES, EntityModel, Pom, TileDef, TileMaterial, TileRect};
use std::path::{Path, PathBuf};

pub const ATLAS: &str = "blocks";
pub const MATERIAL: &str = "blocks_mat";
pub const ENTITY_ATLAS: &str = "entities";
pub const ENTITY_MATERIAL: &str = "entities_mat";
const HEADER: &str = "A texed generálja (cargo run -p texed); a kézi módosítás a következő exportnál elveszik.\nFormátum: src/engine/blocks/mod.rs";
const ENTITY_HEADER: &str = "A texed generálja (cargo run -p texed): az entitás-textúrák helye az atlaszban.\nFormátum: src/engine/blocks/mod.rs (csak a tiles: szekció)";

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
    /// Folyadék (`| liquid`): nem tömör, nem kerül a chunk meshbe.
    pub liquid: bool,
    /// Átlátszó (kivágott) csempe, pl. lomb: nem takar, de tömör.
    pub transparent: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub name: String,
    pub model: EntityModel,
}

/// Ami szerkeszthető (és visszavonható).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    /// Név szerint rendezve.
    pub textures: Vec<Entry>,
    pub blocks: Vec<Block>,
    /// Név szerint rendezve.
    pub entities: Vec<Entity>,
}

pub struct Project {
    pub assets: PathBuf,
    pub content: Content,
    /// A játék `blocks!` enumjának nevei (a forráskódból), ha megtalálható.
    pub enum_names: Vec<String>,
    /// A legutóbb a lemezen lévő textúrák és entitások neve (a törölt fájlokhoz).
    saved_names: Vec<String>,
    saved_entities: Vec<String>,
}

/// Egy mappa `.ext` fájljai név szerint rendezve, a fájlnévvel (kiterjesztés nélkül).
fn files_in(dir: &Path, ext: &str) -> Vec<(String, PathBuf)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|e| e == ext));
    files.sort();
    files.into_iter().map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), p)).collect()
}

impl Project {
    /// Betöltés. A hibás fájlokat kihagyja, és figyelmeztetésként visszaadja.
    pub fn load(assets: &Path, code: &Path) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut textures = Vec::new();
        for (name, path) in files_in(&assets.join("textures/src"), "vtex") {
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Texture::from_ron(&t)) {
                Ok(tex) => textures.push(Entry { name, tex }),
                Err(e) => warnings.push(format!("{}: {e}", path.display())),
            }
        }

        let mut blocks = Vec::new();
        if let Ok(text) = std::fs::read_to_string(assets.join("blocks.txt")) {
            match BlockFile::parse(&text) {
                Ok(file) => {
                    blocks = file.blocks.into_iter().map(|b| Block { name: b.name, sides: b.sides, liquid: b.liquid, transparent: b.transparent }).collect();
                }
                Err(errors) => warnings.push(format!("blocks.txt:\n  {}", errors.join("\n  "))),
            }
        }

        let mut entities = Vec::new();
        for (name, path) in files_in(&assets.join(ENTITY_DIR), ENTITY_EXTENSION) {
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| EntityModel::from_ron(&t)) {
                Ok(model) => entities.push(Entity { name, model }),
                Err(e) => warnings.push(format!("{}: {e}", path.display())),
            }
        }

        let saved_names = textures.iter().map(|e| e.name.clone()).collect();
        let saved_entities = entities.iter().map(|e| e.name.clone()).collect();
        let project = Self {
            assets: assets.to_owned(),
            content: Content { textures, blocks, entities },
            enum_names: scan_block_enum(code),
            saved_names,
            saved_entities,
        };
        (project, warnings)
    }

    pub fn texture_index(&self, name: &str) -> Option<usize> {
        self.content.textures.iter().position(|e| e.name == name)
    }

    pub fn entity_index(&self, name: &str) -> Option<usize> {
        self.content.entities.iter().position(|e| e.name == name)
    }

    /// Új textúra; a név egyedivé tétele után a rendezett helyére kerül. Visszaadja az indexét.
    pub fn add_texture(&mut self, name: &str, tex: Texture) -> usize {
        let name = self.unique_name(name);
        self.content.textures.push(Entry { name: name.clone(), tex });
        self.content.textures.sort_by(|a, b| a.name.cmp(&b.name));
        self.texture_index(&name).unwrap()
    }

    /// Új entitás egyedi névvel, a rendezett helyére. Visszaadja az indexét.
    pub fn add_entity(&mut self, name: &str, model: EntityModel) -> usize {
        let base = sanitize(name);
        let base = if base.is_empty() { "entitas".to_string() } else { base };
        let name = (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}_{i}") }).find(|n| self.entity_index(n).is_none()).unwrap();
        self.content.entities.push(Entity { name: name.clone(), model });
        self.content.entities.sort_by(|a, b| a.name.cmp(&b.name));
        self.entity_index(&name).unwrap()
    }

    pub fn rename_entity(&mut self, index: usize, new_name: &str) -> Result<usize, String> {
        let new_name = sanitize(new_name);
        if new_name.is_empty() {
            return Err("üres név".into());
        }
        if self.entity_index(&new_name).is_some() {
            return Err(format!("már van `{new_name}` entitás"));
        }
        self.content.entities[index].name = new_name.clone();
        self.content.entities.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(self.entity_index(&new_name).unwrap())
    }

    /// Átnevezés, a blokkok és az entitások hivatkozásaival együtt. Visszaadja az új indexet.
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
        for face in self.all_faces_mut() {
            if face.texture == old {
                face.texture = new_name.clone();
            }
        }
        self.content.textures.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(self.texture_index(&new_name).unwrap())
    }

    fn all_faces_mut(&mut self) -> impl Iterator<Item = &mut f::engine::FaceTex> {
        self.content
            .entities
            .iter_mut()
            .flat_map(|e| e.model.parts.iter_mut())
            .flat_map(|p| p.cubes.iter_mut())
            .flat_map(|c| c.faces.iter_mut().flatten())
    }

    /// Használja-e blokk vagy entitás a textúrát.
    pub fn texture_users(&self, name: &str) -> Vec<String> {
        let mut out: Vec<String> = self.content.blocks.iter().filter(|b| b.sides.iter().any(|s| s == name)).map(|b| b.name.clone()).collect();
        out.extend(self.content.entities.iter().filter(|e| e.model.textures().iter().any(|t| t == name)).map(|e| e.name.clone()));
        out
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
            for side in &b.sides {
                match self.texture_index(side) {
                    None => out.push(format!("`{}`: nincs `{side}` textúra", b.name)),
                    Some(i) if !self.content.textures[i].tex.is_square() => {
                        out.push(format!("`{}`: a `{side}` textúra nem négyzetes (blokkhoz az kell)", b.name))
                    }
                    Some(_) => {}
                }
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

    /// Az entitások hibái (ismeretlen textúra, rossz hierarchia).
    pub fn entity_problems(&self, entity: &Entity) -> Vec<String> {
        let mut out = Vec::new();
        if let Err(e) = entity.model.validate() {
            out.push(e);
        }
        for t in entity.model.textures() {
            if self.texture_index(&t).is_none() {
                out.push(format!("nincs `{t}` textúra"));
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
        remove_stale(&src, "vtex", &self.saved_names, |n| self.texture_index(n).is_some())?;
        self.saved_names = self.content.textures.iter().map(|e| e.name.clone()).collect();

        let dir = self.assets.join(ENTITY_DIR);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for e in &self.content.entities {
            let mut model = e.model.clone();
            for clip in &mut model.animations {
                clip.sort();
            }
            write(&dir.join(format!("{}.{ENTITY_EXTENSION}", e.name)), model.to_ron().as_bytes())?;
        }
        remove_stale(&dir, ENTITY_EXTENSION, &self.saved_entities, |n| self.entity_index(n).is_some())?;
        self.saved_entities = self.content.entities.iter().map(|e| e.name.clone()).collect();
        self.export()
    }

    /// Atlaszok, `blocks.txt` és `entities/tiles.txt` a játéknak.
    fn export(&self) -> Result<String, String> {
        let problems: Vec<String> = self.problems().into_iter().filter(|p| p.contains("nincs `") || p.contains("négyzetes")).collect();
        let entity_problems: Vec<String> = self
            .content
            .entities
            .iter()
            .flat_map(|e| self.entity_problems(e).into_iter().map(move |p| format!("`{}`: {p}", e.name)))
            .collect();
        if !problems.is_empty() || !entity_problems.is_empty() {
            return Err(format!("az export nem ment át:\n{}", [problems, entity_problems].concat().join("\n")));
        }
        let baked = bake(&self.content);
        let textures = self.assets.join("textures");
        write_png(&textures.join(format!("{ATLAS}.png")), baked.size, &baked.color)?;
        write_png(&textures.join(format!("{MATERIAL}.png")), baked.size, &baked.material)?;
        write(&self.assets.join("blocks.txt"), baked.file.write(HEADER).as_bytes())?;

        let entities = bake_entities(&self.content);
        write_png(&textures.join(format!("{ENTITY_ATLAS}.png")), entities.size, &entities.color)?;
        write_png(&textures.join(format!("{ENTITY_MATERIAL}.png")), entities.size, &entities.material)?;
        write(&self.assets.join(ENTITY_TILES), entities.file.write(ENTITY_HEADER).as_bytes())?;
        Ok(format!(
            "mentve: {} textúra, {} blokk, {} entitás · atlasz {}x{}, entitás-atlasz {}x{}",
            self.content.textures.len(),
            self.content.blocks.len(),
            self.content.entities.len(),
            baked.size[0],
            baked.size[1],
            entities.size[0],
            entities.size[1],
        ))
    }
}

/// A korábban mentett, azóta törölt nevek fájljainak törlése.
fn remove_stale(dir: &Path, ext: &str, saved: &[String], exists: impl Fn(&str) -> bool) -> Result<(), String> {
    for old in saved.iter().filter(|n| !exists(n)) {
        let path = dir.join(format!("{old}.{ext}"));
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// A kész export memóriában.
pub struct Baked {
    pub size: [u32; 2],
    pub color: Vec<u8>,
    pub material: Vec<u8>,
    pub file: BlockFile,
}

/// A blokkok atlasza: minden textúra, amit blokk használ, vagy amit semmi (hogy a még be nem
/// osztott csempék is a helyükön legyenek); a csak entitásokon használtak nem.
pub fn bake(content: &Content) -> Baked {
    // A Prismek a chunk mesh-be sülnek, ezért a textúráik a blokkok atlaszába kerülnek.
    let prism = |e: &Entity| e.model.kind == f::engine::ModelKind::Prism;
    let entity_only = |name: &str| {
        !content.blocks.iter().any(|b| b.sides.iter().any(|s| s == name))
            && !content.entities.iter().any(|e| prism(e) && e.model.textures().iter().any(|t| t == name))
            && content.entities.iter().any(|e| e.model.textures().iter().any(|t| t == name))
    };
    let entries: Vec<&Entry> = content.textures.iter().filter(|e| !entity_only(&e.name)).collect();
    let (size, color, material, tiles) = bake_atlas(&entries);
    let blocks = content.blocks.iter().map(|b| BlockDef { name: b.name.clone(), sides: b.sides.clone(), liquid: b.liquid, transparent: b.transparent, line: 0 }).collect();
    let file = BlockFile { atlas: ATLAS.into(), material: Some(MATERIAL.into()), tiles, blocks };
    Baked { size, color, material, file }
}

/// Az entitások atlasza: az entitások (a Prismeken kívül) által használt textúrák.
pub fn bake_entities(content: &Content) -> Baked {
    let used: Vec<String> =
        content.entities.iter().filter(|e| e.model.kind != f::engine::ModelKind::Prism).flat_map(|e| e.model.textures()).collect();
    let entries: Vec<&Entry> = content.textures.iter().filter(|e| used.contains(&e.name)).collect();
    let (size, color, material, tiles) = bake_atlas(&entries);
    let file = BlockFile { atlas: ENTITY_ATLAS.into(), material: Some(ENTITY_MATERIAL.into()), tiles, blocks: Vec::new() };
    Baked { size, color, material, file }
}

/// Textúrák egy atlaszba: méret, szín, anyag, csempék. Az animált textúra minden képkockája külön
/// raszterizálódik, és függőlegesen egymás alá kerül; a csempe téglalapja az első kocka.
fn bake_atlas(entries: &[&Entry]) -> ([u32; 2], Vec<u8>, Vec<u8>, Vec<TileDef>) {
    let frames: Vec<Vec<Maps>> = entries
        .iter()
        .map(|e| match &e.tex.animation {
            Some(anim) => (0..anim.frames()).map(|k| rasterize(&e.tex.posed(anim.frame_time(k)), 1)).collect(),
            None => vec![rasterize(&e.tex, 1)],
        })
        .collect();
    let sizes: Vec<[u32; 2]> = frames.iter().map(|f| [f[0].width, f[0].height * f.len() as u32]).collect();
    let packing = pack::pack(&sizes);
    let [w, h] = packing.size;
    let mut color = vec![0u8; (w * h * 4) as usize];
    let mut material: Vec<u8> = [128, 128, 0, 0].repeat((w * h) as usize);
    let mut tiles = Vec::new();

    for ((entry, frames), [x0, y0]) in entries.iter().zip(&frames).zip(&packing.positions) {
        let first = &frames[0];
        for (k, m) in frames.iter().enumerate() {
            let (src_color, src_material) = (m.color_rgba(), m.material_rgba());
            let row_bytes = (m.width * 4) as usize;
            for row in 0..m.height as usize {
                let src = row * row_bytes..(row + 1) * row_bytes;
                let dst = (((y0 + k as u32 * m.height + row as u32) * w + x0) * 4) as usize;
                color[dst..dst + row_bytes].copy_from_slice(&src_color[src.clone()]);
                material[dst..dst + row_bytes].copy_from_slice(&src_material[src]);
            }
        }
        let levels = frames.iter().map(|m| m.levels()).max().unwrap_or(0);
        let rect = TileRect { min: [*x0, *y0].into(), max: [x0 + first.width - 1, y0 + first.height - 1].into() };
        let pom = (levels > 0).then_some(Pom { levels, depth: entry.tex.depth });
        let animated = entry.tex.animation.as_ref().map(|a| (frames.len() as u32, a.fps));
        let material = TileMaterial {
            normal: frames.iter().any(|m| m.has_normals()),
            pom,
            emissive: frames.iter().any(|m| m.has_emissive()),
            frames: animated.map_or(0, |a| a.0),
            fps: animated.map_or(0.0, |a| a.1),
        };
        tiles.push(TileDef { name: entry.name.clone(), rect, material, line: 0 });
    }
    (packing.size, color, material, tiles)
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
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_png(path: &Path, [w, h]: [u32; 2], rgba: &[u8]) -> Result<(), String> {
    image::save_buffer(path, rgba, w, h, image::ColorType::Rgba8).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use f::engine::{Cube, Part};

    #[test]
    fn finds_enum_in_blocks_macro() {
        let text = "use f::blocks;\nblocks! {\n    pub enum Blocks { Grass, Gravel,\n Stone }\n}\nmacro_rules! blocks { () => {} }";
        assert_eq!(enum_in_macro(text), ["Grass", "Gravel", "Stone"]);
    }

    #[test]
    fn bake_writes_tiles_and_materials() {
        let mut flat = Texture::with_background([32, 32], [1, 2, 3, 255]);
        flat.shapes[0].depth = None;
        let mut deep = Texture::with_background([64, 64], [9, 9, 9, 255]);
        let mut pit = super::super::shape::Shape::rect("pit", egui::Rect::from_min_max(egui::pos2(8.0, 8.0), egui::pos2(16.0, 16.0)));
        pit.depth = Some(2);
        deep.shapes.push(pit);
        let content = Content {
            textures: vec![Entry { name: "deep".into(), tex: deep }, Entry { name: "flat".into(), tex: flat }],
            blocks: vec![Block { name: "Stone".into(), sides: std::array::from_fn(|i| if i == 0 { "deep" } else { "flat" }.into()), liquid: false, transparent: false }],
            entities: Vec::new(),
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

    #[test]
    fn animated_textures_bake_a_frame_strip() {
        use crate::doc::TexAnim;
        let mut tex = Texture::with_background([8, 8], [10, 20, 30, 255]);
        let mut anim = TexAnim::new();
        anim.fps = 4.0;
        anim.clip.length = 1.0;
        tex.animation = Some(anim);
        let content = Content { textures: vec![Entry { name: "viz".into(), tex }], blocks: Vec::new(), entities: Vec::new() };
        let baked = bake(&content);
        let tile = &baked.file.tiles[0];
        assert_eq!((tile.material.frames, tile.material.fps), (4, 4.0));
        assert_eq!(tile.rect.size(), bevy_math::UVec2::new(8, 8), "a téglalap az első kocka");
        assert!(baked.size[1] >= 8 * 4, "a csík minden kockája belefér: {:?}", baked.size);
        let parsed = BlockFile::parse(&baked.file.write(HEADER)).unwrap();
        assert_eq!(parsed.tiles[0].material.frames, 4);
    }

    #[test]
    fn entity_textures_get_their_own_atlas() {
        let mut part = Part::new("test", None, [0.0; 3]);
        part.cubes.push(Cube::new([0.0; 3], [8.0, 4.0, 2.0], "bor"));
        let content = Content {
            textures: vec![
                Entry { name: "bor".into(), tex: Texture::with_background([8, 4], [5, 6, 7, 255]) },
                Entry { name: "ko".into(), tex: Texture::with_background([16, 16], [1, 1, 1, 255]) },
            ],
            blocks: Vec::new(),
            entities: vec![Entity { name: "malac".into(), model: EntityModel { parts: vec![part], ..Default::default() } }],
        };
        let entities = bake_entities(&content);
        assert_eq!(entities.file.tiles.len(), 1);
        assert_eq!(entities.file.tiles[0].rect.size(), bevy_math::UVec2::new(8, 4), "nem négyzetes csempe");
        let parsed = BlockFile::parse(&entities.file.write(ENTITY_HEADER)).unwrap();
        assert_eq!(parsed.tiles[0].name, "bor");
        assert_eq!(bake(&content).file.tiles.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["ko"], "a blokk-atlaszban nincs");
    }
}
