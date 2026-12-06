# Companion status

## Wave 0: unknowns (read-only)

2026-12-06, branch `feat/planner-wave0`, revised after review. Details and file:line evidence in
[wave0-findings.md](wave0-findings.md). No code changed; nothing was run against the game.
The F1/F2 *(verify)* items are settled by their own threads and not recorded here.

- **F9 overlay spike.** Native Wayland: no (code); a Tauri `xdg_toplevel` can't stay on top,
  refuse focus or position itself without layer-shell. XWayland on Hyprland 0.49.0: **no
  (measured on Dominik's PC, per the lead's report)**. A dummy override-redirect `Utility` window
  with Tao's 1×1 input region (not a TennoScope run, no click test) is drawn over a tiled XWayland
  window but not over a fullscreen one, mapped before or after the switch; it stays unfocused and
  hover passes to the window below. The v0.52.0 source reading
  (floats, drawn over fullscreen, never focused) is a hypothesis for newer versions only; the same
  reading of v0.49.0 predicted the wrong result. Decision: keep the Python layer-shell overlay on
  Hyprland (review-notes amendment 6). If we choose native layer-shell while the main process
  keeps its forced X11 backend, use a Wayland sidecar; a compositor rule such as `pin` and newer
  Hyprland versions are untested. TennoScope also lacks hide-when-unfocused and the Python card
  placements.
- **F15 lag.** Not explained yet; only hypotheses. A refresh reads the game's memory through
  `/proc/<pid>/mem` in 1 MiB reads (152 MiB, then a 64 MiB sample, then all remaining eligible
  mappings when nothing or one ambiguous pair is found). Hypotheses: `mmap_lock` contention,
  faults/swap-in in the game, CPU/I/O competition. Guards are Full mode, no access transition, one
  refresh at a time and a 15 s debounce; none checks for a mission, and the EE.log monitor
  refreshes on `Inventory sync done`. Separately, `clear_refs` runs at every reward screen, i.e.
  every endless round, so each round is a possible hitch source too. Next: instrument per pass,
  offline workload, passive frame-time observation; no induced mid-mission refresh without the
  player's approval. O4/O5 stay gated on this and the four live cases.
- **Port map.** Python functions, tests and fixtures per feature F1–F17 are listed. `summary.json`
  is a reference, not the F4/F5 oracle: four `plan.py` behaviours contradict the spec and are
  listed as exceptions. Dominik's weighted ranking is the optional scoring; the default needs
  sanitized `sets.py`/`relics.py` outputs on pinned inputs, which we don't have. `index.html` is a
  local visual reference only. The squad-name roster, raw-line capture and `_reward_choice` are
  non-parity internals.
- **Checks:** docs only; the four checks were not run because no code changed.
