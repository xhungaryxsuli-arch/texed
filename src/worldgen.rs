//! A világ generálása (játéklogika, nem az engine része): zajból épített, végtelenül folytatható
//! domborzat. A magasságot kontinens-zaj (tenger és szárazföld), hegység-zaj (gerincek) és dombok adják,
//! tartomány-torzítással (szerves partvonal); az éghajlat (hőmérséklet, csapadék) dönti el a biomot
//! (sivatag, rét, erdő, tajga, hegy, hó), a felszín anyagát és a fákat. Barlangok: 3D-zajból kivájt
//! alagutak és üregek. A fák koronásak (tölgy: gömbkorona, lucfenyő: kúp), és a chunkhatárokon át is
//! folytatódnak: minden chunk kiszámolja a környező fák (rácsra jitterelt, a világpozícióból hash-elt)
//! rá eső részét, így a generálás sorrendtől és szálaktól független.

use crate::Blocks;
use bevy_math::{IVec2, IVec3, UVec3, Vec3, ivec3, vec3};
use f::engine::*;
use std::sync::Arc;

/// A tenger szintje: a legfelső víz-blokk y-ja.
pub const SEA_LEVEL: i32 = 36;
/// A világ magassága chunkokban (y = 0..160).
pub const CHUNK_LAYERS: i32 = 5;
/// Egy fa-rács cellájának oldala.
const TREE_CELL: i32 = 6;
/// A fák koronájának legnagyobb vízszintes kiterjedése a törzstől.
const CROWN_REACH: i32 = 4;

/// A demó Prism- és BlockEntity-modelljei (a `PrismId` / `ModelId` olcsó, `Copy`, így a generátor viheti).
#[derive(Clone, Copy)]
pub struct Props {
    pub log: PrismId,
    pub pole: PrismId,
    pub slab_grass: PrismId,
    pub slab_stone: PrismId,
    pub workbench: ModelId,
}

