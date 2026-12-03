# CLAUDE.md

## Memory

Claude's long-term notes about this project live **in the repo**, in `.claude/memory/`,
not in `~/.claude`. They are committed with the code, so the friend on the project (and
any machine) sees the same notes.

- `.claude/memory/MEMORY.md` is the index: one line per note, `- [Title](file.md) — hook`.
- Every other file is **one fact**, with frontmatter:

  ```markdown
  ---
  name: short-kebab-slug
  description: one line, used to decide whether the note is relevant
  metadata:
    type: user | feedback | project | reference
  ---

  The fact. For feedback/project notes also **Why:** and **How to apply:**.
  Link related notes with [[their-slug]].
  ```

- Types: `user` = who the user is and how they talk; `feedback` = how to work (corrections
  and approaches that worked); `project` = goals, plans, decisions not visible in the code;
  `reference` = links to outside things.
- Before adding a note, check whether one already covers it and update that instead.
  Delete notes that turn out to be wrong. Use absolute dates (2026-12-03), never "yesterday".
- Don't write down what the code or git history already says.
- Notes may be stale: if one names a file, function or flag, check it still exists before
  relying on it.
- Language: notes are in English; talk to the user in Hungarian.

On this machine `~/.claude/projects/-home-lev1-Projects-f/memory` is a symlink to
`.claude/memory/`, so Claude's built-in memory writes land here too. On a new machine, either
recreate the symlink or just read `.claude/memory/MEMORY.md` at the start of a session.

## Ground rules (details in the memory notes)

- The user writes the game (`src/main.rs` and game files); Claude writes the engine
  (`src/engine/**`) and tools (`tools/texed`). Never write game logic beyond a small skeleton
  the user asked for. See `.claude/memory/engine-game-boundary.md`.
- Big features: agree on the API (signatures + usage example) before writing code.
