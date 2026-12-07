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
  sanitized `sets.py`/`relics.py` outputs on pinned inputs. *Resolved later:* they arrived after
  wave 0 (`handoff-navid-golden`, outputs on the same DB copy); F4 and F5 test parity with them. `index.html` is a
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

Branch `feat/planner-f1-item-graph`. New crate `crates/item-graph`; the app builds it at start
(`app/src-tauri/src/item_graph.rs`).

### Built

- `ItemGraph::from_exports` builds one graph from the WFCD item catalog
  (`catalog-generation.json`), WFCD's relic catalog (`relic-generation.json`) and, when fetched,
  DE's `ExportRecipes_en.json` and the official drop tables (`drops.warframestat.us/data/all.json`).
  Everything is keyed by internal path. Store paths (`/Lotus/StoreItems/…`, the prefix only),
  `#rank` ids and `…Blueprint`/`…Component` spellings of one part are normalised on lookup.
- Relic tables (`relics()`): every relic, its rewards keyed by the part's own path, chances at
  Intact, Exceptional, Flawless and Radiant, the displayed rarity (from the Intact chance, as the
  planner shows it; WFCD's own label is kept as `table_rarity`), the vaulted flag with what
  decided it, and where the relic drops. Catalog-only relics (Neo Y2, Lith C15, Axi C13 and
  others) are included. Requiem Eterna is a relic that cannot be refined (`Chances::Unrefinable`).
  `vault_status(part)` gives the (V) mark. `decode_relic` decodes inventory, store and EE.log
  relic paths, including Requiem and Vanguard.
- Recipes (`recipes_for`, `recipe`, `recipe_tree`): every ingredient with its total count,
  including whole items consumed (2× Bronco Prime in Akbronco Prime), with credits and build time.
  `recipe_tree` accepts an item, a part or a DE blueprint path, expands sub-component recipes down
  to resources and lists every node's sources. Every DE blueprint in the real export has a tree.
- Sources (`sources`, typed `Source`, serialised with a `source` tag): see "Who fills which
  source" below. A relic's own path gives its current farm routes: with the official drop tables,
  only their mission, key-mission, rotating-mission and bounty records with their odds (a vaulted
  relic has none; Axi S20's 87 WFCD locations are not routes), and WFCD's locations only without
  the tables. A refined relic's path gives the refinement it is made by, and for Radiant also the
  tables' Radiant drops (Void Storms).
- Drop tables (`drop_tables.rs`): bounty rewards with their stage, syndicate offers with vendor,
  rank and standing, joined to paths by display name only where the name means exactly one item.
  On the real data: 2,953 records joined, 918 unknown (Endo, credit caches and the like), 84
  ambiguous, all skipped and counted (`drop_table_join()`).
- `Recipe.consume_on_use` (for F6): DE's `consumeOnUse` (false on 160 of 1,885 recipes, such as
  the Eidolon alloys, whose blueprint is kept after building); None for a WFCD-only recipe.
- `canonical_paths_named(name)` (for F6): every canonical path a display name means, including
  components and their blueprints (two "Boot Trophy Blueprint" paths on the real catalog).
- `Item.location` (for F6): a resource's "Location:" line from its catalog description, as
  plan.py's `where` reads it (Misc and Resources only; the description itself is not kept). Equal
  to plan.py's on all 223 resources of the real catalog (full-data parity test).
- The planner's part matching (`masterable_groups`, `slots`, `parts`, `part_ids`): built
  Component vs Blueprint ids, nested masterables expanded by shortfall up to depth 2 (Vasto Prime
  in Akvasto Prime), and duplicate names collapsed (Grimoire). Founders items and Moa/Hound parts
  are skipped.
- Caches, in `<app data>/item-graph`: `PublicExportCache` (DE's recipes, refetched only when the
  index hash changes) and `DropTablesCache` (refetched only when `info.json`'s hash changes). Both
  keep the cached copy when a download fails or does not parse, and report a freshness row
  (`public_export`, `drop_tables`).
- App (decision B, option 1): after setup, one background build per start, never on the UI thread.
  It refreshes the two caches when older than a day, falls back to them offline, downloads WFCD's
  two catalogs only if this install never cached them, and builds the graph. Commands:
  `item_graph_lookup(path)` (name, item, `relic` = the relic's own decided `vaulted` and
  `vaulted_by` for a relic path, `vault_status` = the part's (V) mark, sources, recipe tree) and
  `item_graph_freshness` (loading/ready/failed and the two rows). No new tab.
- The access screen has one "Network hosts" table, backed by `NETWORK_HOSTS` in
  `app/src/access.ts` (host, purpose, feature). It lists every host the app contacts, including
  `content.warframe.com` and `drops.warframestat.us`; a test keeps the README's copy in sync. F8
  appends `api.warframestat.us` for the worldstate.

### Vaulting (official drop tables)

Rule (`VaultAuthority`, `Relic::vaulted_by`). With the drop tables available, a relic is
**unvaulted exactly when a current mission, key mission, rotating mission (Void Storm, Kuva
Siphon/Flood, Faceoff) or bounty drops it**, at any refinement; absence means vaulted. Syndicate
offers do not count, and Varzia's stock is not in the tables and does not count either
(`add_offer(Source::Varzia)` changes nothing). A drop-tables file without `missionRewards` is not
an authority. Without the tables, WFCD's flag from whichever of relic-generation.json and the
item catalog has the later `fetched_unix` decides (relic-generation.json first when either time
is missing, as the planner does). `vault_status`, `Source::Relic::vaulted` and `decode_relic`
all carry the result, and so does a relic's own `Item.vaulted` (WFCD's raw flag said vaulted
for Axi C13 and Requiem Eterna).

Evidence, from the supplied catalogs (catalog fetched 1796583274, relic-generation 1796515979)
and all.json: the two WFCD files disagree on 15 relics (60 entries). In all 15, relic-generation
says unvaulted, the newer catalog says vaulted, and no mission, key, rotating-mission or bounty
table lists the relic: Axi S20, Axi T13, Lith A12, Lith K12, Lith Q3, Lith T14, Meso K8, Meso L5,
Meso V15, Meso X1, Neo C8, Neo C9, Neo T11, Neo V11, Neo Y1. All 15 are vaulted. One relic goes the
other way: **Axi C13** (catalog only, flagged vaulted) drops from missions, Void Storms and
Faceoff, so it is unvaulted. Requiem Eterna (flagged vaulted) drops from Kuva Siphons and Floods,
so it is unvaulted. 36 relics are unvaulted in total.

Tests: `tests/graph.rs` (vaulting section) covers absence (Axi S20, Lith K12, Lith Q3), presence
by mission and by a Radiant bounty listing, Axi C13, Varzia and syndicate offers, the fallback in
both directions of `fetched_unix`, and propagation to a part's (V) mark. The full-data test checks
Axi S20, Axi C13 and the parts below.

**Parts whose (V) mark the rule decides.** These parts are dropped only by vaulted relics plus at
least one of the 15. The Python planner (relic-generation flags) shows them "in relics"; the rule
makes all of them (V). Axi C13 changes no part, since every part it drops also drops from another
unvaulted relic. The first 11 are on the account's need list (`summary.json` `need_relics`).

| Part | Overruled relics | Rule | Python planner | Navid's relics.py |
| --- | --- | --- | --- | --- |
| Epitaph Prime Barrel | Neo V11 | (V) | in relics | (V), per F5 |
| Quassus Prime Blade | Lith Q3 | (V) | in relics | (V), per F5 |
| Quassus Prime Blueprint | Lith T14 | (V) | in relics | (V), per F5 |
| Quassus Prime Handle | Axi T13, Neo C8 | (V) | in relics | (V), per F5 |
| Trumna Prime Barrel | Axi T13, Lith T14 | (V) | in relics | (V), per F5 |
| Trumna Prime Blueprint | Lith K12, Meso V15, Neo Y1 | (V) | in relics | (V), per F5 |
| Trumna Prime Receiver | Neo T11 | (V) | in relics | (V), per F5 |
| Trumna Prime Stock | Meso L5 | (V) | in relics | (V), per F5 |
| Xaku Prime Blueprint | Meso X1 | (V) | in relics | (V), per F5 |
| Xaku Prime Chassis Blueprint | Neo C9, Neo V11 | (V) | in relics | (V), per F5 |
| Xaku Prime Systems Blueprint | Axi S20, Lith A12 | (V) | in relics | (V), per F5 |
| Xaku Prime Neuroptics Blueprint (not needed) | Axi T13, Meso K8 | (V) | in relics | not reported |

**Missing comparison data.** Navid's `relics.py` and its output are not in this orb, so the last
column is not checked here. It is F5's audit as the coordinator relayed it: none of the 15 has a
current drop location, and all 11 disputed parts keep (V), matching relics.py. Whether relics.py
agrees on Axi C13 and on the Xaku Prime Neuroptics Blueprint is not known.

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
   `Source::Vendor { vendor, currency, cost, availability }` covers every currency vendor
   (Teshin, Arbitration Honors, Little Duck, Grandmother, Acrithis…). `Source::Activity` covers
   named reward tables.

   **Who fills which source** (coordinator decision A). A cost or stock F1 cannot know is `None`,
   never 0, and `Availability` says whether an offer is always there, rotating, live now or
   unknown.
   - **F1**, from its own exports: `Relic`, `Refine` (Void Traces per refinement), `Mission`,
     `Bounty` (with stage), `Activity`, `Enemy`, `Syndicate` (with vendor, rank and standing),
     `Market`, `Adversary` (Kuva Lich, Sister of Parvos and Coda weapons, by path only: the
     family's folder plus seven listed paths filed elsewhere; Ergo Glast's Tenet exclusives,
     Ferrox, Livia, Agendus, Exec and Grigori, are not Sister weapons, as in the planner's
     `wiki_acq.TENET_GLAST_ONLY`) and `Other`.
   - **F8** (worldstate): `Baro`, `Varzia`, `Invasion`, `Circuit`, `Nightwave`.
   - **F6** (wiki): `DojoResearch`, `Quest`.
   - **F14** (export-plus vendors): `Vendor` (Teshin, Arbitration Honors, Ergo Glast as
     `Availability::Rotating`).
   Other features add their records with `ItemGraph::add_offer(path, source)`.

### Parity with the Python planner

- `tests/fixtures/cut_fixtures.py` cuts 24 items and 11 relic bases from the real exports (with
  the drop-table records that name them). It drops prose and wiki-derived fields, then writes the
  planner's own output on the cut to `expected.json`, and the planner's displayed rewards for the
  cut's relics from the real `summary.json` to `expected-displayed.json`. The expected values come
  from Python, not from the Rust code.
- `tests/parity.rs` compares the graph with the planner's `relic_tables` (info, locations,
  drops_from), its displayed rewards (rarity and all four chances), `PartMatcher.merge_components`/
  `item_parts`, `part_ids` (with DE's recipe index as `by_result`), `dedup_items`,
  `decode_relic_path` and `Catalog.name_of`.
- The vaulted flag is compared everywhere except on the relics the drop tables overrule, and
  that set must be exact: Axi S20, Lith K12, Lith Q3 and Axi C13 in the cut; the 15 conflicts plus
  Axi C13 on the whole data. `name_of` tolerates the planner's null for real `/Lotus/Types/StoreItems/`
  paths (it strips `/StoreItems/` anywhere) and requires the graph to name them.
- On the **whole** real exports (777 masterable items, 799 relics, 3,216 decoded paths, 20,166
  names, every relic in `summary.json`) the `#[ignore]`d full tests pass too. Run them with
  `ITEM_GRAPH_REAL_DATA=<dir> cargo test -p item-graph -- --ignored` after
  `cut_fixtures.py --full`.
- The exports themselves are not committed. The committed cut is about 1.2 MB.

### Checks

On the whole workspace, rebased onto feat/planner 6e73362, with CI's apt dependencies installed in
the orb: `cargo fmt --all --check` ok, `cargo clippy --workspace --all-targets -- -D warnings` ok,
`cargo test --workspace` 1,111 passed, 0 failed, 11 ignored, `cd app && pnpm check` ok (263
Vitest + 7 Node tests). The `#[ignore]`d full-data tests also pass on the real exports. On
planner-integration 81d9103 with this item-graph dropped in, F4, F6 and F14's crates (completion,
source-planner, planner-resets) pass 114 tests and 0 fail. The access screen's hosts table was
checked rendered, wide and narrow.

### Open

- F8 appends its `api.warframestat.us` worldstate row to `NETWORK_HOSTS`; F6, F8 and F14 fill
  their sources through `add_offer`.
- relics.py's own output is still needed to confirm the last column of the vaulting table.
- Login rewards and Alerts have no data source.

## F4: completion engine

2026-12-06, branch `feat/planner-f4-completion`, crate `crates/completion`. Built on F1's
`item_graph` API as agreed with the F1 thread. The branch has no copy of F1: it builds once F1 is
merged into `feat/planner`, and is checked meanwhile on `planner-integration`.

**API.** `completion::sets(&ItemGraph, &Holdings) -> SetsReport`. `Holdings::from_collection`
reads local-store's `Collection` (uses `pending` when the store has it). `SetsReport.sets` is
every set in all six states (not started, some parts, all parts, building, built, mastered),
sorted by held/needed parts descending, then fewest missing, then name. The state follows part
progress (an ingredient weapon held counts); `listed(&Filter)` keeps sets.py's visibility rule (a
recipe part held, or building), its type filter, Prime/non-Prime and `finished` = `--all`.
`closest()` is the first set with some parts. Planner-wide: `needs()`, `reserved()`, `resource_shortfall()` (plan.py's scope),
`resource_shortfall_all()`. Consumers agreed: F5 (`missing_leaves`), F6 (`needs`, shortfall),
F7 (`SetProgress`), F10 (`build_resources`, `credits_needed`, `to_build`, `blueprint`,
`awaiting`: parts only a Foundry build meets), F13
(`reserved`).

**Parity, all by path.**
- Navid's sets.py: `sets.txt` and `sets-all.txt` reproduced row for row
  (`tests/sets_parity.rs`, fixtures cut by `tests/fixtures/cut_fixtures.py`, which first checks
  that sets.py prints both files byte for byte from the cut). The `--only` and `--types` filters
  are checked against the same listing.
- plan.py: `reserved()` equals `allocate_needs` on the full DB copy (194 entries), and `needs()`
  equals its needed groups after allocation (`tests/real_data.rs`, `#[ignore]`, needs
  `COMPLETION_REAL_DATA`; the 79 MB catalog isn't committed). On plan.py's own population
  (masterable goals neither mastered nor owned, 349 on the DB copy), F4's `SomeParts` equals its
  `started` (100), `AllParts` equals its `ready` (18) and the first three `SomeParts` equal its
  `closest`, in the same test. Across all 718 sets the counts differ only by scope: sets.py's
  universe adds non-masterable items with parts (Mantis, Parallax, Scimitar…), which plan.py
  never plans. Nested masterables and the allocation order are tested on a synthetic catalog
  (`tests/engine.rs`); paid builds, nested pricing and DE's alternative recipes on F1's real
  fixtures (`tests/real_recipes.rs`).

**Deliberate deviations (the spec wins):**
- *Blueprints outside `/Lotus/Types/Recipes/` count as parts.* sets.py only counts recipe paths,
  so Dojo, Entrati and Solaris items never appear. F4 lists them: Caustacyst, Ekwana Jai, Kesheg,
  Mios, Twin Krohkur and Vargeet Ii Jai in sets.txt; Dera and Stubba in sets-all.txt.
- *Foundry builds by `pending`.* sets.py and plan.py without `foundry.txt` see only a blueprint
  row at 0. F4 reads `pending` on schema v6 and falls back to that rule on v5. A copy building
  beside a held one counts as held, per the spec.
- *State `building`* is its own state: the main blueprint is in the Foundry. plan.py folds it
  into owned.
- *Sort order:* the spec's (owned over needed, then fewest missing). plan.py sorts `started` by
  fewest missing first; that ordering isn't reproduced beyond the first three, which agree.
- *SomeParts vs. listing.* Akvasto Prime (Vasto Prime held) and Knux (Furax held) are SomeParts,
  as plan.py counts them started; sets.py doesn't list them, and neither does `listed()`.
- *Built needs a held copy.* A gear row at quantity 0 that isn't mastered is not Built.
- *No display-name matching.* plan.py's `qty_by_name` fallback (test_plan.py:58) is dropped. On
  the DB copy, removing it from plan.py changes none of its 777 rows.
- *Credits and component builds.* `credits_needed` and `build_resources` cover what is still to
  pay: the main recipe, each component neither built nor building (DE ExportRecipes through F1),
  and each short ingredient weapon priced as its own build, `EXPAND_DEPTH` deep (an empty
  Akmagnus Prime: 45,000 credits and 20 Orokin Cells). Nothing once the item is building, built or
  mastered. Both scripts leave credits out and count only the final build's resources. `missing_resources` keeps sets.py's final-build
  shortfall. `credits_short` stays `None` until F2 stores the wallet: no inventory row holds
  credits.
- *An ingredient weapon is held as the weapon or as a Foundry build of any recipe that yields
  it,* never as a loose blueprint (Vasto Prime in Akvasto Prime). plan.py ignores the Foundry
  build; the spec counts it. Allocation follows the same split.
- *One recipe per item, everywhere.* F4 builds its own part tree (not F1's `parts`, which always
  uses WFCD's default): the set row, missing leaves, goals, allocation, needs and nested pricing
  all use the same recipe. That is an alternative blueprint when only it is held (Detron's
  `CorpusHandcannonBlueprint`: no Detron barrel or receiver is asked for, and the blueprint is
  reserved), else the main one with DE's ingredients when DE's export is loaded, else WFCD's
  components (sets.py's projection, so parity tests run on WFCD-only input). A Foundry build of
  any recipe whose result is the item makes it Building. Neither script knows these recipes.
- *A pending build counts once.* A Foundry build of a blueprint slot yields the item, so it
  counts for that item (one Magnus Prime of Akmagnus Prime's two), never again as the blueprint
  the next build of it needs.
- Dominik's weighted ranking (×1.5 started, ×2 last part, plat) is not in F4; it stays F5's
  optional scoring.

**Checks:** fmt, clippy `-D warnings`, `cargo test --workspace` and `pnpm check` all pass (see
the commit). **Open:** none for F4 itself; credits shortfall waits on F2's wallet.

## F16: duo planner

Branch `feat/planner-f16-duo`. New crate `crates/duo-planner`; no app wiring yet.

- **Needs file, version 1.** `{"format":"tennoscope-duo-needs","version":1,"parts":[...]}`, parts
  sorted and unique. Only item paths: no names, account IDs, weights or timestamps. A path is
  `/Lotus/` plus non-empty `[A-Za-z0-9_]` segments, at most 256 bytes (every `/Lotus/` path in the
  eyes catalog, 20,361 of them, has that shape).
- **Import treats the file as untrusted.** Checked in this order: at most 4 MiB before parsing,
  JSON (serde_json's depth limit), the `format` marker, no repeated top-level field (decoded as an
  ordered field list, since `serde_json::Value` keeps only the last of two equal keys), the version
  (a newer version is reported as such even with fields this build doesn't know), then exactly the
  three fields, at most 8192 paths, each a valid path and an item the caller's catalog knows, no
  duplicates. The catalog check runs on export too, so a well-formed path that is no item (a
  handle written as `/Lotus/TestTenno`) never enters a list. The app passes F1's lookup. Unknown fields (`name`, `accountId`, ...) are refused,
  not ignored. Error messages give positions only and never repeat file content (a newer version's number
  stays in the error value for the UI, not in the message). The file is decoded once.
- **Ranking** (`rank`): my held relics, valued as my score plus my partner's at each refinement.
  Both players see both rolls and each takes a copy of the card they pick, so the values add.
  F5's rule on that sum: the held refinement with the best combined score (cheaper on a tie),
  relics neither player needs dropped, sorted by score, chance, name (F5 dropped copies held as a
  tie-break). With no partner it's F5's order with no trace plan (`void_traces: None`). Squad relics never enter it (review note 3).
- **Card proposal** (`propose_picks`): each player takes the card worth most to them; both may
  take the same card. Who rolled which card isn't used, since that needs other players' names.
- **Agreed with F5:** `Wants::iter()` gives the export paths (every `held_as` path of each missing
  part); `Wants::from_paths(paths, scoring, prices, relics)` builds the partner's wants (Weighted:
  price rule without x1.5/x2, since flags aren't exported); `relic_value` gives the per-refinement
  values `rank` takes. Since the rebase, duo-planner uses F5's `RelicValue`. Scores and chances
  compare on a fixed 1e-9 grid (a pairwise tolerance isn't transitive and made the order depend
  on input order; F5 asked to adopt the same key), and `rank_held(relics, mine, partner, held)` values each held relic with F5's
  `relic_value`. Parity test: with an empty partner it equals `plan(.., None, ..).ranked`
  (order, refinement, score, chance) under Chance and Weighted on F5's DB-copy fixtures.
- **Planner file v3** (agreed with F3): `schema_v3.sql` adds `duo_partner` (one row, `imported_at`)
  and `duo_partner_part` (item paths). `PlannerState::partner_needs`, `set_partner_needs` (replaces
  the whole list in one transaction) and `clear_partner_needs`. No row means no partner; a row with
  no parts means a partner who needs nothing. `partner_needs` reads both tables in one LEFT JOIN
  statement, so a second handle's write can't pair one import's time with another's parts
  (reproduced with a two-handle stress run, kept in `.amp/in/orb-backup/scratch_torn.rs`). Migration test from a v2 file. If F13's migration
  merges first, this one renumbers (a version is only its position in `MIGRATIONS`).
- **Checks:** fmt, clippy, `cargo test --workspace` and `pnpm check` pass on the whole workspace.
- **Branch state:** rebased onto feat/planner 6e73362 (F3 merged) and merged F5's head 481cafa,
  the one dependency the crate compiles against; F5's own branch stays the source for its review.
- **Open:** Tauri commands (need F1's catalog lookup) and the F7 UI.

## F5: relic and refinement planner

2026-12-06, branch `feat/planner-f5-relics`. Crate `crates/relic-planner`: pure functions, no I/O,
everything matched by path. Built on local relic types until F1 (`item-graph`) merges. F1 has
confirmed its API (`relics()`, `Relic::path(Refinement)`, `decode_relic`, reward paths as the
part's own path, chances in percent), and the rebase swaps the local types for it. Needs come from
F4: `SetProgress.missing_leaves` feeds `NeededItem.missing`.

**Done**
- `Wants::new(needs, goal, scoring, prices, relics)`: a weight per needed part path, keyed by every
  `held_as` path of F4's missing parts (built component and blueprint). G1 completion, G2 target
  (by item path), G3 next of a kind (lead's decision): the item with the fewest expected relic
  runs, `expected_runs` = Σ missing copies ÷ best Intact chance of an unvaulted relic, per part;
  F4's order on ties. Items with a part no unvaulted relic drops have `None` (unknown, never 0 or
  infinity in the UI) and rank last. `Wants::from_paths` for F16's partner list.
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
  refining, every needed part by path with its chance and (V) mark (155 parts, 115 marked), and
  every advice row per stack (verdict, from, to, copies, traces). 450 of 489 traces are planned
  (Neo Z11, Lith H1 and Neo K7 one Flawless each, Axi A1 5 of 7 Flawless), as relics.py plans
  them. Vaulted flags follow the lead's rule (below). The data has no relic whose parts mix (V)
  and farmable, and none held at two refinements; `tests/plan.rs` covers both by hand.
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
- **Vaulted status (lead's decision, implemented in F1).** A relic is unvaulted if and only if the
  official drop tables list a current mission or bounty drop location for it. WFCD's flag is only
  the fallback when the drop tables are unavailable, and then the newer file by generation time.
  Varzia/Prime Resurgence is not "unvaulted" (F8). Audit on the copy with the drop tables as
  published on 2026-12-06 (`all.json`, modified 2026-10-22), in the relics.py parity test:
  - The 15 relics where relic-generation.json (unvaulted, still with locations) and the newer
    catalog (vaulted) disagree have no current drop location: all vaulted, as relics.py says. The
    test asserts Axi S20, Lith A12, Meso L5, Neo T11 and Neo Y1 vaulted.
  - The 11 needed parts only those relics drop all stay (V), the same as relics.py: Quassus Prime
    Blueprint (Lith T14; shown (V) in relics.py's Meso G8 row, the one of the 11 a held relic
    drops), Quassus Prime Blade (Lith Q3), Quassus Prime Handle (Axi T13, Neo C8), Trumna Prime
    Blueprint (Lith K12, Meso V15, Neo Y1), Trumna Prime Barrel (Axi T13, Lith T14), Trumna Prime
    Receiver (Neo T11), Trumna Prime Stock (Meso L5), Xaku Prime Blueprint (Meso X1), Xaku Prime
    Chassis (Neo C9, Neo V11), Xaku Prime Systems (Axi S20, Lith A12), Epitaph Prime Barrel
    (Neo V11). relics.py doesn't print the other 10 (no held relic drops them).
  - One deviation from relics.py: Axi C13 (held) has current drop locations (Tyana Pass,
    Ganymede, Miranda, Ophelia) although both WFCD files call it vaulted, so it is unvaulted here
    and "vaulted" in relics.py's column. Its needed part was farmable either way; no (V) mark,
    ranking or trace plan changes.
  - Dominik's plan.py parity keeps relic-generation.json's flags, which is what plan.py reads.
- G3 is not in either tool. It picks by expected runs rather than F4's order, because the first
  set in F4's order can be the slowest to finish (one part at 2% vs two at 25%, or two copies of
  a common vs one).
- Which parts are needed is F4's answer. With F4's needs, relic chances follow its expansion of
  nested masterables (plan.py's rule, spec F1). relics.py doesn't expand them: Neo N2 is 2% there,
  27% with expanded Akvasto needs. The relics.py parity therefore feeds relics.py's needs.

**Open**
- Rebase onto F1 and wire `item-graph` and F4 (`completion::sets`), then run both parities through
  the real adapters and audit the deltas. The review's final approval waits on this.
- After the rebase: take vaulted flags from F1 (the rule above) and rerun this audit through it;
  key the integrated parity by part path.

**Checks**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace` and `pnpm check`, run on the whole workspace including the app crate
(CI's apt dependencies installed in the orb).

## F13 Economy

Branch `feat/planner-f13-economy`, crate `crates/economy`, view `app_core::economy_view` and the
Orders page's Economy section. In progress: wired into the app with the reserved map and the
planner file as explicit inputs, which this branch does not have yet (see the wiring branch below).

- **Sell list** (`economy::sell_list`): port of plan.py:753-783 and the verdict at :1303. Spare =
  held − F4's `SetsReport::reserved()` (agreed with F4), by path only. Parity: plan.py's 144 rows and
  1,637p on the eyes DB copy, captured by wrapping `allocate_needs`/`write_html` read-only
  (`tests/fixtures/sell_plan_py.json`).
- **Scope guard, from F4's review:** `reserved()` covers part reservations only. A held weapon that
  a pending set uses as an ingredient (Vasto Prime for Akvasto Prime) is counted as held but is not
  in the map. The sell list only lists `prime_part` rows, so it is unaffected. If F13 ever
  recommends selling weapons, it must exclude ingredients itself, using
  `SetProgress.missing_parts[].held` for that path.
- **G4 selectable** (`economy::EconomyMode` re-exports F3's stored `planner_state::Economy`; `DUCATS_PER_PLAT = 10.0`): Both is plan.py's rule,
  Platinum sells anything priced, Ducats trades in anything with ducats. Stored by F3 as
  `Settings.economy`; F17's G4 scoring reuses the enum.
- **Buy list**: per F7, not a second list. `economy::buy_verdict` decides buy against farm
  (runs × the player's plat-per-run) and F6's Routes view calls it. Only an executable price can
  win against farming: `executable_cost` takes the least the live lots charge for the count in
  whole lots (6 for 18p never sells one for 3p), bounded by the stock each order declares. An order with no
  quantity, zero, or less than one lot offers nothing. The daily price is marked `estimate` and only
  stands in where trading is the only route. Live lots come from `economy::live_offers`
  (v2 `/orders/itemId/{id}/top`, path → id via `MarketItems` gameRef)
  through the existing `MarketTransport`, which paces on the shared 3 req/s `RequestPacer`. A 429
  becomes `MarketError::RateLimited` and stops the batch.
- **Liquidity**: open orders and in-game owners from v2 `/orders/itemId/{id}`, read on request,
  plus monthly trades from the daily dump's `trade_rate`.
- **Rivens**: owned rivens from F2/F3 (`Riven{path, compat, level, rerolls, buffs, curses}`,
  approved by the coordinator, fork-only), priced against v1 `/auctions/search?type=riven`
  (deprecated; direct sales only, 4 s apart for the contract-search limit, claimed and sent under one
  process-wide lock so concurrent searches cannot slip under it). Owner names and ids
  have no field in the parse structs. Veiled rivens keep the daily-dump price.

- **Offline cache** (`economy::MarketQuoteCache`): live lots, riven auctions and the riven catalog
  in `economy-quotes.json` next to the collection-price cache, not the F3 file, so a planner reset
  keeps it (F3's rule). Each answer carries its age; past an hour it is still shown, marked stale,
  and asked again when online. A missing, corrupt or other-schema file reads as empty. Only parsed
  fields are written; a test checks no seller name or id reaches the file.

### Trade ledger *(verify)*: settled, source is EE.log

- warframe.market v2 has no history of the player's trades: `/orders/my` lists open orders, and
  `POST /order/{id}/close` returns one Transaction with no list endpoint
  (docs.warframe.market/docs/api/orders, checked 2026-12-06). v1's `/profile/{user}/statistics` is
  deprecated, is per user name, and only covers orders closed on the site.
- An inventory diff sees counts move but not which trade moved them, or for how much plat.
- EE.log writes the trade confirmation with both sides' items and platinum quantities, followed by
  "The trade was successful!", "The trade failed" or "The trade was cancelled by …". Seen in plan.py's
  sanitized fixture `eelog_host_orbiter_dojo.log:206-224` and documented at wiki.warframe.com/w/Chat.
  `economy::TradeLog` parses it and fails closed. Each dialog line is resolved as it is read to a
  catalog path or to platinum; the first line that does not resolve ends the dialog, so no raw
  dialog text is held past the call that read it. It needs exactly one exact separator line (the
  partner's line, matched and dropped), the game's own result dialog (not any line quoting it) and
  the session header read first. The key is
  the session's UTC start plus the dialog's log offset. A read that starts mid-file yields nothing,
  and a full replay yields the same keys, so restarts dedupe.
- Coordinator rule (accepted 2026-12-06): only item names, quantities, plat and the time are
  parsed. The counterpart's name and any id are discarded as the line is read and never stored,
  logged or used in a test; fixtures use `SquadmateB`. `a_stored_trade_has_no_counterpart_field`
  pins the stored shape to `key, observed_unix, offered, platinum_delta, received`.

### F13 checks and open items

- Checks on 256b84a and after: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets
  -- -D warnings`, `cargo test --workspace` and `cd app && pnpm check` all pass. 31 tests in
  `crates/economy`.
- Review: the library (rounds 1-3) is accepted by the reviewer at 05683b7. Feature approval waits
  on the integrated F3/F4/F6 wiring, the Orders-page UI with selectable G4, the stored-row privacy
  test, offline freshness shown in the UI, and F13's hosts on F1's access-screen list.
- **Planner state v4** (F13's migration, after F16's v3 duo tables): `settings.buy_plat_per_run` (REAL,
  nullable, with `buy_plat_per_run`/`set_buy_plat_per_run`) and the ledger tables `trade`
  (UNIQUE `trade_key`, `INSERT OR IGNORE` via `record_trade`) and `trade_line` (path and quantity
  per side). No column exists for a counterpart. Tests: `a_version_3_file_migrates_to_version_4…`,
  and `economy/tests/ledger_store.rs`, which runs the dojo fixture through `TradeLog` into the
  file twice and asserts the stored columns, one row, and no `SquadmateB` in any value or in the
  file's bytes. Deleting the planner file (the reset) clears the ledger too, by F3's design.
- **App wiring on this branch**: the monitor builds an `economy::TradeLog` when it resolves
  EE.log (session start read from the log head, catalog names via `economy::NameIndex`, which
  refuses ambiguous names) and feeds it the bytes it already reads when `observe_ee_log` is on, so
  there is no extra file read. Session trades are deduped by key into the runtime. The Tauri
  command `get_economy_view` reads the collection, the daily prices, the quote cache and those
  trades. It never touches the network or the game, so it answers in every access mode.
  The G4 setting, the plat-per-run rate, the stored ledger and the rivens are passed as `None`
  here, so the view labels the mode "default, not saved" and marks the session's trades "not saved
  yet". `reserved` is wired (below).
- **Orders-page UI** (`EconomySection`, under the order list and shown while unlinked): the G4
  mode with whether it is saved, the daily-dump age and the quote-cache age (stale past an hour,
  said in words), the sell list with verdict, spare, plat, ducats and time to sell, the trade
  ledger newest first with its plat delta, and rivens with all-sales and same-roll medians. Six
  vitest cases in `EconomySection.test.tsx`. Checked rendered in both states with a throwaway Vite
  entry.
- Open: the wiring branch `feat/planner-f13-wiring` (from `planner-integration`, then F7's spine)
  passes the real `reserved()`, reads and writes the G4 setting, the rate, the ledger
  (`record_trade` for session trades) and the rivens through the planner file, and makes the G4
  selector editable.
- Network hosts: done. F1's shared list (`app/src/access.ts` `NETWORK_HOSTS`, rendered on the
  access screen and mirrored in the README table) already had `api.warframe.market`; its row now
  names F13's reads too (v2 order books and riven tables, deprecated v1 `/auctions/search`).
- **Reserved map on feat/planner (056f934)**: `get_economy_view` takes F1's graph from
  `ItemGraphState` and calls `completion::sets(graph, Holdings::from_collection(saved)).reserved()`
  over the same saved collection the view counts, so spare = held − reserved compares one
  inventory. While the graph loads or failed, `reserved` is `None` and the sell list says it waits.
  The planner file (mode, rate, ledger, rivens) stays `None` here until F7's spine is on
  feat/planner; `feat/planner-f13-wiring` carries that wiring on the integration head.