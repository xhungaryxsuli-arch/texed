// Az entitások árnyéktérképe (`EntityRenderer::draw_shadow`): a fény felőli mélység egy R32Float targetbe.

include "entity_face.wgsl";

struct Globals {
    view_proj: mat4x4<f32>,
    first_face: u32,
    face_count: u32,
    part_count: u32,
    bone_base: u32,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> faces: array<EntityFace>;
@group(0) @binding(2) var<storage, read> bones: array<mat4x4<f32>>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) depth: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> VsOut {
    let v = entity_vertex(instance, vertex);
    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(v.world, 1.0);
    out.depth = out.clip_pos.z;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return vec4(in.depth, 0.0, 0.0, 1.0);
}
