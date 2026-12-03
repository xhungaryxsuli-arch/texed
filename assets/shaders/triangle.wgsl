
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
    var baseother = vec3(0.6, 0.68, 0.8);
    let i = 1.0 - exp(-clamp(in.clip_pos.z, 0.0, 1.0));
    if (in.clip_pos.z >= 0.3) {
        baseother = vec3(0.1, 0.2, 0.3);
    }
    return vec4(mix(base, baseother, i), 1.0);
}
