# Wave 0 findings: F9 overlay spike, F15 lag, port map

2026-12-06. Read-only. Answered from the code on `feat/planner` (TennoScope 0.14.0 plus PR #36),
upstream's docs, the Python reference (`python-reference/planner/`, snapshot of `tracker` at
af19973) and Hyprland's source at tag `v0.52.0`. Nothing was run against the game, and no
TennoScope build was started. The *(verify)* items of F1/F2 belong to the F1 and F2 threads and are
not covered here.

Paths without a prefix are in this repository. `py:` means `python-reference/planner/`.
`hypr:` means `hyprwm/Hyprland` at `v0.52.0`.

## 1. F9 spike: can TennoScope's Tauri overlay work on Hyprland?

**Short answer:** not natively on Wayland, but very likely yes through XWayland, which is the path
TennoScope already takes. From the code, Hyprland treats TennoScope's overlay window as a floating,
unfocusable window drawn above a fullscreen game. One live check on Hyprland is still needed before
the Python overlay can retire. The Tauri overlay also lacks two things the Python one has: hiding on
alt-tab, and the extra card placements.

### What TennoScope does today

- The whole app runs on X11, also under Wayland: `gtk::gdk::set_allowed_backends("x11")` whenever
  `DISPLAY` is set (`app/src-tauri/src/lib.rs:2132-2148`). The comment there gives the reason:
  only X11 tells a program where another app's window is and lets it draw above a fullscreen
  surface; `wlr-layer-shell` is missing on GNOME.
- On Linux both overlays (`reward-overlay`, `kiosk-overlay`) are shown by `show_over_game`
  (`app/src-tauri/src/overlay_window.rs:313-349`):
  - `set_accept_focus(false)`, then `realize()` and `set_override_redirect(true)` before mapping
    (`:320-327`);
  - `_NET_WM_WINDOW_TYPE` set to `Utility` so wlroots compositors don't focus it (`:328-330`, with
    the sway freeze it fixed described at `:295-312`);
  - an explicit size, move and raise (`:337-344`), then `set_ignore_cursor_events(true)` (`:347`).
- tao 0.35.3 (`Cargo.lock`) makes click-through on GTK by setting a 1×1 input shape region:
  `WindowRequest::CursorIgnoreEvents` → `input_shape_combine_region`
  (tao `src/platform_impl/linux/event_loop.rs:452-458`). `set_always_on_top` is only
  `gtk_window_set_keep_above` (`event_loop.rs:387`).
- Window config: `transparent`, `alwaysOnTop`, `focus: false`, `focusable: false`, `skipTaskbar`
  (`app/src-tauri/tauri.conf.json`, the `reward-overlay` and `kiosk-overlay` entries).
- Upstream's own status: "The overlay remains XWayland override-redirect. It is proven on sway and
  nested KWin" (`docs/superpowers/specs/2026-08-27-native-wayland-capture-design.md:309-310`); "no
  `gtk-layer-shell`, process split, or WebKitGTK backend change is needed" (`:56-57`). Upstream
  once had a layer-shell path in `show_over_game` and dropped it
  (`docs/research/relic-reward-resolution.md:264-276`). Hyprland is not named anywhere in the docs
  or the code.

### Native Wayland (GDK Wayland backend): no

With the GDK Wayland backend a Tauri window is an `xdg_toplevel`:

- **On top:** `gtk_window_set_keep_above` does nothing on Wayland, and xdg-shell has no
  "above" state. Hyprland would tile the window, and a non-floating window is hidden behind a
  fullscreen one (hypr: `src/render/Renderer.cpp:208`, `:354`).
- **No focus:** an xdg_toplevel cannot refuse focus; `focusable: false` has no protocol behind it.
- **Position:** clients cannot position an xdg_toplevel.
- **Click-through** would work (GTK turns the input shape into a `wl_surface` input region), but
  that alone doesn't help.

So the native route needs `zwlr_layer_shell_v1` (see the options below).

### Through XWayland on Hyprland: yes from the code, needs one live check

Hyprland dropped wlroots in 0.42 (July 2024) and has its own XWayland window manager, so sway's
behaviour, which the `Utility` hint was written for, doesn't carry over automatically. Reading
Hyprland v0.52.0:

