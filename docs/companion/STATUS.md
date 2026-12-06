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

## F10: Foundry manager

2026-12-06, branch `feat/planner-f10-foundry`. New crate `crates/foundry` plus
`app/src/foundry.ts` and `app/src/FoundryPanel.tsx`. Not wired into app-core yet: F1–F4 and F6 are
unmerged, so the crate takes mirror input types (`input.rs`) that match their agreed shapes field
for field. Wiring is a conversion done on rebase.

- **Done.** `foundry::view(&FoundryInput) -> FoundryView` lists:
  - builds in the Foundry (F2/F3 `FoundryBuild`), named by recipe result, ready ones first;
  - next builds split into `ready` and `blocked`, each with what to start (unbuilt components,
    then the main blueprint);
  - the total resource shortfall (plan.py `resource_shortfall`, same scope: all parts held, plus
    one part away with progress), each with F6's farm line;
  - a credit shortfall against the wallet;
  - "the next three missions cover X", a greedy plan over F6 farm routes weighted by the share of
    each shortage a run covers, with the blocked sets it unblocks.
  `foundry::card` (READY / BUILD NOW / NEED RES. / FARM, at most 4 rows of 60 characters) and
  `foundry::orbiter_line` feed F9. `FoundryPanel` is F7's fifth Planner view, and it opens with a
  one-line answer.
- **Spec over reference.** Readiness counts credits and the resources of component sub-builds; plan.py
  leaves out both. So the eyes DB's `ready_now` (Garuda, Sarofang Prime) can differ once F4 feeds
  real data.
- **Amendment 2.** No desktop notification. A ready build shows in the tab and on the overlay
  cards. Readiness is recomputed from `completes_at_ms` on the caller's clock, so it never needs an
  inventory refresh.
- **Unknown vs empty.** `builds_known = false` when the sync didn't carry `PendingRecipes`, and an
  unknown wallet never blocks a build (`credits_short: null`).
- **Review round 1 fixes.**
  - A set whose part is still in the Foundry goes to `waiting` with `awaiting` parts (claim or
    time left), never to "start". This needs F4's new `SetProgress.awaiting` (requested).
  - Every surface names the component to start ("Garuda Systems"), not the set.
  - Mission `unblocks` shares stock, expected yield and wallet between blocked sets.
    `ready_together = false` marks ready sets that compete for stock as a choice.
  - The tab shows "credits needed, balance unknown" when the wallet is unknown.
- **Review round 2 fixes.**
  - A waiting set still offers its components held as blueprints (never the main blueprint)
    when its resources and credits cover it.
  - When the startable sets compete for stock (`ready_together = false`), the card, the Orbiter
    line and the headline show one set's starts plus "(or N more)".
- **Review round 3 fixes.**
  - The Foundry runs one build per recipe at a time, claimed or not
    (wiki.warframe.com/w/Foundry#Forging). A recipe in the timer list or in F4's `awaiting` is
    never an immediate start; a later copy (Akbronco's second Bronco Prime) becomes an awaited
    part. Repeated recipes are suggested once.
  - The tab's waiting row uses the same affordability check as the card and shows the shortage
    instead of "start".
- **Open.** Wire `PlannerView.foundry` in app-core (F7), F9's card hook, and a parity run on the
  eyes DB once F4 lands.
