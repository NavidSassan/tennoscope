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
# Status

Per feature: what was built, which checks passed, what is open, and any *(verify)* item settled,
with its evidence.

## F3. Planner state

Branch `feat/planner-f3-planner-state`, new crate `crates/planner-state`.

### What was built

- **A separate, versioned file.** `tennoscope-planner.sqlite3` sits in TennoScope's data
  directory (`planner_state::path_in(app_data)`), never inside `tennoscope.sqlite3`.
  `PRAGMA application_id` marks the file as the planner's (`TSPL`), so `open` refuses
  TennoScope's own database or any other SQLite file instead of creating tables in it.
  `user_version` carries the schema version. `MIGRATIONS` holds one SQL file per version, and
  each step commits together with its version number. A file written by a newer planner is
  refused untouched.
- **Goals as a prioritised list** (`goal` table, `position` 0 first). G1 `Completion`,
  G2 `Target { item }`, G3 `NextOfType { gear }` and G4 `MaxValue` (F17) are entries in it, so
  F17's wishlist is the same list with more entries. Duplicates are refused, a move past the end means last, and the
  last goal cannot be removed (`LastGoal`). A fresh file starts with `[Completion]`.
- **Settings**: the sources toggle (`relics_only` | `everything`), scoring (`chance` |
  `weighted`), the economy (`both` | `platinum` | `ducats`, shared by G4 and F13's sell list)
  and hidden item paths.
- **Manual corrections**, replacing `building.txt`/`foundry.txt`: one value per item path and
  field (`owned`, `building`, `mastered`), with a note and a timestamp. A new value replaces the
  old one; clearing a value hands the item back to the synced count.
- **One snapshot per sync**, written by `record_sync(&SyncRecord)` right after TennoScope's own
  commit, from the same decoded response. It holds the inventory rows (quantity, mastered,
  rank, max rank, equipped, pending; each `None` stays unknown) and F2's account fields: MR, standing and the daily standing left, star chart
  and Steel Path nodes, junctions (same shape as nodes), intrinsics, Helminth (each member
  separately unknown), Foundry builds with finish times, currencies, per-item affinity (XPInfo),
  the player's own rivens (parsed fields only; level and rerolls unknown while veiled), and
  F11's quests, Kuva/Tenet/Coda innate buffs, Incarnon evolution and adapters, and installed
  Archon shards.
- **"Since last session"** (ported from `history.py`): `delta(from, to)` per item path, with
  ranked mod copies summed so a rank-up is no change, and `session_baseline(snapshots, login)`
  with history.py's rules (login-sync window 180 s, 5 s tolerance, a 2 h gap without EE.log).
  The baseline test copies `test_history.TestSession.test_baseline_rules` case for case.
  Retention keeps 300 snapshots, as history.py's `KEEP`; dropped snapshots cascade to their rows
  and account fields.
- **Serde wire shapes for F7**: `Goal` is `{kind: "completion" | "target" | "next_of_type", ...}`,
  and `ItemPath` is a string that is checked when deserialised.

### Decisions

- **The planner never reads `tennoscope.sqlite3`.** The coordinator chose option B (2026-12-06):
  F2's account fields live in this file. app-core writes each sync in-process after
  TennoScope's commit, so nothing polls the database. My first version polled
  `snapshot_audit` max(id) with a short read-only transaction (1.9 ms on the 2,242-row copy).
  It was replaced before the first commit. Because there is no reader, there is no read
  transaction to keep short against TennoScope's DELETE + INSERT rewrite.
- **Sync ids.** `SyncId::fresh()` (nanoseconds, pid, counter) is the snapshot key. A retry with
  the same id is a no-op (`Recorded::AlreadyStored`); the id decides, not the content.
  TennoScope's `snapshot_audit` rowid is stored as `audit_rowid`, for provenance only.
- **Complete or absent, never mixed.** One IMMEDIATE transaction per sync. Reads go through
  `latest_sync()` / `load_sync(id)`, which return one snapshot's info, rows and account in one
  read transaction. Snapshots have one stable order, `(observed_at, sync_id)` with the id
  compared as bytes, used for listings, "latest", the retention cutoff and eviction. It never
  depends on which record was written first, so a late retry of an older sync does not replace
  a newer one, and a sync evicted at a same-second tie cannot come back by being replayed
  (review round 2). A record strictly older than every snapshot a full retention
  window keeps returns `Recorded::NotRetained` and writes nothing, instead of an id that the same
  transaction evicts. Item names and categories are interned as immutable (id, name, category)
  triples, so a later sync that renames an item never rewrites an older snapshot.
- **No reset helper.** Resetting is deleting the file. An earlier `PlannerState::reset(path)`
  would unlink whatever path it was given, `tennoscope.sqlite3` included, so it was removed
  (review round 1).
- **Unknown, known-empty and zero stay apart.** Scalars are NULL when unknown. Each list section
  has a `*_known` flag, so "known to be empty" is flag 1 with no rows. A snapshot from before
  version 2 has no account row and reads as all unknown. A section that names an entry twice
  fails the whole record (fail closed). Integers past `i64::MAX` are refused.
- **Schema v1 + v2.** v1 holds goals, settings, corrections and snapshots; v2 adds F2's account
  tables. Splitting them gives a real v1 → v2 migration test and shows how the next version
  extends the file.
- **Mastery inputs, not a total** (coordinator decision, option b): the file stores junctions,
  nodes, intrinsics and per-item affinity, and F11 derives the total once F1 is merged. Gear XP
  lives only in this file, never in `tennoscope.sqlite3` (review note 4).
- **Rivens** (coordinator decision): own upgrades only, with path, compat, level, rerolls and
  buffs/curses as `(tag, value)`. No instance id, and never the raw fingerprint string.
- **F11's sections** (coordinator decision): quests, nemesis innate buffs, Incarnon evolution and
  installed adapters, and Archon shards, under the same rules as rivens. Unknown is kept per entry
  (F2, after F11's review): a quest's completion, an evolution rank, a held weapon's adapter
  flag, a nemesis element or value, and a shard colour can each be `None` inside a known
  section. Nemesis weapons are one per copy, so a path can repeat. They went into v2 rather
  than a later migration because v2 has not shipped.
- **Later sections are later migrations.** Several features want tables here: F16's partner
  list, F13's trade ledger and `buy_plat_per_run`, F14's reset marks and weekly-progress keys
  (after F2 and F3 merge). Each feature adds its own `schema_vN.sql` and a
  migration test after F3 merges. If two branches pick the same N, the second to merge renumbers
  (a version is only its position in `MIGRATIONS`). Data-source caches (worldstate, riven
  auction quotes) stay in their own JSON files, so resetting the planner keeps them.
- **`AccountRecord` is planner-state's own type.** It mirrors F2's `AccountProgress` field for
  field. F2 adds a `From<&AccountProgress>` in app-core, so this crate does not depend on an
  unmerged branch.
- **No app wiring here.** F2 wires `record_sync` into app-core's `finish_inventory_refresh`
  after `replace_collection`, holding one `Option<PlannerState>` on `AppCore`. F7 reads goals
  and settings through the same handle. Agreed with both threads.

### Checks

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace` and `cd app && pnpm check` pass. planner-state has 31 tests plus 1
ignored test against a DB copy. The orb has no system Tauri libraries, so the checks ran in a
Nix dev shell (webkitgtk 4.1, pipewire, mesa/gbm, clang, tesseract), without sudo.

- "Deleting the file resets only the planner": `deleting_the_file_resets_only_the_planner`
  fills every part of the file, deletes it by hand, and asserts defaults on reopen. It also
  asserts that TennoScope's database is byte-identical and that its collection and audit count
  are unchanged.
- The coordinator's required cases: an F3 failure between commits (the planner file locked
  after TennoScope commits; the planner keeps showing the previous whole snapshot; the retry
  succeeds), a duplicate retry, an upstream-only sync, the v1 → v2 migration, a failed migration
  step rolling back, and a failure before commit storing nothing. Review round 1 added: two
  syncs naming one path differently read back as recorded, a sync older than a full window is
  not retained (repeated), `max_rank`/`equipped` round-trip None/Some(0)/Some(n), and goal
  removal from two handles cannot empty the list (move and remove read and write under one
  IMMEDIATE transaction).
- Real data: `PLANNER_TEST_DB=<copy> cargo test -p planner-state -- --ignored` records the
  2,242-row copy from the eyes bundle in 19 ms on the orb and leaves the copy byte-identical.

### Open

- F2's `From<&AccountProgress> for AccountRecord` and the call after `replace_collection`
  (F2's thread). Field names and shapes follow F2's `AccountProgress` as of 2026-12-06 (F2
  adopted `affinity`, `junctions`, `rivens`; Riven level/rerolls and the Helminth members are
  `Option`).
- `ee_login_time` (EE.log's "Logged in" line) is not ported. `session_baseline` takes the login
  time as an argument; F9/F15 own EE.log parsing.
- history.py's `diff` classification (parts vs resources, relics opened by refinement, noise
  resources, catalog names) needs F1's catalog. F4/F7 build it on `delta`.
- The scrubbed DB copy in the eyes bundle has no `market_credential` table, so
  `SqliteStore::open` refuses it (`QueryReturnedNoRows` in the v5 → v6 migration). Read it with
  plain SQL, as the ignored test does.

## F1. Item graph

Branch `feat/planner-f1-item-graph`. New crate `crates/item-graph`.

### Built

- `ItemGraph::from_exports` builds one graph from the WFCD item catalog
  (`catalog-generation.json`), WFCD's relic catalog (`relic-generation.json`) and, when fetched,
  DE's `ExportRecipes_en.json`. Everything is keyed by internal path. Store paths
  (`/Lotus/StoreItems/…`) and `#rank` ids are normalised on lookup.
- Relic tables (`relics()`): every relic, its rewards keyed by the part's own path, chances at
  Intact, Exceptional, Flawless and Radiant, the vaulted flag, and where the relic drops. The 112
  catalog-only relic entries (Neo Y2, Lith C15, Axi C13 and others; 28 relics) are included.
  `vault_status(part)` gives the (V) mark. `decode_relic` decodes inventory, store and EE.log
  relic paths, including Requiem and Vanguard.
- Recipes (`recipes_for`, `recipe`, `recipe_tree`): every ingredient with its total count,
  including whole items consumed (2× Bronco Prime in Akbronco Prime), with credits and build time.
  `recipe_tree` expands sub-component recipes down to resources and lists every node's sources.
- Sources (`sources`, typed `Source`): relic rewards; mission, bounty, activity, enemy and
  syndicate drops parsed from WFCD's drop lists, each with its stack size; and Market prices. The
  `Source` enum also has typed records for Dojo research, vendors, Baro, Varzia, quests, invasions,
  the Circuit, Nightwave and Lich/Sister/Coda weapons. Later features fill those from the
  worldstate and the wiki.
- The planner's part matching (`masterable_groups`, `slots`, `parts`, `part_ids`): built
  Component vs Blueprint ids, nested masterables expanded by shortfall up to depth 2 (Vasto Prime
  in Akvasto Prime), and duplicate names collapsed (Grimoire). Founders items and Moa/Hound parts
  are skipped.
- `PublicExportCache`: caches DE's `ExportRecipes_en.json` from `content.warframe.com`. It refetches
  only when the index hash changes, never replaces a good copy with a bad download, and reports a
  `public_export` freshness row.

### Merge rule (DE's export wins over WFCD)

Recipes are keyed by **blueprint path**. When DE's export is present, every DE recipe replaces
WFCD's recipe for the same blueprint. A result keeps every blueprint DE lists for it. WFCD's
recipes stand only where DE has no entry, or before the export has been fetched once. Relic
rewards, drops, prices and masterable flags come from WFCD; DE's export does not carry them in a
usable form (see below).

Tested on the real conflicts. Across all 1,342 WFCD items with a recipe, WFCD and DE disagree on
exactly two: **Detron** and **Sheev**. In both cases DE lists two blueprints for the same result.
Detron has `CorpusHandcannonBlueprint` (25,000 credits, 24 h, resources only) as well as WFCD's
`DetronBlueprint` (15,000 credits, 12 h). Sheev has `GrineerCombatKnifeBlueprint` as well as
`GrineerCombatKnifeSortieBlueprint`. Joined by result, the two sources conflict. Keyed by
blueprint, they agree, and the graph keeps both (`tests/graph.rs`,
`a_result_keeps_every_recipe_des_export_lists`). DE also supplies the component recipes WFCD lacks
entirely (Garuda Prime Chassis: 15,000 credits, 12 h, 5,500 Alloy Plate…).

### *(verify)* answers

1. **Does `ExportRecipes` carry credits and build time? Yes.** Fetched
   `content.warframe.com/PublicExport/index_en.txt.lzma` and `Manifest/ExportRecipes_en.json!00_oac+…`
   on 2026-12-06. All 1,885 recipes have `buildPrice`, `buildTime`, `skipBuildTimePrice`, `num`
   and `ingredients[{ItemType, ItemCount}]`. Example: `AkvastoPrimeBlueprint` has buildPrice
   15000, buildTime 43200, and Vasto Prime listed twice as an ingredient. Ingredients use
   `/Lotus/Types/…` paths (0 store paths). WFCD items carry the same `buildPrice` and `buildTime`
   for top-level recipes, but not for component recipes.
2. **WFCD licence: MIT.** The GitHub licence API and the `LICENSE` file give MIT (Copyright 2017
   Kaptard) for `WFCD/warframe-items`, `WFCD/warframe-drop-data` and
   `WFCD/warframe-worldstate-parser`. `THIRD_PARTY_NOTICES.md` already credits it. Caveat: some
   WFCD item fields are scraped from the wiki (`wikiaUrl`, `wikiaThumbnail`, `introduced`, release
   and vault dates, the vaulted flag on Prime items). The fixture cutter drops all of those, so no
   wiki-derived content is committed.
3. **Is the non-drop source list complete? No.** Compared with the official drop tables' parse
   (`drops.warframestat.us/data/all.json`: transient rewards, key rewards, sortie rewards, bounty
   tables, syndicates) and the drop locations in the real catalog (5,939 distinct). The list in
   requirements.md is missing these, now added as typed records or activities:
   - **Sorties** and **Archon Hunts** (sortie and key reward tables).
   - **Arbitrations** (Vitus Essence vendor and drops).
   - **Steel Path / Teshin** (Steel Essence vendor).
   - **Open-world syndicate vendors** with a vendor and rank (Ostron, Solaris United, Entrati,
     The Holdfasts, Kahl's Garrison, …).
   - **Cephalon Simaris**.
   - **Void Storms (Railjack)**, **Duviri** (Circuit, Undercroft), **Deep/Temporal Archimedea**,
     **Netracells**, **Zariman/Albrecht's Laboratories/Höllvania bounties** and **events**
     (Plague Star, Hallowed Flame, Faceoff).
   - **Enemy drops** (blueprint and resource tables, Acolytes, Liches).
   - **Clan/Dojo** covers research only. **Login rewards** and **Alerts** have no data source.
   `Source::Vendor { vendor, currency, cost }` covers every currency vendor (Teshin, Arbitration
   Honors, Little Duck, Grandmother, Acrithis…). `Source::Activity` covers named reward tables.

### Parity with the Python planner

- `tests/fixtures/cut_fixtures.py` cuts 20 items and 8 relic bases from the real exports. It
  drops prose and wiki-derived fields, then writes the planner's own output on the cut to
  `expected.json`. The expected values come from Python, not from the Rust code.
- `tests/parity.rs` compares the graph with the planner's `relic_tables` (info, locations,
  drops_from), `PartMatcher.merge_components`/`item_parts`, `part_ids` (with DE's recipe index as
  `by_result`), `dedup_items`, `decode_relic_path` and `Catalog.name_of`.
- On the **whole** real exports (777 masterable items, 799 relics, 3,216 decoded paths, 20,166
  names) the `#[ignore]`d full test passes too. Run it with
  `ITEM_GRAPH_REAL_DATA=<dir> cargo test -p item-graph -- --ignored` after
  `cut_fixtures.py --full`. A mutation check confirmed it is not vacuous: an off-by-one in the
  expansion depth fails it.
- The exports themselves are not committed. The committed cut is about 730 KB.

### Checks

On the whole workspace, with CI's apt dependencies installed in the orb: `cargo fmt --all --check` ok,
`cargo clippy --workspace --all-targets -- -D warnings` ok, `cargo test --workspace` 1,056 passed,
0 failed, 9 ignored, `cd app && pnpm check` ok. The ignored full-export parity test and the live
`content.warframe.com` refresh test also pass.

### Open

- **App wiring.** `PublicExportCache` is not called by the app yet, so the app contacts no new
  host. When F7 wires it (fetch at start, never on a timer mid-mission), it must add
  `content.warframe.com` to F8's `NETWORK_HOSTS` list in `app/src/access.ts` and to the README.
- **Official drop tables** (`drops.warframestat.us`). Not used. WFCD's embedded drops already give
  node, mission type, rotation and chance for every mission, bounty and enemy drop the planner
  needs. Bounty **stages** are only in the official tables and are left `None`. There is no
  `drop_tables` cache, so there is no freshness row for it.
- **Syndicate standing costs** (`standing`) are `None`: WFCD's drops do not carry them. The
  official tables' `syndicates` section has them by item name.
- Non-drop records other than Market are typed but not filled: Baro, Varzia, the Circuit and
  Nightwave come from the worldstate (F8); Dojo research, vendors and quests from the wiki (F6).
