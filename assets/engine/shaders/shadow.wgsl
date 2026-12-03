// A napárnyék mintavétele (`ShadowRenderer`), közös a chunkok és az entitások shaderében.
// Az includer adja: `globals` (shadows, shadow_view_proj, shadow_params mezőkkel) és a
// `shadow_map0..2` textúrák (R32Float: a fény felőli legközelebbi felület mélysége, kaszkádonként).

fn shadow_depth(cascade: u32, uv: vec2<f32>) -> f32 {
    switch (cascade) {
        case 0u: { return textureLoad(shadow_map0, vec2<i32>(uv * vec2<f32>(textureDimensions(shadow_map0))), 0).r; }
        case 1u: { return textureLoad(shadow_map1, vec2<i32>(uv * vec2<f32>(textureDimensions(shadow_map1))), 0).r; }
        default: { return textureLoad(shadow_map2, vec2<i32>(uv * vec2<f32>(textureDimensions(shadow_map2))), 0).r; }
    }
}

// 1: a napot nem takarja semmi, 0: árnyékban. A legkisebb (legélesebb) kaszkád, amelyikben a pont
// benne van; egy pontos minta, éles szél. `normal`: a felület geometriai normálja.
fn sun_visibility(world: vec3<f32>, normal: vec3<f32>) -> f32 {
    if (globals.shadows == 0u) {
        return 1.0;
    }
    for (var i = 0u; i < 3u; i++) {
        let params = globals.shadow_params[i];
        let clip = (globals.shadow_view_proj[i] * vec4(world + normal * params.y, 1.0)).xyz;
        // A viewport Y-t fordít: a clip +y a kép teteje.
        let uv = vec2(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
        // Egy kis szegély, hogy a normál menti eltolás se lógjon ki.
        if (all(uv > vec2(0.002)) && all(uv < vec2(0.998)) && clip.z <= 1.0) {
            return select(0.0, 1.0, clip.z <= shadow_depth(i, uv) + params.x);
        }
    }
    return 1.0;
}