| Need | Hyprland code | Result for TennoScope's window |
| --- | --- | --- |
| Floating, not tiled | `shouldBeFloated` returns true for `m_overrideRedirect` (hypr: `src/managers/XWaylandManager.cpp:119`); applied at map (hypr: `src/events/Windows.cpp:130-133`) | floats at the X11 position TennoScope sets |
| Above a fullscreen game | floating windows get `m_createdOverFullscreen = true` at map (hypr: `src/events/Windows.cpp:419-421`); the fullscreen pass draws floating `m_createdOverFullscreen` windows above the fullscreen one (hypr: `src/render/Renderer.cpp:352-356`) | drawn above the game |
| Never takes focus | `wantsFocus()` returns false for `_NET_WM_WINDOW_TYPE_UTILITY` (hypr: `src/xwayland/XSurface.cpp:144-158`) → `m_X11ShouldntFocus` (hypr: `src/events/Windows.cpp:135`) and no initial focus for an override-redirect window that doesn't want it (`:618-619`); activation requests are refused too (hypr: `src/events/Windows.cpp:949-962`, `listener_activateX11`) | no focus steal on map, so the sway-style freeze of a native-Wayland game shouldn't happen |
| Click-through | XShape input region, handled by Xwayland; the same mechanism upstream proved on sway | expected to work, not verified on Hyprland |

**Caveats from the code:**

1. **Hide on alt-tab is missing.** TennoScope has no notion of whether Warframe is focused: no
   `_NET_ACTIVE_WINDOW` reads, no compositor IPC (a search for `focus` in `app/src-tauri/src`
   finds only unrelated comments). The overlays show and hide only on EE.log and OCR events. The
   Python overlay gates every card on Hyprland's `activewindow>>` events from `.socket2.sock`
   (py: `wf-overlay.py:715-787`, `953-962`). AGENTS.md requires hiding when Warframe isn't focused.
2. **Placement:** Tauri has only two overlays, a strip under the reward cards and the full-window
   kiosk (`overlay_window.rs:41-116`). The Python cards (top-centre picker/loading/orbiter and the
   left-edge mission panel, py: `wf-overlay.py:844-866`) would be new windows or a new full-window
   surface.
3. **Coordinates:** the strip is placed from the game's X11 rectangle (`overlay_window.rs:228-243`).
   On Dominik's machine the game is an XWayland client (`GAME_CLASS = "steam_app_230410"`, py:
   `wf-overlay.py:123`), so that works. With `PROTON_ENABLE_WAYLAND=1` the rect comes from the
   OCR-matched capture and assumes a borderless game filling one monitor
   (`overlay_window.rs:160-192`). On a scaled monitor, Hyprland's `xwayland:force_zero_scaling`
   decides whether X11 and logical coordinates agree; `logical_for_gtk` only covers GDK's integer
   scale (`overlay_window.rs:262-282`).
4. **Window rules:** a user's Hyprland rules (`nofocus`, `pin`, `float`) could change any of the
   above; the default config needs none.

### Options, cheapest first

1. **Keep the XWayland override-redirect path (recommended first step).** Spike: on Hyprland, with
   a fullscreen XWayland window (not the game), show `reward-overlay` and confirm (a) it draws
   above, (b) clicks reach the window below, (c) `hyprctl activewindow` doesn't change. Then add
   focus gating (Hyprland socket2 on Hyprland, `_NET_ACTIVE_WINDOW` on X11 compositors) and the
   card placements. No new dependency.
2. **gtk-layer-shell inside Tauri.** Tauri windows are GTK3 windows, so the `gtk-layer-shell`
   crate could call `init_for_window` before realize. But layer-shell needs the GDK *Wayland*
   backend, and `lib.rs:2147` forces X11 for the whole process because capture and reward
   placement rely on it. That means splitting the overlay into its own process (a sidecar) on the
   Wayland backend, and layer-shell still doesn't exist on GNOME. Large change; upstream already
   rejected it (spec `:56-57`).
3. **Keep the Python GTK layer-shell overlay** (py: `wf-overlay.py:813-929`) as the Hyprland path,
   per review-notes amendment 6, until option 1 passes the live check and matches the Python
   cards.

