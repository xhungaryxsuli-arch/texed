# Architektúra

Vulkan (ash) + GLFW alá egy OpenGL-szerű réteg, Bevy ECS-be (app/ecs/input/math) csomagolva.
Shaderek WGSL-ben, naga fordítja SPIR-V-re. Minden feature után frissül.

```mermaid
graph TD
    main["src/main.rs<br/>chunk demó (pigs.rs, fps.rs)"]
    features["examples/features.rs<br/>GPU-teszt"]
    wgslint["src/bin/wgslint.rs<br/>shader linter"]
    texed["tools/texed/<br/>textúraszerkesztő"]

    subgraph engine["src/engine/ (nyilvános)"]
        assets["assets.rs<br/>Assets, Image"]
        blocks["blocks/<br/>blocks!, BlockFile, BlockTable"]
        chunks["chunks.rs<br/>Chunks, ChunksPlugin"]
        renderer["chunk_renderer/<br/>ChunkRenderer, Face, PrismFace"]
        entity["entity/<br/>EntityRenderer, EntityModel, Animator"]
        shadow["shadow_renderer.rs<br/>ShadowRenderer, ShadowMap"]
        wgsl["wgsl/<br/>preprocess, analyze"]
    end

    subgraph internal["src/engine/internal/ (Vulkan-wrapper, rejtett)"]
        graphics["graphics.rs<br/>Graphics, GraphicsPlugin"]
        res["resources.rs<br/>Buffer, Texture"]
        shader["shader.rs<br/>Shader, hot reload"]
        rend["renderer.rs<br/>frame, draw, ring"]
        pipe["pipeline.rs<br/>State, pipeline cache"]
        dev["device.rs, swapchain.rs,<br/>attachment.rs, target.rs"]
        win["window.rs, input.rs,<br/>frame_limiter.rs"]
    end

    main --> chunks & renderer & shadow & assets & blocks & graphics
    features --> graphics
    wgslint --> wgsl
    texed --> blocks
    assets --> blocks
    renderer --> chunks & blocks & assets & graphics
    renderer -. Prism-modellek .-> entity
    entity --> blocks & assets & graphics
    texed --> entity
    chunks --> blocks
    shader --> wgsl
    graphics --> rend & res & shader & win & dev
    rend --> pipe & res & shader & dev
```

| Modul | Mit csinál | Fő típusok |
|---|---|---|
| `engine/internal/graphics.rs` | A grafika belépési pontja, ablak + Vulkan context, GLFW futtató ciklus | `Graphics` (resource, olcsó klón), `GraphicsPlugin`, `Clear` |
| `engine/internal/resources.rs` | GPU bufferek és textúrák (késleltetett felszabadítás) | `Buffer`, `BufferDesc`, `Texture`, `TextureDesc` |
| `engine/internal/shader.rs` | Shader program, uniformok/textúrák/bufferek név szerint, hot reload | `Shader`, `ShaderSource` |
| `engine/internal/renderer.rs` | Frame-ek, rajzolás, uniform ring buffer, render passok | `DrawDesc`, `Indirect` |
| `engine/internal/pipeline.rs` | Rajzolási állapot és pipeline cache | `State`, `Blend`, `Cull`, `DepthState` |
| `engine/internal/vertex.rs` | Vertex layoutok, `impl_vertex!` | `Vertex`, `VertexLayout` |
| `engine/internal/window.rs`, `input.rs` | GLFW ablak, események → Bevy input | `WindowDesc`, `Cursor`, `TextInput` |
| `engine/internal/frame_limiter.rs` | FPS-korlát, idő | `FrameLimiter`, `DeltaTime`, `Time` |
| `engine/internal/device.rs`, `swapchain.rs`, `attachment.rs`, `target.rs` | Vulkan eszköz, swapchain, mélységi és MSAA képek (`WindowDesc::msaa`, alapból 4x, a swapchainre oldva), render targetek | `RenderTarget` |
| `engine/wgsl/` | GPU-független WGSL előfeldolgozó (include, struct a structban) és elemző | `analyze`, `preprocess` |
| `engine/assets.rs` | Fájlbetöltés az `assets/` mappából, csak CPU-adat | `Assets`, `Image`, `AssetError` |
| `engine/blocks/` | Blokk-enum makró; `file.rs`: a `blocks.txt` szintaxisa (olvasás + írás, a szerkesztő is használja); `table.rs`: enumhoz és képekhez kötés | `blocks!`, `BlockId`, `TileId`, `BlockFile`, `TileMaterial`, `Pom`, `BlockTable`, `Side` |
| `engine/chunks.rs` | Chunkok a memóriában, párhuzamos generálás, üzenetek; a chunk a blokkok mellett Prismeket (`add_prism`) és BlockEntityket (`add_block_entity`) is tárol, a worldgen írja őket | `Chunks`, `Chunk`, `ChunkHandle`, `ChunkLoaded`, `PrismPlacement`, `BlockEntityPlacement`, `ChunksPlugin` |
| `engine/chunk_renderer/` | `mesh.rs`: meshelés (instancolt quadok, AO; a Prismek oldalai a takart oldalak kihagyásával, `PrismFace`); `prism.rs`: a `ModelKind::Prism` modellek a blokk-csempékre kötve, elforgatás (`face_map`); `textures.rs`: szín- és anyag-atlasz, `GpuTile`; `mod.rs`: rajzolás, normal map, lépcsős POM texelenkénti sugárkövetéssel (valódi falak, saját árnyék, zugok szórtfény-takarása; shader: `chunk_shade.wgsl` a közös árnyalás, `chunk.wgsl` blokkok, `chunk_prism.wgsl` + `chunk_prism_face.wgsl` Prismek, `chunk_face.wgsl`, `chunk_pom.wgsl`), világító csempék, látótér-vágás, `draw_shadow` |  `ChunkRenderer`, `ChunkRendererDesc`, `ChunkView`, `Lighting`, `Face`, `PrismFace`, `PrismId`, `BlockTextures` |
| `engine/entity/` | Entitás-modellek (`.ent`, RON): részek (csontok), kockák és lapok, animációk; `ModelKind`: **Entity** (mozgó, animált), **Block** (BlockEntity: mozdulatlan, több részes, a chunkban egy cellához kötve) és **Prism** (egyetlen doboz, csak méret + 6 oldal; a chunk mesh-be sül). `renderer.rs`: modellenként egy instancolt draw; a mozgó példányok csontmátrixai frame-enként, a mozdulatlan csoportok (`add_static_group`, chunkonként, látótér-vágva) egyszer; `placed.rs`: a chunkok BlockEntityi → csoport; `animator.rs`, `pose.rs`, `geometry.rs`: ugyanazt számolja a texed előnézete | `EntityModel`, `ModelKind`, `EntityRenderer`, `EntityRenderHandle`, `StaticGroupId`, `Animator`, `EntityLibrary` |
| `engine/shadow_renderer.rs` | Irányított fény árnyéktérképe, 3 kaszkád (24 / 96 / 384 blokk sugár, 1024², R32Float), kaszkádonként csak akkor rajzol újra, ha egy 16 blokk magas vető árnyéka texelnyit mozdul; a mozgó vetők (entitások) csak az első kaszkádba, és csak ha a közelben mozog valami (`EntityRenderer::dynamic_revision_near`); a vetők a closure-ben rajzolnak bele | `ShadowRenderer`, `ShadowDesc`, `ShadowMap`, `ShadowPass` |
| `tools/texed/` | Vektoros textúra- és entitásszerkesztő (egui; az entitás-mód: részek fája jobb klikk menüvel, animációs idővonal, Prism-szerkesztő, 3D nézet): `doc/` adatmodell, raszterizálás, export, globális színpaletták (`palette.rs`), szakaszhajlítás (`shape::bend`); `ui/` felület, `ui/tools/` vászoneszközök (toll: csak pontok, görbítés utólag a szakaszok/pontok húzásával; vágólap: `clipboard.rs`), `ui/palette.rs` színgomb + felugró színválasztó a palettákkal; a jobb panel alján rögzített 3D előnézet; `pom.rs` a POM CPU-s referenciája (tesztekkel), `preview.rs` kocka-előnézet | `Texture`, `Shape`, `Project`, `Maps`, `Palettes` |

