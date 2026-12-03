---
name: feedback-api-style
description: User's API/design preferences for the engine - OpenGL-feel, no global state, resources over plugin fields
metadata:
  type: feedback
---

- Plugins are unit structs with NO fields; configuration lives in Resources inserted before `add_plugins` (e.g. WindowDesc, FrameLimiter).
- Use `..default()` desc structs for options; no thread-local/global context; `Graphics` is a cheap Clone+Send+Sync handle used as `Res<Graphics>`.
- OpenGL-like feel (shader.uniform, texture binding, draw anywhere) but Vulkan underneath; only three primitives: Buffer, Texture, Shader (no Mesh/Material, no VertexArray, no descriptors exposed).
- Exit via Bevy `AppExit` message, time via `Res<DeltaTime>(Duration)` from FrameLimiter plugin, input via bevy_input types.
- Asset loading is separate from Graphics.

- For big features the user wants a separate design phase first: agree on a concrete API (signatures + usage example) before any code.

**Why:** user finds heavy abstractions "kindergarten" and hates hidden global state in Rust; wants Zig-like clarity.
**How to apply:** propose designs in this style; explain any hidden cost honestly; answer questions as questions (they say when something is a question, not a request).
