// Chunk-oldalak: minden instance egy `Face` (quad), a 6 vertexet a vertex_index adja (`chunk_face.wgsl`).
// Az árnyalás közös a Prismekkel: `chunk_shade.wgsl`.

include "chunk_shade.wgsl";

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
