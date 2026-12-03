---
name: prisms-and-block-entities
description: Design of Prism (box baked into chunk mesh) and BlockEntity (static multi-part model) — what lives where, user's decisions
metadata:
  type: project
---

Model kinds (`ModelKind` in src/engine/entity/model.rs, `kind` field of the .ent file, texed `+ Új` menu): Entity (animated), Block = BlockEntity (static multi-part, no animation, one cell, origin = cell floor center, game handles direction), Prism (exactly one part + one cube, only size + 6 face textures editable).

- Prisms are baked into the chunk mesh (chunk_renderer/prism.rs, mesh.rs `PrismFace` 32 B, shaders chunk_prism*.wgsl, shared `chunk_shade.wgsl`). Hidden faces culled against solid blocks and exactly-covering neighbor prisms of the same chunk. Textures come from the BLOCKS atlas (texed bake puts prism textures there). Worldgen writes `chunk.add_prism(PrismId, float pos = min corner in chunk-local blocks, facing: Side = where the top points)`; `chunk.add_block_entity(ModelId, cell)`.
- BlockEntities: per-chunk static group in EntityRenderer (`add_static_group`, frustum culled), entity atlas.
- User decisions: BlockEntity name kept; placement is free floats (no Min/Center/Max); the game decides placement; no AABB/physics yet; ChunkHandle stays single (chunk unload drops everything).
- Perf lessons (iGPU, debug): per-instance spawning of 130k prisms was the FPS killer; shadows cost ~8 FPS; GPU is face-count bound → next idea: greedy meshing of block faces.

**Why:** user wants prisms fast and "voxel-like" (logs, terrain slabs), placed by worldgen.
**How to apply:** do not spawn prisms one by one; keep new static geometry in chunk meshes.
