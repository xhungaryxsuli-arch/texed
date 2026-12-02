
struct VsIn {
    @location(0) pos: vec3<f32>,
}

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec3<f32>,
}

struct Globals {
    projection: mat4x4<f32>,
    model: mat4x4<f32>,
    time: f32,
}

@group(0) @binding(0) var<uniform> globals: Globals;

@vertex 
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = globals.projection * globals.model * vec4(in.pos, 1.0);
    out.local_pos = in.pos;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let base = vec3(0.5, 0.2, 0.1);
    let shade = 1.0 - in.clip_pos.z;
    return vec4(base * shade, 1.0);
}
