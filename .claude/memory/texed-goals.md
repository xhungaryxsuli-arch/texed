---
name: texed-goals
description: Where the texed texture editor should go (pro vector art editor) and the user's complaints as of 2026-12-03
metadata:
  type: project
---

texed (`tools/texed`) should become a real, professional **vector art** editor. The reference textures the user studies were made in Adobe Photoshop; texed should feel close to that level. Few tutorials exist for the target style, so the user is learning it as they go.

Complaints (2026-12-03): missing icons in places; too few paste options (rotate/flip etc. on copy-paste); sometimes laggy; selection is not smart (dragging to select several moves the back layer instead; no ctrl/shift multi-select); wants a right-click context menu for quick color etc., or a far more practical sidebar.

Launched from the desktop menu (~/Desktop/menu.json, under "Klaudia", fullscreen).

Status 2026-12-03: selection (marquee, Ctrl/Shift multi-select, backdrop never moves on drag, layer lock), right-click menu, paste/transform options, icons and the main lag sources were fixed. The user chose the right panel layout "layers on top" (selection quick-bar, Rétegek, Alakzat; Textúra and Animáció collapsible). Still open: the per-frame full `Content` clone/compare in `track_changes`, and the context menu has only been checked by headless tests, not by hand.

**How to apply:** treat these as the texed backlog; fix the interaction basics (selection, multi-select, context menu, perf) before adding new tools. Related: [[vector-not-voxel]].
