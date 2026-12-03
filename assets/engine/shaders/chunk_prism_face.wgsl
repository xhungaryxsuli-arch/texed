// Egy lerakott Prism-oldal (`PrismFace`, chunk_renderer/mesh.rs) kibontása 6 vertexszé.
//   min, size: a doboz a chunkban (blokk); info: side | rot << 3 | tile << 5;
//   uv: a csempe része, négy u8: u0, v0, u1, v1 (255-ödekben).
// Az oldal sarkai ugyanazok, mint a blokkoknál (`chunk_face.wgsl`); a csempe-sarkok `rot`-tal tolva.

struct PrismIn {
    @location(0) min: vec3<f32>,
    @location(1) info: u32,
    @location(2) size: vec3<f32>,
    @location(3) uv: u32,
}

struct PrismVertex {
    // Chunkon belüli pozíció.
    pos: vec3<f32>,
    // A csempe koordinátája ebben a sarokban (0..1 az egész csempén), u jobbra, v lefelé.
    uv: vec2<f32>,
    side: u32,
    tile: u32,
}

fn prism_vertex(face: PrismIn, vertex: u32) -> PrismVertex {
    var corners = array<vec3<f32>, 24>(
        vec3(0.0, 1.0, 1.0), vec3(1.0, 1.0, 1.0), vec3(1.0, 1.0, 0.0), vec3(0.0, 1.0, 0.0), // top
        vec3(0.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(1.0, 0.0, 1.0), vec3(0.0, 0.0, 1.0), // bottom
        vec3(1.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), vec3(1.0, 1.0, 0.0), // north
        vec3(0.0, 0.0, 1.0), vec3(1.0, 0.0, 1.0), vec3(1.0, 1.0, 1.0), vec3(0.0, 1.0, 1.0), // south
        vec3(1.0, 0.0, 1.0), vec3(1.0, 0.0, 0.0), vec3(1.0, 1.0, 0.0), vec3(1.0, 1.0, 1.0), // east
        vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 1.0), vec3(0.0, 1.0, 1.0), vec3(0.0, 1.0, 0.0), // west
    );
    var uvs = array<vec2<f32>, 4>(vec2(0.0, 1.0), vec2(1.0, 1.0), vec2(1.0, 0.0), vec2(0.0, 0.0));
    var order = array<u32, 6>(0u, 1u, 2u, 2u, 3u, 0u);

    let side = face.info & 7u;
    let rot = (face.info >> 3u) & 3u;
    let tile = face.info >> 5u;
    let corner = order[vertex];
    let rect = vec4(
        f32(face.uv & 255u),
        f32((face.uv >> 8u) & 255u),
        f32((face.uv >> 16u) & 255u),
        f32((face.uv >> 24u) & 255u),
    ) / 255.0;

    var out: PrismVertex;
    out.pos = face.min + corners[side * 4u + corner] * face.size;
    out.uv = mix(rect.xy, rect.zw, uvs[(corner + rot) % 4u]);
    out.side = side;
    out.tile = tile;
    return out;
}