Recommendation: keep the Python overlay on Hyprland for now, and run the option-1 spike as Phase C's
first task. It needs a Hyprland session but not the game.

## 2. F15: why a mid-mission "Refresh inventory" can stall the game

**Short answer:** a refresh reads hundreds of MiB of the game's memory through `/proc/<pid>/mem`, in
1 MiB pread calls, from an ordinary-priority thread. If the credential isn't found in the budgeted
sample, it reads the game's **whole** address space. Each read goes through the kernel's remote-VM
path, which takes the game's `mmap_lock` and faults in pages the game hasn't touched. That
contends with the game's own allocations and page faults while it renders. Upstream knows the cost:
the debounce comment says "A process-memory read costs the player a stutter"
(`app/src-tauri/src/lib.rs:475-477`). Everything below is from the code; the kernel-side mechanisms
are hypotheses until measured, and nothing was run.

### The call path

1. `refresh_inventory` (`lib.rs:1037-1040`) → `refresh_shared` → `spawn_blocking(refresh_blocking)`
   (`lib.rs:1713-1717`). The UI thread is not blocked. The only guard is a 15 s debounce
   (`RefreshWindow::begin`, `lib.rs:474-492`); nothing checks whether a mission is running.
2. The same `refresh_blocking` also runs **without a click**: the EE.log monitor sees
   `Inventory sync done` (`app/src-tauri/src/monitor.rs:71`, `ingest` at `:248-279`) and starts a
   refresh after a cooldown (`schedule`, `:234-246`; spawned on a plain `std::thread` at
   `:1536-1543`, `:1646-1650`). The game logs that marker after a sync, which can happen around
   missions, so an automatic refresh could also land at a bad time.
3. `ProductionAcquisition::refresh` (`lib.rs:1753-1794`): loads the catalog (it may download WFCD),
   then `InventoryAcquirer::acquire` (`crates/warframe-acquisition/src/orchestrator.rs:29-62`):
   process discovery → authorization scan → HTTPS fetch → decode.
4. **Discovery** (`crates/warframe-acquisition/src/linux_proc.rs:107-170`) reads `comm` and
   `stat` for every PID, then the game's `/proc/<pid>/maps` (`:138`). Reading `maps` takes the
   game's `mmap_lock` for reading. Under Proton the map has tens of thousands of entries.
5. **Authorization scan** (`crates/warframe-acquisition/src/authorization.rs:44-210`) looks for the
   `accountId=…&nonce=…` session pair in the game's memory:
   - `readable_regions` reads `maps` again (`linux_proc.rs:205-214`);
   - preferred pass: up to **152 MiB** of writable anonymous regions (`authorization.rs:13`,
     `:64-90`);
   - fallback pass: another **64 MiB** sampled in 4 MiB slices round-robin over everything else,
     including file-backed mappings (`:14-16`, `:92-112`, `drain_fallback` `:217-265`);
   - **if nothing was found, the budget becomes `usize::MAX`**: every readable byte of the process
     is read (`:114-142`). With a single ambiguous candidate it also re-reads whole regions and
     then drains the rest (`:143-198`);
   - every read is `memory.read_at` in 1 MiB chunks (`orchestrator.rs:7`, `scan_range`
     `authorization.rs:350-393`), which is `FileExt::read_at` on `/proc/<pid>/mem`
     (`linux_proc.rs:216-238`).
6. **Fetch:** blocking HTTPS to `mobile.warframe.com`, 20 s timeout (`inventory.rs:16-38`, `:58`).
   This is network I/O on TennoScope's thread and doesn't block the game, but it is a second
   request with the game's live session nonce.
7. `apply_outcome` writes the snapshot to SQLite under the runtime mutex (`lib.rs:1804-1818`).
   That doesn't touch the game; it can delay the reward monitor, which takes the same mutex.

### Why that can stall the game (in order of likelihood)

1. **`mmap_lock` contention.** A read of `/proc/<pid>/mem` goes through `access_remote_vm`, which
   takes the target's `mmap_read_lock` and pins pages with `get_user_pages_remote`. Hundreds of
   1 MiB reads mean thousands of lock acquisitions over a short time. The game takes the same lock
   for writing on every `mmap`/`munmap`/`mprotect`. Wine and DXVK/VKD3D do that constantly while
   streaming assets and allocating per frame. A writer that waits behind readers stalls a render
   or streaming thread: a frame hitch. Reading `maps` twice adds to it.
