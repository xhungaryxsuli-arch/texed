---
name: user-background
description: "User comes from OpenGL, is not familiar with multithreading; writes unstructured Hungarian prompts (answering questions) and that is fine"
metadata:
  type: user
---

- Comes from OpenGL: uses GL words (VAO, SSBO) for concepts; map them to our engine terms without making it awkward.
- Does not know multithreading yet: hide threads behind simple APIs (e.g. `chunks.generate(area, fn)`), explain the one rule they must know in plain words.
- Writes prompts unstructured, answering questions in order; confirmed that is OK for them, no need to suggest more structure.
- Wants a module overview diagram (mermaid) later, once they call the chunk system done; not before.

Related: [[feedback-api-style]], [[engine-architecture]].
