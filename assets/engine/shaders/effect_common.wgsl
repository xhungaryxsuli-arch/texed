// Utófeldolgozó effektek közös része (`EffectRenderer`): teljes képernyős háromszög, és a jelenet
// színe / mélysége. Az effekt shadere ezt includolja, a saját paramétereit a @binding(3)-tól veszi fel.
//
// A `scene` az effekt bemenete (az első effektnél a jelenet, a továbbiaknál az előző effekt kimenete),
// a `scene_depth` mindig a jelenet mélysége (R: 0..1, a kamera `near`/`far` síkja között).

struct EffectGlobals {
    inv_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    camera: vec3<f32>,
    time: f32,
    // A kép mérete pixelben.
    screen: vec2<f32>,
    near: f32,
    far: f32,
}

@group(0) @binding(0) var<uniform> fx: EffectGlobals;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var scene_depth: texture_2d<f32>;

struct FsIn {
    @builtin(position) clip_pos: vec4<f32>,
    // A kép koordinátája: (0, 0) bal felül, (1, 1) jobb lent.
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> FsIn {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: FsIn;
    out.clip_pos = vec4(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2(x, 1.0 - y);
    return out;
}

fn pixel_of(uv: vec2<f32>) -> vec2<i32> {
    return clamp(vec2<i32>(uv * fx.screen), vec2(0), vec2<i32>(fx.screen) - 1);
}

fn scene_color(uv: vec2<f32>) -> vec3<f32> {
    return textureLoad(scene, pixel_of(uv), 0).rgb;
}

fn scene_depth_at(uv: vec2<f32>) -> f32 {
    return textureLoad(scene_depth, pixel_of(uv), 0).r;
}

// A kép pontjának helye a világban (a mélységből). A kép tetején az NDC y = +1.
fn world_at(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let w = fx.inv_view_proj * ndc;
    return w.xyz / w.w;
}

// Egy világpont képkoordinátája a megadott view_proj-jal.
fn uv_of(m: mat4x4<f32>, world: vec3<f32>) -> vec2<f32> {
    let c = m * vec4(world, 1.0);
    let ndc = c.xy / c.w;
    return vec2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
}