2. **Page faults forced into the game.** `get_user_pages_remote` faults in pages that aren't
   resident: untouched anonymous pages, swapped-out pages (swap-in I/O), and file-backed pages,
   which the exhaustive pass reads in full, from disk. The game then competes for that I/O and
   page cache. This is the likeliest cause of a long freeze, as opposed to a short hitch, and it
   only happens when the budgeted sample misses, which `authorization.rs:114-118` says happens
   ("on a small-memory machine the guess misses").
3. **CPU.** The scanning thread runs at normal priority. Nothing in the repo calls `nice`,
   `setpriority` or an I/O class (search for `nice|setpriority|ioprio` finds nothing). Searching
   is cheap per byte (384 MiB in 89 ms, `docs/research/memory-reward-live-validation.md:11`), so
   the budgeted pass costs little CPU, but the exhaustive pass over a multi-GiB Proton address
   space does not.
4. **Mid-mission the credential sits differently.** The scan is tuned for where the session URL
   and login response live in the Orbiter. In a mission, allocations churn and the newest nonce
   can move or have fewer copies, so the exhaustive fallback (cause 2) becomes more likely exactly
   when it hurts most. This is a hypothesis.

A related cost on a different path: the reward monitor writes `4` to `/proc/<pid>/clear_refs` when
the reward screen opens (`monitor.rs:1007-1012`, `linux_proc.rs:240-250`). That clears every
soft-dirty bit, which takes the game's `mmap_lock` for writing, write-protects its pages and
flushes TLBs, so each next write to a page faults once. That happens at end of mission, not
mid-mission, and isn't part of `refresh_inventory`, but it belongs on the same F15 list.

### What would settle it (for F15, not done here)

- Log per phase: `maps` size, bytes read in each pass, whether the exhaustive pass ran, wall time
  (`authorization.rs:53`, `:200` already log some of this at debug level).
- Measure the game's frame times (MangoHud) during a refresh in the Orbiter vs. in a mission, with
  `perf trace -e 'mmap_lock:*'` or `/proc/<pid>/status` `VmSwap` on the game.
- Cheap fixes to test afterwards: no refresh while EE.log says a mission is running; skip
  file-backed regions; cap the exhaustive pass; lower the scanning thread's priority; read with
  `process_vm_readv` in large batches (already used for the soft-dirty snapshot,
  `linux_proc.rs:296-330`) instead of 1 MiB preads.

## 3. Port map: Python reference per feature

`plan.py` writes `summary.json` and `index.html`. The eyes bundle has both, produced on the DB copy
(`eyes-bundle/summary.json`, `index.html`, `outputs.txt`, from `tennoscope-copy.sqlite3`,
`catalog-generation.json`, `relic-generation.json`, `collection-prices.json`). Those are the
golden outputs for parity tests. The four EE.log fixtures are in `py: tests/fixtures/`:
`eelog_client_fissure.log` (real, client, public squad), `eelog_host_fissure_synthetic.log`,
`eelog_host_orbiter_dojo.log` (real, host), `ee_picker.txt` (real picker windows, endless rounds).
Navid's `sets.py`/`relics.py` are not in the bundle.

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
  Fixtures: the synthetic catalog in `test_wfdata.py:100-130`, and the eyes catalog JSONs.

**F2 Account model**
- `wfdata.Inventory` (py: `wfdata.py:216-251`), `load_inventory` `:253`, `inv_columns` `:199`
  (switches on optional columns such as `pending`), `base_id` `:203`, `_rank_suffix` `:207`
  (`path#rank` rows), `ReadOnlyDB`/`_check_sql` `:133-172` (table allowlist, never
  `market_credential`), `open_db`/`read_txn` `:174-197` (read-only, short transactions).
- Foundry: `pending` column or `building.txt` (py: `plan.py:549-598`).
- Fields the Python doesn't read from the inventory: MR and standing (only standing *gains* from
  EE.log, `eelog._standing` py: `eelog.py:1001`), Aya from the inventory counter
  (`worldstate._Lazy.aya` py: `worldstate.py:219`), Void Traces by path (`plan.py:41`, `:617`).
