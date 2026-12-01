include "common.wgsl";

struct Uniforms {
    mvp: mat4x4<f32>,
    tint: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var albedo: texture_2d<f32>;
@group(0) @binding(2) var albedo_sampler: sampler;

@vertex
fn vs_main(i: Sprite::Vertex) -> Sprite::Out {
    var o: Sprite::Out;
    o.clip = u.mvp * vec4(i.pos, 0.0, 1.0);
    o.uv = i.uv;
    return o;
}

@fragment
fn fs_main(i: Sprite::Out) -> @location(0) vec4<f32> {
    let color = textureSample(albedo, albedo_sampler, i.uv) * u.tint;
    if color.a < 0.01 {
        discard; // az átlátszó texelek ne írjanak mélységet
    }
    return color;
}
