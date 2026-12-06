# Wave 0 findings: F9 overlay spike, F15 lag, port map

2026-12-06, revised after review (GPT-6.2 Astra, thread T-01a24d6f). Read-only. Answered from the
code on `feat/planner` (TennoScope 0.14.0 plus PR #36), upstream's docs, the Python reference
(`python-reference/planner/`, snapshot of `tracker` at af19973), Hyprland's source at tags
`v0.49.0` and `v0.52.0`, and two live results from Dominik's PC (Hyprland 0.49.0, dummy X11
windows, no game). Nothing was run against the game here, and no TennoScope build was started. The
*(verify)* items of F1/F2 belong to the F1 and F2 threads and are not covered here.

Paths without a prefix are in this repository. `py:` means `python-reference/planner/`.
`hypr:` means `hyprwm/Hyprland` at `v0.52.0`; `hypr 0.49:` means `v0.49.0`.

Labels: **measured** = observed live; **code** = read from source; **hypothesis** = not verified.

## 1. F9 spike: can TennoScope's Tauri overlay work on Hyprland?

**Short answer:** no, not on the Hyprland Dominik runs.

- **Native Wayland: no (code).** A Tauri window on the GDK Wayland backend is an `xdg_toplevel`;
  it can't stay above a fullscreen window, refuse focus or position itself without layer-shell.
