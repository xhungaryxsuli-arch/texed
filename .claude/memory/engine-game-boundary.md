---
name: engine-game-boundary
description: "Division of labor and the line between engine and game code (user writes game, AI writes engine)"
metadata:
  type: feedback
---

User writes the game-specific code (src/main.rs game logic, pigs.rs, water.rs, ...); the AI writes the engine (src/engine/**, internal Vulkan wrapper, texed tool). Team's other half isn't working yet, user wants to "chill" and finish the mandatory engine work first.

Line: engine = mechanism + generic data-driven renderers; game = policy (what/where/when/parameters). Test: could another game use it unchanged by passing different data? Examples: `liquid` block flag, particles, water-surface quads, effect chain = engine; where water surfaces are, when the camera is underwater, splash presets, ambient dust = game (demo code in src/water.rs is just a demo of the pattern). Effects are a trait the game can implement itself. Physics (2026-12-03): engine = Body/PhysicsWorld/OrbitCamera/fixed step; game = player controller (src/player.rs), tuning, animation state selection. Foliage deferred (many kinds, user: "not yet").

**Lesson (2026-12-03):** commit 697e8a9 shipped a ~1200-line near-complete game (worldgen, player, pigs, water demo) the user never asked for; they deleted it and were left with no small base to extend. Never write game logic beyond a minimal skeleton the user can read in one sitting. Demos of a new engine feature: a few lines, or in `examples/`, never grown into main.rs. Ask before adding any game-side file.

**Why:** user asked (2026-12-03) after worrying that foliage/grass sway/water were too close to game logic.
**How to apply:** when adding an engine feature, expose data-in APIs (spawn/set_surfaces/Effect trait), keep decisions out; demo usage lives in src/ game files.
