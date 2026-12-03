//! A `blocks.txt` szintaxisa: beolvasás és kiírás, a játék enumja és a képek nélkül.
//! Formátum: lásd a `blocks` modult.

use super::{Side, TileRect};
use bevy_math::UVec2;

/// A feldolgozott, de még nem ellenőrzött `blocks.txt`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockFile {
    /// A színatlasz neve (`textures/<név>.png`).
    pub atlas: String,
    /// Az anyag-atlasz neve (normal + mélység), ha van.
    pub material: Option<String>,
    pub tiles: Vec<TileDef>,
    pub blocks: Vec<BlockDef>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TileDef {
    pub name: String,
    pub rect: TileRect,
    pub material: TileMaterial,
    /// A sor száma a fájlban (hibaüzenetekhez); kódból létrehozva 0.
    pub line: usize,
}

/// A csempe anyaga: mit olvas a shader az anyag-atlaszból.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TileMaterial {
    pub normal: bool,
    pub pom: Option<Pom>,
    /// Világító részei vannak (anyag-atlasz A = erősség): ott a saját színe látszik, fénytől függetlenül.
    pub emissive: bool,
    /// Animált csempe: ennyi képkocka, függőlegesen egymás alatt az atlaszban (a `rect` az első).
    /// 0 vagy 1: nem animált.
    pub frames: u32,
    /// Másodpercenként hány képkocka (animált csempénél).
    pub fps: f32,
}

impl TileMaterial {
    /// Az alapértelmezett képkocka-sebesség.
    pub const DEFAULT_FPS: f32 = 8.0;
    pub const MAX_FRAMES: u32 = 255;

    pub fn is_animated(&self) -> bool {
        self.frames > 1
    }
}

/// Parallax occlusion mapping: a mélység szintekre bontva, lépcsőzetesen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pom {
    /// Mélységi szintek száma, 1..=`Pom::MAX_LEVELS`. Ennyi lépésben keres a shader.
    pub levels: u8,
    /// Egy szint mélysége texelben.
    pub depth: f32,
}

impl Pom {
    pub const MAX_LEVELS: u8 = 5;
    pub const DEFAULT_DEPTH: f32 = 2.0;
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockDef {
    pub name: String,
    /// Oldalanként a csempe neve, `Side` szerint indexelve.
    pub sides: [String; 6],
    /// `| liquid`: folyadék (víz): nem tömör, nem takar, nem kerül a chunk meshbe; a lapjait a
    /// játék adja a `WaterSurfaceRenderer`-nek.
    pub liquid: bool,
    /// `| transparent`: kivágott (alfa-átlátszó) csempe, pl. lomb: nem takarja a szomszédos oldalakat, de
    /// tömör az ütközésnek; két azonos átlátszó blokk között nincs oldal.
    pub transparent: bool,
    pub line: usize,
}

impl BlockFile {
    /// A szöveg feldolgozása. Minden hibát összegyűjt, soronként egyet (`sor N: ...`).
    pub fn parse(text: &str) -> Result<Self, Vec<String>> {
        let mut file = BlockFile::default();
        let mut errors = Vec::new();
        let mut has_header = false;

        #[derive(PartialEq)]
        enum Section {
            None,
            Tiles,
            Blocks,
        }
        let mut section = Section::None;

        for (i, raw) in text.lines().enumerate() {
            let line = i + 1;
            let content = raw.split('#').next().unwrap().trim();
            if content.is_empty() {
                continue;
            }
            let Some((key, rest)) = content.split_once(':') else {
                errors.push(format!("sor {line}: hiányzik a `:` (`név: ...`)"));
                continue;
            };
            let (key, rest) = (key.trim(), rest.trim());

            if key == "tiles" {
                if has_header {
                    errors.push(format!("sor {line}: csak egy `tiles:` szekció lehet"));
                } else {
                    match parse_header(rest) {
                        Ok((atlas, material)) => (file.atlas, file.material) = (atlas, material),
                        Err(e) => errors.push(format!("sor {line}: {e}")),
                    }
                    has_header = true;
                }
                section = Section::Tiles;
                continue;
            }
            if key == "blocks" {
                if !rest.is_empty() {
                    errors.push(format!("sor {line}: a `blocks:` sorban nem lehet más"));
                }
                section = Section::Blocks;
                continue;
            }

            let result = match section {
                Section::None => Err("`tiles:` vagy `blocks:` szekción kívül".to_string()),
                Section::Tiles => parse_tile(key, rest, line).map(|t| file.tiles.push(t)),
                Section::Blocks => parse_block(rest)
                    .map(|(sides, liquid, transparent)| file.blocks.push(BlockDef { name: key.to_string(), sides, liquid, transparent, line }))
                    .map_err(|e| format!("`{key}`: {e}")),
            };
            if let Err(e) = result {
                errors.push(format!("sor {line}: {e}"));
            }
        }
        if !has_header {
            errors.push("hiányzik a `tiles: <atlasz>` sor".into());
        }
        if errors.is_empty() { Ok(file) } else { Err(errors) }
    }