- **XWayland on Hyprland 0.49.0: no (measured, per the lead's report).** On Dominik's PC a dummy
  override-redirect X11 window with `_NET_WM_WINDOW_TYPE_UTILITY` and Tao's 1×1 input region, the
  properties `show_over_game` sets (not a TennoScope run, and no click test):
  - is drawn over a *tiled* XWayland window;
  - is **not** drawn once that window is fullscreen, whether the overlay was mapped before or
    after the fullscreen switch;
  - stays mapped and unfocused, and hover over its area reaches the window below.
- **XWayland on newer Hyprland: hypothesis.** Reading `v0.52.0` suggests the window should float
  above a fullscreen window (table below), but the same reading of `v0.49.0` suggests that too, and
  0.49.0 measured otherwise. So the source reading does not predict behaviour; only a live test on a
  given version does.

**Recommendation:** keep the Python GTK layer-shell overlay (py: `wf-overlay.py:813-929`) as the
Hyprland path (review-notes amendment 6). If we choose native layer-shell while the main process
keeps its forced X11 backend, use a Wayland sidecar (option 2). Untested alternatives: a compositor
rule such as `pin` (option 3), or a newer Hyprland; the dummy-window test should be re-run for
either.

### What TennoScope does today (code)

- The whole app runs on X11, also under Wayland: `gtk::gdk::set_allowed_backends("x11")` whenever
  `DISPLAY` is set (`app/src-tauri/src/lib.rs:2132-2148`).
- On Linux both overlays (`reward-overlay`, `kiosk-overlay`) are shown by `show_over_game`
  (`app/src-tauri/src/overlay_window.rs:313-349`): `set_accept_focus(false)`, `realize()` and
  `set_override_redirect(true)` before mapping (`:320-327`), `_NET_WM_WINDOW_TYPE` = `Utility`
  (`:328-330`, sway freeze at `:295-312`), explicit size, move and raise (`:337-344`),
  `set_ignore_cursor_events(true)` (`:347`).
- tao 0.35.3 (`Cargo.lock`) implements click-through by setting a **1×1** input shape region, not
  an empty one (tao `src/platform_impl/linux/event_loop.rs:452-458`). The Python overlay sets an
  empty `cairo.Region()` (py: `wf-overlay.py:837-838`). `set_always_on_top` is only
  `gtk_window_set_keep_above` (tao `event_loop.rs:387`).
- When it shows: on reward-screen and kiosk events, **and** from the `show_reward_overlay` preview
  command, which shows the strip with no OCR or log event (`lib.rs:2046-2064`).
- Upstream's status: "The overlay remains XWayland override-redirect. It is proven on sway and
  nested KWin" (`docs/superpowers/specs/2026-08-27-native-wayland-capture-design.md:309-310`); no
  `gtk-layer-shell` or process split (`:56-57`). Upstream once had a layer-shell path and dropped
  it (`docs/research/relic-reward-resolution.md:264-276`). Hyprland is not named in the docs or
  code.

### Native Wayland (GDK Wayland backend): no (code)

- **On top:** `gtk_window_set_keep_above` does nothing on Wayland; xdg-shell has no "above" state.
  A tiled window is hidden behind a fullscreen one (hypr: `src/render/Renderer.cpp:208`, `:354`).
- **No focus:** an xdg_toplevel cannot refuse focus; `focusable: false` has no protocol behind it.
- **Position:** clients cannot position an xdg_toplevel.
- **Click-through** would work (input region), but that alone doesn't help.

### XWayland on Hyprland: measured on 0.49.0, source reading for 0.52.0

Hyprland dropped wlroots in 0.42 and has its own XWayland window manager, so sway's behaviour
doesn't carry over.

| Need | Source reading (`v0.52.0`; `v0.49.0` has the same lines) | 0.49.0 measured |
| --- | --- | --- |
| Floating, not tiled | `shouldBeFloated` true for `m_overrideRedirect` (hypr: `src/managers/XWaylandManager.cpp:119`), applied at map (hypr: `src/events/Windows.cpp:130-133`) | floats over a tiled window |
| Above a fullscreen window | floating windows get `m_createdOverFullscreen = true` at map (hypr: `src/events/Windows.cpp:419-421`; hypr 0.49: `:424-426`); the fullscreen pass draws them (hypr: `src/render/Renderer.cpp:352-365`; hypr 0.49: `:340`) | **not drawn**, mapped before or after the switch |
| Never takes focus | `wantsFocus()` false for `UTILITY` (hypr: `src/xwayland/XSurface.cpp:144-158`, same in 0.49) → `m_X11ShouldntFocus` (hypr: `src/events/Windows.cpp:135`), no initial focus (`:618-619`), activation refused (`:949-962`) | unfocused |
| Click-through | XShape input region via Xwayland | hover reached the window below |

Conditions in the source that could explain the 0.49.0 result (hypotheses, not verified):

- The fullscreen pass only draws windows on the **same workspace** as the fullscreen window
  (hypr: `src/render/Renderer.cpp:354-362`). An override-redirect window's workspace is assigned
  from the monitor at map and on geometry changes; if it differs, the window is skipped.
- A fullscreen transition **clears** `m_createdOverFullscreen` for every non-pinned window on the
  workspace (hypr: `src/Compositor.cpp:2417-2421`; hypr 0.49: `:2366`). That explains "mapped
  before" but not "mapped after".
- Pointer hit testing returns the last focused window for an override-redirect window that doesn't
  want focus (hypr: `src/Compositor.cpp:941-957`). That is consistent with the measured hover, and
  means input goes to the game rather than through the overlay's input region.

**Other caveats (code):**

1. **Hide on alt-tab is missing.** TennoScope has no notion of whether Warframe is focused: no
   `_NET_ACTIVE_WINDOW` reads, no compositor IPC. The Python overlay gates every card on Hyprland's
   `activewindow>>` events (py: `wf-overlay.py:715-787`, `953-962`).
2. **Placement:** Tauri has only the reward strip and the full-window kiosk
   (`overlay_window.rs:41-116`). The Python cards (top-centre, left edge; py:
   `wf-overlay.py:844-866`) would be new windows.
3. **Coordinates:** the strip is placed from the game's X11 rectangle (`overlay_window.rs:228-243`)
   or, for a native-Wayland game, from the OCR-matched capture (`:160-192`). Which backend
   Warframe uses on Dominik's PC is not proven by `GAME_CLASS = "steam_app_230410"` (py:
   `wf-overlay.py:123`); check the `xwayland` field of `hyprctl clients -j`. On a scaled monitor,
   `xwayland:force_zero_scaling` decides whether X11 and logical coordinates agree;
   `logical_for_gtk` covers only GDK's integer scale (`overlay_window.rs:262-282`).
4. **Window rules** (`pin`, `float`, `nofocus`) can change all of the above. `pin` would bypass the
   cleared flag (hypr: `src/render/Renderer.cpp:354`), but needs a user rule and was not tested.

### Options

1. **Keep the Python GTK layer-shell overlay on Hyprland (recommended).** It is the only path
   known to work there today.
