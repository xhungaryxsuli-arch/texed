// A chunkok árnyéktérképe (`ChunkRenderer::draw_shadow`): a fény felőli mélység egy R32Float targetbe.
// A POM-ot nem követi: a face síkja vet árnyékot, a csempék belsejét a `chunk.wgsl` POM-ja árnyékolja.

include "chunk_face.wgsl";

struct Globals {
    view_proj: mat4x4<f32>,
    chunk_origin: vec3<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) depth: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, face: FaceIn) -> VsOut {
    let v = face_vertex(face, vertex);
    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(globals.chunk_origin + v.pos, 1.0);
    out.depth = out.clip_pos.z;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return vec4(in.depth, 0.0, 0.0, 1.0);
}
