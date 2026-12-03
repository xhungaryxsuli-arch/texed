// Chunk-oldalak: minden instance egy `Face` (quad), a 6 vertexet a vertex_index adja (`chunk_face.wgsl`).
//
// A csempe helyi koordinátája (`uv`) a face-en 0..1: u jobbra, v lefelé (mint a képen).
// Az érintőtér: x = +u, y = +v, z = kifelé. Az anyag-atlasz ugyanebben a térben tárolja a normált:
// R, G = normál x, y; B = mélységi szint / 5; A = világítás.
//
// A szín mindig egy pontos texel (nincs szűrés, nincs kitalált szín). A fény, az árnyék és az AO a
// POM találat pontos helyén számolódik: ezek a texel színét nem cserélik, csak megvilágítják.

include "chunk_face.wgsl";
include "chunk_pom.wgsl";

struct Globals {
    view_proj: mat4x4<f32>,
    chunk_origin: vec3<f32>,
    camera: vec3<f32>,
    sun_dir: vec3<f32>,
    sun_color: vec3<f32>,
    ambient: vec3<f32>,
    pom_distance: f32,
    normal_distance: f32,
    // Árnyék-kaszkádok (`ShadowRenderer`), a legkisebbtől: világ → a térkép clip-tere.
    shadow_view_proj: array<mat4x4<f32>, 3>,
    // x: mélységi eltolás (a térkép mélységében), y: normál menti eltolás (világban), az árnyék-pattanás ellen.
    shadow_params: array<vec4<f32>, 3>,
    // 0 = nincs árnyék.
    shadows: u32,
}

// Lásd `GpuTile` (chunk_renderer/textures.rs).
struct Tile {
    min: vec2<u32>,
    size: vec2<u32>,
    // Egy szint mélysége a face méretéhez képest.
    level_depth: f32,
    levels: u32,
    flags: u32,
    pad: u32,
}

const TILE_NORMAL: u32 = 1u;
const TILE_EMISSIVE: u32 = 2u;

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> tiles: array<Tile>;
@group(0) @binding(2) var atlas: texture_2d<f32>;
@group(0) @binding(3) var material: texture_2d<f32>;
// R32Float: a fény felőli legközelebbi felület mélysége, kaszkádonként.
@group(0) @binding(4) var shadow_map0: texture_2d<f32>;
@group(0) @binding(5) var shadow_map1: texture_2d<f32>;
@group(0) @binding(6) var shadow_map2: texture_2d<f32>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) @interpolate(flat) ao: vec4<f32>,
    // x: side, y: tile
    @location(3) @interpolate(flat) ids: vec2<u32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, face: FaceIn) -> VsOut {
    let v = face_vertex(face, vertex);
    let world = globals.chunk_origin + v.pos;
    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(world, 1.0);
    out.uv = v.uv;
    out.world = world;
    out.ao = v.ao;
    out.ids = vec2(v.side, face.tile);
    return out;
}

fn shadow_depth(cascade: u32, uv: vec2<f32>) -> f32 {
    switch (cascade) {
        case 0u: { return textureLoad(shadow_map0, vec2<i32>(uv * vec2<f32>(textureDimensions(shadow_map0))), 0).r; }
        case 1u: { return textureLoad(shadow_map1, vec2<i32>(uv * vec2<f32>(textureDimensions(shadow_map1))), 0).r; }
        default: { return textureLoad(shadow_map2, vec2<i32>(uv * vec2<f32>(textureDimensions(shadow_map2))), 0).r; }
    }
}

// 1: a napot nem takarja semmi, 0: árnyékban. A legkisebb (legélesebb) kaszkád, amelyikben a pont
// benne van; egy pontos minta, éles szél. `normal`: a felület geometriai normálja.
fn sun_visibility(world: vec3<f32>, normal: vec3<f32>) -> f32 {
    if (globals.shadows == 0u) {
        return 1.0;
    }
    for (var i = 0u; i < 3u; i++) {
        let params = globals.shadow_params[i];
        let clip = (globals.shadow_view_proj[i] * vec4(world + normal * params.y, 1.0)).xyz;
        // A viewport Y-t fordít: a clip +y a kép teteje.
        let uv = vec2(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
        // Egy kis szegély, hogy a normál menti eltolás se lógjon ki.
        if (all(uv > vec2(0.002)) && all(uv < vec2(0.998)) && clip.z <= 1.0) {
            return select(0.0, 1.0, clip.z <= shadow_depth(i, uv) + params.x);
        }
    }
    return 1.0;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let tile = tiles[in.ids.y];
    let frame = tangent_frame(in.ids.x);
    let to_eye = globals.camera - in.world;
    let dist = length(to_eye);
    let size = f32(tile.size.x);
    let q0 = in.uv * size;

    var hit = PomHit(vec2<i32>(floor(q0)), 0.0, vec2(0.0), q0);
    var depth_px = 0.0;
    if (tile.levels > 0u && dist < globals.pom_distance) {
        // Elhalványul a határ előtt, hogy a kikapcsolás ne ugorjon.
        let fade = 1.0 - smoothstep(globals.pom_distance * 0.8, globals.pom_distance, dist);
        depth_px = tile.level_depth * size * fade;
        if (depth_px > 0.01) {
            hit = pom_trace_view(tile, q0, (to_eye / dist) * frame, depth_px);
        }
    }

    let pixel = tile_pixel(tile, hit.cell);
    let color = textureLoad(atlas, pixel, 0);
    if (color.a < 0.5) {
        discard;
    }
    let mat = textureLoad(material, pixel, 0);

    // Fal: a fal saját iránya. Különben a normal map, ha van és közel van.
    var normal = frame[2];
    if (any(hit.wall != vec2(0.0))) {
        normal = frame * vec3(hit.wall, 0.0);
    } else if ((tile.flags & TILE_NORMAL) != 0u && dist < globals.normal_distance) {
        let xy = mat.rg * 2.0 - 1.0;
        normal = normalize(frame * vec3(xy, sqrt(max(1.0 - dot(xy, xy), 0.0))));
    }

    // A fény a találat pontos helyén: a csempe saját domborzata és a világ árnyéka.
    let shade = pom_light_point(hit);
    var sun = max(dot(normal, globals.sun_dir), 0.0);
    if (sun > 0.0 && depth_px > 0.0 && pom_sun_blocked(tile, shade.xy, shade.z, globals.sun_dir * frame, depth_px)) {
        sun = 0.0;
    }
    if (sun > 0.0) {
        // A face síkján (a gödrök belsejét a POM árnyékolja), kicsit kifelé tolva.
        let on_face = in.world + frame * vec3((shade.xy - q0) / size, 0.0);
        sun *= sun_visibility(on_face, frame[2]);
    }

    let ao = face_ao(in.ao, clamp(shade.xy / size, vec2(0.0), vec2(1.0)));
    // A zugok (gödör alja, falak töve) kevesebb szórt fényt kapnak.
    var open = 1.0;
    if (depth_px > 0.0) {
        open = pom_cavity(tile, hit, depth_px);
    }
    var light = (globals.ambient * open + globals.sun_color * sun) * ao;
    if ((tile.flags & TILE_EMISSIVE) != 0u) {
        // A világító rész a saját színét mutatja, fénytől és árnyéktól függetlenül.
        light = mix(light, vec3(1.0), mat.a);
    }
    return vec4(color.rgb * light, 1.0);
}