2. **gtk-layer-shell in a separate overlay process.** Tauri windows are GTK3, so the
   `gtk-layer-shell` crate could init the window before realize, but layer-shell needs the GDK
   *Wayland* backend while `lib.rs:2147` forces X11 for the whole process (capture and reward
   placement depend on it). So: a sidecar overlay process on the Wayland backend, fed by the main
   process. Large change; upstream rejected it once (spec `:56-57`). Layer-shell is absent on GNOME,
   so the X11 path stays for other desktops.
3. **XWayland override-redirect on a newer Hyprland or with a `pin` rule.** Only after a live test
   on that version; the source reading alone was wrong for 0.49.0.

## 2. F15: why a mid-mission "Refresh inventory" could stall the game

**Short answer (code + hypotheses):** a refresh scans the game's memory through `/proc/<pid>/mem`
in 1 MiB reads from an ordinary-priority thread: up to 152 MiB, then a 64 MiB sample, and in two
cases it then attempts every remaining eligible mapping. Upstream knows a refresh costs something:
"A process-memory read costs the player a stutter" (`app/src-tauri/src/lib.rs:475-477`). **How**
it stalls the game is not measured. The mechanisms below are hypotheses, not a ranked diagnosis.
Separately, the reward monitor's soft-dirty reset runs at **every** reward screen, which in
endless fissures is mid-mission, so it is a second, independent hitch candidate.

### The refresh call path (code)

1. `refresh_inventory` (`lib.rs:1037-1040`) → `refresh_shared` → `spawn_blocking(refresh_blocking)`
   (`lib.rs:1713-1717`). The UI thread is not blocked.
2. Guards in `refresh_blocking` (`lib.rs:1719-1742`): Full access mode and no access-mode
   transition in progress (`inventory_refresh_authorized`, `:1724-1726`, `:548-550`); no refresh
   already running and none started in the last 15 s (`RefreshWindow::begin`, `:481-492`,
   `:1727-1732`). **Nothing checks whether a mission is running.**
3. The same `refresh_blocking` also runs without a click: the EE.log monitor sees
   `Inventory sync done` (`app/src-tauri/src/monitor.rs:71`, `ingest` `:248-279`) and starts a
   refresh after a cooldown (`schedule` `:234-246`; plain `std::thread` at `:1536-1543`,
   `:1646-1650`).
4. `ProductionAcquisition::refresh` (`lib.rs:1753-1794`): catalog (may download WFCD), then
   `InventoryAcquirer::acquire` (`crates/warframe-acquisition/src/orchestrator.rs:29-62`):
   discovery → authorization scan → HTTPS fetch → decode.
5. **Discovery** (`crates/warframe-acquisition/src/linux_proc.rs:107-170`) reads `comm` for every
   PID (`:121`); only PIDs whose name matches then get `stat` (`:130`, `:146`) and the game's
   `/proc/<pid>/maps` (`:138`).
6. **Authorization scan** (`crates/warframe-acquisition/src/authorization.rs:44-210`):
   - `readable_regions` reads `maps` again (`linux_proc.rs:205-214`). Eligible mappings are those
     with `r` permission, minus `[vdso]`, `[vvar]`, `[vsyscall]` (`linux_proc.rs:376-386`);
   - preferred pass: up to 152 MiB of writable anonymous regions (`authorization.rs:13`, `:64-90`);
   - fallback pass: 64 MiB sampled in 4 MiB slices round-robin over the rest, file-backed
     mappings included (`:14-16`, `:92-112`, `drain_fallback` `:217-265`);
   - **no candidate found** (`exhaustive`, `:126`): the budget becomes `usize::MAX` and the scan
     attempts every remaining eligible mapping (`:127-142`);
   - **exactly one candidate pair, budget incomplete or bytes skipped** (`:143-198`): it re-scans the
     whole regions holding that pair; it returns there if the result is decisive (`:179-182`),
     otherwise it also drains everything left with `usize::MAX` (`:183-197`). `exhaustive` is not set
     on this branch;
   - reads are `read_at` in 1 MiB chunks (`orchestrator.rs:7`, `scan_range`
     `authorization.rs:350-393`) = `FileExt::read_at` on `/proc/<pid>/mem`. A mapping that answers
     `EIO` returns 0 bytes and the rest of that range is skipped (`linux_proc.rs:226-236`,
     `authorization.rs:373-376`), so "attempts" is not "reads every byte".