## Asset-mappák

- `assets/engine/`: az engine saját assetjei (pl. `shaders/chunk.wgsl`).
- `assets/`: a játéké (`blocks.txt`, `textures/`, `shaders/`, `entities/*.ent` + `entities/tiles.txt`).

## Egy frame (chunkok)

1. `Update`: a játék rendszerei (`chunks.load`, szerkesztés + `renderer.set_dirty`, `renderer.draw`).
2. `PostUpdate`: `generate_chunks` (a függő chunkok párhuzamos generálása → `ChunkLoaded`/`ChunkUnloaded`),
   utána `sync_chunk_renderer` (piszkos chunkok párhuzamos meshelése, blokkok és Prismek együtt →
   `ChunkMeshLoaded`/`ChunkMeshUnloaded`) és `sync_chunk_models` (a chunkok BlockEntityi → mozdulatlan csoport).
3. `PreUpdate`: az animációk léptetése (`EntityPlugin`).

## Prismek és BlockEntityk

- A worldgen a chunkba írja őket (`chunk.add_prism(PrismId, pos, facing)`, `chunk.add_block_entity(modell, cella)`); nem
  egyesével spawnoljuk. A `pos` szabad float (a doboz legkisebb sarka, chunk-koordinátában), a `facing` a doboz tetejének
  iránya (6 irány). Nincs AABB / fizika még; a lerakott doboz mérete: `placed_size`.
- A Prism a chunk mesh része: a cellahatárra eső oldalait a túloldali tömör blokk vagy egy pontosan fedő szomszéd Prism
  (ugyanabban a chunkban) takarja, ezek kimaradnak. A textúrái a **blokkok atlaszában** vannak (a texed oda exportálja).
- A BlockEntity (pl. munkapad) az entitás-atlaszt használja; a modell origója a cella alján, vízszintesen középen van.

## Textúrák

- Forrás: `assets/textures/src/*.vtex` (vektoros, RON), a `tools/texed` szerkeszti: `cargo run -p texed`.
- Mentéskor (Ctrl+S) vagy `cargo run -p texed -- --export`: `textures/blocks.png` (szín), `textures/blocks_mat.png`
  (R, G: normál; B: mélységi szint / 5; A: világítás) és az újraírt `blocks.txt`; az entitásoknak külön atlasz
  (`textures/entities.png`, `entities_mat.png`, `entities/tiles.txt`), a `.ent` modellek az `entities/` mappában.
  A Prism-modellek textúrái a blokkok atlaszába kerülnek. Ezeket ne szerkeszd kézzel.
- Színpaletták: `assets/textures/palettes.ron` (globális, minden textúrához; a texed azonnal menti, nem visszavonható).
- Vágólap: a texed a kijelölt alakzatot RON szövegként teszi a rendszer vágólapjára (`texed-alakzat` fejléccel),
  így textúrák és ablakok között is beilleszthető; más méretű textúrában arányosan méreteződik.
- A napszak, a nap/hold iránya és a fények a játéké (`main.rs`: `DayCycle`), az engine `ChunkView`-ban kapja meg,
  az árnyéktérképpel együtt (`ShadowRenderer::render` a fény irányával).
