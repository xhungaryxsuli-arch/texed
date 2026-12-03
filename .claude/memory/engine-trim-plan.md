---
name: engine-trim-plan
description: User thinks the engine took over too much; parts of src/engine will be deleted later
metadata:
  type: project
---

On 2026-12-03 the user said the engine absorbed too much (commit 697e8a9 added noise, ChunkStreamer, physics, sky, effects, particles, water surfaces...). Later some of this will be **removed** from the engine. Not decided yet what; the user will say.

Also pending: once the user has made textures, write a minimal (~70 line) skeleton src/main.rs they can extend (window, block table, small flat world, fly camera, draw) and restore src/lib.rs (`pub mod engine;`, deleted by accident with the game files).

**How to apply:** don't build on top of the questionable engine parts or grow them further without asking; when the trim comes, help list what each module does and what depends on it. Related: [[engine-game-boundary]].