    /// Visszaírás szövegbe. A `parse` ugyanezt adja vissza (a sorszámokat kivéve);
    /// a megjegyzések nem maradnak meg, a `header` kerül a fájl elejére.
    pub fn write(&self, header: &str) -> String {
        let mut out = String::new();
        for line in header.lines() {
            out += &format!("# {line}\n");
        }
        out += &format!("tiles: {}", self.atlas);
        if let Some(material) = &self.material {
            out += &format!(", {material}");
        }
        out += "\n";
        let width = self.tiles.iter().map(|t| t.name.len()).max().unwrap_or(0) + 1;
        for t in &self.tiles {
            let r = t.rect;
            out += &format!("{:width$} {}, {}, {}, {}", format!("{}:", t.name), r.min.x, r.min.y, r.max.x, r.max.y);
            if t.material.normal {
                out += ", normal";
            }
            if let Some(pom) = t.material.pom {
                out += &format!(", pom {}", pom.levels);
                if pom.depth != Pom::DEFAULT_DEPTH {
                    out += &format!(", depth {}", pom.depth);
                }
            }
            if t.material.emissive {
                out += ", emissive";
            }
            if t.material.is_animated() {
                out += &format!(", frames {}", t.material.frames);
                if t.material.fps != TileMaterial::DEFAULT_FPS {
                    out += &format!(", fps {}", t.material.fps);
                }
            }
            out += "\n";
        }
        out += "\nblocks:\n";
        let width = self.blocks.iter().map(|b| b.name.len()).max().unwrap_or(0) + 1;
        for b in &self.blocks {
            let flags = format!("{}{}", if b.liquid { " | liquid" } else { "" }, if b.transparent { " | transparent" } else { "" });
            out += &format!("{:width$} {}{flags}\n", format!("{}:", b.name), write_sides(&b.sides));
        }
        out
    }
}

/// `blocks` vagy `blocks, blocks_mat`.
fn parse_header(rest: &str) -> Result<(String, Option<String>), String> {
    let names: Vec<&str> = rest.split(',').map(str::trim).collect();
    let valid = |n: &&str| !n.is_empty() && !n.contains(char::is_whitespace);
    match names.as_slice() {
        [atlas] if valid(atlas) => Ok((atlas.to_string(), None)),
        [atlas, material] if valid(atlas) && valid(material) => Ok((atlas.to_string(), Some(material.to_string()))),
        _ => Err("a `tiles:` után az atlasz neve kell, utána opcionálisan az anyag-atlaszé (`tiles: blocks, blocks_mat`)".into()),
    }
}

/// `x1, y1, x2, y2` és utána az anyag: `normal`, `pom N`, `depth D`, `emissive`, `frames N`, `fps F`.
fn parse_tile(name: &str, rest: &str, line: usize) -> Result<TileDef, String> {
    let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
    let nums: Vec<u32> = parts.iter().take(4).filter_map(|s| s.parse().ok()).collect();
    let [x1, y1, x2, y2] = nums[..] else {
        return Err(format!("a `{name}` csempéhez 4 szám kell: x1, y1, x2, y2"));
    };
    if x1 > x2 || y1 > y2 {
        return Err(format!("`{name}`: x1 <= x2 és y1 <= y2 kell"));
    }

    let mut material = TileMaterial::default();
    let mut depth = None;
    let mut fps = None;
    for part in &parts[4..] {
        let mut words = part.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some("normal"), None, _) => material.normal = true,
            (Some("emissive"), None, _) => material.emissive = true,
            (Some("frames"), Some(n), None) => match n.parse::<u32>() {
                Ok(frames @ 2..=TileMaterial::MAX_FRAMES) => material.frames = frames,
                _ => return Err(format!("`{name}`: a `frames` után 2..={} kell", TileMaterial::MAX_FRAMES)),
            },
            (Some("fps"), Some(f), None) => match f.parse::<f32>() {
                Ok(f) if f > 0.0 && f <= 1000.0 => fps = Some(f),
                _ => return Err(format!("`{name}`: az `fps` után pozitív szám kell")),
            },
            (Some("pom"), Some(n), None) => match n.parse::<u8>() {
                Ok(levels @ 1..=Pom::MAX_LEVELS) => {
                    material.pom = Some(Pom { levels, depth: Pom::DEFAULT_DEPTH })
                }
                _ => return Err(format!("`{name}`: a `pom` után 1..={} szint kell", Pom::MAX_LEVELS)),
            },
            (Some("depth"), Some(d), None) => match d.parse::<f32>() {
                Ok(d) if d > 0.0 && d.is_finite() => depth = Some(d),
                _ => return Err(format!("`{name}`: a `depth` után pozitív szám kell (texel)")),
            },
            _ => return Err(format!("`{name}`: ismeretlen anyag: `{part}` (normal, pom N, depth D, emissive, frames N, fps F)")),
        }
    }
    match (&mut material.pom, depth) {
        (Some(pom), Some(d)) => pom.depth = d,
        (None, Some(_)) => return Err(format!("`{name}`: a `depth` csak `pom` mellett értelmes")),
        _ => {}
    }
    match (material.is_animated(), fps) {
        (true, f) => material.fps = f.unwrap_or(TileMaterial::DEFAULT_FPS),
        (false, Some(_)) => return Err(format!("`{name}`: az `fps` csak `frames` mellett értelmes")),
        (false, None) => {}
    }
    let rect = TileRect { min: UVec2::new(x1, y1), max: UVec2::new(x2, y2) };
    Ok(TileDef { name: name.to_string(), rect, material, line })
}

