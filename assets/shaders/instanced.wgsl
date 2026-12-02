// Instancing: a 0. vertex buffer a háromszög/négyzet, az 1. példányonkénti (offset + szín).
// A paletta storage buffer a 1. group-ban van.
struct Globals {
    origin: vec2<f32>,
    scale: f32,
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var<storage, read> palette: array<vec4<f32>>;

struct VsIn {
    @builtin(instance_index) id: u32,
    @location(0) pos: vec2<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) color: vec4<f32>,
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) @interpolate(flat) id: u32,
}

@vertex
fn vs_main(i: VsIn) -> VsOut {
    var o: VsOut;
    o.clip = vec4(g.origin + i.pos * g.scale + i.offset, 0.0, 1.0);
    o.color = i.color;
    o.id = i.id;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    return palette[i.id % arrayLength(&palette)] * i.color;
}
