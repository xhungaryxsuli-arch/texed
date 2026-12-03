// Víz felületek (`WaterSurfaceRenderer`): minden instance egy négyszög (origin + edge_u / edge_v).
// A felszín hullámzik: a csúcspontok a világ x-z helyétől és az időtől függő hullámmagasságot kapnak
// (a szomszédos lapok közös csúcsa ugyanoda kerül, ezért nincs repedés). A színt a víz csempéje adja
// (a blokk-atlaszból, pontos texelekkel, görgetve), a fényt a nap és a hullámok normálisa; a part
// felé (kis mélység) a víz átlátszóbb, a hullámtaréj habosabb.

struct Globals {
    view_proj: mat4x4<f32>,
    camera: vec3<f32>,
    sun_dir: vec3<f32>,
    sun_color: vec3<f32>,
    ambient: vec3<f32>,
    // A csempe (a blokk-atlaszban): min.xy, size.xy; tile_valid = 0: sima szín.
    tile_min: vec2<f32>,
    tile_size: vec2<f32>,
    tile_valid: u32,
    // Animált csempe: képkockák száma és sebessége (a kockák függőlegesen egymás alatt).
    tile_frames: u32,
    tile_fps: f32,
    time: f32,
    color: vec3<f32>,
    // x: átlátszatlanság sekélyen, y: mélyen.
    opacity: vec2<f32>,
    scroll: vec2<f32>,
    // Egy csempe-ismétlés hány blokk.
    uv_scale: f32,
    wave_height: f32,
    wave_length: f32,
    wave_speed: f32,
    glint: f32,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;

// A hullámok: négy különböző irányú és hosszúságú szinusz. x: magasság (-1..1), yz: a lejtés
// (a magasság deriváltja x és z szerint, blokkonként).
fn waves(p: vec2<f32>, t: f32) -> vec3<f32> {
    let k0 = 6.2831853 / globals.wave_length;
    var dirs = array<vec2<f32>, 4>(vec2(0.8, 0.6), vec2(-0.5, 0.86), vec2(0.97, -0.24), vec2(-0.3, -0.95));
    var scale = array<f32, 4>(1.0, 1.7, 2.6, 4.1);
    var amp = array<f32, 4>(0.5, 0.3, 0.14, 0.06);
    var speed = array<f32, 4>(1.0, 1.3, 1.7, 2.3);
    var h = 0.0;
    var d = vec2(0.0);
    for (var i = 0; i < 4; i++) {
        let k = k0 * scale[i];
        let phase = dot(p, dirs[i]) * k + t * globals.wave_speed * speed[i] * 1.6;
        h += amp[i] * sin(phase);
        d += amp[i] * k * cos(phase) * dirs[i];
    }
    return vec3(h, d);
}

struct QuadIn {
    @location(0) origin_flow_x: vec4<f32>,
    @location(1) edge_u_flow_y: vec4<f32>,
    @location(2) edge_v: vec4<f32>,
    @location(3) depth: vec4<f32>,
}

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) depth: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, q: QuadIn) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
        vec2(1.0, 1.0), vec2(0.0, 1.0), vec2(0.0, 0.0),
    );
    // A sarkok mélysége: origin, +u, +u+v, +v.
    var corner_index = array<u32, 6>(0u, 1u, 2u, 2u, 3u, 0u);
    let c = corners[vertex];
    var world = q.origin_flow_x.xyz + q.edge_u_flow_y.xyz * c.x + q.edge_v.xyz * c.y;
    let flow = vec2(q.origin_flow_x.w, q.edge_u_flow_y.w);
    let depth = q.depth[corner_index[vertex]];

    // A part felé (kis mélység) laposodó hullámok.
    let w = waves(world.xz, globals.time);
    world.y += w.x * globals.wave_height * (0.25 + 0.75 * clamp(depth * 1.5, 0.0, 1.0));

    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4(world, 1.0);
    // A csempe-koordináta a blokk-méretben, hogy a szomszédos lapok folytatódjanak.
    out.uv = world.xz / globals.uv_scale + (globals.scroll + flow) * globals.time;
    out.world = world;
    out.depth = depth;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var color = globals.color;
    if (globals.tile_valid != 0u) {
        // Pontos texel a csempéből, körbeismételve.
        let st = fract(in.uv);
        var frame = 0u;
        if (globals.tile_frames > 1u) {
            frame = u32(floor(globals.time * globals.tile_fps)) % globals.tile_frames;
        }
        let base = globals.tile_min + vec2(0.0, f32(frame) * globals.tile_size.y);
        let px = vec2<i32>(base + min(floor(st * globals.tile_size), globals.tile_size - 1.0));
        color = textureLoad(atlas, px, 0).rgb * globals.color;
    }

    let w = waves(in.world.xz, globals.time);
    // A normál a hullám lejtéséből; a magasság a blokk-méretű hullámmagassággal arányos.
    let normal = normalize(vec3(-w.y * globals.wave_height, 1.0, -w.z * globals.wave_height));
    let crest = clamp(w.x, -1.0, 1.0);

    let to_eye = normalize(globals.camera - in.world);
    let sun = max(dot(normal, globals.sun_dir), 0.0);
    // A völgyek sötétebbek, a taréjok világosabbak.
    let shade = 0.85 + 0.25 * crest;
    var light = globals.ambient + globals.sun_color * sun;
    let half_vec = normalize(globals.sun_dir + to_eye);
    let spec = pow(max(dot(normal, half_vec), 0.0), 80.0) * globals.glint;
    var rgb = color * light * shade + globals.sun_color * spec;

    // Hab: a taréjon és a parton (kis mélységnél), pontozott, pixeles mintával.
    let cell = floor(in.world.xz * 6.0);
    let noise = fract(sin(dot(cell, vec2(12.9898, 78.233)) + floor(globals.time * 2.0)) * 43758.5453);
    let foam_amount = smoothstep(0.55, 0.95, crest) * 0.7 + (1.0 - smoothstep(0.0, 0.25, in.depth)) * 0.8;
    let foam = step(1.0 - foam_amount * 0.6, noise);
    rgb = mix(rgb, vec3(0.95, 0.98, 1.0) * (globals.ambient + globals.sun_color * 0.6), foam);

    let alpha = mix(globals.opacity.x, globals.opacity.y, clamp(in.depth, 0.0, 1.0));
    return vec4(rgb, clamp(alpha + spec + foam * 0.4, 0.0, 1.0));
}
