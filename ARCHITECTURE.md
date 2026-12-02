# Architektúra

Vulkan (ash) + GLFW alá egy OpenGL-szerű réteg, Bevy ECS-be (app/ecs/input/math) csomagolva.
Shaderek WGSL-ben, naga fordítja SPIR-V-re. Minden feature után frissül.

```mermaid
graph TD
    main["src/main.rs<br/>chunk demó"]
    features["examples/features.rs<br/>GPU-teszt"]
    wgslint["src/bin/wgslint.rs<br/>shader linter"]

    subgraph engine["src/engine/ (nyilvános)"]
        assets["assets.rs<br/>Assets, Image"]
        blocks["blocks.rs<br/>blocks!, BlockTable"]
        chunks["chunks.rs<br/>Chunks, ChunksPlugin"]
        renderer["chunk_renderer.rs<br/>ChunkRenderer, Face"]
        wgsl["wgsl/<br/>preprocess, analyze"]
    end

    subgraph internal["src/engine/internal/ (Vulkan-wrapper, rejtett)"]
        graphics["graphics.rs<br/>Graphics, GraphicsPlugin"]
        res["resources.rs<br/>Buffer, Texture"]
        shader["shader.rs<br/>Shader, hot reload"]
        rend["renderer.rs<br/>frame, draw, ring"]
        pipe["pipeline.rs<br/>State, pipeline cache"]
        dev["device.rs, swapchain.rs,<br/>depth.rs, target.rs"]
        win["window.rs, input.rs,<br/>frame_limiter.rs"]
    end

    main --> chunks & renderer & assets & blocks & graphics
    features --> graphics
    wgslint --> wgsl
    assets --> blocks
    renderer --> chunks & blocks & assets & graphics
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
| `engine/internal/device.rs`, `swapchain.rs`, `depth.rs`, `target.rs` | Vulkan eszköz, swapchain, mélységi buffer, render targetek | `RenderTarget` |
| `engine/wgsl/` | GPU-független WGSL előfeldolgozó (include, struct a structban) és elemző | `analyze`, `preprocess` |
| `engine/assets.rs` | Fájlbetöltés az `assets/` mappából, csak CPU-adat | `Assets`, `Image`, `AssetError` |
| `engine/blocks.rs` | Blokk-enum makró, `blocks.txt` (tiles + blocks) parser | `blocks!`, `BlockId`, `TileId`, `BlockTable`, `Side` |
| `engine/chunks.rs` | Chunkok a memóriában, párhuzamos generálás, üzenetek | `Chunks`, `Chunk`, `ChunkHandle`, `ChunkLoaded`, `ChunksPlugin` |
| `engine/chunk_renderer.rs` | Chunk meshelés (instancolt quadok, AO), rajzolás | `ChunkRenderer`, `ChunkRendererDesc`, `Face`, `BlockTextures` |

## Asset-mappák

- `assets/engine/`: az engine saját assetjei (pl. `shaders/chunk.wgsl`).
- `assets/`: a játéké (`blocks.txt`, `textures/`, `shaders/`).

## Egy frame (chunkok)

1. `Update`: a játék rendszerei (`chunks.load`, szerkesztés + `renderer.set_dirty`, `renderer.draw`).
2. `PostUpdate`: `generate_chunks` (a függő chunkok párhuzamos generálása → `ChunkLoaded`/`ChunkUnloaded`),
   utána `sync_chunk_renderer` (piszkos chunkok párhuzamos meshelése → `ChunkMeshLoaded`/`ChunkMeshUnloaded`).
