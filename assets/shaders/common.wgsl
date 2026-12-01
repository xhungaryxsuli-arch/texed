// Közös típusok a 2D shaderekhez. A mezők nélküli `Sprite` csak névtér.
struct Sprite {
    struct Vertex {
        @location(0) pos: vec2<f32>,
        @location(1) uv: vec2<f32>,
    }

    struct Out {
        @builtin(position) clip: vec4<f32>,
        @location(0) uv: vec2<f32>,
    }
}