7. **Fetch:** blocking HTTPS to `mobile.warframe.com`, 20 s timeout (`inventory.rs:16-38`, `:58`).
   Network I/O on TennoScope's thread; it doesn't touch the game process.
8. `apply_outcome` writes SQLite under the runtime mutex (`lib.rs:1804-1818`), which can delay the
   reward monitor but not the game.

### What the existing numbers do and don't say

- "384 MiB in 89 ms" (`docs/research/memory-reward-live-validation.md:11`) measures a bounded
  **reward-name probe**, not a refresh, and not game frame time.
- "A naive full-address-space authorization scan exceeded ninety seconds and was stopped"
  (`docs/research/2026-07-24-live-warframe-acquisition-spike.md:48`) is wall time of the scan, not
  game frame time. It shows the unbudgeted path can run long, nothing more.
- No frame-time measurement of a refresh exists in the repo.

### Hypotheses for how a refresh could stall the game (unranked, unverified)

- **H1 `mmap_lock` contention.** Each `/proc/<pid>/mem` read goes through the kernel's remote-VM
  access, which takes the target's `mmap_lock` for reading; reading `maps` does too. The game takes
  it for writing on `mmap`/`munmap`/`mprotect`, which Wine and DXVK/VKD3D do often. A writer
  waiting behind readers would stall that game thread. Applies to every pass.
- **H2 Faults in the game's address space.** Remote reads fault in non-resident pages: untouched
  anonymous pages, swapped-out pages, file-backed pages read from disk. Possible in the budgeted
  passes too (the fallback samples file-backed mappings); larger in the drain-everything cases.
- **H3 CPU and I/O competition.** The scan thread runs at normal priority; nothing in the repo
  calls `nice`, `setpriority` or an I/O class.
- **H4 Mid-mission makes the long path likelier.** Where the session credential sits may differ
  mid-mission, making the no-candidate or one-pair drain more likely. Pure hypothesis.

### Second candidate: the soft-dirty reset at every reward screen (code)

`RewardLogEvent::RewardWindowOpened` is emitted on each `OpenVoidProjectionRewardScreen` line
(`app/src-tauri/src/reward_log.rs:2`, `:93-103`). With Full-mode memory access the monitor then
writes `4` to `/proc/<pid>/clear_refs` (`monitor.rs:1007-1012`, `linux_proc.rs:240-250`), which
clears every soft-dirty bit (`mmap_lock` for writing, write-protects pages, TLB flush; each next
write to a page faults once). That happens at **each reward screen**, not only at extraction: the
client fissure fixture has six opens in one endless run (py:
`tests/fixtures/eelog_client_fissure.log:396, 489, 638, 800, 971, 1046`). Treat every round as a
possible independent hitch source, and never as a safe moment to trigger a refresh.

### What would settle it (for F15, not done here)

Order: offline first, then passive observation, and a mid-mission refresh only with the player's
explicit approval for that session.

1. **Instrument** per refresh: `maps` size, bytes read per pass, which branch ran (budgeted,
   no-candidate drain, one-pair rescan, one-pair drain), duration per pass. `authorization.rs:53`
   and `:200-208` log part of this at debug level.
2. **Offline workload:** run the scanner against a stand-in process with a large Proton-like
   address space and allocation churn, and measure that process's loop latency per branch, with
   `perf trace` / `mmap_lock` tracepoints. No game involved.
3. **Passive observation:** record game frame times (MangoHud) during refreshes the player starts
   anyway in the Orbiter, and around reward screens (clear_refs) in fissures they run anyway.
4. Only then candidate fixes: no refresh while EE.log says a mission is running; skip file-backed
   regions; cap the drain; lower the scan thread's priority; batch reads with `process_vm_readv`
   (already used for the soft-dirty snapshot, `linux_proc.rs:296-330`).

**Gate unchanged:** O4/O5 stay blocked until the lag is explained *and* the four live cases are
done (`docs/companion/requirements.md:269-279`).

## 3. Port map: Python reference per feature

