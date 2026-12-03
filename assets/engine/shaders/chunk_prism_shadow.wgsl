// A lerakott Prismek árnyéktérképe (lásd `chunk_shadow.wgsl`): a fény felőli mélység.

include "chunk_prism_face.wgsl";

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
fn vs_main(@builtin(vertex_index) vertex: u32, face: PrismIn) -> VsOut {
    let v = prism_vertex(face, vertex);
    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(globals.chunk_origin + v.pos, 1.0);
    out.depth = out.clip_pos.z;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return vec4(in.depth, 0.0, 0.0, 1.0);
}
