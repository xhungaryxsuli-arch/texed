// Az entitások közös része (`entity.wgsl`, `entity_shadow.wgsl`): egy oldal kibontása.
//
// Rajzolás modellenként egyben: instance = entitás * face_count + oldal. Az oldal a `faces`
// bufferből jön (statikus, a modellek betöltésekor), a rész mátrixa a `bones`-ból (frame-enként).
// Az includer adja: `faces`, `bones`, és `globals` a first_face, face_count, part_count,
// bone_base mezőkkel.

// Lásd `GpuEntityFace` (entity/renderer.rs), 80 bájt.
struct EntityFace {
    // Bal felső sarok a rész terében (modell-egység).
    origin: vec3<f32>,
    part: u32,
    // Jobbra (u) és lefelé (v), a rész terében.
    edge_u: vec3<f32>,
    flags: u32,
    edge_v: vec3<f32>,
    pad0: u32,
    // Az atlaszban, pixelben: a bal felső sarok textúrapontja és a két él.
    uv0: vec2<f32>,
    uv_u: vec2<f32>,
    uv_v: vec2<f32>,
    pad1: vec2<f32>,
}

const FACE_NORMAL: u32 = 1u;
const FACE_EMISSIVE: u32 = 2u;

struct EntityVertex {
    world: vec3<f32>,
    // Az atlaszban, pixelben.
    uv: vec2<f32>,
    face: EntityFace,
    bone: mat4x4<f32>,
}

fn entity_vertex(instance: u32, vertex: u32) -> EntityVertex {
    // Sarkok (u, v), ugyanúgy körbejárva, mint a chunkok oldalai: bal alsó, jobb alsó, jobb felső, bal felső.
    var corners = array<vec2<f32>, 4>(vec2(0.0, 1.0), vec2(1.0, 1.0), vec2(1.0, 0.0), vec2(0.0, 0.0));
    var order = array<u32, 6>(0u, 1u, 2u, 2u, 3u, 0u);
    let face = faces[globals.first_face + instance % globals.face_count];
    let entity = instance / globals.face_count;
    let bone = bones[globals.bone_base + entity * globals.part_count + face.part];
    let c = corners[order[vertex]];

    var out: EntityVertex;
    let local = face.origin + face.edge_u * c.x + face.edge_v * c.y;
    out.world = (bone * vec4(local, 1.0)).xyz;
    out.uv = face.uv0 + face.uv_u * c.x + face.uv_v * c.y;
    out.face = face;
    out.bone = bone;
    return out;
}