impl Props {
    pub fn find(blocks: &ChunkRenderer, entities: &EntityRenderer) -> Option<Self> {
        let missing = |name: &str| eprintln!("[props] nincs `{name}` modell (assets/entities/{name}.ent)");
        let prism = |name: &str| {
            blocks.prism(name).or_else(|| {
                missing(name);
                None
            })
        };
        Some(Self {
            log: prism("log")?,
            pole: prism("pole")?,
            slab_grass: prism("slab_grass")?,
            slab_stone: prism("slab_stone")?,
            workbench: entities.model("workbench").or_else(|| {
                missing("workbench");
                None
            })?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Biome {
    Ocean,
    Beach,
    Desert,
    Plains,
    Forest,
    Taiga,
    Mountain,
    Peak,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    /// A legfelső tömör blokk y-ja.
    pub height: i32,
    pub biome: Biome,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TreeKind {
    Oak,
    Spruce,
}

#[derive(Clone, Copy, Debug)]
struct Tree {
    x: i32,
    z: i32,
    /// A talajt adó (legfelső tömör) blokk y-ja; a törzs fölötte kezdődik.
    ground: i32,
    kind: TreeKind,
    trunk: i32,
    radius: f32,
}

pub struct WorldGen {
    noise: Noise,
    seed: u32,
    props: Option<Props>,
    spawn: IVec2,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl WorldGen {
    pub fn new(seed: u32, props: Option<Props>) -> Self {
        let mut world = Self { noise: Noise::new(seed), seed, props, spawn: IVec2::ZERO };
        world.spawn = world.find_spawn();
        world
    }

    /// A játékos kezdőoszlopa: az origóhoz legközelebbi rét vagy erdő, mérsékelt magasságban.
    pub fn spawn(&self) -> IVec2 {
        self.spawn
    }

    fn find_spawn(&self) -> IVec2 {
        for r in 0..80 {
            let radius = r * 8;
            let steps = (r * 6).max(1);
            for i in 0..steps {
                let a = i as f32 / steps as f32 * std::f32::consts::TAU;
                let (x, z) = ((a.cos() * radius as f32) as i32, (a.sin() * radius as f32) as i32);
                let c = self.column(x, z);
                if matches!(c.biome, Biome::Plains | Biome::Forest) && (SEA_LEVEL + 4..=72).contains(&c.height) {
                    return IVec2::new(x, z);
                }
            }
        }
        IVec2::ZERO
    }

    /// A domborzat pontos magassága (lebegőpontos) egy oszlopban.
    pub fn height_f(&self, x: f32, z: f32) -> f32 {
        let n = &self.noise;
        // Tartomány-torzítás: szerves, nem rács-szerű partvonalak.
        let wx = x + 60.0 * n.fbm2(x * 0.0035 + 50.0, z * 0.0035, 3);
        let wz = z + 60.0 * n.fbm2(x * 0.0035, z * 0.0035 + 70.0, 3);
        let continent = n.fbm2(wx * 0.0013, wz * 0.0013, 5);
        let land = smoothstep(-0.02, 0.3, continent);
        let mut h = SEA_LEVEL as f32 + 3.0 + continent * 46.0;
        h += n.fbm2(wx * 0.011, wz * 0.011, 4) * (3.5 + 11.0 * land);
        // Hegységek: gerincek, csak a szárazföld belsejében.
        let ridge = n.ridged2(wx * 0.0042 + 9.0, wz * 0.0042, 5);
        let m = smoothstep(0.2, 0.62, ridge) * smoothstep(0.0, 0.3, continent);
        h += m * m * 82.0;
        h.clamp(3.0, (CHUNK_LAYERS * CHUNK_SIZE as i32 - 8) as f32)
    }

    /// Hőmérséklet és csapadék (-1..1).
    fn climate(&self, x: f32, z: f32) -> (f32, f32) {
        let n = &self.noise;
        // A fraktál átlaga nulla körül kicsi: felnagyítjuk, hogy a biomok ténylegesen váltakozzanak.
        (
            (n.fbm2(x * 0.0022 + 300.0, z * 0.0022 - 120.0, 3) * 1.8).clamp(-1.0, 1.0),
            (n.fbm2(x * 0.0026 - 800.0, z * 0.0026 + 500.0, 3) * 1.8).clamp(-1.0, 1.0),
        )
    }

    fn biome_for(&self, x: i32, z: i32, height: i32) -> Biome {
        if height <= SEA_LEVEL {
            return Biome::Ocean;
        }
        if height >= 106 {
            return Biome::Peak;
        }
        if height >= 84 {
            return Biome::Mountain;
        }
        if height <= SEA_LEVEL + 1 {
            return Biome::Beach;
        }
        let (t, u) = self.climate(x as f32, z as f32);
        if t > 0.2 && u < 0.08 {
            Biome::Desert
        } else if t < -0.22 {
            Biome::Taiga
        } else if u > 0.02 {
            Biome::Forest
        } else {
            Biome::Plains
        }
    }

    pub fn column(&self, x: i32, z: i32) -> Column {
        let height = self.height_f(x as f32, z as f32) as i32;
        Column { height, biome: self.biome_for(x, z, height) }
    }

    pub fn height(&self, x: i32, z: i32) -> i32 {
        self.height_f(x as f32, z as f32) as i32
    }

    /// A streameléshez: egy chunk-oszlop tartott chunk-y tartománya (a felszín és a fák magasságáig).
    pub fn column_chunks(&self, column: IVec2) -> (i32, i32) {
        let size = CHUNK_SIZE as i32;
        let mut top = SEA_LEVEL;
        for dz in 0..=4 {
            for dx in 0..=4 {
                let h = self.height(column.x * size + dx * size / 4, column.y * size + dz * size / 4);
                top = top.max(h + 12);
            }
        }
        (0, (top / size).min(CHUNK_LAYERS - 1))
    }

    /// A felszín anyaga egy oszlopban (a `depth`: a felszín alatti mélység, 0 a legfelső).
    fn ground_block(&self, biome: Biome, x: i32, z: i32, y: i32, height: i32) -> Blocks {
        let depth = height - y;
        let r = hash3(x, y, z, self.seed ^ 0x6b);
        match biome {
            Biome::Ocean | Biome::Beach | Biome::Desert => {
                // A mély tengerfenék kavicsos.
                if biome == Biome::Ocean && height < SEA_LEVEL - 6 && r % 3 == 0 {
                    Blocks::Gravel
                } else if depth < 4 {
                    Blocks::Sand
                } else {
                    Blocks::Stone
                }
            }
            Biome::Plains | Biome::Forest | Biome::Taiga => match depth {
                0 => Blocks::Grass,
                1..=3 => Blocks::Dirt,
                _ => Blocks::Stone,
            },
            Biome::Mountain => {
                if depth == 0 && r % 5 == 0 { Blocks::Gravel } else { Blocks::Stone }
            }
            Biome::Peak => {
                if depth < 2 { Blocks::Snow } else { Blocks::Stone }
            }
        }
    }

    /// Barlang-e a cellában (3D-zajból: alagutak és üregek). A felszín közelében nincs.
    fn cave(&self, x: i32, y: i32, z: i32, height: i32) -> bool {
        if y < 8 || y > height - 6 {
            return false;
        }
        let (fx, fy, fz) = (x as f32, y as f32, z as f32);
        let n = &self.noise;
        // Két zaj nullszintjének metszete: kanyargó alagutak.
        let a = n.perlin3(fx * 0.022, fy * 0.034, fz * 0.022);
        let b = n.perlin3(fx * 0.022 + 100.0, fy * 0.034 + 50.0, fz * 0.022 - 70.0);
        if a * a + b * b < 0.006 {
            return true;
        }
        // Nagy üregek a mélyben.
        y < 46 && n.perlin3(fx * 0.012 - 40.0, fy * 0.02, fz * 0.012 + 20.0) > 0.52
    }

    fn tree_in_cell(&self, cx: i32, cz: i32) -> Option<Tree> {
        let r = hash2(cx, cz, self.seed ^ 0x7ee5);
        let (jx, jz) = (1 + (r % 4) as i32, 1 + ((r >> 8) % 4) as i32);
        let (x, z) = (cx * TREE_CELL + jx, cz * TREE_CELL + jz);
        let column = self.column(x, z);
        let chance = match column.biome {
            Biome::Forest => 0.82,
            Biome::Taiga => 0.55,
            Biome::Plains => 0.07,
            _ => return None,
        };
        if unit(hash2(cx, cz, self.seed ^ 0x51)) >= chance {
            return None;
        }
        let pick = (r >> 16) % 4;
        let (kind, trunk, radius) = match column.biome {
            Biome::Taiga => (TreeKind::Spruce, 7 + pick as i32, 0.0),
            _ => (TreeKind::Oak, 4 + (pick % 3) as i32, 2.4 + (pick % 2) as f32 * 0.7),
        };
        Some(Tree { x, z, ground: column.height, kind, trunk, radius })
    }

    /// A fa blokkja egy világ-cellában, ha oda esik.
    fn tree_block(&self, t: &Tree, wx: i32, wy: i32, wz: i32) -> Option<Blocks> {
        let (dx, dz, dy) = ((wx - t.x) as f32, (wz - t.z) as f32, wy - t.ground);
        if dx == 0.0 && dz == 0.0 && dy >= 1 && dy <= t.trunk {
            return Some(Blocks::Log);
        }
        let hole = |edge: bool| edge && hash3(wx, wy, wz, self.seed ^ 0x1eaf) % 7 == 0;
        match t.kind {
            TreeKind::Oak => {
                // Gömbkorona a törzs tetején, kissé lapítva.
                let cy = (t.trunk - 1) as f32;
                let d2 = dx * dx + dz * dz + (dy as f32 - cy - 0.5).powi(2) * 1.35;
                let r2 = t.radius * t.radius;
                (d2 <= r2 && !hole(d2 > (t.radius - 1.0).powi(2))).then_some(Blocks::Leaves)
            }
            TreeKind::Spruce => {
                // Kúp: alul széles, fölfelé szűkül, a rétegek váltakozva szűkebbek.
                let top = t.trunk + 2;
                if dy < 3 || dy > top {
                    return None;
                }
                let mut radius = (top - dy) as f32 * 0.36 + 0.4;
                if dy % 2 == 0 {
                    radius -= 0.7;
                }
                let r2 = radius.max(0.0).powi(2) + 0.3;
                (dx * dx + dz * dz <= r2 && !hole(dx * dx + dz * dz > r2 - 1.4)).then_some(Blocks::Leaves)
            }
        }
    }

    /// Egy chunk tartalma: terep, barlangok, tenger, fák, díszek.
    pub fn generate(&self, chunk: &mut Chunk) {
        let size = CHUNK_SIZE as i32;
        let origin = chunk.origin();
        // Az oszlopok magassága és biomja egyszer.
        let mut columns = Vec::with_capacity((size * size) as usize);
        for z in 0..size {
            for x in 0..size {
                columns.push(self.column(origin.x + x, origin.z + z));
            }
        }
        for z in 0..size {
            for x in 0..size {
                let c = columns[(z * size + x) as usize];
                for y in 0..size {
                    let wy = origin.y + y;
                    let block = if wy == 0 {
                        Blocks::Stone
                    } else if wy <= c.height {
                        if self.cave(origin.x + x, wy, origin.z + z, c.height) {
                            continue;
                        }
                        self.ground_block(c.biome, origin.x + x, origin.z + z, wy, c.height)
                    } else if wy <= SEA_LEVEL {
                        Blocks::Water
                    } else {
                        break;
                    };
                    chunk.set(UVec3::new(x as u32, y as u32, z as u32), block);
                }
            }
        }
        self.add_trees(chunk, origin);
        if let Some(props) = self.props {
            self.add_decorations(chunk, origin, &props, &columns);
            self.add_showcase(chunk, &props);
        }
    }

    fn add_trees(&self, chunk: &mut Chunk, origin: IVec3) {
        let size = CHUNK_SIZE as i32;
        let reach = CROWN_REACH;
        let (c0x, c1x) = ((origin.x - reach).div_euclid(TREE_CELL), (origin.x + size + reach).div_euclid(TREE_CELL));
        let (c0z, c1z) = ((origin.z - reach).div_euclid(TREE_CELL), (origin.z + size + reach).div_euclid(TREE_CELL));
        for cz in c0z..=c1z {
            for cx in c0x..=c1x {
                let Some(tree) = self.tree_in_cell(cx, cz) else { continue };
                let top = tree.ground + tree.trunk + 4;
                if top < origin.y || tree.ground + 1 >= origin.y + size {
                    continue;
                }
                for wz in (tree.z - reach).max(origin.z)..=(tree.z + reach).min(origin.z + size - 1) {
                    for wx in (tree.x - reach).max(origin.x)..=(tree.x + reach).min(origin.x + size - 1) {
                        for wy in (tree.ground + 1).max(origin.y)..=top.min(origin.y + size - 1) {
                            let local = UVec3::new((wx - origin.x) as u32, (wy - origin.y) as u32, (wz - origin.z) as u32);
                            // A fa csak levegőbe nő (a terepet nem írja felül); a lomb a törzs mellé is.
                            if !chunk.get(local).is_air() {
                                continue;
                            }
                            if let Some(block) = self.tree_block(&tree, wx, wy, wz) {
                                chunk.set(local, block);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Kidőlt fák (fekvő Prism-rönkök) az erdőkben és kövek a réteken: ezeket Prismek adják.
    fn add_decorations(&self, chunk: &mut Chunk, origin: IVec3, props: &Props, columns: &[Column]) {
        let size = CHUNK_SIZE as i32;
        const CELL: i32 = 12;
        for cz in origin.z.div_euclid(CELL)..=(origin.z + size - 1).div_euclid(CELL) {
            for cx in origin.x.div_euclid(CELL)..=(origin.x + size - 1).div_euclid(CELL) {
                let r = hash2(cx, cz, self.seed ^ 0xd0c);
                let (x, z) = (cx * CELL + (r % 8) as i32, cz * CELL + ((r >> 8) % 8) as i32);
                // Csak a saját chunkunk oszlopaira (a gazdachunk minden díszt kiszámol, a többit a szomszéd).
                if x < origin.x || x >= origin.x + size - 4 || z < origin.z || z >= origin.z + size - 2 {
                    continue;
                }
                let column = columns[((z - origin.z) * size + (x - origin.x)) as usize];
                let roll = unit(r >> 4);
                let y = column.height + 1;
                if y < origin.y || y >= origin.y + size {
                    continue;
                }
                let local = vec3((x - origin.x) as f32, (y - origin.y) as f32, (z - origin.z) as f32);
                match column.biome {
                    Biome::Forest | Biome::Taiga if roll < 0.35 => {
                        // Fekvő rönk 3 blokk hosszan (csak sík talajon).
                        let flat = (0..3).all(|i| self.height(x + i, z) == column.height);
                        if flat && (0..3).all(|i| !self.tree_blocks_cell(x + i, y, z)) {
                            for i in 0..3 {
                                chunk.add_prism(props.log, local + vec3(i as f32, 0.0, 0.0), Side::East);
                            }
                        }
                    }
                    Biome::Plains | Biome::Mountain if roll < 0.3 => {
                        // Kisebb szikla: két fél blokk magas lap egymás mellett, egy a tetejükön.
                        let flat = self.height(x + 1, z) == column.height;
                        if flat {
                            chunk.add_prism(props.slab_stone, local, Side::Top);
                            chunk.add_prism(props.slab_stone, local + vec3(1.0, 0.0, 0.0), Side::Top);
                            chunk.add_prism(props.slab_stone, local + vec3(0.0, 0.5, 0.0), Side::Top);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Van-e fa-blokk (törzs vagy lomb) ezen a cellán (a díszek ne lógjanak bele).
    fn tree_blocks_cell(&self, x: i32, y: i32, z: i32) -> bool {
        let (cx, cz) = (x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL));
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(tree) = self.tree_in_cell(cx + dx, cz + dz)
                    && self.tree_block(&tree, x, y, z).is_some()
                {
                    return true;
                }
            }
        }
        false
    }

    /// A bemutató-lap a kezdőpont mellett: kőlap, rajta félblokkok, rönkök, oszlopok, két munkapad.
    fn showcase_items(&self, props: &Props) -> (IVec3, IVec3, Vec<Placed>) {
        let (x0, z0) = (self.spawn.x + 5, self.spawn.y + 3);
        let y = self.height(x0 + 4, z0 + 5).max(SEA_LEVEL + 1) + 4;
        let mut out = Vec::new();
        for (i, offset) in [0.0, 0.25, 0.5].into_iter().enumerate() {
            let model = if i % 2 == 0 { props.slab_stone } else { props.slab_grass };
            out.push(Placed::Prism(model, vec3((x0 + i as i32) as f32, y as f32 + offset, z0 as f32), Side::Top));
        }
        for (i, facing) in [Side::Top, Side::Bottom, Side::North, Side::South, Side::East, Side::West].into_iter().enumerate() {
            out.push(Placed::Prism(props.log, vec3((x0 + i as i32) as f32, y as f32, (z0 + 3) as f32), facing));
        }
        for (ox, oz) in [(0.1, 0.1), (0.55, 0.2), (0.3, 0.6), (0.7, 0.75)] {
            out.push(Placed::Prism(props.pole, vec3(x0 as f32 + ox, y as f32, (z0 + 6) as f32 + oz), Side::Top));
        }
        out.push(Placed::Block(props.workbench, ivec3(x0, y, z0 + 9)));
        out.push(Placed::Block(props.workbench, ivec3(x0 + 2, y, z0 + 9)));
        (ivec3(x0 - 1, y - 1, z0 - 1), ivec3(x0 + 6, y - 1, z0 + 10), out)
    }

    fn add_showcase(&self, chunk: &mut Chunk, props: &Props) {
        let (min, max, items) = self.showcase_items(props);
        for wx in min.x..=max.x {
            for wz in min.z..=max.z {
                let (pos, local) = world_to_chunk(ivec3(wx, min.y, wz));
                if pos == chunk.pos() {
                    chunk.set(local, Blocks::Stone);
                }
            }
        }
        let origin = chunk.origin().as_vec3();
        for item in items {
            match item {
                Placed::Prism(model, at, facing) => {
                    let local = at - origin;
                    if local.cmpge(Vec3::ZERO).all() && local.cmplt(Vec3::splat(CHUNK_SIZE as f32)).all() {
                        chunk.add_prism(model, local, facing);
                    }
                }
                Placed::Block(model, cell) => {
                    let (pos, local) = world_to_chunk(cell);
                    if pos == chunk.pos() {
                        chunk.add_block_entity(model, local);
                    }
                }
            }
        }
    }
}

/// Egy lerakott dolog világ-koordinátában.
enum Placed {
    /// A doboz legkisebb sarka.
    Prism(PrismId, Vec3, Side),
    Block(ModelId, IVec3),
}

/// A megosztott világ-generátor (a streamer és a játékrendszerek is használják).
#[derive(bevy_ecs::prelude::Resource, Clone)]
pub struct WorldRes(pub Arc<WorldGen>);

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> WorldGen {
        WorldGen::new(2024, None)
    }

    #[test]
    fn terrain_is_varied_with_sea_land_and_mountains() {
        let w = world();
        let (mut ocean, mut land, mut high, mut max_h) = (0, 0, 0, 0);
        for x in (-1500..1500).step_by(30) {
            for z in (-1500..1500).step_by(30) {
                let h = w.height(x, z);
                max_h = max_h.max(h);
                if h <= SEA_LEVEL {
                    ocean += 1;
                } else {
                    land += 1;
                }
                if h >= 84 {
                    high += 1;
                }
            }
        }
        let total = (ocean + land) as f32;
        assert!(ocean as f32 / total > 0.15 && ocean as f32 / total < 0.7, "tenger {ocean} / szárazföld {land}");
        assert!(high > 0, "van hegység (legmagasabb {max_h})");
        assert!(max_h < CHUNK_LAYERS * CHUNK_SIZE as i32, "belefér a világba: {max_h}");
    }

    #[test]
    fn biomes_vary_and_spawn_is_on_land() {
        let w = world();
        let mut seen = std::collections::HashSet::new();
        for x in (-3000..3000).step_by(60) {
            for z in (-3000..3000).step_by(60) {
                seen.insert(format!("{:?}", w.column(x, z).biome));
            }
        }
        assert!(seen.len() >= 6, "{seen:?}");
        let s = w.spawn();
        let c = w.column(s.x, s.y);
        assert!(matches!(c.biome, Biome::Plains | Biome::Forest) && c.height > SEA_LEVEL, "{c:?}");
    }

    #[test]
    fn generation_is_deterministic_and_trees_continue_across_chunk_borders() {
        let w = world();
        // Egy erdős oszlopot keresünk, majd a fa törzsét és koronáját a két szomszéd chunk együtt adja.
        let mut found = None;
        'search: for cx in -200..200 {
            for cz in -200..200 {
                if let Some(t) = w.tree_in_cell(cx, cz)
                    && t.kind == TreeKind::Oak
                    && t.x.rem_euclid(32) >= 29
                {
                    found = Some(t);
                    break 'search;
                }
            }
        }
        let tree = found.expect("van a chunk szélén fa");
        let (pos, _) = world_to_chunk(ivec3(tree.x, tree.ground + 2, tree.z));
        let next = pos + IVec3::X;
        let mut a = Chunks::default();
        let (ha, hb) = (a.load(pos, {
            let w = Arc::new(world());
            move |c| w.generate(c)
        }), a.load(next, {
            let w = Arc::new(world());
            move |c| w.generate(c)
        }));
        a.generate_pending();
        let leaves_next = a.get(hb).unwrap().blocks().iter().filter(|b| **b == BlockId::from(Blocks::Leaves)).count();
        let trunk = a.block(ivec3(tree.x, tree.ground + 2, tree.z));
        assert_eq!(trunk, Blocks::Log.into(), "a törzs ott áll, ahol a fa");
        assert!(leaves_next > 0, "a korona átnyúlik a szomszéd chunkba");
        // Ugyanaz újra: azonos blokkok.
        let mut b = Chunks::default();
        let hc = b.load(pos, {
            let w = Arc::new(world());
            move |c| w.generate(c)
        });
        b.generate_pending();
        assert_eq!(a.get(ha).unwrap().blocks(), b.get(hc).unwrap().blocks());
    }

    #[test]
    fn caves_exist_but_not_near_the_surface() {
        let w = world();
        let (mut cave, mut shallow) = (0, 0);
        for x in (0..400).step_by(4) {
            for z in (0..400).step_by(4) {
                let h = w.height(x, z);
                for y in (8..h.min(80)).step_by(3) {
                    if w.cave(x, y, z, h) {
                        cave += 1;
                        if y > h - 6 {
                            shallow += 1;
                        }
                    }
                }
            }
        }
        assert!(cave > 100, "{cave}");
        assert_eq!(shallow, 0);
    }
}

