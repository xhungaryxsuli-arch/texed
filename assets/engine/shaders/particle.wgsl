// Részecskék (`ParticleRenderer`): minden instance egy négyszög, kamera felé fordulva vagy vízszintesen.
//   pos: a középpont (világ), size: az oldalhossz (blokk), color: szín + alfa (textúránál a szorzója).
//   Textúra: a blokk-atlasz egy csempéje (animált csempénél a CPU által választott `frame`), a csempe
//   világító texelei (anyag-atlasz A) és az `emission` fénytől függetlenek.

struct Globals {
    view_proj: mat4x4<f32>,
    right: vec3<f32>,
    up: vec3<f32>,
    sun_color: vec3<f32>,
    ambient: vec3<f32>,
}

// Lásd `GpuTile` (chunk_renderer/textures.rs).
struct Tile {
    min: vec2<u32>,
    size: vec2<u32>,
    level_depth: f32,
    levels: u32,
    flags: u32,
    anim: u32,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> tiles: array<Tile>;
@group(0) @binding(2) var atlas: texture_2d<f32>;
@group(0) @binding(3) var material: texture_2d<f32>;

const NO_TILE: u32 = 0xffffffffu;

struct ParticleIn {
    @location(0) pos: vec3<f32>,
    @location(1) size: f32,
    @location(2) color: vec4<f32>,
    // x: alak | tájolás << 8, y: csempe, z: képkocka
    @location(3) flags: vec3<u32>,
    // x: fényfüggetlenség (0..1), y: elforgatás (radián)
    @location(4) extra: vec2<f32>,
}

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) flags: vec3<u32>,
    @location(3) @interpolate(flat) emission: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, p: ParticleIn) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(0.5, 0.5),
        vec2(0.5, 0.5), vec2(-0.5, 0.5), vec2(-0.5, -0.5),
    );
    let c = corners[vertex];
    let s = sin(p.extra.y);
    let k = cos(p.extra.y);
    let turned = vec2(c.x * k - c.y * s, c.x * s + c.y * k);
    var axis_x = globals.right;
    var axis_y = globals.up;
    if ((p.flags.x >> 8u) == 1u) {
        // Vízszintes lap (pl. hullámgyűrű a felszínen).
        axis_x = vec3(1.0, 0.0, 0.0);
        axis_y = vec3(0.0, 0.0, 1.0);
    }
    let world = p.pos + (axis_x * turned.x + axis_y * turned.y) * p.size;
    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(world, 1.0);
    // A csempe koordinátája: (0, 0) bal felül.
    out.uv = vec2(c.x + 0.5, 0.5 - c.y);
    out.color = p.color;
    out.flags = p.flags;
    out.emission = p.extra.x;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var rgb = in.color.rgb;
    var alpha = in.color.a;
    var emission = in.emission;
    let shape = in.flags.x & 255u;
    if (shape == 1u) {
        alpha *= 1.0 - smoothstep(0.5, 1.0, length((in.uv - 0.5) * 2.0));
    }
    if (in.flags.y != NO_TILE) {
        let tile = tiles[in.flags.y];
        let size = vec2<f32>(tile.size);
        let px = vec2<i32>(vec2<f32>(tile.min) + vec2(0.0, f32(in.flags.z) * size.y) + min(floor(clamp(in.uv, vec2(0.0), vec2(0.9999)) * size), size - 1.0));
        let texel = textureLoad(atlas, px, 0);
        rgb *= texel.rgb;
        alpha *= texel.a;
        emission = max(emission, textureLoad(material, px, 0).a);
    }
    if (alpha <= 0.003) {
        discard;
    }
    // Fény: szórt + egy kevés nap (nincs normál); a világítás kihagyja.
    let light = globals.ambient + globals.sun_color * 0.5;
    rgb = mix(rgb * light, rgb, clamp(emission, 0.0, 1.0));
    return vec4(rgb, alpha);
}
