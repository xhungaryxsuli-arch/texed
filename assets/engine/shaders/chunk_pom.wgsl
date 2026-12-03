// Lépcsős POM, texelenkénti pontos sugárkövetéssel. A CPU-s referencia és a tesztek:
// `tools/texed/src/pom.rs`; ha az egyiket módosítod, a másikat is.
//
// A mélységmező texelenként egy egész szint, így a felszín vízszintes lapokból és függőleges
// falakból áll. A sugár texelről texelre halad (DDA), és pontosan tudja, hogy egy texel alját vagy
// egy magasabb texel oldalfalát találta el. A fal a magasabb (perem-) texel színét kapja, a normálja
// a fal iránya: minden felület egyszínű, éles határral, nincs kitalált szín.
//
// Koordináták: `q` texelben (0..méret), a mélység szintben (0 = felszín). A csempe körbeér.
// Az includer adja: `Tile` struct és a `material` textúra (B = szint / MAX_LEVELS).

const POM_MAX_STEPS: i32 = 64;
const POM_EPS: f32 = 1e-4;
const MAX_LEVELS: f32 = 5.0;
// Laposan nézve ennél nem nagyobb az eltolás (a sugár ne nyúljon végtelenre).
const POM_MIN_VIEW_Z: f32 = 0.2;
const POM_FAR: f32 = 1e30;

// A texel a csempén belül, körbeérve.
fn tile_wrap(tile: Tile, cell: vec2<i32>) -> vec2<i32> {
    let s = vec2<i32>(tile.size);
    return ((cell % s) + s) % s;
}

// A csempe aktuális képkockája (animált csempénél az idő szerint, különben 0).
fn tile_frame(tile: Tile) -> i32 {
    let frames = tile.anim & 255u;
    if (frames <= 1u) {
        return 0;
    }
    let fps = f32(tile.anim >> 8u) / 16.0;
    return i32(u32(floor(globals.time * fps)) % frames);
}

// A képkockák függőlegesen egymás alatt vannak az atlaszban (színben és anyagban is).
fn tile_pixel(tile: Tile, cell: vec2<i32>) -> vec2<i32> {
    return vec2<i32>(tile.min) + tile_wrap(tile, cell) + vec2(0, tile_frame(tile) * i32(tile.size.y));
}

fn tile_level(tile: Tile, cell: vec2<i32>) -> f32 {
    return round(textureLoad(material, tile_pixel(tile, cell), 0).b * MAX_LEVELS);
}

struct PomHit {
    // A texel, amelynek a színe látszik (fal esetén a magasabb, perem-texel). Nincs körbeérve.
    cell: vec2<i32>,
    // A találat mélysége szintben.
    depth: f32,
    // Fal esetén a fal kifelé mutató normálja érintőtérben, különben 0.
    wall: vec2<f32>,
    // A találat pontja texelben.
    point: vec2<f32>,
}

// Egy tengely DDA-kezdete: (az első rácsvonal távolsága, két rácsvonal távolsága), `d` egységben.
fn dda_axis(q: f32, dq: f32) -> vec2<f32> {
    if (dq > 0.0) {
        return vec2((floor(q) + 1.0 - q) / dq, 1.0 / dq);
    }
    if (dq < 0.0) {
        return vec2((floor(q) - q) / dq, -1.0 / dq);
    }
    return vec2(POM_FAR, POM_FAR);
}

// A nézősugár követése a felszíntől lefelé. `view_t`: a szem felé mutató egységvektor érintőtérben,
// `depth_px`: egy szint mélysége texelben.
fn pom_trace_view(tile: Tile, q0: vec2<f32>, view_t: vec3<f32>, depth_px: f32) -> PomHit {
    let dq = -view_t.xy / max(view_t.z, POM_MIN_VIEW_Z) * depth_px;
    var cell = vec2<i32>(floor(q0));
    let step = vec2<i32>(sign(dq));
    let ax = dda_axis(q0.x, dq.x);
    let ay = dda_axis(q0.y, dq.y);
    var t_max = vec2(ax.x, ay.x);
    let t_delta = vec2(ax.y, ay.y);

    var d_in = 0.0;
    var wall = vec2(0.0);
    for (var i = 0; i < POM_MAX_STEPS; i++) {
        let level = tile_level(tile, cell);
        if (d_in >= level - POM_EPS) {
            // Már a texel alja alatt lépünk be: a texel oldalfala (az első texelnél a felszíne).
            return PomHit(cell, max(d_in, level), wall, q0 + dq * d_in);
        }
        let d_out = min(t_max.x, t_max.y);
        if (d_out >= level) {
            return PomHit(cell, level, vec2(0.0), q0 + dq * level);
        }
        if (t_max.x < t_max.y) {
            cell.x += step.x;
            d_in = t_max.x;
            t_max.x += t_delta.x;
            wall = vec2(-f32(step.x), 0.0);
        } else {
            cell.y += step.y;
            d_in = t_max.y;
            t_max.y += t_delta.y;
            wall = vec2(0.0, -f32(step.y));
        }
    }
    return PomHit(cell, tile_level(tile, cell), vec2(0.0), q0 + dq * d_in);
}