/// Egy blokk sora: az oldalak, utána opcionálisan `| liquid`, `| transparent` (jelzők `|`-lal elválasztva).
fn parse_block(rest: &str) -> Result<([String; 6], bool, bool), String> {
    let (sides, flags) = match rest.split_once('|') {
        Some((sides, flags)) => (sides, flags),
        None => (rest, ""),
    };
    let (mut liquid, mut transparent) = (false, false);
    for flag in flags.split(|c: char| c == '|' || c == ',').map(str::trim).filter(|f| !f.is_empty()) {
        match flag {
            "liquid" => liquid = true,
            "transparent" => transparent = true,
            other => return Err(format!("ismeretlen jelző: `{other}` (van: liquid, transparent)")),
        }
    }
    Ok((parse_sides(sides)?, liquid, transparent))
}

/// `grass` vagy `t: grass_top, nsew: grass_side, b: dirt`.
fn parse_sides(rest: &str) -> Result<[String; 6], String> {
    if !rest.contains(':') {
        let name = rest.trim();
        if name.is_empty() || name.contains(',') {
            return Err("egy csempenév, vagy `oldalak: csempe` párok kellenek".into());
        }
        return Ok(std::array::from_fn(|_| name.to_string()));
    }

    let mut sides: [Option<String>; 6] = Default::default();
    for part in rest.split(',') {
        let Some((letters, tile)) = part.split_once(':') else {
            return Err(format!("`{}`: `oldalak: csempe` alak kell", part.trim()));
        };
        let (letters, tile) = (letters.trim(), tile.trim());
        if letters.is_empty() {
            return Err("hiányzó oldalbetűk (t b n s e w)".into());
        }
        if tile.is_empty() {
            return Err(format!("`{letters}`: hiányzik a csempe neve"));
        }
        for c in letters.chars() {
            let side = Side::from_letter(c).ok_or_else(|| format!("ismeretlen oldal: `{c}` (t b n s e w)"))?;
            if sides[side as usize].replace(tile.to_string()).is_some() {
                return Err(format!("a(z) `{c}` oldal kétszer van megadva"));
            }
        }
    }

    let missing: String = Side::ALL.iter().filter(|s| sides[**s as usize].is_none()).map(|s| s.letter()).collect();
    if !missing.is_empty() {
        return Err(format!("hiányzó oldalak: {missing}"));
    }
    Ok(sides.map(Option::unwrap))
}