`plan.py` writes `summary.json` and `index.html`. The eyes bundle has both, produced on the DB copy
(`eyes-bundle/summary.json`, `index.html`, `outputs.txt`, from `tennoscope-copy.sqlite3`,
`catalog-generation.json`, `relic-generation.json`, `collection-prices.json`). The four EE.log
fixtures are in `py: tests/fixtures/`: `eelog_client_fissure.log` (real, client, public squad),
`eelog_host_fissure_synthetic.log`, `eelog_host_orbiter_dojo.log` (real, host), `ee_picker.txt`
(real picker windows, endless rounds). Navid's `sets.py`/`relics.py` are not in the bundle.

### What the Python outputs are, and aren't

- **`summary.json` is a reference, not an acceptance oracle for F4/F5.** Where `plan.py` differs
  from the spec, the port follows the spec and tests those cases by path against the spec, not
  against `summary.json`:
  - `count_part` takes `max(by id, by name)`, so a different path with the same display name can
    count (py: `plan.py:127-140`; `test_plan.py:58-61` expects it). The spec says match by path
    only (`requirements.md:32`).
  - A main blueprint in the Foundry makes the item `owned` (py: `plan.py:631-635`). The spec keeps
    "building" as its own state (`requirements.md:123-124`).
  - `started` sorts fewest missing first, then progress (py: `plan.py:697`). The spec sorts by
    owned over needed, then fewest missing (`requirements.md:127`).
  - Readiness ignores credits and each part's own sub-build cost (py: `plan.py:1159`). The spec
    includes credits (`requirements.md:125`).
- **Two rankings, kept apart.** Dominik's weighted score (price, ×1.5 started, ×2 last part, py:
  `plan.py:700-721`) is the spec's *optional* scoring (`requirements.md:145`). Navid's
  `relics.py` ranking is the default. "Same ranking as `relics.py`" and "same output as `sets.py`"
  (`requirements.md:128`, `:147`) need sanitized outputs of those scripts on pinned inputs before
  either comparison can be claimed. G2/G3 are requirements, not verified script behaviour.
- **`index.html` is a local visual reference only.** Don't commit it as a CI golden: it can embed
  wiki prose (py: `plan.py:970-995`, `:1046-1047`), which must never be committed or bundled.
