// Chunk-oldalak: minden instance egy `Face` (quad), a 6 vertexet a vertex_index adja.
// data: x | y << 5 | z << 10 | side << 15 | ao << 18 | flip << 26
//   side: top, bottom, north(-z), south(+z), east(+x), west(-x)
//   ao: sarkonként 2 bit (0 = legsötétebb, 3 = nincs takarás), flip: a quad a másik átlója mentén vágva

struct Globals {
    view_proj: mat4x4<f32>,
    chunk_origin: vec3<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
// Csempénként: uv min.xy, uv max.xy (az atlaszban, a bal felső sarok a 0,0).
@group(0) @binding(1) var<storage, read> tiles: array<vec4<f32>>;
@group(0) @binding(2) var atlas: texture_2d<f32>;
@group(0) @binding(3) var atlas_sampler: sampler;

struct FaceIn {
    @location(0) data: u32,
    @location(1) tile: u32,
}

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) shade: f32,
    @location(2) ao: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, face: FaceIn) -> VsOut {
    // Oldalanként 4 sarok kívülről nézve az óramutatóval ellentétesen: bal alsó, jobb alsó, jobb felső, bal felső.
    var corners = array<vec3<f32>, 24>(
        vec3(0.0, 1.0, 1.0), vec3(1.0, 1.0, 1.0), vec3(1.0, 1.0, 0.0), vec3(0.0, 1.0, 0.0), // top
        vec3(0.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(1.0, 0.0, 1.0), vec3(0.0, 0.0, 1.0), // bottom
        vec3(1.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), vec3(1.0, 1.0, 0.0), // north
        vec3(0.0, 0.0, 1.0), vec3(1.0, 0.0, 1.0), vec3(1.0, 1.0, 1.0), vec3(0.0, 1.0, 1.0), // south
        vec3(1.0, 0.0, 1.0), vec3(1.0, 0.0, 0.0), vec3(1.0, 1.0, 0.0), vec3(1.0, 1.0, 1.0), // east
        vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 1.0), vec3(0.0, 1.0, 1.0), vec3(0.0, 1.0, 0.0), // west
    );
    var uvs = array<vec2<f32>, 4>(vec2(0.0, 1.0), vec2(1.0, 1.0), vec2(1.0, 0.0), vec2(0.0, 0.0));
    // Két háromszög: alapból a 0-2 átló mentén, flip esetén az 1-3 mentén.
    var order = array<u32, 12>(0u, 1u, 2u, 2u, 3u, 0u, 1u, 2u, 3u, 3u, 0u, 1u);
    // AO erőssége: a 0..3 takarási szinthez tartozó fényerő. Debug buildben futás közben is átírható.
    var ao_levels = array<f32, 4>(0.12, 0.3, 0.5, 1.0);
    var shades = array<f32, 6>(1.0, 0.5, 0.8, 0.8, 0.65, 0.65);

    let local = vec3<f32>(
        f32(face.data & 31u),
        f32((face.data >> 5u) & 31u),
        f32((face.data >> 10u) & 31u),
    );
    let side = (face.data >> 15u) & 7u;
    let flip = (face.data >> 26u) & 1u;
    let corner = order[flip * 6u + vertex];
    let ao = (face.data >> (18u + corner * 2u)) & 3u;

    let world = globals.chunk_origin + local + corners[side * 4u + corner];
    let rect = tiles[face.tile];

    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(world, 1.0);
    out.uv = mix(rect.xy, rect.zw, uvs[corner]);
    out.shade = shades[side];
    out.ao = ao_levels[ao];
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let color = textureSample(atlas, atlas_sampler, in.uv);
    if (color.a < 0.5) {
        discard;
    }
    return vec4(color.rgb * in.shade * in.ao, 1.0);
}