// A fény számításának pontja (xy: texelben, z: mélység szintben): a találat pontosan (nem a texel
// közepe, így az árnyék széle a valódi geometriát követi), falnál egy hajszállal a fal előtt.
fn pom_light_point(hit: PomHit) -> vec3<f32> {
    return vec3(hit.point + hit.wall * 0.01, hit.depth);
}

// A `pom_cavity` erősségei: szintenkénti halványulás, a falak tövének sötétsége, a legnagyobb takarás.
const CAVITY_DEPTH: f32 = 0.07;
const CAVITY_CORNER: f32 = 0.45;
const CAVITY_MAX: f32 = 0.6;

// Mennyire látja az eget a találat pontja (1: teljesen, kisebb: zugban). Csak a szórt fényt
// halványítja, a texel színét nem: a mélyebb rész és a falak töve sötétebb, a falak felé finoman
// átmenettel, így a mélység akkor is olvasható, ha a perem és az alj ugyanolyan színű.
fn pom_cavity(tile: Tile, hit: PomHit, depth_px: f32) -> f32 {
    if (hit.depth <= POM_EPS) {
        return 1.0;
    }
    var occlusion = 0.0;
    if (any(hit.wall != vec2(0.0))) {
        // A fal a magasabb texel oldala; a tövénél (a fal előtti, mélyebb texel szintjén) a legsötétebb.
        let top = tile_level(tile, hit.cell);
        let bottom = tile_level(tile, hit.cell + vec2<i32>(hit.wall));
        let t = clamp((hit.depth - top) / max(bottom - top, POM_EPS), 0.0, 1.0);
        occlusion = CAVITY_CORNER * t * t;
    } else {
        // Az alj: a szomszédos magasabb texelek falai felé sötétedik (a szomszéd texel határáig).
        let f = hit.point - vec2<f32>(hit.cell);
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                if (dx == 0 && dy == 0) {
                    continue;
                }
                let wall = (hit.depth - tile_level(tile, hit.cell + vec2(dx, dy))) * depth_px;
                if (wall <= 0.0) {
                    continue;
                }
                let d = vec2(dx, dy);
                let gap = select(vec2(0.0), select(1.0 - f, f, d < vec2(0)), d != vec2(0));
                let dist = min(length(gap), 1.0);
                let weight = select(1.0, 0.5, dx != 0 && dy != 0);
                let fall = 1.0 - dist;
                occlusion += weight * CAVITY_CORNER * min(wall * 0.5, 1.0) * fall * fall;
            }
        }
    }
    return (1.0 - CAVITY_DEPTH * hit.depth) * (1.0 - min(occlusion, CAVITY_MAX));
}

// Takarja-e a csempe saját domborzata a napot a `q` pontból (`depth` mélységről). `sun_t`: a nap felé
// mutató egységvektor érintőtérben.
fn pom_sun_blocked(tile: Tile, q: vec2<f32>, depth: f32, sun_t: vec3<f32>, depth_px: f32) -> bool {
    if (depth <= POM_EPS) {
        return false;
    }
    if (sun_t.z <= 0.0) {
        return true;
    }
    // Felfelé haladva szintenként ennyit lép oldalra.
    let dq = sun_t.xy / sun_t.z * depth_px;
    var cell = vec2<i32>(floor(q));
    let step = vec2<i32>(sign(dq));
    let ax = dda_axis(q.x, dq.x);
    let ay = dda_axis(q.y, dq.y);
    var t_max = vec2(ax.x, ay.x);
    let t_delta = vec2(ax.y, ay.y);
    for (var i = 0; i < POM_MAX_STEPS; i++) {
        var up: f32;
        if (t_max.x < t_max.y) {
            up = t_max.x;
            cell.x += step.x;
            t_max.x += t_delta.x;
        } else {
            up = t_max.y;
            cell.y += step.y;
            t_max.y += t_delta.y;
        }
        if (up >= depth) {
            return false;
        }
        // A sugár itt a legmélyebb ebben a texelben; ha a texel felszíne fölötte van, takar.
        if (tile_level(tile, cell) < depth - up - POM_EPS) {
            return true;
        }
    }
    return false;
}
