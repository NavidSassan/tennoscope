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

## F5: relic and refinement planner

2026-12-06, branch `feat/planner-f5-relics`. Crate `crates/relic-planner`: pure functions, no I/O,
everything matched by path. Built on local relic types until F1 (`item-graph`) merges. F1 has
confirmed its API (`relics()`, `Relic::path(Refinement)`, `decode_relic`, reward paths as the
part's own path, chances in percent), and the rebase swaps the local types for it. Needs come from
F4: `SetProgress.missing_leaves` feeds `NeededItem.missing`.

**Done**
- `Wants::new(needs, goal, scoring, prices, relics)`: a weight per needed part path, keyed by every
  `held_as` path of F4's missing parts (built component and blueprint). G1 completion, G2 target
  (by item path), G3 next of a kind: the item with the fewest expected relic runs (summed
  1 ÷ best Intact chance of an unvaulted relic per missing part), F4's order on ties and when no
  item of the kind has an estimate. `Wants::from_paths` for F16's partner list.
- `plan(relics, wants, held, void_traces, prices)`: held relics that drop a needed part (`ranked`),
  unvaulted relics that drop one (`farm`), and the Void Trace plan (`refining`). The default score
  is the summed chance of the needed parts at each refinement. Dominik's weighting (plat, 10 if
  unknown, floor 5; ×1.5 started, ×2 last part) is the optional `Scoring::Weighted`. `ranked` is
  sorted by the score at `run_refinement`, the best-scoring refinement among the copies held once
  the planned refinements are done, then by name.
- Trace plan: costs 25/50/100 from Intact, and an already refined relic pays the difference. Every
  held stack (relic and refinement) gets its best step by **chance** gained per trace, in both
  scoring modes (the weighted score only ranks); on a tie, the higher target. Stacks of relics that
  drop a (V) part go first, then gain per trace, then name. Each copy is refined once while its
  step fits the traces left. Advice per held stack: refine to X (copies, traces), later (worth it
  but no traces left), or no; each row carries chance and score before and after. Unknown traces
  refine nothing.
- (V) per part: `RewardView.vaulted_only` marks a needed part that no unvaulted relic drops under
  any of its held-as paths (a relic dropping the built component makes the blueprint farmable).
- `squad(relics, wants, equipped)`: what squadmates' relics drop for you, for the picker card. It
  never feeds `plan` (review note 3). `RankedRelic.radshare` is the chance that one of four Radiant
  copies drops a needed part.
- Public helpers for F8/F9/F16/F17: `relic_value`, `expected_plat`, `Wants::iter`/`weight`/`is_last`,
  `RewardView.last_part`.

**Parity** (`tests/parity.rs`, fixtures in `tests/fixtures/`, all on the scrubbed DB copy with 489
Void Traces):
- **Navid's relics.py, default ranking and trace plan.** Fed relics.py's own needed parts, so the
  test covers F5 alone: the full order of all 89 useful relics, copies, chance before and after
  refining, every needed part's chance and (V) mark (155 parts, 115 marked), and every advice row
  per stack (verdict, from, to, copies, traces). 450 of 489 traces are planned (Neo Z11, Lith H1
  and Neo K7 one Flawless each, Axi A1 5 of 7 Flawless), as relics.py plans them. It also applies
  relics.py's vaulted source (see deviations). The data has no relic whose parts mix (V) and
  farmable, and none held at two refinements; `tests/plan.rs` covers both by hand.
- **Dominik's plan.py, with `Scoring::Weighted`.** It matches every part weight (156 relic rewards),
  the full crack list (91 relics: chance, score, Radiant chance, copies), the top three of
  `summary.json` `crack` and the full farm list (46 relics with best location). plan.py ignores
  traces, so this runs with traces unknown. Order is compared between groups of equal score:
  inside a tie plan.py follows DB row order.
- Fixtures are cut from read-only runs of both tools on copies (`dump_reference.py` and
  `cut_fixtures.py` for plan.py; `navid_dump.py` and `cut_navid.py` for relics.py). They hold no
  wiki prose and no names of other players.

**Deliberate deviations**
- From plan.py: the refinement to run is the held one with the best score; plan.py runs Radiant
  whenever one is held, which lowers a needed common's chance. No relic on the copy is affected.
  Default ranking is by chance, with Dominik's weighting optional (spec).
- From relics.py: `ranked` has one row per relic, ranked at its best runnable copy after
  refining; relics.py ranks each stack. Advice stays per stack, as in relics.py.
- From relics.py: vaulted flags come from relic-generation.json (F1's rule); relics.py reads the
  catalog's. 15 relics differ, all unvaulted per relic-generation (which still lists their drop
  locations, e.g. Axi S20 on Mithra and Mot) and vaulted in the newer catalog; none is held. With
  F1's rule the ranking and trace plan on the copy are unchanged, but 11 needed parts those relics
  drop (Xaku, Trumna and Quassus Prime parts, Epitaph Prime Barrel) lose their (V) mark, first
  visible on Meso G8. Which source is right is an open F1 question.
- G3 is not in either tool. It picks by expected runs rather than F4's order, because the first
  set in F4's order can be the slowest to finish (one part at 2% vs two at 25%).
- Which parts are needed is F4's answer. With F4's needs, relic chances follow its expansion of
  nested masterables (plan.py's rule, spec F1). relics.py doesn't expand them: Neo N2 is 2% there,
  27% with expanded Akvasto needs. The relics.py parity therefore feeds relics.py's needs.

**Open**
- Rebase onto F1 and wire `item-graph` and F4 (`completion::sets`), then run both parities through
  the real adapters and audit the deltas. The review's final approval waits on this.
- G3's estimate uses runs only; a plat-based estimate (buy instead of farm) belongs to F6's routes.

**Checks**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace` and `pnpm check`, run on the whole workspace including the app crate
(CI's apt dependencies installed in the orb).