- Tests: `test_wfdata.py` `TestDB` (`:131-186`), `TestInventory` (`:188-222`), `TestRealData`
  (`:344-369`, needs `WFDATA_TEST_DB` = the eyes DB copy). Fixture: `tennoscope-copy.sqlite3`.

**F3 Planner state**
- `history.py`: `open_hist` (py: `history.py:128`), `poll` `:249` (snapshot copy after a quiet DB,
  never writes TennoScope's DB), `_store` `:205`, `_maybe_vacuum` `:234`, `list_snapshots`/
  `load_snapshot` `:147-175`.
- Manual corrections: `building.txt` (py: `plan.py:584-598`), the `foundry.txt` to replace.
- Caches: `wiki_cache.json` (`wiki_acq.load_cache`/`save_cache` `:239-261`, `CLEAN_VERSION`),
  `worldstate.json` (`worldstate._read_cache` `:78`), `session.json` (EE.log follower).
  `wfdata.write_json_atomic` `:392`, `dir_lock` `:410`.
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
- Golden output: `summary.json` `closest`, `ready`, `ready_now`, `ready_blocked`, `level`,
  `mastery` (`plan.py:863-885`).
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
- Golden output: `summary.json` `crack`, `farm`, `relics` (and `outputs.txt`).
- Tests: `RelicTablesTest`; `test_overlay.PickerCard` (`:95-208`);
  `test_review_fixes` `test_used_counter_*` (`:187-207`).
- Missing in Python: the greedy trace plan over Exceptional/Flawless (it only compares Intact and
  Radiant) and G2/G3 goals. Those come from Navid's `relics.py`.

**F6 Source planner**
- Wiki fallback: `wiki_acq.fetch` (py: `wiki_acq.py:197`), `clean` `:152`, `transclude` `:99`,
  `ensure` `:280` (budget, 429 breaker), `stale` `:268`, `polluted` `:263`, `best_sources` `:371`,
  `hint` `:381`; `plan.refresh_wiki` (py: `plan.py:481`).
- Routes in the dashboard: `drop_text` `:1018`, `where_html` `:1026`, `relic_list` `:1051`;
  `closest[].via` (owned relic, open relic or trade) `:872-875`.
- Tests: `test_wiki.py` (all classes), `test_plan.RefreshWikiTest`.

**F7 Planner tab**
- `plan.write_html` (py: `plan.py:1061-1370`) builds the dashboard. Golden output: eyes
  `index.html`. Tests: only `test_plan.ArgsTest`.

### Phase C

**F8 Now feed**
- `worldstate.fetch` (py: `worldstate.py:87`, 5 min cache, offline fallback), `data_age` `:70`,
  `clean` `:158` (drops expired entries, hides short-lived feeds when stale), `Needs` `:236`
  (match by unique name, name fallback), `_varzia` `:313`, `live_actions` `:379` (invasions
  `:426`, Varzia `:447`, Baro `:452`, Darvo `:469`, Circuit `:481`, fissures with Omnia winning
  ties `:490-519`, Steel Path and Archon `:521-533`).
- Tests: `test_worldstate.py` (all classes). Golden: `summary.json` `today`.

**F9 Overlay contexts**
- EE.log model: `eelog.State` (py: `eelog.py:205`), `LogContext` `:287-1015` (loading `:424-495`,
  squad and host/client `:558-627`, picker `:724-760`, relic dialogs `:762-808`, mission end and
  host migration `:662-723`), `EELogFollower` `:1024-1184` (bootstrap, rotation, truncation).
- Cards: `Director.card` (py: `wf-overlay.py:362`), `picker_card` `:451`, `relic_card` `:481`,
  `loading_card` `:516`, `mission_card` `:550`, `orbiter_card` `:565`, `foundry_card` `:587`,
  `vendor_card` `:607`.
- Surface and placement: `Surface` `:813-929`, `css_for` `:790` (TV-readable size), `game_screen`
  `:700`, focus gating `focus_watcher` `:740`, redacting `Capture` `:628-688`.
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

**F17 Wishlist and G4**: no reference. The part weights in F5 (`plan.py:700-714`) are the closest
starting point for plat/ducat scoring.
