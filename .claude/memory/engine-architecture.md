---
name: engine-architecture
description: Layout and tech decisions for the Vulkan+Bevy game engine in this project (src/engine/internal, WGSL, glfw)
metadata:
  type: project
---

Game graphics backend: Vulkan (ash, 1.3 dynamic rendering + sync2, gpu-allocator), GLFW window (no winit), shaders in WGSL via naga -> SPIR-V, wrapped in Bevy ECS (bevy_app/ecs/input/math only, no bevy_time/winit).

Layout: `src/engine/internal/` = Vulkan wrapper (not public); `src/engine/` = shared engine features (SpriteRenderer etc., close to game); `src/game/` = only unique game logic (future).

Done (2026-12-01): window/input/FrameLimiter, Buffer/Texture/Shader (naga reflection, uniforms by name, `<tex>_sampler` convention, @group(0) only), pipeline cache, draw/draw_arrays/draw_indexed, textured quad verified by screenshot. Shaders use negative viewport for Y-up.

Also done: WGSL preprocessor (engine/internal/preprocess.rs: include + struct-in-struct, field-less struct = namespace; ShaderSource::file for includes, include_wgsl! embedded has none).

Also done: engine/assets.rs (AssetConfig resource + AssetsPlugin, Assets resource: path/read/read_string/load_image, sync only; TextureDesc::from_image). Handle<T>/background loading deferred.

Also done: depth buffer (D32, auto-managed, resized with swapchain; State.depth: Option<DepthState>; gfx.clear(Clear{..})).

Also done: render targets (gfx.render_target, gfx.render_to(&rt, |gfx| ..), rt.color() as Texture; passes tracked in renderer, auto layout barriers).

Also done: shader hot reload (debug builds poll mtimes every 250ms incl. includes; gfx.reload_shaders() manual; failed compile keeps old version; uniform/texture values kept by name; dropped shader versions retire their cached pipelines). Textures/images NOT hot-reloaded yet.

Also done (2026-12-02): lib+bin split (src/lib.rs; engine::wgsl = pure preprocess+analyze shared with src/bin/wgslint.rs), multi @group, storage buffers (shader.buffer(name,&buf); uniform buffers too), BufferUsage flags, instancing (BufferDesc::instance, locations numbered consecutively across vertex buffers), draw family (draw/arrays/indexed/_instanced/_indirect, memory_barrier), device features (multi-draw-indirect, stores/atomics). Verified by examples/features.rs. nvim: ~/.config/nvim/lua/config/wgsl.lua + syntax/wgsl.vim + after/ftplugin/wgsl.lua (wgslint on save/typing, include errors on include line).

User scope rule: this is ONLY a Vulkan backend wrapper to make Vulkan feel like OpenGL; do not build engine-level stuff (sprite renderer, cameras, text...) unless asked. Game is hard 3D.

Also done (2026-12-02, uncommitted until user says): chunk system under src/engine/: blocks.rs (blocks! macro, BlockId 0=air, TileId, BlockTable, Assets::load_blocks::<B>("blocks.txt") with tiles:/blocks: sections), chunks.rs (Chunks resource, load(pos, generator) generates all pending in parallel in PostUpdate via thread::scope, generational ChunkHandle, ChunkLoaded/Unloaded messages, ChunksPlugin), chunk_renderer.rs (Face = instanced quad 8 bytes, BlockTextures = atlas+tiles SSBO, set_dirty, auto neighbor rebuild, ChunkMeshLoaded/Unloaded). Engine assets live in assets/engine/ (chunk.wgsl). Demo in src/main.rs (fly cam, F/G edit). Verified by screenshots.

Planned next: #[derive(Vertex)] (needs proc-macro crate; now `impl_vertex!`), more draw variants (indirect), compute.

**Why:** user wants Zig-like, explicit dev experience and OpenGL-like ergonomics on top of Vulkan.
**How to apply:** put wrapper code under engine/internal, re-export only needed items from engine/mod.rs. Exception (user, 2026-12-02): Chunks and ChunkRenderer (and block-table loading) live directly under src/engine/, NOT engine/internal — game-facing engine features go there.
