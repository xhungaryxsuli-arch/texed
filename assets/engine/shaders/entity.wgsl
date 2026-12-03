// Entitások: animált kockák és lapok, instancolva (`EntityRenderer`). A szín pontos texel az
// atlaszból (pixeles, mint a blokkok); fény: szórt + nap a normal mappel, árnyék, világítás.

include "entity_face.wgsl";
include "shadow.wgsl";

struct Globals {
    view_proj: mat4x4<f32>,
    sun_dir: vec3<f32>,
    sun_color: vec3<f32>,
    ambient: vec3<f32>,
    shadow_view_proj: array<mat4x4<f32>, 3>,
    shadow_params: array<vec4<f32>, 3>,
    // 0 = nincs árnyék.
    shadows: u32,
    // A rajzolt modell oldalai a `faces`-ben, a részei száma, és az első csontja a `bones`-ban.
    first_face: u32,
    face_count: u32,
    part_count: u32,
    bone_base: u32,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> faces: array<EntityFace>;
@group(0) @binding(2) var<storage, read> bones: array<mat4x4<f32>>;
@group(0) @binding(3) var atlas: texture_2d<f32>;
@group(0) @binding(4) var material: texture_2d<f32>;
@group(0) @binding(5) var shadow_map0: texture_2d<f32>;
@group(0) @binding(6) var shadow_map1: texture_2d<f32>;
@group(0) @binding(7) var shadow_map2: texture_2d<f32>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    // Az oldal téglalapja az atlaszban (min, max), pixelben.
    @location(2) @interpolate(flat) rect: vec4<f32>,
    // A textúra +x, +y iránya és a kifelé mutató normál, világban.
    @location(3) @interpolate(flat) tex_x: vec3<f32>,
    @location(4) @interpolate(flat) tex_y: vec3<f32>,
    @location(5) @interpolate(flat) normal: vec3<f32>,
    @location(6) @interpolate(flat) flags: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> VsOut {
    let v = entity_vertex(instance, vertex);
    let f = v.face;
    let m = mat3x3(v.bone[0].xyz, v.bone[1].xyz, v.bone[2].xyz);
    let eu = m * f.edge_u;
    let ev = m * f.edge_v;

    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(v.world, 1.0);
    out.uv = v.uv;
    out.world = v.world;
    let a = f.uv0;
    let b = f.uv0 + f.uv_u + f.uv_v;
    out.rect = vec4(min(a, b), max(a, b));
    // A textúra tengelyei az oldalon: a (uv_u, uv_v) mátrix inverze.
    let det = f.uv_u.x * f.uv_v.y - f.uv_v.x * f.uv_u.y;
    let inv = select(1.0 / det, 0.0, abs(det) < 1e-6);
    let x_face = vec2(f.uv_v.y, -f.uv_u.y) * inv;
    let y_face = vec2(-f.uv_v.x, f.uv_u.x) * inv;
    out.tex_x = normalize(eu * x_face.x + ev * x_face.y + vec3(1e-9));
    out.tex_y = normalize(eu * y_face.x + ev * y_face.y + vec3(1e-9));
    out.normal = normalize(cross(ev, eu) + vec3(1e-9));
    out.flags = f.flags;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = clamp(floor(in.uv), in.rect.xy, max(in.rect.zw - 1.0, in.rect.xy));
    let pixel = vec2<i32>(texel);
    let color = textureLoad(atlas, pixel, 0);
    if (color.a < 0.5) {
        discard;
    }
    let mat = textureLoad(material, pixel, 0);

    var normal = in.normal;
    if ((in.flags & FACE_NORMAL) != 0u) {
        let xy = mat.rg * 2.0 - 1.0;
        normal = normalize(in.tex_x * xy.x + in.tex_y * xy.y + in.normal * sqrt(max(1.0 - dot(xy, xy), 0.0)));
    }
    var sun = max(dot(normal, globals.sun_dir), 0.0);
    if (sun > 0.0) {
        sun *= sun_visibility(in.world, in.normal);
    }
    var light = globals.ambient + globals.sun_color * sun;
    if ((in.flags & FACE_EMISSIVE) != 0u) {
        light = mix(light, vec3(1.0), mat.a);
    }
    return vec4(color.rgb * light, 1.0);
}