- **Non-parity internals (don't port literally):**
  - Name rosters: `_add_member` keeps squad names in `State.members` (py: `eelog.py:568-578`),
    `_join_cb` keeps the host's name (`:614-618`). Port anonymous counts, roles, relic paths and
    screen events only; discard names on read.
  - Raw-line capture: `Capture` writes selected log lines after best-effort replacement of known
    names (py: `wf-overlay.py:660-686`), not through an allowlist of safe fields. No raw-line
    capture in the port.
  - Not pick truth: `_reward_choice` records the reward screen's lifecycle, not the chosen card
    (py: `eelog.py:881-899`), and host drops are deliberately not recorded (py:
    `wf-overlay.py:334-340`). F15 has to establish picks itself.

### Phase A

**F1 Item graph**
- Catalog: `wfdata.Catalog` (py: `wfdata.py:305-345`), `load_catalog` `:347`, `load_relics`
  `:359`, `masterable_items` `:368` (skips modular and unobtainable), `part_name` `:289` (no double
  prefix), `store_to_uid` `:424`, `decode_relic_path` `:437` (projection path → relic and
  refinement, Requiem and Vanguard cases).
- Recipes and parts: `plan.recipe_index` (py: `plan.py:80`), `part_ids` `:100` (Component ↔
  Blueprint ids), `is_blueprint_id` `:114`, `part_names` `:118`, `dedup_items` `:147` (duplicate
  catalog names, such as Grimoire), `PartMatcher.merge_components`/`make_part`/`item_parts`
  `:297-376` (nested masterables such as Vasto Prime in Akvasto Prime, depth limit).
- Relics: `relic_tables` `:446-478` (Intact and Radiant only; catalog-only relics such as Neo Y2
  filled from the catalog), `vault_status` `:279`, the 4-refinement reward table `:896-906`,
  rarity from the Intact chance `:923-926`.
- Non-drop sources: worldstate Baro/Varzia/Darvo/invasions (see F8); hand-written Kuva, Tenet and
  Coda lines `wiki_acq._adversary` (py: `wiki_acq.py:340`); resource locations from the catalog
  description `plan.py:690-695`.
- Tests: `test_wfdata.py` `TestCatalog`, `TestIds` (`:224-336`); `test_plan.py` `PartIdsTest`,
  `DedupTest`, `VaultStatusTest`, `ExpansionTest`, `NestedNeedsTest`, `RelicTablesTest`.
  Fixtures: the synthetic catalog in `test_wfdata.py:50-97`, and the eyes catalog JSONs.

**F2 Account model**
- `wfdata.Inventory` (py: `wfdata.py:216-251`), `load_inventory` `:253`, `inv_columns` `:199`
  (switches on optional columns such as `pending`), `base_id` `:203`, `_rank_suffix` `:207`
  (`path#rank` rows), `ReadOnlyDB`/`_check_sql` `:133-172` (table allowlist, never
  `market_credential`), `open_db`/`read_txn` `:174-197` (read-only, short transactions).
- Foundry: `pending` column or `building.txt` (py: `plan.py:549-598`).
- Currencies read by path: Aya (`worldstate._Lazy.aya`, py: `worldstate.py:219-233`), Void Traces
  (py: `plan.py:41`, `:617`).
- Not read: MR and syndicate standing (only standing *gains* from EE.log, `eelog._standing` py:
  `eelog.py:1001`), star chart, intrinsics, Helminth.
- Tests: `test_wfdata.py` `TestDB` (`:131-186`), `TestInventory` (`:188-222`), `TestRealData`
  (`:341-350` setup: needs `WFDATA_TEST_DB` = the eyes DB copy, and the catalog and relic JSONs at
  `wfdata.CATALOG`/`wfdata.RELICS`). Fixtures: `tennoscope-copy.sqlite3`,
  `catalog-generation.json`, `relic-generation.json`.

**F3 Planner state**
- `history.py`: `open_hist` (py: `history.py:128`), `poll` `:249` (snapshot copy after a quiet DB,
  never writes TennoScope's DB), `_store` `:205`, `_maybe_vacuum` `:234`, `list_snapshots`/
  `load_snapshot` `:147-175`.
- Manual corrections: `building.txt` (py: `plan.py:584-598`), the `foundry.txt` to replace.
- Caches: `wiki_cache.json` (`wiki_acq.load_cache`/`save_cache` `:239-261`, `CLEAN_VERSION`),
  `worldstate.json` (`worldstate._read_cache` `:78`), `session.json` (EE.log follower).
  `wfdata.write_json_atomic` `:392`, `dir_lock` `:410`.
- Re-planning: after a quiet DB at startup and after each sync, plus every `PLAN_EVERY`, never
  while a mission loads (`App.housekeeping_step`/`housekeeping`, py: `wf-overlay.py:1093-1129`).
- Tests: `test_history.py` `TestCapture` (`:120-206`), `test_wfdata.WriteJsonTest`,
  `test_review_fixes.Housekeeping` (`:274-326`).

### Phase B

**F4 Completion engine**
- `count_part` (py: `plan.py:127`, built and blueprint copies, Foundry builds, max of id and name
  never double-counted), `allocation_order` `:170`, `allocate_needs` `:179` (built copy first, then
  Foundry, then blueprints), `resource_shortfall` `:203`, `part_progress` `:377`, `part_missing`
  `:387`, `flat_parts` `:396`, `part_resources` `:402`, `collect_needs` `:409`,
  `collect_all_needs` `:419`.
- Item states and lists in `main`: owned/mastered/building `:619-660`, `level_now`/`to_get`
  `:661-663`, `ready`/`ready_blocked`/`near` `:678-689`, `started` sorted by fewest missing then
  progress `:696-698`, `is_frame_like` `:58`, `mastery_xp` `:70`.
- Reference output (not the acceptance oracle; see the exceptions above): `summary.json`
  `closest`, `ready`, `ready_now`, `ready_blocked`, `level`, `mastery` (`plan.py:863-885`).
- Tests: `test_plan.py` `CountPartTest`, `AllocateTest`, `ResourceShortfallTest`,
  `ExpansionTest`, `NestedNeedsTest`, `MasteryXpTest`.
- Missing: the type filters and Prime/non-Prime split from `sets.py` (not in the bundle).

**F5 Relic and refinement planner**
- Part weights: price, ×1.5 started set, ×2 last missing part (py: `plan.py:700-714`).
- `relic_score` `:716-721` (summed chance of needed parts, weighted score, expected plat), `crack`
  `:723-739` (owned relics, uses Radiant if held, `refine_tip` when Radiant adds ≥12 points),
  `farm` `:741-751` (unvaulted, with drop locations), `TRACES_TO_RADIANT = 100` `:42`.
- Overlay data: `relics`, `need_relics`, `relic_names`, `parts` (`:886-960`).
- Picker ranking per era, Omnia = any, Requiem only: `Director.fissure_era`/`best_relics`/
  `picker_tip` (py: `wf-overlay.py:402-480`); local used-relic counter `_settle_used` `:230`.
- Reference output for the *optional* weighted scoring only: `summary.json` `crack`, `farm`,
  `relics` (and `outputs.txt`). The default ranking needs Navid's `relics.py` output.
- Tests: `RelicTablesTest`; `test_overlay.PickerCard` (`:95-208`);
  `test_review_fixes` `test_used_counter_*` (`:187-207`).
- Missing in Python: the greedy trace plan over Exceptional/Flawless (it only compares Intact and
  Radiant) and G2/G3 goals. Implement these from the requirements; the unavailable `relics.py`
  is not evidence of G2/G3 behaviour.

**F6 Source planner**
- Wiki fallback: `wiki_acq.fetch` (py: `wiki_acq.py:197`), `clean` `:152`, `transclude` `:99`,
  `ensure` `:280` (budget, 429 breaker), `stale` `:268`, `polluted` `:263`, `hint` `:381`;
  `plan.refresh_wiki` (py: `plan.py:481`). `split_text`/`best_sources` (`:350-379`) only format
  chance and expected runs from the wiki's drop rows; they are not a general odds engine.
- Market vs Dojo research for non-Prime blueprints: a regex over wiki text plus `bpCost` (py:
  `plan.py:984-991`). A heuristic, to be replaced by typed sources (F1).
- Routes in the dashboard: `drop_text` `:1018`, `where_html` `:1026`, `relic_list` `:1051`;
  `closest[].via` (owned relic, open relic or trade) `:872-875`.
- Tests: `test_wiki.py` (all classes), `test_plan.RefreshWikiTest`.

**F7 Planner tab**
- `plan.write_html` (py: `plan.py:1061-1370`) builds the dashboard. Eyes `index.html` is a local
  visual reference, never a committed golden (it can hold wiki prose). Tests: only
  `test_plan.ArgsTest`.

### Phase C

**F8 Now feed**
- `worldstate.fetch` (py: `worldstate.py:87`, 5 min cache, offline fallback), `data_age` `:70`,
  `clean` `:158` (drops expired entries, hides short-lived feeds when stale), `Needs` `:236`
  (match by unique name, name fallback), `_varzia` `:313`, `live_actions` `:379` (invasions
  `:426`, Varzia `:447`, Baro `:452`, Darvo `:469`, Circuit `:481`, fissures `:490-519`, Steel
  Path and Archon `:521-533`).
- Differences from the spec: fissures skip Void Storms (`isStorm`, `:498`) and are ranked
  lexicographically by (relic rank, mission speed, Steel Path, not Omnia) (`:505-506`), not by
  value × speed; the weekly entries are not filtered by need (`:521-533`).
- Tests: `test_worldstate.py` (all classes). Reference output: `summary.json` `today`.

**F9 Overlay contexts**
- EE.log model: `eelog.State` (py: `eelog.py:205`), `LogContext` `:287-1015` (loading `:424-495`,
  squad and host/client `:558-627`, picker `:724-760`, relic dialogs `:762-808`, mission end and
  host migration `:662-723`), `EELogFollower` `:1024-1184` (bootstrap, rotation, truncation).
- Cards: `Director.card` (py: `wf-overlay.py:362`), `picker_card` `:451`, `relic_card` `:481`,
  `loading_card` `:516`, `mission_card` `:550`, `orbiter_card` `:565`, `foundry_card` `:587`,
  `vendor_card` `:607`.
- Surface and placement: `Surface` `:813-929`, `css_for` `:790` (TV-readable size), `game_screen`
  `:700`, focus gating `focus_watcher` `:740`.
- Non-parity: the name roster in `State` and the raw-line `Capture` (see the list above). Port
  anonymous counts, roles, relic paths and screen events.
- Tests: `test_eelog.py` (all), `test_overlay.py` (all), `test_triggers.py` (all),
  `test_review_fixes.py` `EELogFixes`, `DirectorFixes`, `ErrLogCaptureCss`. Fixtures: all four
  EE.log files.

**F10 Foundry manager**
- `ready`/`ready_now`/`ready_blocked` and the shortfall (see F4), `eelog._foundry` (py:
  `eelog.py:941`), `Director.foundry_card` (py: `wf-overlay.py:587`).
- Tests: `test_overlay.OtherCards.test_foundry_card_timed`, `ResourceShortfallTest`.

### Phase D

**F11 Mastery**: `mastery_xp` (py: `plan.py:70`), `masterable_items` (py: `wfdata.py:368`),
`summary.mastery` and `level` (`plan.py:881-883`). Tests: `MasteryXpTest`,
`TestCatalog.test_masterable_items`, `test_junk_gear_rows_filtered`. Nothing for star chart,
intrinsics, Helminth, Incarnon adapters or quests.

**F12 Mods and arcanes**: `arcane_copies` (py: `plan.py:229`), `arcane_state` `:234`,
`arcane_action` `:241`, `mod_spares` `:252`, `norm_uid` `:267` (Beginner variants), `is_riven`
`:273`, duplicates `:784-822`, missing mods with augments for owned frames first `:823-848`.
Tests: `ArcaneModTest`, `ArcaneActionTest`.

**F13 Economy**: sell and ducat list (py: `plan.py:753-783`, uses `allocate_needs`), prices from
`collection-prices.json`. Tests: `AllocateTest`, `ExpansionTest.test_sub_parts_leave_the_sell_list`.

**F14 Resets and vendors**: EE.log `_repstore` (py: `eelog.py:963`), `_manifest` `:969`, `_arbi`
`:975`, `_nightwave` `:990`, `_standing` `:1001`; `vendor_lines`/`vendor_card` (py:
`wf-overlay.py:603-614`); weekly lines (py: `worldstate.py:521-533`); `void_traces` in
`summary.json`. Tests: `test_overlay.OtherCards.test_vendor_card_only_with_data`. Thin; most of
F14 is new.

### Phase E

**F15 Pick detection**
- Reward screen and own reward: `_reward_open` (py: `eelog.py:873`), `_reward_choice` `:881`,
  `_close_reward_screen` `:896`, `_reward_info` `:901` (client learns its own id), `_gets_reward`
  `:915` (own line by id; host case unverified), `_projection`/`_could_be_own` `:809-846`,
  `_send_vote`/`_on_vote` `:847-856`; `Director.drop_record` (py: `wf-overlay.py:247`).
- Not pick truth: `_reward_choice` is the screen lifecycle, not the chosen card (py:
  `eelog.py:881-899`), and host drops are suppressed (py: `wf-overlay.py:334-340`). O4/O5 stay
  gated on the lag investigation and the four live cases (`requirements.md:269-279`).
- After the mission: `history.diff` (py: `history.py:353`), `format_delta` `:430`,
  `ee_login_time` `:481`, `session_baseline` `:521`, `summary_fields` `:548`.
- Tests: `test_eelog` `ClientFissureTest.test_reward_screens_and_own_rewards`,
  `HostFissureSyntheticTest` (`:245-284`), `test_overlay.Drops` (`:294-319`), `test_history`
  `TestDiff`, `TestSession`; housekeeping never runs while a mission loads
  (`test_review_fixes.Housekeeping`).

**F16 Duo planner**: only squad awareness exists: `State` squad relics (`_projection`, py:
`eelog.py:809`), `Director.squad_line` (py: `wf-overlay.py:438`), `need_relics` (py:
`plan.py:927-936`). Tests: `test_eelog.ClientFissureTest.test_squad_relics`,
`test_overlay.PickerCard.test_squad_line_and_own_relic_excluded`,
`test_review_fixes.EELogFixes.test_squadmate_projection_first_does_not_steal_our_relic`. No
export or import.

**F17 Wishlist and G4**: no wishlist. For G4, `relic_score` already computes expected plat per
relic run (`ev`, py: `plan.py:720`); there is no ducat equivalent.
