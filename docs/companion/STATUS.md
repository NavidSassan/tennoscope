# Companion status

## Wave 0: unknowns (read-only)

2026-12-06, branch `feat/planner-wave0`. Details and file:line evidence in
[wave0-findings.md](wave0-findings.md). No code changed; nothing was run against the game.
The F1/F2 *(verify)* items are settled by their own threads and not recorded here.

- **F9 overlay spike.** Native Wayland: no; a Tauri `xdg_toplevel` can't stay on top, refuse
  focus or position itself without layer-shell. XWayland: very likely yes, because TennoScope
  already forces GDK X11 and shows an override-redirect `Utility` window. In Hyprland v0.52.0 that
  window floats, is drawn above a fullscreen window and never takes focus. Still open: a live check
  on Hyprland (no game needed), hiding when Warframe isn't focused (TennoScope has none), and the
  Python card placements. Recommendation: keep the Python layer-shell overlay on Hyprland until
  that passes (review-notes amendment 6). A layer-shell port inside Tauri would need a separate
  Wayland-backend process.
- **F15 lag.** A refresh scans the game's memory through `/proc/<pid>/mem` in 1 MiB preads: 152 MiB
  preferred plus 64 MiB fallback, and the **whole address space** when the credential isn't found.
  Likely causes, unverified: contention on the game's `mmap_lock`, pages faulted or swapped into
  the game, and a normal-priority scan. Nothing stops a refresh during a mission, and the EE.log
  monitor also starts refreshes on `Inventory sync done`. Next: measure per phase and frame times.
- **Port map.** Python functions, tests and fixtures per feature F1–F17 are listed. Navid's
  `sets.py`/`relics.py` aren't in the bundle, so the F4 filters, the F5 trace plan and G2/G3 have no
  Python reference. F16 and F17 have none either.
- **Checks:** docs only; the four checks were not run because no code changed.