/// A `parse_sides` fordítottja: azonos csempéjű oldalak egy csoportban, az első előfordulás sorrendjében.
fn write_sides(sides: &[String; 6]) -> String {
    if sides.iter().all(|s| *s == sides[0]) {
        return sides[0].clone();
    }
    let mut groups: Vec<(String, &str)> = Vec::new();
    for (side, tile) in Side::ALL.iter().zip(sides) {
        match groups.iter_mut().find(|(_, t)| *t == tile) {
            Some((letters, _)) => letters.push(side.letter()),
            None => groups.push((side.letter().to_string(), tile)),
        }
    }
    groups.iter().map(|(letters, tile)| format!("{letters}: {tile}")).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn animated_tiles_round_trip() {
        let text = "tiles: a\nwater: 0, 0, 3, 3, frames 4, fps 6\nlava: 4, 0, 7, 3, frames 3\nstone: 8, 0, 11, 3\nblocks:\nX: water\n";
        let file = super::BlockFile::parse(text).unwrap();
        assert_eq!((file.tiles[0].material.frames, file.tiles[0].material.fps), (4, 6.0));
        assert_eq!((file.tiles[1].material.frames, file.tiles[1].material.fps), (3, super::TileMaterial::DEFAULT_FPS));
        assert!(!file.tiles[2].material.is_animated());
        let again = super::BlockFile::parse(&file.write("h")).unwrap();
        assert_eq!(again.tiles[0].material, file.tiles[0].material);
        assert!(super::BlockFile::parse("tiles: a\nw: 0, 0, 3, 3, fps 4\nblocks:\n").is_err());
    }

    #[test]
    fn liquid_flag_round_trips() {
        let text = "tiles: a\nwater: 0, 0, 3, 3\nblocks:\nWater: water | liquid\nStone: water\n";
        let file = super::BlockFile::parse(text).unwrap();
        assert!(file.blocks[0].liquid && !file.blocks[1].liquid);
        let again = super::BlockFile::parse(&file.write("h")).unwrap();
        assert!(again.blocks[0].liquid && !again.blocks[1].liquid);
        assert!(super::BlockFile::parse("tiles: a\nblocks:\nX: w | gas\n").unwrap_err()[0].contains("jelző"));
    }

    use super::*;

    const TEXT: &str = "
        tiles: blocks, blocks_mat
        top:  0, 0, 63, 63, normal
        side: 64, 0, 127, 63, normal, pom 3, depth 1.5   # megjegyzés
        flat: 0, 64, 63, 127, pom 5, emissive

        blocks:
        Grass: t: top, nsew: side, b: flat
        Stone: side
    ";

    #[test]
    fn parses_header_tiles_and_materials() {
        let file = BlockFile::parse(TEXT).unwrap();
        assert_eq!(file.atlas, "blocks");
        assert_eq!(file.material.as_deref(), Some("blocks_mat"));
        assert_eq!(file.tiles.len(), 3);
        assert_eq!(file.tiles[0].material, TileMaterial { normal: true, pom: None, emissive: false, ..Default::default() });
        assert_eq!(file.tiles[1].material.pom, Some(Pom { levels: 3, depth: 1.5 }));
        assert_eq!(file.tiles[2].material, TileMaterial { normal: false, pom: Some(Pom { levels: 5, depth: 2.0 }), emissive: true, ..Default::default() });
        assert_eq!(file.tiles[1].rect.size(), UVec2::new(64, 64));
        assert_eq!(file.blocks[0].sides[Side::Top as usize], "top");
        assert_eq!(file.blocks[0].sides[Side::Bottom as usize], "flat");
        assert_eq!(file.blocks[0].sides[Side::West as usize], "side");
        assert_eq!(file.blocks[1].line, 9);
    }

    #[test]
    fn write_round_trips() {
        let file = BlockFile::parse(TEXT).unwrap();
        let text = file.write("generált");
        assert!(text.starts_with("# generált\n"), "{text}");
        assert!(text.contains("Grass: t: top, b: flat, nsew: side"), "{text}");
        let mut again = BlockFile::parse(&text).unwrap();
        // A sorszámokon kívül minden ugyanaz.
        let mut original = file;
        for t in original.tiles.iter_mut().chain(again.tiles.iter_mut()) {
            t.line = 0;
        }
        for b in original.blocks.iter_mut().chain(again.blocks.iter_mut()) {
            b.line = 0;
        }
        assert_eq!(original, again);
    }

    #[test]
    fn reports_syntax_errors() {
        let text = "
            tiles: a, b, c
            x: 1, 2, 3
            y: 0, 0, 1, 1, pom 6
            z: 0, 0, 1, 1, depth 2
            w: 0, 0, 1, 1, shiny
            blocks:
            Grass: t: a, nsw: a
            Stone: tt: a, bnsew: a
        ";
        let all = BlockFile::parse(text).unwrap_err().join("\n");
        for needle in ["anyag-atlasz", "4 szám", "1..=5", "csak `pom` mellett", "ismeretlen anyag", "hiányzó oldalak: be", "kétszer van megadva"] {
            assert!(all.contains(needle), "{needle}: {all}");
        }
    }
}
