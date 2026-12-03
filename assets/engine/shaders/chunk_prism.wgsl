// Lerakott Prismek (`PrismFace`, `chunk_prism_face.wgsl`): a doboz egy oldala, a csempe egy részével.
// Az árnyalás közös a blokk-oldalakkal: `chunk_shade.wgsl`.

include "chunk_shade.wgsl";
include "chunk_prism_face.wgsl";

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, face: PrismIn) -> VsOut {
    let v = prism_vertex(face, vertex);
    let world = globals.chunk_origin + v.pos;
    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(world, 1.0);
    out.uv = v.uv;
    out.world = world;
    out.ao = vec4(1.0);
    out.ids = vec2(v.side, v.tile);
    return out;
}
