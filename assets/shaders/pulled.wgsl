// Vertex pulling: nincs vertex buffer, a csúcsok a 0. group storage bufferéből jönnek.
// A 1. group szándékosan üres, az uniform a 2. group-ban van.
struct Params {
    origin: vec2<f32>,
    cell: f32,
}

@group(0) @binding(0) var<storage, read> corners: array<vec2<f32>>;
@group(2) @binding(0) var<uniform> u: Params;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> VsOut {
    let col = f32(i % 3u);
    let row = f32(i / 3u);
    let p = u.origin + corners[v] * u.cell * 0.4 + vec2(col, row) * u.cell;

    var o: VsOut;
    o.clip = vec4(p, 0.0, 1.0);
    o.color = vec3(f32(i) / 8.0, 1.0 - f32(i) / 8.0, 0.6);
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    return vec4(i.color, 1.0);
}
