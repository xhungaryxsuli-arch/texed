
struct VsIn {
    @location(0) pos: vec2<f32>,
}

@vertex 
fn vs_main(in: VsIn) -> @builtin(position) vec4<f32> {
    return vec4(in.pos, 0.0, 1.0);
}
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4(1.0, 0.5, 0.2, 1.0);
}
