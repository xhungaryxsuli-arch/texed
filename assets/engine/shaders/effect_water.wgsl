// Víz alatti effekt (`WaterEffect`): kékes szín, mélységi köd, kameramozgás-elmosás és enyhe hullámzás.

include "effect_common.wgsl";

struct Params {
    tint: vec3<f32>,
    fog_color: vec3<f32>,
    fog_density: f32,
    strength: f32,
    blur: f32,
    wobble: f32,
}

@group(0) @binding(3) var<uniform> params: Params;

@fragment
fn fs_main(in: FsIn) -> @location(0) vec4<f32> {
    let k = params.strength;
    var uv = in.uv;
    // Hullámzó torzítás.
    uv += params.wobble * k * 0.004 * vec2(sin(uv.y * 38.0 + fx.time * 2.1), cos(uv.x * 31.0 + fx.time * 1.7));

    let depth = scene_depth_at(uv);
    let world = world_at(uv, depth);

    // Kameramozgás-elmosás: a pont elmozdulása az előző frame-hez képest.
    var velocity = (uv - uv_of(fx.prev_view_proj, world)) * params.blur * k;
    let speed = length(velocity);
    if (speed > 0.06) {
        velocity *= 0.06 / speed;
    }
    var rgb = vec3(0.0);
    let taps = 8;
    for (var i = 0; i < taps; i++) {
        let t = f32(i) / f32(taps - 1) - 0.5;
        rgb += scene_color(uv + velocity * t);
    }
    rgb /= f32(taps);

    // Szín + köd a kamera távolságával.
    rgb = mix(rgb, rgb * params.tint, k);
    let dist = length(world - fx.camera);
    let fog = (1.0 - exp(-params.fog_density * dist)) * k;
    rgb = mix(rgb, params.fog_color, clamp(fog, 0.0, 1.0));
    return vec4(rgb, 1.0);
}
