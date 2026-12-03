---
name: feedback-visual-testing
description: "How to run visual/input tests of the demo on the user's X11 laptop without disturbing them"
metadata:
  type: feedback
---

Visual tests run the demo on the user's real screen (DISPLAY=:0, X11). Screenshot with `import -window $WID`; send input with xdotool.

- `xdotool windowactivate` + keys without `--window` steals focus and the keys go to whatever is focused. Tell the user before such input tests, and keep them short.
- `xdotool key --window` (XSendEvent) works for letters (WASD/F/G) but GLFW ignored it for arrow keys; arrows needed real focused-window keys.
- The user often runs/plays the demo themselves (same window title). Never find the window by name: start the binary with `& PID=$!` and use `xdotool search --pid $PID`, then `kill $PID`.
- `cargo clippy` does not rebuild target/debug/f: always `cargo build` before running the demo.
- The user's laptop sometimes beeps (PC speaker / X bell) during tests even when muted; `xset b off` / blacklisting pcspkr turns it off.

**Why:** the user works on other things while tests run and asked whether they may switch focus away (2026-12-02).
**How to apply:** screenshot-only runs: the user can keep working. Synthetic input runs: warn them first.
