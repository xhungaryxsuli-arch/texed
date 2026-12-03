// A chunk-oldalak közös része (`chunk.wgsl`, `chunk_shadow.wgsl`): a `Face` instance kibontása.
// data: x | y << 5 | z << 10 | side << 15 | ao << 18 | flip << 26
//   side: top, bottom, north(-z), south(+z), east(+x), west(-x)
//   ao: sarkonként 2 bit (0 = legsötétebb, 3 = nincs takarás), flip: a quad a másik átlója mentén vágva
// Lásd `Face` (chunk_renderer/mesh.rs).

struct FaceIn {
    @location(0) data: u32,
    @location(1) tile: u32,
}

struct FaceVertex {
    // Chunkon belüli pozíció.
    pos: vec3<f32>,
    // A csempe helyi koordinátája ebben a sarokban: u jobbra, v lefelé (mint a képen).
    uv: vec2<f32>,
    side: u32,
    // A négy sarok AO-ja (sarok-sorszám szerint), fényerőként.
    ao: vec4<f32>,
}

fn face_side(face: FaceIn) -> u32 {
    return (face.data >> 15u) & 7u;
}

fn face_vertex(face: FaceIn, vertex: u32) -> FaceVertex {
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
    // AO erőssége: a 0..3 takarási szinthez tartozó fényerő.
    var ao_levels = array<f32, 4>(0.12, 0.3, 0.5, 1.0);

    let block = vec3<f32>(
        f32(face.data & 31u),
        f32((face.data >> 5u) & 31u),
        f32((face.data >> 10u) & 31u),
    );
    let side = face_side(face);
    let flip = (face.data >> 26u) & 1u;
    let corner = order[flip * 6u + vertex];
    let ao = vec4<u32>(
        (face.data >> 18u) & 3u,
        (face.data >> 20u) & 3u,
        (face.data >> 22u) & 3u,
        (face.data >> 24u) & 3u,
    );

    var out: FaceVertex;
    out.pos = block + corners[side * 4u + corner];
    out.uv = uvs[corner];
    out.side = side;
    out.ao = vec4(ao_levels[ao.x], ao_levels[ao.y], ao_levels[ao.z], ao_levels[ao.w]);
    return out;
}

// Az AO a csempe `uv` pontjában, a négy sarok között bilineárisan (sarkok: lásd `uvs`).
fn face_ao(ao: vec4<f32>, uv: vec2<f32>) -> f32 {
    let top = mix(ao.w, ao.z, uv.x);
    let bottom = mix(ao.x, ao.y, uv.x);
    return mix(top, bottom, uv.y);
}

// Az oldal érintőtere: +u, +v (lefelé a képen), kifelé. Ugyanaz, mint a sarkok táblázata.
fn tangent_frame(side: u32) -> mat3x3<f32> {
    var t = array<vec3<f32>, 6>(vec3(1.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(-1.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(0.0, 0.0, -1.0), vec3(0.0, 0.0, 1.0));
    var b = array<vec3<f32>, 6>(vec3(0.0, 0.0, 1.0), vec3(0.0, 0.0, -1.0), vec3(0.0, -1.0, 0.0), vec3(0.0, -1.0, 0.0), vec3(0.0, -1.0, 0.0), vec3(0.0, -1.0, 0.0));
    var n = array<vec3<f32>, 6>(vec3(0.0, 1.0, 0.0), vec3(0.0, -1.0, 0.0), vec3(0.0, 0.0, -1.0), vec3(0.0, 0.0, 1.0), vec3(1.0, 0.0, 0.0), vec3(-1.0, 0.0, 0.0));
    return mat3x3(t[side], b[side], n[side]);
}
