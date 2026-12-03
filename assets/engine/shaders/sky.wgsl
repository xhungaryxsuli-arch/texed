// Égbolt (`SkyRenderer`): teljes képernyős háromszög, a nézési irányból számolt szín: színátmenet a
// horizont és a zenit között, nap és hold korongja fénykoszorúval, csillagok, és egy görgő felhőréteg.
// A kép pixeles marad: a csillagok és a felhők rácsra kerekítve.

struct Globals {
    inv_view_proj: mat4x4<f32>,
    camera: vec3<f32>,
    zenith: vec3<f32>,
    horizon: vec3<f32>,
    ground: vec3<f32>,
    sun_dir: vec3<f32>,
    sun_color: vec3<f32>,
    moon_dir: vec3<f32>,
    moon_color: vec3<f32>,
    cloud_color: vec3<f32>,
    sun_size: f32,
    moon_size: f32,
    stars: f32,
    time: f32,
    cloud_coverage: f32,
    cloud_height: f32,
    cloud_speed: f32,
}

@group(0) @binding(0) var<uniform> globals: Globals;

struct FsIn {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> FsIn {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: FsIn;
    out.clip_pos = vec4(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    out.ndc = vec2(x * 2.0 - 1.0, y * 2.0 - 1.0);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

fn hash31(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3(127.1, 311.7, 74.7))) * 43758.5453);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash21(i), hash21(i + vec2(1.0, 0.0)), u.x), mix(hash21(i + vec2(0.0, 1.0)), hash21(i + vec2(1.0, 1.0)), u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        v += a * value_noise(q);
        q = q * 2.03 + vec2(17.0, 9.0);
        a *= 0.5;
    }
    return v;
}

@fragment
fn fs_main(in: FsIn) -> @location(0) vec4<f32> {
    let far = globals.inv_view_proj * vec4(in.ndc, 1.0, 1.0);
    let dir = normalize(far.xyz / far.w - globals.camera);
    let up = dir.y;

    // Színátmenet: a horizont körül a horizont színe, fent a zenit, lent a föld.
    var sky = mix(globals.horizon, globals.zenith, pow(clamp(up, 0.0, 1.0), 0.55));
    sky = mix(sky, globals.ground, smoothstep(0.0, -0.25, up));

    // Csillagok: a nézési irány rácsra kerekítve, kis pontok, enyhe villogás.
    if (globals.stars > 0.001 && up > -0.05) {
        let cell = floor(dir * 160.0);
        let h = hash31(cell);
        let twinkle = 0.7 + 0.3 * sin(globals.time * 3.0 + h * 40.0);
        let star = step(0.9965, h) * twinkle * globals.stars * smoothstep(-0.05, 0.15, up);
        sky += vec3(star);
    }

    // Nap és hold: korong és fénykoszorú.
    let s = dot(dir, normalize(globals.sun_dir));
    let sun_edge = cos(globals.sun_size);
    sky += globals.sun_color * (smoothstep(sun_edge - 0.0006, sun_edge, s) * 3.0 + pow(max(s, 0.0), 48.0) * 0.35);
    let m = dot(dir, normalize(globals.moon_dir));
    let moon_edge = cos(globals.moon_size);
    sky += globals.moon_color * (smoothstep(moon_edge - 0.0004, moon_edge, m) * 1.6 + pow(max(m, 0.0), 120.0) * 0.12);

    // Felhők: egy vízszintes sík a kamera fölött, rácsra kerekítve, lassan sodródva.
    if (up > 0.03 && globals.cloud_coverage > 0.001) {
        let t = globals.cloud_height / up;
        let p = (globals.camera.xz + dir.xz * t) / 24.0 + vec2(globals.time * globals.cloud_speed, 0.0);
        let q = floor(p * 12.0) / 12.0;
        let density = fbm(q);
        let cover = smoothstep(1.0 - globals.cloud_coverage, 1.0 - globals.cloud_coverage + 0.18, density);
        // A horizonthoz közel elhalványul, a nappal szemben sötétebb az alja.
        let fade = smoothstep(0.03, 0.22, up);
        let lit = 0.75 + 0.25 * clamp(dot(vec3(0.0, 1.0, 0.0), normalize(globals.sun_dir)), 0.0, 1.0);
        sky = mix(sky, globals.cloud_color * lit, cover * fade * 0.92);
    }
    return vec4(sky, 1.0);
}
