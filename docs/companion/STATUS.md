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

## F2. Account model

Branch `feat/planner-f2-account-model` (off `feat/planner`).

### Decisions

- **Storage: option B (coordinator, 2026-12-06).** No schema v7 in `tennoscope.sqlite3`. Upstream
  owns local-store's version numbers, and #36 already takes v6. A fork-only v7 would claim a number
  upstream will later use for something else. The account fields go into the planner's own file
  (F3, crate `planner-state`) until upstream accepts a migration. This is review note 5's
  fallback.
- **The decoder is the upstream candidate** and stays independent of SQLite. One parse of the
  response yields the snapshot, the mastery facts and the account:
  `InventoryJsonDecoder::decode_with_account`.
- **Commits stay separate:**
  1. the decoder and model (upstream candidate);
  2. this file;
  3. rivens (fork-only);
  4. F11's sections (fork-only);
  5. fork persistence (audit rowid and the F3 write);
  6. any later upstream migration.
- **Scope exception: total mastery XP (coordinator, 2026-12-06).** The requirement line "Mastery
  Rank and total mastery XP" is met in two parts.
  - **F2:** MR (`PlayerLevel`) and the raw inputs, stored in the F3 file. The inputs are normal and
    Steel Path node completions, junctions, Railjack and Drifter intrinsic ranks, and per-item
    `XPInfo` affinity keyed by item path.
  - **F11, after F1 merges:** the derived total. It caps each item's affinity by its max rank and
    type, adds node mastery from ExportRegions, junctions, and intrinsics × 1500, and shows unknown
    when an input is missing.
  - **Why:** the response carries no total, and an honest one needs F1's catalog and ExportRegions.
- **Per-item affinity is gear XP.** It goes only to the F3 file, never to `tennoscope.sqlite3`.
  That keeps review note 4: `rank`, `max_rank` and `equipped` stay NULL for gear rows there,
  confirmed on Dominik's copy.
- **Shared database warning.** A fork build containing #36 migrates the shared
  `tennoscope.sqlite3` to v6 on open. After that, upstream 0.14.0 refuses the database
  (`UnsupportedSchemaVersion(6)`). Fork builds need their own data dir
  (`XDG_DATA_HOME=...`) unless the player switches to the fork for good.
- **Void Traces, Aya and ducats need no new field.** They are already `MiscItems` resource rows:
  `/Lotus/Types/Items/MiscItems/VoidTearDrop` (489 on Dominik's copy), `.../SchismKey` (Aya, 26)
  and `.../PrimeBucks` (ducats, 210).

### Inventory field names *(verify)*, settled

TennoScope's own decoder and `docs/research` name only the item sections (`Suits` ...
`PendingRecipes`, `XPInfo`). The research doc names `RegularCredits` as FrameForge's blob needle.
No account section was read before F2. The names below come from two independent open
implementations of the same response. Nothing was fetched from the live endpoint.

- **SNS:** OpenWF SpaceNinjaServer, commit `49bb777` (2026-11-29). It reimplements the server the
  game client talks to, so its types are the client's contract.
  `src/types/inventoryTypes/inventoryTypes.ts`.
- **FF:** Sikewyrm/FrameForge, commit `0949f53`, `src-tauri/src/memory_scanner.rs`. It parses the
  real in-memory account blob (GPLv3).

| Feature | Key and shape | Evidence |
| --- | --- | --- |
| Mastery Rank | `PlayerLevel: number`, Legendary ranks included | SNS L467; FF L631 |
| Standing per syndicate | `Affiliations: [{Tag, Standing, Title?, ...}]`. `Title` is the rank, negative when opposed, and absent at rank 0 | SNS L489, L607-615; `syndicateStandingHelper.ts` (missing title = rank 0) |
| Standing left today | `DailyAffiliation`, `DailyAffiliationPvp`, `...Library`, `...Cetus`, `...Quills`, `...Solaris`, `...Ventkids`, `...Vox`, `...Entrati`, `...Necraloid`, `...Zariman`, `...Kahl`, `...Cavia`, `...Hex`: top-level numbers, one per limit bin | SNS L384-399; bin map `inventoryService.ts` L1999-2032, which subtracts earned standing |
| Syndicate → bin | `dailyLimitBin` per syndicate | warframe-public-export-plus 0.6.13 `ExportSyndicates.json` |
| Daily cap | 16,000 + 500 × MR, for every bin | SNS `inventoryController.ts` L95 (daily reset) and L660, model default 16000 L1809 |
| Star chart | `Missions: [{Tag, Completes, Tier?}]`. `Tag` is the `ExportRegions` key | SNS L458, L991-999 |
| Junctions | `Missions` rows tagged `<Planet>To<Planet>Junction` | SNS `missionInventoryUpdateService.ts` L1582; `ExportRegions.json` |
| Steel Path | `Missions[].Tier == 1` | SNS `completeAllMissionsController.ts` L36-38; `missionInventoryUpdateService.ts` L421, L1337 |
| Intrinsics | `PlayerSkills: {LPP_SPACE, LPS_PILOTING, LPS_GUNNERY, LPS_TACTICAL, LPS_ENGINEERING, LPS_COMMAND, LPP_DRIFTER, LPS_DRIFT_COMBAT, LPS_DRIFT_RIDING, LPS_DRIFT_OPPORTUNITY, LPS_DRIFT_ENDURANCE}`. `LPS_*` are ranks, `LPP_*` unspent points | SNS L1144-1156; `playerSkillsController.ts` L14 (cost by rank); `missionInventoryUpdateService.ts` L549-550 (points earned) |
| Helminth | `InfestedFoundry: {ConsumedSuits: [{s: path, c?}], Resources: [{ItemType, Count}], XP, ...}` | SNS L882-906; FF L828 |
| Foundry completion time | `PendingRecipes[].CompletionDate`: `{"$date":{"$numberLong":"<ms>"}}` or legacy `{sec, usec}` | SNS L1066-1073, `commonTypes.ts` L10-21; FF L819-821 |
| Item affinity | `XPInfo: [{ItemType, XP}]` (already read for mastery marks) | SNS L462; FF L805-812 |
| Credits | `RegularCredits` | SNS L432; FF L627 |
| Platinum | `PremiumCredits`, of which `PremiumCreditsFree` was given | SNS L433-434; FF L629-630 |
| Endo | `FusionPoints` | SNS L435; FF L628 |
| Regal Aya | `PrimeTokens` | SNS L437; `addCurrencyController.ts` L63 (`PrimeTokens: "addRegalAya"`) |

Not read on purpose: `InfestedFoundry.Name`, `ConsumedSuits[].c` (colours), `Affiliations[]`
favour and weekly-mission lists, and every key not in this table.

### How the account reads

- **One parse.** Each allowlisted key is a named field of `RawInventory`, kept as sent; an explicit
  null is kept apart from an absent key. Every other key is skipped by the parser and never kept.
- **Unknown, empty and zero stay apart.**
  - Absent, null or a shape this doesn't read is `None`.
  - Only a well-formed empty section is known-empty.
  - Zero is zero.
- **Fail closed.** One malformed row, or a repeated tag, makes its whole section unknown, because
  a section with a row missing cannot vouch for being complete. Helminth members are unknown on
  their own, and a repeated `ConsumedSuits` path makes only `subsumed` unknown (F3 keys it by
  path, so a repeat would otherwise fail the whole planner write). A repeated `XPInfo` path keeps
  the larger reading, as the mastery facts do.
- **Game content only.**
  - Syndicate tags must be in the registry.
  - `Missions` tags must be numbered nodes of a known family, a listed junction or a listed named
    region.
  - Intrinsics are the eleven defined skills.
  - Paths pass the item decoder's `validate_item_type`.
  - Anything else is dropped. A placeholder identity in any of these places never reaches the
    serialized account (tested).
  - The registries are generated by `scripts/gen-account-registries.py` from
    warframe-public-export-plus 0.6.13 (MIT, credited in THIRD_PARTY_NOTICES.md).
- **Limit bins.** One unreadable bin makes the whole map unknown. A bin not carried has no entry.
  `AccountProgress::standing_left_today(tag)` and `standing_earned_today(tag)` go through the
  syndicate's bin. They return unknown for:
  - an unknown MR or bin;
  - a syndicate without a cap;
  - inputs that disagree.
- **Steel Path.** `Tier` absent or 0 is false, 1 is true, anything else is unknown.
- **Dates.** A date that can't be read exactly is unknown.
- **The item rows are unchanged.** #36's counts read `PendingRecipes` as before, so an unreadable
  section still means nothing is building there.
- **Memory reads: unchanged.** The account comes from the response Full mode already fetches. No
  new request, no new scan.

### Fork-only sections

These sit outside the allowlist proposed upstream (review note 5). They live in their own commits
after the decoder, are read from the same parse, and are stored only in the F3 file.

- **Rivens (coordinator, 2026-12-06; for F13).**
  - Source: `Upgrades` rows under `/Upgrades/Mods/Randomized/`, as
    `Riven{path, compat, level, rerolls, buffs, curses}`. The fingerprint shape is from SNS
    `src/helpers/rivenHelper.ts` L7-34.
  - Veiled rivens: `challenge` only, so `compat`, `level` and `rerolls` are `None`.
  - Unveiled rivens: `compat`, `lvl`, optional `rerolls` (absent means 0), `buffs`, optional
    `curses`.
  - Stats are `(Tag, Value)` integers, in order with repeats kept. Tags must be riven stats the
    game defines (`RIVEN_STATS`, generated from ExportUpgrades 0.6.13) and `compat` a Lotus path,
    so a name- or id-shaped string fails the riven.
  - Never kept: the fingerprint string, the instance id and a veiled riven's challenge.
  - Absent, null or another shape is unknown, and one unreadable riven makes the list unknown.
    `Some([])` means none owned.

- **F11's progression sections (coordinator, 2026-12-06).** Shapes come from SNS
  `inventoryTypes.ts` (L251-262 quests, L1252-1256 evolution) and `equipmentTypes.ts` (L30
  `INCARNON_GENESIS: 512`, L105-108 shards), and `nemesisController.ts` L50-65 for the innate buff.
  Shapes follow F11's review: an unreadable value stays on its row as `None`.
  - `quests`: `QuestKeys[{ItemType, Completed?}]` → path → `Option<bool>`; a row without
    `Completed` is a started quest (false).
  - `incarnon_evolution`: `EvolutionProgress[{ItemType, Rank}]` → base weapon path →
    `Option<u32>`.
  - `nemesis_weapons`: one per `LongGuns`/`Pistols`/`Melee`/`SpaceGuns` copy whose `UpgradeType`
    is `.../KuvaLich/Upgrades/InnateDamageRandomMod`, as
    `{path, element: Option<buffs[0].Tag>, value: Option<u32>}`.
  - `incarnon_installed`: every held `LongGuns`/`Pistols`/`Melee` path → `Option<bool>` from
    `Features & 512`. Copies combine: true if any copy is, unknown if any copy cannot say.
  - `installed_shards`: `Suits[].ArchonCrystalUpgrades[{Color?, UpgradeType?}]` →
    `{suit, color: Option, upgrade: Option}`; empty `{}` slots are padding and skipped.
  - Quests and evolution are their own sections: absent, null or another shape is unknown. The
    gear facts come from holdings sections, kept as sent on this path only: absent is none owned
    (the endpoint omits an empty section, and the item rows read it so), while null, another
    shape or a row that is not an object makes every fact read from that section unknown. A
    well-formed `[]` is known-empty.
  - A row that cannot be keyed, or a repeated key, makes its fact unknown. A path that is not a
    Lotus path reads as `None`. The element must be one of the 7 `InnateDamageRandomMod`
    `upgradeEntries` tags (`PROGENITOR_ELEMENTS`, export 0.6.13) and the colour one of the 12
    `ACC_*` colours (`SHARD_COLOURS`, SNS `shardHelper.ts` L1-13, with `_MYTHIC`); anything else,
    a name- or id-shaped string included, reads as `None`, never as text.
  - Never read or kept: `ItemName` or other player-entered text, instance ids, and the raw
    `UpgradeFingerprint`.

### Fork persistence (F2 → F3)

- `SqliteStore::replace_collection` returns the `snapshot_audit` rowid
  (`last_insert_rowid()` on the same connection), and only after the commit succeeds.
- `app_core::account_record(&AccountProgress)` maps the decoded account to F3's `AccountRecord`
  field for field: `None` stays unknown, `Some` of nothing stays known-empty. It is a function
  rather than a `From`, because both types are foreign to app-core.
- F7 owns the planner handle on `AppCore` and the call after the main commit. On
  `planner-integration`, `finish_inventory_refresh` passes the decoded result and the audit rowid
  to F7's `record_planner_sync`, which writes `account_record(result.account())` under a fresh
  `SyncId` with the rowid as provenance (`feat/planner-f2-on-integration`). `feat/planner` has no
  F7 spine yet, so that wiring is not on the F2 branch.
- If the main commit fails, F3 gets nothing. If the F3 write fails, the main sync stands and the
  record waits in memory under its sync id: `retry_planner_sync` and the next sync's write retry
  it first, a no-op once stored. F7's open-failure path turns the planner off.
- `tennoscope.sqlite3` gains no table or column. Affinity and the other account fields exist only
  in `<app_data>/tennoscope-planner.sqlite3`.

### Checks

Each commit is checked on its own in a scratch worktree. The checks are `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (the whole
workspace, Tauri crate included, with CI's apt packages installed in the orb) and
`cd app && pnpm check`.

### Open

- Verify on the next live sync: the daily cap formula, and that `Title` is absent rather than 0
  at rank 0.
- Upstream: an issue and PR draft for the decoder in `docs/companion/upstream/` (not written yet).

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
- **App wiring** (branch `feat/planner-f16-wiring`, cut from integration 0c1671a; F1 stays off
  `feat/planner-f16-duo` while F1 has changes requested): `app-core::duo` reads F7's
  `plan_inputs()`, so the duo ranking uses the planner tab's wants, relics, held and prices.
  `duo_export` (my top goal's `Wants` paths, checked against F1's `name_of`), `duo_import`
  (F1's `name_of` as the catalog check, stored with `set_partner_needs`; a refused file keeps
  the earlier partner), `duo_clear`, `duo_view` (partner count and time, my held relics ranked
  by `rank_held`, each with the cards either player needs marked You / Partner / Both). Tauri:
  `get_duo_view`, `export_duo_needs`, `import_duo_needs`, `clear_duo_partner`. UI: a Duo view in
  the Planner tab: copy my needs to the clipboard, paste the partner's, forget the partner. No
  new network host. Tests: app-core `tests/duo.rs` on F1's fixture catalog (export holds only
  wants paths, import reranks and survives a restart, a handle path is refused without
  echo, clear, no graph), `DuoPanel.test.tsx` (copy, import, refused file, forget, no sync).
  Rendered both states in a browser preview with a mocked invoke.
- **Open:** `order_key` from F5's new head once the integration build has it (F16's private key
  is identical meanwhile); a duo card on the reward-screen overlay (F9) is not part of F16's
  spec and is not built.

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

**Sort order** (from F16's review): every comparison uses `order_key`, the value rounded to a 1e-9
grid. The old "|a − b| < 1e-12 is a tie" rule wasn't transitive and ordered three near-equal
weighted scores by input order. duo-planner uses the same key.

**Integration** (on `feat/planner` 056f934, F1 and F4 merged):
- `relic_planner::adapt`:
  - `relics(graph)`: F1's table, `drop_path()` as key, F1's vaulted flag, and Requiem Eterna's single
    chance at all four refinements, so it is never refined.
  - `needs(report)`: F4's NotStarted/SomeParts/AllParts sets, `missing_leaves`, copies = needed − held.
  - `held(graph, rows)`: inventory rows decoded with `decode_relic`.
  - `prices(graph, by_name)`, and `plan_from(graph, report, rows, goal, scoring, prices_by_name)`,
    the one call F7 and F9 make.
- `started` for the weighted ×1.5 follows plan.py's `have_n > 0`: a held ingredient weapon or
  sub-part starts the set. F4's `started` is sets.py's rule and ignores an ingredient weapon.
  Without this, Akvasto Prime's relics (Neo N2, Axi S7, Neo D1) scored below plan.py.
- Real-input audit, `tests/real_data.rs` (ignored; `RELIC_PLANNER_REAL_DATA` with the eyes catalog,
  relic-generation, prices, inventory rows and the official `all.json`). It runs F1 graph → F4 report
  → adapter → plan, against relics.py (chance scoring, 489 traces) and plan.py (weighted). Every
  difference is pinned in `tests/fixtures/real-data-deltas.json` with its cause, and the order
  outside the deltas must match. Result:
  - relics.py: same order, chances, (V) marks by part path and advice, 450 of 489 traces planned,
    except 3 rows. Axi S7 and Neo D1 are new (25%) and Neo N2 goes 2% → 27% ("no" instead of
    "later"): F4 expands Akvasto Prime's missing second Vasto Prime, so the Vasto Prime Barrel is
    needed. relics.py doesn't expand nested masterables; plan.py and the spec do.
  - plan.py: the crack list is identical (91 relics, chance and score). The farm list differs only by
    the vault rule: the 15 conflicting relics leave it (plan.py reads relic-generation.json), and
    Axi C13 joins it (current mission locations; no location shown, since relic-generation lists
    none for it).
- (V) audit (`vaulted_parts_match_relics_py`): relics.py marks 86 distinct parts (V) among the 119 it
  shows (the coordinator's `relics-py-v-parts.txt`, the same 86 by path). F1's `vault_status` and
  F5's per-reward mark agree on all 119: 0 mismatches.

**Open**
- F7 and F9 wire `adapt::plan_from` into the Planner tab and the overlay (their crates).
**Open**
- Rebase onto F1 and wire `item-graph` and F4 (`completion::sets`), then run both parities through
  the real adapters and audit the deltas. The review's final approval waits on this.
- After the rebase: take vaulted flags from F1 (the rule above) and rerun this audit through it;
  key the integrated parity by part path.

**Checks**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace` and `pnpm check`, run on the whole workspace including the app crate
(CI's apt dependencies installed in the orb).

## F6: source planner (route model, wiki fallback)

2026-12-06, branch `feat/planner-f6-sources` (off `feat/planner` at 54bdcc0). F1 (item graph) and
F2/F4 (account, needs) have not merged, so F6 is the route model and the wiki fallback, built
tests-first against values cut from the eyes bundle; the wiring to the real graph comes with the
rebase.

- **Crate `crates/source-planner`.** `plan(&PlanInput) -> RoutesView` is pure: needs (F4's
  `Need { path, count, for_items, last }`), facts per path (`ItemFacts { name, sources, build,
  location, wiki }`, from F1's graph), holdings (counts, credits, Regal Aya, standing; `None` =
  unknown), prices (live lowest sell, relics.run daily), in-stock vendor offers (F8's now-feed)
  and F3's sources toggle. `Source` and `Need` mirror F1's and F4's types field for field and
  become re-exports on the rebase.
- **Routes**, serialised for F7 (tag `kind`, chances 0–1, refinement lowercase). Every cost is
  per unit and each route says how many units the missing count takes, so totals are explicit:
  - relic: the refinement you hold with the best chance for that reward (a common reward cracks
    Intact even if a Radiant is held), with the stock at that refinement (`None` = unknown); a
    vaulted relic only while you may hold one;
  - farm (mission, bounty with its stage, activity, enemy): runs = ⌈missing ÷ stack⌉ ÷ chance;
  - buy: the live total for the whole count (F13's `executable_cost`, lots kept whole) and the
    relics.run daily price per unit and in total, marked `~` as an estimate; offered whenever any
    price exists (WFCD marks Stropha's Stock untradeable though relics.run prices it);
  - vendor: live stock (Baro with ducats and credits, Varzia) and permanent offers
    (`Source::Vendor`, F14); a Varzia relic is joined to the reward you need, with its odds and
    the relics it takes;
  - standing, in-game Market (blueprint credits or platinum), Dojo research, events (with
    Nightwave cred), the catalog's resource "Location:" line, craft (a known recipe alone), and
    the credited wiki text.
  Order: runs first, then in-game currencies and standing, then plat, then wiki text. (V) is the
  reference's `vault_status`: relics drop it and all are vaulted, whatever you hold. Summary:
  "2× ~33 runs of Axi A3 Flawless or ~24p · build 30,000cr". The build carries its blueprint,
  credits, time and resources per missing copy. A path the graph lacks still gets its price or
  stock before it counts as `no_source`; relics-only keeps relic and Varzia-relic routes
  (`hidden_by_sources`).
- **Wiki fallback** (`source_planner::wiki`), ported from `wiki_acq.py`: `clean` (Acquisition
  wrappers, data templates, one-level Transclude, PAGENAME), `hint`, `stale` (14 days minus a
  per-name jitter, empty answers after a day, polluted text right away), `fetch` (sections, search
  fallback, intro fallback), `refresh` (budget, missing first, stops at a 429 or three failures in
  a row), an atomic JSON cache `wiki-acquisition.json` in the cache dir, and `freshness()` for
  F7's strip. `WikiHttp` talks only to `wiki.warframe.com` (400 ms gap, 8 s timeout, 4 MiB cap).
  Only `missingtitle`/`invalidtitle` count as "no page"; any other API error or an answer
  without wikitext is transient and keeps the last good entry. After one failed transclusion no
  further request is sent for that page. HTTP redirects are refused (one host).
  Differences from Python: a 429 ends the run at once (no 30 s back-off), and a section that
  comes from a template falls back to the intro instead of scraping rendered HTML. Test wikitext
  is synthetic; no wiki content is committed.
- **Wiki-typed sources.** F1 leaves Dojo research and quest rewards to F6 (coordinator
  decision): `wiki::typed_sources` reads them from the cached acquisition text (the Dojo's labs by
  name, research only when the Dojo or a lab is named; quests from "completing ... quest").
  F1's own source of the same kind wins; the wiki text stays next to the typed route as its
  credited source; the text is shown next to every route read out of it.
- **New host named:** `wiki.warframe.com` in the README. The access screen's single "Network
  hosts" list is F1's; F6 adds the host to it on the rebase (no second list).
- **Agreed APIs:** F7 (RoutesView shape, `for_items` as a list), F4 (`completion::Need`,
  `resource_shortfall`; route from `report.needs()`, never from `SetProgress.missing_parts`,
  which lists top-level components for sets.py parity), F8 (`now_feed::offers` → `StockOffer`; F8 owns worldstate freshness),
  F10 (farm runs and place grouping), F12 (mods and arcanes go through `plan`), F13
  (`economy::live_lowest_sells` feeds `Prices.live`; `buy_verdict` to be used on the rebase).
  Asked F1 for a drop stack `quantity` on every drop variant and for typing vendor-less syndicate
  offerings ("New Loka, Bountiful", 12 syndicates, ~1,240 drops) as `Syndicate`.
- **Checks:** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -D warnings`,
  `cargo test --workspace` and `pnpm check` pass on the whole workspace (CI's apt dependencies
  installed in the orb).
- **Vendors (F14):** F14 fills `Source::Vendor` (Teshin, Arbitration Honors, Ergo Glast; all
  permanent stock, so no `StockOffer`s) from `planner_resets::buy::vendor_offers`; currency names
  come from `planner_resets::buy::currency_display` on the rebase.
- **Rebase notes:** F8's `now_feed::offers` gives `Offer { item, vendor: Vendor, currency:
  Currency { Ducats | Aya | RegalAya }, cost: u64, credits: Option<u64>, until }`: `StockOffer`'s
  currency becomes that enum (Regal Aya has no path; its held count is F2's
  `currencies.regal_aya`), and `live_sources` adds invasions and the Circuit. F13's
  `economy::live_offers` + `executable_cost` fill `Prices.live_total`, and `buy_verdict` (daily
  price only decides when no farm route exists) marks where buying wins.
- **Review round 1** (GPT-6.2 Astra, on 9b7583a): findings 1–6 fixed with a regression test each
  (stack rounding and bounty stage; refinement by reward odds and stock at that refinement, (V)
  as vault_status; totals with every currency; Varzia relic joins and permanent vendors; sources
  evaluated before `no_source`, craft routes, blank wiki entries; wiki credit, transclusion
  short-circuit, transient errors, no redirects). Finding 7 (app wiring, access-screen host,
  account-level coverage check on the eyes data) is the rebase gate.
- **Review round 2** (on ff267b5): offers in the same currency now rank by their total for the
  missing count (extra credits break ties), independent of input order, and are never converted
  between currencies; the in-game Market is two routes (blueprint for credits, finished item for
  platinum), crafting stays a route wherever a recipe exists, and the summary adds the build cost
  only to a route that needs the build. A malformed OpenSearch hit is transient.
- **Review round 3** (on 277d555): relic and direct vendor offers in one currency share one
  ranking by total (the certain direct offer wins a tie). A Market blueprint route buys only the
  blueprints still missing (`units`), and none when they are all held.
- **Review round 4** (on f8aa2cf): `Craft { blueprint_held, ready }` ranks first only when
  `ready`: the blueprint, the ingredients and the credits for every missing copy are all known to
  be held. A shortfall or an unknown balance keeps it an ordinary alternative. Unknown blueprint stock buys one per missing copy.
- **Integration (2026-12-07):** rebased onto `feat/planner` 6e73362 (F3). F1's `item-graph`
  is a snapshot of planner-integration 81d9103 (8dfbc14) plus the `Recipe.consume_on_use` F1
  is adding (c9e9a2f); F1's merge replaces both. `Source` is F1's own type: a relic that can't
  be refined cracks at its one chance and is held under its bare path; a syndicate rank may be
  absent; a `Vendor` is a standing route only when `Always` on sale with a currency and a cost
  (rotating and live stock only through the worldstate list); `Refine` is no route.
  `facts_from_graph(&ItemGraph, paths, Option<&WikiCache>)` builds the facts.
- **Integration review round 1** (on c1aed33): `ItemFacts.recipes` keeps every recipe; each is
  its own `Craft { blueprint_held, ready, build }` route, ready ones first, then held
  blueprints, then the graph's order, and `ItemRoutes.build` is the first one's. A build counts
  batches (⌈missing ÷ quantity⌉, `Build.builds`) and needs one blueprint per build, or one in
  all where DE says the build keeps it (`consumeOnUse` false); unknown plans as consumed. Wiki
  text attaches only where the display name is the path's alone (the two Grimoires get none).
  Wire changes for F7: `Craft.build`, `Build.builds`, a nullable `Standing.rank`.
- **Integration review round 2** (on 2d72bc9): the wiki check now asks F1's whole name index
  (`canonical_paths_named`, components included; mirrored in the snapshot at d757147 until F1
  exposes it), so the two "Boot Trophy Blueprint"s and "Pride Blade"s get no text even asked
  for alone. With blueprint stock unknown, a Market blueprint route buys what the preferred
  recipe's builds take (one for a kept blueprint), not one per missing copy.
- **Open:** `Need` is still a mirror of F4's; `Location` waits on F1's `Item.location`;
  wire `plan` and the wiki refresh into the app (refresh off the UI thread, never mid-mission);
  parity check against `index.html`'s "Almost done" routes on the eyes DB copy; the syndicate
  tag table *(verify)* against a real `Affiliations` array (tags from SpaceNinjaServer); standing
  costs, which WFCD doesn't carry.

## F7: Planner tab

2026-12-06, branch `feat/planner-f7-tab`. Built ahead of F3–F6 against a typed view model agreed
with each thread; every section says `available: false` until its engine merges.

- **Done.** A Planner page (`app/src/PlannerPage.tsx`, types and helpers in `app/src/planner.ts`)
  between Collection and Mastery; the nav is now two rows of four. It reads one combined
  `get_planner_view` command, assembled by `AppCore::planner_view()`
  (`crates/app-core/src/planner_view.rs`), and reads it again when a new sync lands. It reads only
  the saved snapshot and caches, so it works in every access mode.
  - Goal line ("Planning for Game completion, then …") with an editor: add completion, a target
    item picked by name and sent by path, or the next new item of a type; move up; remove (never
    the last goal, as F3 enforces).
  - Answer band: crack next, closest set, refine, farm next. Each view opens with its answer in
    one sentence and shows 8 rows before "Show all", so the first screen of every view is read in
    one look at the shipped 1180×760 window.
  - Sets and Relics use Navid's `sets.py`/`relics.py` columns (Parts/Set/Type/Vaulted/Status/
    Missing parts/Missing ingredients; Relic/Owned/Vaulted/Chance/Refine?/Needed parts). Refining
    shows F5's verdicts, copies, traces and the chance gained. Routes shows F6's summary line and
    every route; wiki text always carries its CC BY-NC-SA credit and opens in the system browser.
  - Data sources strip: inventory, catalog and prices reuse the Diagnostics health rows; Public
    Export and drop tables (F1), market and wiki (F6) and worldstate (F8) are idle rows until their
    owners wire them.
- **Contract.** `app/src/planner.fixture.json` is cut from `plan.py` run on the eyes DB copy
  (Akbolto Prime 5/6, Axi C5 64%, Axi A22, 489 traces), plus one hand-made route of each kind the
  Python tool can't produce. The tab's tests render it, and
  `crates/app-core/tests/planner_view.rs` checks the backend's JSON keeps its shape.
- **Agreed with:** F3 (goal/settings serde shapes, the list is never empty), F4 (sets.py shape:
  integer parts, top-level missing parts with `masterable`, `vaulted`, misc hidden by default),
  F5 (`copies`, `radshare`, `run_refinement`, `last_part`/`vaulted_only`, one advice row per held
  stack with its score before and after), F6 after f8aa2cf (`for_items`, per-unit costs with
  `units`/`runs`, nullable build cost with its blueprint, event/location/craft routes (craft says
  `blueprint_held` and `ready`; only a ready build reads "Ready to build"), market split
  into blueprint-for-credits and finished-for-platinum, the build cost shown on the craft route
  only, `hidden_by_sources`), F10/F12/F17 (they add `foundry`, `mods`, `wishlist`
  sections to the same view), F13 (economy views stay out of this tab).
- **Goals.** `goals_available` is false until F3's file is part of the build: the goal editor,
  scoring and sources controls are disabled with a note instead of failing on click.
- **Open.** Wire F3–F6 once they merge, and set `goals_available` from F3. Freshness: take F1's Public Export and drop-tables rows from
  its `item_graph_freshness` command (`{state, message, sources}`; it reads "loading" until the
  graph is built) (coordinator decision B: F1 owns the start-up refresh and names content.warframe.com and
- **Spine (branch `feat/planner-f7-spine`, on planner-integration).** AppCore opens F3's file at
  startup (a failure shows on the Planner file row), records every successful sync into it, and
  serves goal and setting commands. `AppCore::plan_inputs` is the one pipeline F7, F8, F9, F13 and
  F17 read: the stored sync with F3 corrections applied as replacements, F2's wallet, F1's graph,
  F4's sets and F5's plan for the top goal; it names what is missing (no file, no sync, no graph,
  unreadable file). Sets, Relics and Refining are filled from it; Ready to build also excludes
  whole-build resource shortages and parts still in the Foundry ("Short or waiting"). The
  inventory row dates the stored sync the plan used, and the tab re-reads the plan on
  `planner-inputs-changed` (the graph finishing its load). On the eyes DB the chance values match
  plan.py (Neo A16 78%, Axi C5 64%); plan.py ranks by its weighted score, the documented exception.
- **Open.** Routes (F6's inputs); F1's own freshness rows; switch to F5's `adapt::plan_from` once
  it reaches integration; F2's account record at the sync call. Freshness: take F1's rows from its `item_graph_freshness`
  command (coordinator decision B: F1 owns the start-up refresh and names content.warframe.com and
  drops.warframestat.us), F8's worldstate row and F6's wiki row. Build an item lookup on F1's
  `item_graph_lookup(path)` (recipe tree and every source per item; F1 adds no tab of its own).
  Mount F10's `FoundryPanel` as a Foundry view and add F12's and F17's sections when they merge.
  Navid's scripts retire after a week of use (the spec's done criterion).
- **Checks:** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `cd app && pnpm check`; results in the commit's review message.
## F8: "Now" feed from the worldstate

2026-12-06, branch `feat/planner-f8-now-feed`. Crate `crates/now-feed`, Tauri module
`app/src-tauri/src/now_feed.rs`, frontend contract `app/src/nowFeed.ts`.

**Done**
- `WorldState`: a lenient typed parse of `api.warframestat.us/pc`. Every section is optional and
  bad elements drop alone. Sections: fissures (Void Storms and Steel Path included), invasions,
  Baro, Varzia, Darvo, the Circuit, Teshin (rotation and evergreens), Archon Hunt, sortie,
  arbitration, Nightwave, bounties, Archimedea and Descendia. Times are unix seconds.
  Fixture: a real 2026-12-06 capture, cut to these sections and two syndicates.
- `WorldStateCache`: `worldstate.json` in the app data dir (a data-source cache, not planner
  state; F3 agreed). It stores the typed `WorldState`, never the HTTP body: warframestat's
  `darkSectors` carry player names (`deployerName`, `battlePaySetBy`, `taxChangedBy`), so only
  the allowlisted model reaches disk (test with a `SquadmateB` sentinel). At most one fetch every 300 s, written atomically, served offline. A non-
  worldstate response keeps the cache. `Freshness` gives `live`/`lagging`/`offline`/`unavailable`
  and tells warframestat's own lag apart from our network failing (Python's three causes).
- `build_feed`: entries that serve the goal only, each with an absolute `expires_at`, so views
  count down locally (`Feed::orbiter_line`, `nowFeed.ts` `timeLeft`/`liveEntries`). Improvements
  over `worldstate.py`, each covered by a test that fails on Python's behaviour:
  - Fissures ranked by relic value for the goal ÷ minutes per run, not by crack-list position
    then speed. Omnia wins ties, then normal over Steel Path, then ground over a storm. Void
    Storms and Steel Path are included. Requiem fissures take only Requiem relics, and Omnia
    takes Lith to Axi but not Requiem (DE, Dante Unbound dev workshop:
    https://forums.warframe.com/topic/1387467-dante-unbound-dev-workshop-general-quality-of-life/).
    Fissures not yet open are skipped.
  - Varzia relics ranked by value for the goal, not by the count of needed parts.
  - Weekly entries (sortie, Archon Hunt, arbitration, Teshin) shown only when they give
    something the goal needs. Python always listed Teshin's offer and the Archon Hunt.
    Nightwave matches only Nora's permanent offerings (`NIGHTWAVE_EVERGREENS`: Nitain, Kuva,
    Orokin Catalyst and Reactor, Vauban's parts; paths checked in the WFCD catalog) while a
    season runs, expiring with the season. The rotating offerings are not in the worldstate.
  - Invasions are matched by path whatever their reward type (Python's gear-type gate hid a
    needed Fieldron), and say "N% done, end unknown": the feed gives no end time.
  - Names from name-only feeds (bounties, the Circuit, Teshin) are used only when they resolve to
    exactly one catalog path; Intensify (normal, Beginner, Expert) is left out.
  - Bounties (new): per syndicate, the live job with the best chance at a needed part.
  - Circuit Incarnon choices (new): unspaced names (`DualToxocyst`) resolved to the Genesis path.
    The Circuit holds until the weekly reset after the data was read, not the Duviri mood cycle.
  - Stale data hides invasions only; everything with an expiry is checked against the local clock.
- `offers(world, now)` for F6 (vendors present now, Varzia relics by base path) and
  `live_sources` / `nightwave_source` filling F1's Baro, Varzia, invasion, Circuit and Nightwave
  source variants (coordinator decision A).
- Tauri: a `worldstate` thread starts once an access mode is confirmed (every mode: it never
  observes the game), publishes the cache at once, then refreshes every 300 s and emits
  `now-feed-updated`; command `get_now_feed`. No desktop notifications (amendment 2).
- Host: `api.warframestat.us` has its own Now feed row in F1's `NETWORK_HOSTS` (access screen)
  and the README hosts table. The thread starts only after an access mode is confirmed, so the
  host is disclosed before the first fetch.

**Wiring (branch `feat/planner-f8-wiring`, on F7's `plan_inputs` eff76a9)**
- `app_core::now_inputs` turns F7's `PlanInputs` into the feed's inputs. Needs come from F5's
  wants plus whole items with no parts. Relic values come from the relic plan's ranked relics at
  the held refinement. Holdings are Aya, ducats and relic counts from the sync rows (a missing
  row is zero, per F3) and Regal Aya from the account fields. `GraphCatalog` is F1's graph.
- Before DE's recipes are fetched, F1's graph has no name for a component blueprint. Such a
  blueprint is named after its component through `part_ids`, so no raw path reaches the text.
- `get_now_feed` runs the plan on a blocking task. Without a plan it returns an empty feed with
  `unavailable` (`no_planner_file`, `no_sync`, `no_graph`).
- The Planner tab's Now panel lists the live entries with local countdowns (30 s tick). Ended
  entries drop out offline too, and a note gives the cache's age. The panel re-reads on
  `now-feed-updated`, a new sync, or a source change such as item data loading. Each empty state
  says why.
- Checks: `app-core/tests/now_inputs.rs` on F1's cut graph, and an ignored end-to-end test
  (`NOW_FEED_EYES`) on the eyes DB, full catalogs and the 2026-12-06 worldstate. It gives 8
  entries: 3 Steel Path fissures, Varzia relics and items, 2 bounties and the sortie. Each serves
  a need, and the same worldstate with nothing needed gives none. Two hours later, offline, the
  fissures and bounties are gone and the rest stay in order.

**Open**
- Nora's rotating offerings are not in the worldstate; only the permanent ones are matched.
- Map `LiveSource` onto F1's `Source` variants after the rebase.
- `live_sources` is not yet fed into F1's graph (`add_offer` needs a mutable graph behind
  F7's `Arc`). The Planner's "Worldstate" freshness row is still F7's placeholder, not this
  cache's `Freshness`.

## F9. Overlay contexts (surface-independent part)

Branch `feat/planner-f9-overlay-contexts`. On Hyprland the drawing surface stays Dominik's Python
layer-shell overlay: an override-redirect `Utility` X11 window is not drawn over a fullscreen
XWayland window (live result on Hyprland 0.49.0; review-notes amendment 6).

- **New crate `crates/overlay-contexts`** (pure, no Tauri):
  - `eelog`: port of `eelog.py`'s `LogContext`. Contexts: menu, loading, orbiter, dojo, relay,
    mission, relic picker, reward screen, end of mission, and **Foundry** (new: open from
    `DiegeticFoundry.lua: InitializeGrid()`, survives its own popups, ends when another screen
    takes focus or the level changes; the close is inferred, so it is marked unverified). Host and
    client: `Host loading` Lua blocks and `Client loaded` JSON blocks, host migration, client exit
    without `SS_ENDING`.
  - Privacy is stricter than the Python: the player's own name, squadmates' names, the host name,
    the IP and every 24-hex account/clan id are never captured (the regexes have no group for
    them). Mission blocks are parsed field by field as their lines arrive, never stored raw; any
    value holding a 24-hex id (or over 256 characters) is dropped, fallbacks included (the dojo's
    clan-id location becomes "dojo"). Level paths are cut before their first id-named segment
    and classified by the kept prefix, so a dojo level named by its hash is still the dojo.
    Nested block tables keep only "is this the root's missionReward", never their keys. No raw log line is kept. Pick detection (own reward, vote
    ids: F15) is not ported.
  - `follower`: port of `EELogFollower` (silent bootstrap, head+bridge+tail for big logs,
    rotation by file identity or a shrink below the largest size seen, in every phase, partial
    lines). Every poll reads at most 4 MiB and parses for about 5 ms (64 KiB slices, at least
    one per poll), bootstrap and backlog included: the bootstrap is staged over polls (head, one backward scan of the
    middle for all marker kinds, the markers' lines in small slices, then the tail). Measured on a
    64 MiB log: 17 polls, 64 MiB + 282 bytes read in total. On 56 concatenated client fixtures
    (6.8 MB, markers all through; release, thread CPU at 4 ms clock ticks): 16–18 polls, at most
    8–12 ms CPU per poll, about 90 ms in total, 0 ms per idle poll.
  - `cards`: port of `Director` (picker with Omnia = any era and Requiem only, equipped relic's
    rewards, loading, in-mission panel with the reactant line, Orbiter, Foundry, used-relic
    counter until the plan reflects the sync), plus **O2** (`best_reward`: needed > last part of a
    set > platinum > ducats, joined on catalog paths and their `…Component`/`…Blueprint` sibling,
    never on display names; a name the catalog knows as two parts stays unknown; one
    publication per screen, kept through the bootstrap, dropped at the close, on reset or
    20 s after publishing without its screen) and **O3**
    (next relic for the fissure's era after a reward screen, 12 s, until a picker or a load takes over). With no plan loaded the cards say the needs are
    unknown instead of "nothing you need". The Foundry card ends when the Foundry closes. The
    Orbiter NOW line counts F8 entries down locally in F8's `orbiter_line` format (F8's `Entry`
    JSON loads as is); the planner's `today` lines show only when the plan has no `now` field
    at all, so expired or explicitly empty F8 entries show nothing.
  - `feed`: `overlay-feed.json` v1 (context, anonymous squad count and role, mission facts, the
    card as text and Pango markup). Written atomically, on change plus a 5 s heartbeat.
- **App wiring** (`app/src-tauri/src/overlay_feed.rs`): one worker thread per monitor generation,
  only when the access mode observes EE.log (Overlay and Full). 1 poll/s; never on the UI thread.
  The feed exists only while live: with the game not running, EE.log missing, or the state still
  rebuilding, the file is removed; a new process or log path starts the session's state over.
  The monitor hands the worker the confirmed process's pid with that process's own resolved log
  path each poll, never the last path another process left.
  It reads the plan from `overlay-plan.json` in the app data directory (summary.json shape, so the
  Python planner's output works as is) and gets the reward card names from the existing reward
  publication for O2, resolved to catalog paths on the worker's thread with the monitor's
  `CatalogIndex`. TennoScope's own reward and kiosk overlays are unchanged.
- **Parity tests** on the four Python fixtures: `eelog_parity` (30), `follower` (7, including a
  per-poll byte budget), `cards_parity` (29, including `test_triggers`' one-poll-per-second
  picker windows, O2 aliases and ambiguous names), `feed` (4, including an id-carrying dojo block
  left incomplete and a scan of every feed a whole run produces for names, ids, IPs and log
  lines). App: 3 worker tests (liveness, the plan's states, reward names to paths).
  Deliberate differences from the Python, asserted as such: the Foundry context in the context
  sequence, and no own-reward or name data.
- **Open:** adapters from F5 (`RankedRelic`/`Wants`), F8 (`now_feed::Feed`) and F10
  (`foundry::card`) to `Plan` once they are merged (APIs agreed in their threads). The Python
  overlay still has to read `overlay-feed.json` (a change in Dominik's repo, not made here). Live
  check of the Foundry close on a real log. The host forms are still synthetic.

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
- **Wiring (2026-12-07, branch `feat/planner-f10-wiring` on `planner-integration` 0c1671a).**
  F10 reads only through `AppCore::plan_inputs()`: F4's sets in the inputs (masterable goals only,
  as plan.py; `awaiting`, `to_build`, `build_resources`, `credits_needed`), the stored sync's account
  fields (F3) for Foundry builds and credits, and F6's `source_planner::plan` over F1's drops for
  farm lines and the mission plan (`app_core::planner_foundry`). `PlannerView` gains `foundry`,
  `available: false` until plan inputs exist. The Planner tab mounts `FoundryPanel` as its fifth
  view, its button counting builds ready to claim on a 60 s clock.
- **Eyes DB parity** (`FOUNDRY_EYES_DIR=… cargo test -p app-core --test planner_foundry_real --
  --ignored`): the sets with every part held are exactly plan.py's 18 `ready`; ready = Garuda,
  Sarofang Prime (= `ready_now`); blocked = plan.py's 16 `ready_blocked`. Card: BUILD NOW Garuda
  Chassis, Garuda Neuroptics +2 / NEED RES. … +13 / FARM 3× Orb Vallis. The copy has no account
  fields, so builds and wallet are unknown there.
- **Open.** F9's director still reads `overlay-plan.json`; it can call `foundry::card` and
  `foundry::orbiter_line` on `AppCore::foundry_view()`. Common resources with only a catalog
  location line (Orokin Cell) get no farm line or mission plan.

## F11: mastery and progression

2026-12-06, branch `feat/planner-f11-mastery`. New fork-only crate `crates/progression`.
`progression::progression(&Catalog, &[HeldRow], &Account) -> Progression` builds the whole picture
for one sync. Its inputs are what the planner's F3 file holds: held rows (path, quantity,
mastered) and F2's account sections. Every account section is an `Option`; a missing one shows
as "unknown" and is never read as zero.

**What it shows**

- **MR progress:** the rank, the exact total mastery XP, XP to the next rank (2,500 × rank² up to
  30, then +147,500 per Legendary rank), and the inputs still missing. The total is the sum of:
  - affinity per item, ranked as isqrt(affinity ÷ (5 × XP per rank)) and capped at the max rank;
  - nodes and junctions, normal and Steel Path;
  - intrinsic ranks × 1,500.

  Gear XP comes from the same list the tab shows, so each item counts once: duplicate catalog
  paths (two Grimoires) share their largest reading. It is exact only when affinity, nodes,
  junctions, intrinsics and every Steel Path state are known, no positive affinity row is
  unpriceable (`unpriced`), and no item is flagged mastered past rank 30 without a reading
  (`item_rank`). Otherwise `earned` and `to_next` are unknown and `earned_at_least` counts what
  the known inputs prove.
- **Affinity over the mastered flag.** A reading, zero included, decides the rank. The decoder
  sets the flag against its own cap (warframe-acquisition `catalog_max_rank`, by name), which
  can be lower than the catalog's: Dual Coda Torxica gets 30 there, 40 in WFCD. A flag without
  a reading proves only that cap, mirrored in `decoder_flag_cap`: Kuva Kohm's flag proves 40 and
  mastery, while Torxica's makes its state `unknown`, with rank 30's XP kept as `xp_proven`.
- **XP left per category:** Warframes, Primary, Secondary, Melee, Companions, Archwing, Zaw,
  Kitgun, Amp, K-Drive, MOA, Hound, Star chart, Steel Path, Railjack intrinsics and Drifter
  intrinsics. Each has done, unknown and total counts, XP total, `xp_left` (only when exact) and
  `xp_left_at_most`. Without affinity, XP left is never exact: a copy sold part-way could already
  have paid some of it.
- **Gear list for the mastery tab:** "level these" (held, not mastered) first, then missing,
  unmastered, unknown and mastered. A modular part is never "level these", because no row proves
  it is held; with a reading it is `unmastered` and shows its partial rank.
- **Catalog exceptions, keyed by path.** WFCD marks Venari and Venari Prime unmasterable and has
  no Plexus (`/Lotus/Types/Game/CrewShip/RailJack/DefaultHarness`); each pays 6,000. Sirocco is
  in WFCD's Primary but is counted with the Amps. Source: the wiki's "Mastery Rank" total table
  (Kavats include Venari, Companions include Plexus, Amps 9 = 8 prisms + Sirocco), and OpenWF
  `maxPlexusController.ts` (900,000 affinity = frame rate, rank 30). The decoder can only flag an item
  mastered when the catalog calls it masterable (`warframe-acquisition` inventory.rs), so for
  these exceptions a missing flag proves nothing: without affinity they are `unknown`.
- **Star chart and Steel Path nodes not done,** each with its mastery XP.
- **Intrinsics:** rank per school and unspent points.
- **Helminth:** what is subsumed, what to feed next (held, mastered, not subsumed) and which frames
  not to sell yet (held, not subsumed).
- **Incarnon:** Genesis adapters held, installed and evolved, plus built-in Incarnon weapons.
- **Lich/Sister weapons:** owned and mastered, with the element and bonus % of the best held copy.
  The progenitor element per Warframe is listed too.
- **Archon shards:** held and installed, per colour and Tauforged.
- **Quests:** not done.

**Settled *(verify)* items**

- **Modular items, counted by the part that gives mastery.** A modular item's XPInfo row sits on
  its first part whose type is in `xpEarningParts`: `LWPT_BLADE` (Zaw strike), `LWPT_GUN_BARREL`
  (Kitgun chamber), `LWPT_AMP_OCULUS` (Amp prism), `LWPT_MOA_HEAD`, `LWPT_ZANUKA_HEAD` (Hound
  model) and `LWPT_HB_DECK` (K-Drive deck). Evidence: OpenWF SpaceNinjaServer `49bb777`,
  `src/services/inventoryService.ts:2549-2560` (`applyClientEquipmentUpdates`) and
  `src/helpers/modularWeaponHelper.ts`.
  - Parts under `/Lotus/Weapons/` earn at weapon rate (100 per rank, 3,000); the others at frame
    rate (200, 6,000) (`itemDataService.ts:5153-5158`). Conclave `PvPVariant` copies earn nothing.
  - warframe-public-export-plus 0.6.13 lists 37 such parts: 11 Zaw strikes, 6 Kitgun chambers,
    8 Amp prisms, 5 K-Drive decks, 4 MOA heads and 3 Hound heads.
  - WFCD marks Amp prisms `masterable: false`, and plan.py drops MOA and Hound heads, so neither
    WFCD's flags nor plan.py's skip list are used for modular items.
  - The inventory row of a built modular item is the generic weapon (`LotusModularWeapon`), so
    it says nothing about the strike. Without affinity a part is "unknown"; with affinity it is
    mastered, leveling or not levelled.
- **Incarnon data.** An installed Genesis is bit 512 (`INCARNON_GENESIS`) of the weapon row's
  `Features` (OpenWF `src/types/equipmentTypes.ts:23-31`). Evolution is
  `EvolutionProgress[{ItemType, Progress, Rank}]` (`missionInventoryUpdateService.ts:403-417`,
  `inventoryModel.ts:2078-2080`). Matching is by path only, from the bundled table: a Genesis
  fits its base weapon and the weapons whose `parentName` is that base, and `EvolutionProgress`
  is keyed by the base (`evolveWeaponController.ts` stores `EvoType`;
  `equipmentFeaturesController.ts:31-38` looks up the item, then its `parentName`). The
  generator resolves each adapter's base once, by exact English name, and fails if a name
  doesn't resolve to exactly one weapon. All 45 bases equal OpenWF's `evolutionWeapons` list
  (`src/constants/evolutionWeapons.ts`). So Braton covers Braton Prime, Braton Vandal and
  MK1-Braton, while Dual Cestra and Dex Furis are not variants of Cestra and Furis.
- **Node mastery XP.** DE's ExportRegions (fetched 2026-12-06, 269 nodes) has no `masteryExp`.
  warframe-public-export-plus 0.6.13 (MIT) has it per node. Nodes paying XP sum to 14,569; with
  13 junctions at 1,000 the total is 27,569, which matches the wiki's "Mastery Rank" total table
  (a cross-check only). Steel Path pays the same again. The generated table is
  `crates/progression/data/mastery-sources.json` (`scripts/gen_mastery_sources.py`, credited in
  THIRD_PARTY_NOTICES). It shares the pin 0.6.13 with F14's runtime fetch, and a test fails if
  the recorded version moves.
- **Intrinsics:** keys `LPS_TACTICAL`, `LPS_PILOTING`, `LPS_GUNNERY`, `LPS_ENGINEERING`,
  `LPS_COMMAND`, `LPS_DRIFT_COMBAT`, `LPS_DRIFT_RIDING`, `LPS_DRIFT_OPPORTUNITY` and
  `LPS_DRIFT_ENDURANCE`, each max 10; unspent points are `LPP_SPACE` and `LPP_DRIFTER` (OpenWF
  `inventoryModel.ts:644-656`, PEP ExportIntrinsics). Each rank pays 1,500 (wiki cross-check).
- **Lich/Sister bonus:** 25% + Value ÷ 0x3FFFFFFF × 35% (OpenWF `nemesisController.ts:58`). The
  progenitor element per Warframe comes from PEP ExportWarframes `nemesisUpgradeTag`.
- **Archon shard colours:** `ACC_RED/YELLOW/BLUE/GREEN/ORANGE/PURPLE[_MYTHIC]` map to
  `ArchonCrystal{Amar,Nira,Boreal,Green,Orange,Violet}[Mythic]` (OpenWF `src/helpers/shardHelper.ts`).
- **MR thresholds:** OpenWF `inventoryController.ts:1337-1342`.

**Account inputs are nullable per field.** Quest completion, Incarnon evolution rank, nemesis
element and roll, and shard colour are each `Option` inside their records, so partial records
survive. A partial nemesis record still names the element. A shard without a colour is counted
in `archon_shards_unknown_colour`, so per-colour counts are lower bounds. `Evolution` is `unknown`, `none` (section known, no row), or `evolved` with a
rank that may be unknown. `incarnon_installed` maps each held weapon to `Some(bool)`, or `None`
when its `Features` were unreadable, so an unreadable row is never read as "not installed". A
nemesis weapon's element and bonus always come from the same copy: the highest known roll, then
the more complete record.

**Where it differs from plan.py on purpose**

- Modular parts are counted, as their own categories (the spec asks for it), and Venari and the
  Plexus are added. The parity test is scoped to plan.py's subset: core gear plus Sirocco,
  without Venari and the Plexus.
- Founders gear (Excalibur/Lato/Skana Prime) is listed when there's evidence the player has it
  (mastered, held, or a positive affinity reading) and is otherwise left out; plan.py always
  leaves it out.
- An item whose main blueprint is building is not in "level these": you can't level it yet.
  plan.py counts it as owned. F4's `Building` state covers it.

**Checks (review round 4):** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, `cargo test --workspace` (1,049 passed, 0 failed, 8 ignored) and `pnpm check`
pass on the whole workspace, Tauri crate included. The ignored parity test on the eyes bundle
(`PROGRESSION_EYES_DIR=… cargo test -p progression -- --ignored`) passes: plan.py's 422 of 777
mastered, 1,334,000 XP left and its six-item `level` list, on plan.py's subset. The reviewer's
case on the eyes catalog (Venari at max, both Grimoire paths at rank 30, Dual Coda Torxica at
rank 30 with the mastered flag set) now gives exactly 12,000.

**Open**

- Wiring (branch `feat/planner-f11-wiring` on integration 0c1671a): `progression::from_sync`
  reads F3's `SyncView`. `AppCore::mastery_inputs` takes the latest sync F7's
  `record_planner_sync` stored and F1's graph under the app lock; `app_core::mastery_report`
  builds the catalog from the graph's items and computes after the lock. The Tauri command
  `get_mastery_report` returns `needs_full`, `no_planner_file`, `no_sync`, `no_graph` or
  `ready{observed_at, report}`.
  - Access: F11's lowest mode is Full (requirements.md:30 and :46). Below Full it returns
    `needs_full` without reading anything, and it checks the mode again after building, so a
    downgrade mid-read hides the report too. The UI drops a load still in flight when the mode
    changes.
  - Freshness: F11 never syncs or polls. The tab says "From the inventory read <age>. This tab
    doesn't sync" and reloads on a new sync or a mode change. While F1's graph loads it offers
    "Try again".
  - Mastery tab: the rank band, the per-source table, "level these", the star chart, Kuva/Tenet/Coda
    with progenitors, Archon shards, Incarnon, Helminth, intrinsics and quests. XP that is only
    bounded shows as "≤"/"≥"; unknown shows as a dash. Proven XP past the next threshold reads
    "MR n test unlocked". Checked rendered on the eyes report through a Vite harness.
- `PlannerState::open_read_only` (reviewer-approved, 852acfc on local branch
  `wip/f11-wiring-pre-0c1671a`) is not on the wiring branch: the report reads through AppCore's
  handle and never opens the file itself, so nothing would call it.
- F2 decodes the four approved sections (quests, nemesis roll, Incarnon, installed shards) in its
  own commit. Until then those show as unknown.
- Junctions: F2 should keep Steel Path state per junction (`NodeProgress`). A plain tag list
  leaves the Steel Path total unknown.
## F12: mods and arcanes

2026-12-07, branch `feat/planner-f12-mods` on `feat/planner` 6e73362.

### Done

- `crates/mods-planner`: pure `plan(&ModsInput) -> ModsView`.
  - Missing cards: augments for held frames first, matched by the frame's
    `/Lotus/Powersuits/<Frame>/` folder so Primes and Umbras count. Then sorted by daily price.
  - Equipped mods below max rank, with Endo and credits for every installed copy:
    base × (2^to − 2^from). Bases per rarity are 10/20/30/40 Endo and 483/966/1,449/1,932
    credits, checked against the wiki's Fusion tables.
  - Arcane copies held toward max rank, counting a rank-r arcane as (r+1)(r+2)/2 copies. Each is
    short, spare, maxed or unknown.
- Catalog identity is the exact path; a display name never joins two paths.
  - A Flawed (`/Beginner/`) copy never holds the real card.
  - Maglev and Quick Thinking exist in WFCD only at their Beginner path and nowhere else by name;
    they are listed at the plain path the inventory uses, with name and type only. The Flawed
    ceiling (3) and rarity are not the real card's, so its rank and cost stay unknown unless the
    inventory row carries them. Reflex Coil, Rifle Aptitude and Sure Shot have Beginner paths too,
    but are published (and held) at another path, so their Beginner path is just Flawed.
  - `/Intermediate/XIntermediate` and `/Expert/XExpert` hold the card at `/X` when that path is
    published with the same name and type. Every other same-named path is its own card.
- Equipped counts the read did not establish are counted (`equipped_unknown`), never read as 0;
  the view never says every equipped mod is maxed while any row is unjudged.
- Arcanes: `ready` (enough copies, not yet fused to max) is kept apart from `maxed`.
  - Rivens, Focus Ways and codex-hidden entries are not listed.
- `app-core::mods_view`: reads holdings and `currencies.{endo, credits}` from F3's newest
  `SyncView`, never from `tennoscope.sqlite3`. It says `available: false` without a catalog or a
  sync.
- `app/src/ModsView.tsx` and `mods.ts`: one-sentence lead, Missing / To rank up / Arcanes, and the
  tab's row cut. Rendered and inspected with F7's styles in planner-integration.
- Copies worth selling stay TennoScope's Collection filters (spec: already done).

### Checks

fmt, clippy `-D warnings`, `cargo test --workspace` (82 suites, 0 failed), `pnpm check`
(270 tests): all pass.

### Parity with plan.py on the eyes DB copy

- Missing: 949 cards against plan.py's 940. plan.py dedupes by display name; the 9 extra are
  same-named cards at unrelated paths (Health Conversion's Tau path, Adaptation, Pressure Point's
  heavy-kill path, and Intermediate/Expert paths of Reflex Coil, Rifle Aptitude and Sure Shot
  whose file names don't match the plain path).
- Augments: 139 against plan.py's 140. Ambush is a sentinel precept that plan.py tags only
  through a name match; the spec asks for Warframe augments.
- Price order and arcane copy counts are identical.
- Upgrades: 128 rows, 787,140 Endo, 5 rows with an unknown max rank (the plain R5 Maglev and
  Quick Thinking rows store none). plan.py has no equivalent.

### Open

- Mounting the view as `PlannerView.mods` in F7's tab, once F7 is on `feat/planner`, with the
  Full-mode gate the reviewer asked for.
- F6's per-card summaries through `source_planner::facts_from_graph`, which is on F6's branch at
  c1aed33 and not yet in planner-integration. Until then `summary` is `None` and shows "–".
- Building `ModCatalog` from F1's `ItemGraph` instead of reading WFCD JSON directly.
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
## F14. Resets, standing and vendors
- **Wiring (branch `feat/planner-f13-wiring`, on integration 0c1671a)**:
  `AppCore::planner_economy_view` reads F7's `plan_inputs()`: the sell list counts holdings from
  `plan.sync` (the stored sync F4 allocated over) minus `plan.sets.reserved()`; without a plan the
  section names why (`no_planner_file`, `no_sync`, `no_graph`). The G4 setting, `buy_plat_per_run`,
  the stored ledger and the account's rivens come from the planner file (`planner()`). The monitor
  stores each new EE.log trade with `AppCore::record_trade` (INSERT OR IGNORE on the key; a failed
  write leaves it marked unsaved and logs only the key). The G4 selector writes through F7's
  `set_planner_economy`, the plat-per-run field through `set_buy_plat_per_run`; both are disabled
  without the file, and each write is followed by a fresh read. Conversions live in `economy`
  (`Trade::to_record`, `From<&TradeRecord>`, `From<&planner_state::Riven>`). Tests: 8 in
  `app-core/tests/economy_view.rs` (two through a real planner file: mode, rate, ledger dedupe
  against session trades, rivens), 10 vitest cases in `EconomySection.test.tsx`.
- Network hosts: F1's `NETWORK_HOSTS` row for `api.warframe.market` names F13's reads (v2 order
  books and riven tables, deprecated v1 `/auctions/search`), mirrored in the README.
- Network hosts: F1 owns the access screen's single shared host list (coordinator decision).
  F13's reads (`api.warframe.market` v2 orders/riven tables, deprecated v1 `/auctions/search`) are
  named in the README now and get appended to F1's list on the rebase.

## F14: resets, standing and vendors

2026-12-06, branch `feat/planner-f14-resets`. Crate `crates/planner-resets` (fork only), plus
`warframe_domain::{WeeklyProgress, PEPLUS_VERSION}`. Its logic is a pure function of the
account (from the planner's F3 file), the worldstate (from F8) and reference data fetched at
runtime.

### Done
- **Void Trace cap:** `traces::trace_status`, with three levels: ok, near (100 or fewer traces of
  room, which is one Radiant refinement) and at cap. It shows no status until the MR is known.
- **Standing:** `standing::standing_report` gives, per syndicate, the room left below the rank's
  cap, the standing that can be spent (only what is above the rank's floor, since standing is
  cumulative), the standing left today on its `DailyAffiliation*` bin (unknown if the snapshot is
  from before today's reset), and the standing a full day would waste. An unreadable rank stays
  unknown, and nothing is computed from it. When an offering costs credits and the credit balance
  is unknown, its affordability is unknown. When standing is capped or would go to waste, it lists what to spend it on: items the
  planner needs, then mods not yet held, then relic packs. All are matched by path. Opposed
  syndicates and Kahl (which counts missions, not standing) are left out.
- **Weekly checklist:** `checklist::checklist` covers the sortie, Archon Hunt, Teshin, Nightwave
  weeklies, Circuit (normal and Steel Path), search pulses (shared by Netracells and Archimedea: OpenWF
  counts one per Netracell and two per Archimedea unlock, so the count is pulses spent, not
  Netracells run), Deep and Temporal Archimedea, Descendia
  and Kahl. A task is marked done from `WeeklyProgress` where the inventory has it. Otherwise it
  is `Unknown` and the player can tick it by hand; it is never shown as not done. Each task has
  its own period: the live window when the feed has a current entry (the sortie runs 17:00 to
  17:00 UTC), otherwise one computed from the reset times. Ticks are keyed by
  `(period_start, task)`. Expired feed entries are never used. Inventory progress from an earlier
  period reads as "not done" only when the snapshot was taken inside the current period;
  otherwise it is `Unknown`. F3 agreed to the `reset_mark(period_start, task, set_at)` table,
  which is added on rebase.
- **Rotating vendors with a 9-week forecast:** `vendors`. Teshin's forecast continues the feed's
  own rotation. The Circuit uses the wiki's 11-week and 9-week tables, pinned by the observed
  choices. A feed entry or choices observed in an earlier week are never live; they still pin the
  cycle, shifted by the weeks elapsed since. A Circuit choice counts as wanted only when it
  resolves to exactly one catalog path that the planner needs: the "<name> Incarnon Genesis"
  adapter for Steel Path, the Warframe itself for normal. Its part blueprints join through F1 on
  rebase. Ergo Glast's stock comes from ExportVendors, with the next reroll from the wiki's
  countdown. Every week is tagged `live`, `derived` or `unknown`. Glast is always `derived`
  (coordinator: never shown as live).
- **Buy now with what you hold:** `buy::buy_now` covers Baro (ducats) and Varzia (Aya for relics,
  Regal Aya otherwise; warframestat puts Varzia's relic price in `credits` and the rest in
  `ducats`) while they are in stock, plus the permanent stock of Teshin (Steel
  Essence), Arbitration Honors (Vitus Essence) and Ergo Glast (Corrupted Holokeys). Only items the
  planner wants are listed, affordable ones first. Baro's credit cost counts too. When either
  balance is unknown, so is the affordability.
- **F1 vendor sources (scope added by the coordinator):** `buy::vendor_offers` produces the
  records for F1's `item_graph::Source::Vendor { vendor, currency: Option, cost: Option,
  availability }` (F1 at 1a99728), for Teshin and Arbitration Honors (`Always`) and Ergo Glast
  (`Rotating`). An unknown currency or price is None, never 0. On rebase each record goes in
  through `graph.add_offer(item, source)`.
  `buy::currency_display` names the vendor currencies for F6.
- **Sources:** `sources::SourceCache` keeps a rebuildable directory next to the planner file. It
  serves a fresh copy, falls back offline to the stale copy, and records when each copy was
  fetched. A download replaces the cached copy only after it parses. warframe-public-export-plus is pinned to npm 0.6.13 (`PEPLUS_VERSION`, the one place
  F11 also reads), on cdn.jsdelivr.net. The wiki (`The_Circuit`, `Tenet_Weapons` wikitext) is
  fetched at runtime only, credited in the report (`credits`), and never committed. Unit-test fixtures
  use invented rows, names and dates in the wiki's syntax; real page content is only read by the
  ignored live tests.
- **Hosts:** cdn.jsdelivr.net and wiki.warframe.com are named in the README and in
  THIRD_PARTY_NOTICES. The access-screen list belongs to F1 (coordinator decision), and F14
  appends its two hosts to F1's shared source on rebase.

### Verify items settled
- **Void Trace cap = 100 + 50 × MR, from the raw PlayerLevel, so Legendary ranks raise it.**
  Sources: the wiki's Void Traces page ("(Mastery Rank × 50) + 100", e.g. MR 13 → 750 and
  MR 30 → 1600, plus the changelog line "Void Traces cap is now Mastery Rank based (100 + 50 *
  MR)"), and OpenWF SpaceNinjaServer 49bb777 `src/services/inventoryService.ts:2684-2690`
  (`maxVoidTraces = 100 + masteryRank * 50`, where `getMasteryRank` returns `PlayerLevel`,
  `src/helpers/inventoryHelpers.ts:85-91`). Test: `traces::tests::the_cap_follows_raw_mastery_rank_including_legendary`
  (MR 0, 13, 30 and Legendary 2 = 32).
- **Which rotating vendors the live feed lacks:** checked against api.warframestat.us/pc at
  2026-12-06T22:29:09Z.
  - Teshin: present. `steelPath.currentReward`, the full 8-entry `rotation` and the `evergreens`.
  - The Circuit: this week only. `duviriCycle.choices` (normal and hard), with no forecast. The
    wiki tables reproduce this week from their anchors alone (ignored live test
    `the_wiki_tables_agree_with_the_live_feed`, passing).
  - Ergo Glast: absent. No key in the feed mentions him. His stock (5 Tenet weapons, 40
    Corrupted Holokeys each) comes from ExportVendors `PerrinSequenceWeaponVendorManifest`, and
    the 4-day reroll anchor (2015-12-03 00:00 UTC) from the wiki. The progenitor bonuses are
    unknown.
  - DE's raw feed: `content.warframe.com/dynamic/worldState.php` returns 404 from the orb, and
    `api.warframe.com/cdn/worldState.php` returns 403.
- **Daily standing cap:** 16,000 + 500 × MR, from OpenWF `inventoryController.ts:95`. Rank caps
  come from ExportSyndicates `titles[].maxStanding`; rank 0 = rank 1's `minStanding`, and Simaris
  is 125,000 (OpenWF `syndicateStandingHelper.ts:3-12`). The bin-to-key map is from OpenWF
  `inventoryService.ts:1997-2015`.

### Decisions recorded
- **Weekly-progress inventory keys (coordinator: approved, fork only, in their own F2-style
  commit after F2 and F3 merge):** LastSortieReward and LastLiteSortieReward SortieId,
  EntratiVaultCountLastPeriod with its ResetDate, EntratiLabConquestUnlocked and
  EchoesHexConquestUnlocked, EndlessXP, and DescentRewards. Every field is Option; None means
  unknown and falls back to a manual tick. They are stored only in the planner's F3 file, with no
  ids beyond the SortieId comparison and no names or free text. The model is
  `warframe_domain::WeeklyProgress`. The decoder follows F2's round-2 pattern (explicit
  `Option<Value>` fields with a `present` deserializer; a malformed row makes its section None).
  Kahl's WeeklyMissions stays a manual tick for now.
- **warframe-public-export-plus (coordinator: approved):** MIT, pinned to 0.6.13 and credited in
  THIRD_PARTY_NOTICES.

### Open
- **Wiring (branch `feat/planner-f14-wiring`, from integration 0c1671a):** `get_resets_report`
  reads planner data only through `AppCore::plan_inputs()`: `state::account(&plan.sync)` and
  `state::needs` over the G2 targets plus every item and part in `plan.needs`, minus hidden items.
  With no plan (no planner file, no sync, or no graph yet) the report has no account and marks
  nothing wanted. `cdn.jsdelivr.net` and `wiki.warframe.com` are in F1's `NETWORK_HOSTS` and the
  README table.
- `ResetsView` is a panel and adds no row to the primary navigation (the coordinator ruled out
  new nav rows; F7's Planner tab is the eighth). It is the fifth button, "Resets", in the
  Planner tab's view strip.
- Still open: the switch from `report::world_from_warframestat` to F8's `now-feed` snapshot, the
  weekly decoder and its F3 migration, the `reset_mark` migration for manual ticks, and feeding
  `buy::vendor_offers` into F1's graph with `add_offer`.

## F17: wishlist mode (G5) and max value per run (G4)

2026-12-06, branch `feat/planner-f17-wishlist`. New pure crate `crates/wishlist`; no I/O, no
network host, nothing touches the game or TennoScope's database.

- **Decisions** (review-notes' recommended answers): G4 is selectable, plat-weighted scoring stays
  F5's `Scoring::Weighted` option within G1, and the default list stays `[Completion]`; the
  wishlist is the same F3 list with more entries.
- **G4 currency:** one setting shared with F13, `Economy { Both (default), Platinum, Ducats }`,
  stored by F3 as `Settings.economy`. Both values a part at max(plat, ducats ÷ 10), plan.py:1303's
  ≥10 ducats/plat verdict. F3 stores G4 as `Goal::MaxValue` (`{"kind":"max_value"}`) in schema v1.
- **G5:** `resolve` walks the list in order, drops targets that are built or mastered (a Foundry
  build stays), always puts G1 last as the fallback (F3's default list has it first, so a pin
  appended after it would otherwise never win a part) and returns the finished goal ids; the app
  removes those with F3's `remove_goal`, adding Completion first when the removal would hit
  `LastGoal`.
- **Ranking:** `rank` orders held relics by per-goal score vectors, the first goal deciding and
  later goals breaking ties. A part counts only for the highest goal that wants it, and G4 does
  not value selling a part a higher goal keeps. Each relic uses its best held refinement, the
  cheaper one on a tie. Scores compare as integer keys at 1e-7, so float noise from summing the
  same drops in another order cannot outrank a real difference on a later goal.
- **Parity:** expected plat per run matches plan.py's `ev` (plan.py:720) at Intact and Radiant on
  34 real relics from the eyes bundle (fixture cut by `tests/fixtures/cut_fixture.py`).
- **Persistence:** `sync_goals` resolves F3's stored list and removes finished targets from the
  planner file, adding G1 first when the finished target is the last goal (F3 refuses an empty
  list). Tests on a real file show the removal survives a reopen, a second sync is a no-op and a
  fresh file keeps the `[Completion]` default. `Goal`, `GoalEntry`, `GoalId` and `Economy` are F3's
  own types now.
- **Open:** F4 and F5 types are still mirrored until those branches merge. The app wiring
  (`PlannerView.wishlist`, the "Most value" goal kind in F7's GoalPanel, the economy selector,
  calling `sync_goals` after a sync) needs a `PlannerState` handle on AppCore and the goal and
  settings Tauri commands, which nobody has wired yet on planner-integration 81d9103; asked the
  coordinator who owns it.
- **Open:** F3, F4, F5 and F13 types are mirrored locally until those branches merge; on the
  rebase they become re-exports, and the app wiring (`PlannerView.wishlist`, the "Most value" goal
  kind in F7's GoalPanel, the fixture sample) follows F7's merge.

## F12: mods and arcanes

2026-12-07, branch `feat/planner-f12-mods` on `feat/planner` 6e73362.

### Done

- `crates/mods-planner`: pure `plan(&ModsInput) -> ModsView`.
  - Missing cards: augments for held frames first, matched by the frame's
    `/Lotus/Powersuits/<Frame>/` folder so Primes and Umbras count. Then sorted by daily price.
  - Equipped mods below max rank, with Endo and credits for every installed copy:
    base × (2^to − 2^from). Bases per rarity are 10/20/30/40 Endo and 483/966/1,449/1,932
    credits, checked against the wiki's Fusion tables.
  - Arcane copies held toward max rank, counting a rank-r arcane as (r+1)(r+2)/2 copies. Each is
    short, spare, maxed or unknown.
- Catalog identity is the exact path; a display name never joins two paths.
  - A Flawed (`/Beginner/`) copy never holds the real card.
  - Maglev and Quick Thinking exist in WFCD only at their Beginner path and nowhere else by name;
    they are listed at the plain path the inventory uses, with name and type only. The Flawed
    ceiling (3) and rarity are not the real card's, so its rank and cost stay unknown unless the
    inventory row carries them. Reflex Coil, Rifle Aptitude and Sure Shot have Beginner paths too,
    but are published (and held) at another path, so their Beginner path is just Flawed.
  - `/Intermediate/XIntermediate` and `/Expert/XExpert` hold the card at `/X` when that path is
    published with the same name and type. Every other same-named path is its own card.
- Equipped counts the read did not establish are counted (`equipped_unknown`), never read as 0;
  the view never says every equipped mod is maxed while any row is unjudged.
- Arcanes: `ready` (enough copies, not yet fused to max) is kept apart from `maxed`.
  - Rivens, Focus Ways and codex-hidden entries are not listed.
- `app-core::mods_view`: reads holdings and `currencies.{endo, credits}` from F3's newest
  `SyncView`, never from `tennoscope.sqlite3`. It says `available: false` without a catalog or a
  sync.
- `app/src/ModsView.tsx` and `mods.ts`: one-sentence lead, Missing / To rank up / Arcanes, and the
  tab's row cut. Rendered and inspected with F7's styles in planner-integration.
- Copies worth selling stay TennoScope's Collection filters (spec: already done).

### Checks

fmt, clippy `-D warnings`, `cargo test --workspace` (82 suites, 0 failed), `pnpm check`
(270 tests): all pass.

### Parity with plan.py on the eyes DB copy

- Missing: 949 cards against plan.py's 940. plan.py dedupes by display name; the 9 extra are
  same-named cards at unrelated paths (Health Conversion's Tau path, Adaptation, Pressure Point's
  heavy-kill path, and Intermediate/Expert paths of Reflex Coil, Rifle Aptitude and Sure Shot
  whose file names don't match the plain path).
- Augments: 139 against plan.py's 140. Ambush is a sentinel precept that plan.py tags only
  through a name match; the spec asks for Warframe augments.
- Price order and arcane copy counts are identical.
- Upgrades: 128 rows, 787,140 Endo, 5 rows with an unknown max rank (the plain R5 Maglev and
  Quick Thinking rows store none). plan.py has no equivalent.

### Wiring (branch `feat/planner-f12-wiring`, on integration 0c1671a)

- `PlannerView.mods` is computed from `AppCore::plan_inputs()` only: the stored sync and F1's
  `ItemGraph` (`catalog_from_graph`, one `ModFacts::from_catalog` rule shared with the WFCD
  reader). Prices for missing cards come from TennoScope's daily table, which `plan_inputs()`
  carries only for relic rewards.
- The Planner tab has a Mods view; its button counts the augments missing for held Warframes.
- Access modes: like the rest of the tab, the view shows in every mode and plans from the stored
  sync. Below Full no new sync is written and nothing reads the game; every figure is dated to its
  sync (`observed_at`), and the tab says it plans from the saved snapshot. The reviewer agreed no
  hard Full-only gate is needed. Tested with and without a stored sync, and after a downgrade
  (`crates/app-core/tests/mods_section.rs`).

### Open

- F6's per-card summaries through `source_planner::facts_from_graph`, which is on F6's branch at
  c1aed33 and not in integration 0c1671a. Until it lands `summary` is `None` and shows "–";
  with it, a card with no route will say so from F6's `no_source`.
- **App wiring** (stacked branch `feat/planner-f17-wiring` on planner-integration 5c5a9c3, which
  has F7's spine): the crate now uses F4's `State`, F5's relic table and `Wants`, and F13's
  `DUCATS_PER_PLAT`; no mirrors are left. `wants` maps the planned goals to one F5 `Wants` each
  under the scoring setting, so weighted scoring stays an option within every goal, G1 included.
  `wishlist::view` gives `PlannerView.wishlist` (`available`, `active`, `finished`, `fallback`,
  `goals`, `relics`). `AppCore::prune_finished_goals` removes finished targets from the planner
  file; `planner_view` is `&self`, so pruning cannot happen inside it, and a target only finishes
  through a sync, so its call site is the sync path. The tab: a "Most value" goal kind,
  `max_value` in `goalLabel`/`sameGoal`, a "Value in" toggle (plat or ducats, plat, ducats) next to
  scoring that calls `set_planner_economy`, and while `wishlist.active` the Relics view, its count
  and the Crack next cell all read `wishlist.relics`, with the planned order in the goal line.
  Checked in the browser against the fixture (band, Relics view, ducats toggle).
- **On F7's `plan_inputs`** (eff76a9): `planner_view` fills the section with
  `wishlist::view` over the shared inputs, using F4's `sets[].state` per item path.
  `record_planner_sync` prunes finished targets right after storing the sync, so the production
  sync path (`finish_inventory_refresh`) and the tests go through the same call. Tested on F1's
  fixture graph: a sync holding a built Bronco Prime removes its target, the pruning survives a
  reopen, and the wishlist ranks for [G4, G1] with one score per goal; G1 alone keeps F5's view.
- **Open:** none for F17 beyond review. F7 fills sets, relics and refining in the same
  `planner_view`; F17's part is the single `wishlist: self.wishlist_section()` line.

## Integration review pass (2026-12-07, local, branch `planner-integration`)

Fixes for the blockers the second reviewer raised on the assembled build, each with a test that
failed first. Evidence on the real account is from the scrubbed DB copy (the eyes data).

- **F1.** `ItemGraph::name_of` names a part's `…Blueprint` after its `…Component` before DE's
  recipes are fetched. A cache route names its node once ("Sabmir Cloud", mode "Caches").
- **F4.** `SetProgress.progress` (plan.py's `have_n`) and `SetsReport::whole_items()` (pending
  masterable items with no parts).
- **F5.** One adapter: the app calls `relic_planner::adapt` instead of its own copies. Farm routes
  come from `graph.sources(drop_path)`; at equal chance the earlier rotation leads. `started`
  follows `progress > 0`, so two Vasto Prime Barrels start the Akvasto Prime. The G3 pick keeps
  F4's order on near-ties. `real-data-deltas.json` gains 19 `where`-only deltas with their cause
  (4 Profit-Taker Radiant drops, 15 rotation ties); rerun on 2026-12-07 with today's `all.json`.
- **F7.** The farm list on the tab leaves out relics you hold (the tab said crack Neo A16 next
  and farm Neo A16 next). The Data sources rows for the worldstate, Public Export and drop tables
  are stated by the shell from its caches instead of fixed "not loaded" placeholders.
- **F8.** Needs include what the goal's builds are short of and part-less items. On the eyes
  data the feed now shows the Fieldron and Detonite Injector invasions and Nora's Nitain. An
  offer of nothing but resources sorts after every other offer; the panel shows four lines and
  the rest on request. Lagging and offline are both stated with the data's age. The overlay
  reads the same inputs as the tab (`PlannerSide` is `NowInputs`).
- **F10.** A resource's catalog "Location:" line reaches the routes and the Foundry view (Orokin
  Cell: "Ceres, Saturn, and Deimos"). An enemy drop counts kills and ranks behind any route
  counted in runs. The Foundry view uses the tab's styles.
- **F12.** The Mods view's Where column is filled from F6 (it was never set): on the eyes data
  744 of 949 missing cards and 137 of 139 augments now name a source. Prices need the daily
  price table, which the eyes run does not load.
- **F16.** The export works on the real account (142 of 1,032 wanted paths were refused before
  the F1 naming fix). An import before the first sync saves nothing. Each relic names the one
  card each player takes (`propose_picks`).
- **Rendered.** All eight Planner views were rendered headlessly (Vite, mocked IPC, headless
  Firefox, the real core's view of the eyes data) and inspected; no window was opened.
- **Open.**
  - Archon Hunt in the Now feed: the drop tables list only each Archon's own shard under the
    boss's name, so a match needs this week's boss; no masterable item depends on it. Not done.
  - The second reviewer has not yet read the app wiring of F6, F7, F9, F11, F12, F13, F14 and
    F17; its blockers above are from F5, F8, F10 and F16.
  - Not run against the live game in this pass.

## First run of the built app (2026-12-07, local, branch `planner-integration`)

The debug build was started for the first time with this code: in a headless sway session with
its own runtime directory and D-Bus (no window on the desktop, clicks sent through a virtual
pointer in that session only), `XDG_DATA_HOME=/var/tmp/tennoscope-dev`, Companion mode, the
game not running, no inventory refresh. The data directory was seeded from the scrubbed eyes
copy: its 2,242 inventory rows in a fresh schema-v6 database and the same sync recorded in the
planner file. The worldstate, Public Export, drop tables and daily prices were fetched live.

- **Went through.** Collection, Planner (all eight views), Mastery, Rewards, Orders,
  Diagnostics, Settings and About; the goal editor (add a target, restart, still listed); Duo
  "Copy my needs" (75 KB of item paths on the session's clipboard, nothing else in it) and an
  import of broken text (refused with the JSON position, nothing saved). No error, warning or
  panic in the app's log.
- **Found and fixed**, each with a test that failed first:
  - A target goal read as its path (`/Lotus/Powersuits/Runner/Runner`) on every start until
    the first refresh: its name came from the mastery catalog only. It now falls back to the
    item graph.
  - With several goals the line said "Planning for Gauss" while the badge sat on Game
    completion. The badge follows the goal the line names.
  - A build line named its blueprint by path ("Build: /Lotus/…/DuviriRifleBarrelBlueprint
    0/1"). `facts_from_graph` now names every recipe's blueprint.
  - With the live drop tables a resource led with a reward table that also lists it (38 Orokin
    Cells: "~114 runs of Venus/Orb Vallis rot A"). The catalog's "Location:" line now leads;
    the table route stays listed after it. This is a ranking decision for every item that has
    a "Location:" line.
  - "Buy now with what you hold" listed five Tenet weapons at 0 Corrupted Holokeys. Known
    shortfalls are listed under "On sale, not enough held".
- **Also found, not a planner defect.** The scrubbed eyes copy is not a database the app opens
  (it has two tables); setup fails on it with "Query returned no rows" and the app panics.
  Upstream behaviour for a damaged database, not changed here.
- **Not covered by this run.**
  - The real sync path (Refresh inventory under Full access with the game running), which is
    what writes the planner file in normal use. The seed went through the same
    `record_planner_sync`, but with an empty account record, so the Resets checklist read
    "unknown", the Foundry view had no builds and Mastery had no report.
  - A valid Duo import through the window (typed input was cut off by the test harness); it
    is covered by the `duo` tests on the real data.
  - The reward and kiosk overlay windows, which need the game.
- **Open, seen in the run.** With a non-prime target first (Gauss), the answer band still
  leads with relics for Game completion; nothing on the first screen says how to get Gauss.
- **Checks** on the fixes: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --
  -D warnings`, `cargo test --workspace` (1,719 passed, 0 failed, 21 ignored) and `pnpm check`
  (404 Vitest, 7 Node) all pass.

## Release build and local install (2026-12-07, local)

- **The release build was broken.** `pnpm build` runs `tsc -b`, which type-checks `src` with the
  app's tsconfig; `pnpm check` runs `tsc --noEmit` on the root tsconfig, whose `files` is empty,
  so it checks nothing. Three test files of this branch failed `tsc -b`: `node:fs` without Node
  types in `AccessSelector.test.tsx`, and two fixture casts. Fixed; `pnpm tauri build
  --no-bundle` now builds. Run `pnpm build` next to the four checks until `check` type-checks.
- **Installed for the player, without root:** the binary in `~/.local/lib/tennoscope-planner/`,
  a launcher `~/.local/bin/tennoscope-planner` and a desktop entry "TennoScope Planner". The
  launcher sets `XDG_DATA_HOME=~/.local/share/tennoscope-planner`, so the installed 0.14.0 and
  its schema-v5 database are not touched. The data directory starts with the eyes copy of the
  inventory and Companion mode. The installed build was started once in the headless session:
  the Planner loads, no error in its log.

## Weekly progress, worldstate for resets, and the run on XWayland (2026-12-07, local)

- **F14's checklist had no account data.** Every weekly row read "unknown" because nothing
  decoded the week from a sync. `warframe-acquisition/src/weekly.rs` now reads
  `LastSortieReward`, `LastLiteSortieReward`, the `EntratiVaultCount*` fields, the two
  Archimedea unlocks, `EndlessXP` and `DescentRewards`. *(verify)* The key shapes come from
  OpenWF's `inventoryTypes.ts` (spaceninjaserver mirror, fetched 2026-12-07), not from a live
  sync: the first Full-mode Refresh with the game running settles them.
- **Planner file schema v5** stores the week as one JSON column on the snapshot. The v4 to v5
  migration is covered by tests; it has not yet run on a file a player used.
- **The resets report was passed `world: None`.** It now reads the worldstate the Now feed
  already caches, so Sortie and Archon Hunt match the live week, Teshin's week shows, and Baro
  and Varzia reach "Buy now". No new network host.
- **Run on XWayland**, the path the player's desktop takes: the installed build relaunches
  itself with `WEBKIT_DISABLE_DMABUF_RENDERER=1`. In Full mode with the game closed, Refresh
  reports "Warframe is not running" and nothing else.
- **Synthetic sync through the production path** (the real decoder, then `refresh_from`) into
  an isolated data dir, checked by screenshot: Resets shows the Sortie done, Circuit progress,
  the pulses, the standing rows and Varzia's offers; Foundry shows a build ready to claim and
  one with its remaining time.
- **Checks:** the four checks and `pnpm build` passed at `61e73a4` (1,725 Rust tests) and at
  `97ca0f8`.
- **Open:**
  - The live Refresh with the game running; Mastery with real data; a Duo import through the
    window; the reward and kiosk overlays.
  - `relic_planner::adapt::held` and `prices` are run only by tests, while
    `app-core/src/plan_inputs.rs` computes held relics and prices itself. One path should
    serve both.
  - With a non-prime goal first, the first screen still leads with completion relics.
  - Manual ticks for the checklist (`reset_mark`) are not built; Kahl's weekly stays manual.
  - Economy passes G4, rate, ledger and rivens as `None`; the overlay director still reads
    `overlay-plan.json`; F15 stays gated.
  - A second reviewer has not read the wiring of F6, F7, F9, F11, F12, F13, F14 and F17.

## F9: the Hyprland drawer for the overlay feed (2026-12-07, local)

- **Nothing drew `overlay-feed.json`.** F9 left the drawing surface to the Python overlay, which
  was to read the feed (a change in Dominik's repo that was never made), so on Hyprland the
  planner's cards were never on screen. `packaging/hyprland/tennoscope_overlay.py` now draws
  them: a GTK 3 layer-shell surface, click-through, no keyboard focus, hidden while Warframe is
  not the focused window, scaled by the screen height. It reads only the feed and Hyprland's IPC
  socket. Python because the layer-shell development headers are not installed and no system
  package may be added; the `GtkLayerShell` typelib is what the Python overlay already uses.
- **Placement, from the player's report** that the top-centre card covered the relic picker's
  search. Screenshots of 2026-12-07 (2560x1440) showed the picker card over the tabs, the
  refinement filter and the search box, and the Orbiter card over the ESC menu's squad loadouts.
  The picker card moved to the right edge (29% down, below the minimap's corner) and the Orbiter
  card to the bottom centre; the other kinds stay where the feed's `surface` says. The measured
  game UI rectangles are the keep-out boxes of the placement tests.
- **Checked:** 12 unit tests (feed validity and staleness, placement, scaling); with every kind
  in the old top-centre slot two of them fail. Rendered in a headless sway session at 2560x1440
  over the player's screenshots: the picker card clears the search row, the grid and the "Select
  a Relic" text; the Orbiter card clears the menu list and the Nightwave widgets; a feed older
  than 15 s removes the card. The drawer's IPC calls answer on the player's Hyprland 0.57.2.
  CPU 0.0% in `top`, 58 MB resident.
- **Open:**
  - Not yet seen over the live game; the Foundry, reward and loading slots are unchanged and
    unmeasured.
  - With a relic selected in the picker, the game may draw its rewards where the card now is.
  - A fourth wrapped row in the picker card would reach the "Select a Relic" text.
  - Nothing starts the drawer with the app, and the Python overlay still draws its own cards
    until the player stops it.

## First live run of the overlay, and two fixes from it (2026-12-07, local)

- **Live on the player's Hyprland**, Overlay mode, as a client in a public Omnia survival: the
  feed followed mission, reward screen, end of mission, loading, Orbiter and Foundry, and the
  drawer drew the in-mission card (the equipped relic's needed drops and the reactant line) on
  the left edge, 27 px under the mission timer, over no HUD element. The installed TennoScope
  0.14.0 and the Python overlay were stopped for the session, with the player's consent: both
  use the app's single-instance name, and the Python overlay restarts 0.14.0 whenever the game
  runs without it.
- **The Foundry and Orbiter cards were empty.** `overlay_contexts::adapt::plan_from` filled the
  relic rows only. It now takes F4's sets: `ready_now` (every part held, resources and credits
  there), `ready_blocked`, `level` (built, not mastered) and the three closest started sets
  with each missing part's source (a held relic, else one that still drops, else a trade), as
  plan.py's summary has them. Two tests, written from the inputs.
- **A set ready to build was not on the set list** (reported by the second tester with a
  Sarofang, every part held). The list opened on "Started", which is `some_parts` only, so a
  finished set sat behind another button. It now opens on "Do next": builds that can start now
  first, then the started sets in F4's order. One test; rendered headlessly on the seeded data
  (Sarofang Prime 3/3 leads, the 5/6 sets follow).
- **Checks:** the four checks (1,728 Rust tests) and the release build pass at `fb4169a`.
- **Open, seen live:**
  - No card on the reward screen: no reward names reached the director, so O2 never showed.
  - The picker and Orbiter slots of the drawer are still unseen over the live game.
  - The loading card's "bring one" row, the mastery row and the session rows of the Orbiter
    card are not filled by the planner's plan (`mastery`, `delta_session`, `delta_last`).
  - No Full-mode Refresh yet, so the planner still works on the inventory of 2026-12-06.

## Audit against the requirements checklist (2026-12-07, head `4741d4a`)

A second model read every unticked box of `requirements.md` against the code (read-only, no
build, no game). Its counts: ground rules 6 done, 6 partial; F1 to F17 51 done, 4 built but not
wired, 33 partial, 4 missing (all F15, gated), 3 not decidable from code. "Done" means in the
code and reachable from the app, not tested live. The findings below marked ✔ were re-read in
the code afterwards; the others are the audit's and still to verify.

- **Built, not wired**
  - ✔ F3 manual corrections and hidden items: stored and read by `plan_inputs`, no command or
    control writes them.
  - ✔ F6 wiki fallback: `AppCore::set_wiki_cache` and `source_planner::wiki::fetch` have no
    caller in the shell (F14's wiki fetch is separate).
  - F10 ready-to-claim on the overlay: `foundry::card` and `orbiter_line` have no overlay caller.
  - F13 buy list: `buy_verdict` is called only by tests.
- **Partial, the ones that change what the player is told**
  - ✔ F6/F13 live market (orders fixed below; riven auctions still open): `MarketQuoteCache`
    is only loaded; nothing fetches orders or riven auctions. `routes` passes `live_total: BTreeMap::new()` and `stock: &[]`, so no live
    order and no Baro or Varzia stock reaches a route.
  - ✔ F9/F8 (G5 fixed below; G4 still open): the overlay's picker, best reward and next relic,
    and the fissure ranking, use F5's single-goal plan even when a G4 or G5 wishlist is active.
  - F9: the reactant row is the fixed text "10 reactant", not a count.
  - ✔ F14: a vendor offer whose affordability is unknown was listed under "Buy now"
    (fixed here: it has its own list, "On sale, balance not known"); the checklist is passed
    no manual ticks; the
    standing report skips opposed factions; Ergo Glast shows the next reroll, not nine weeks.
  - F2: standing earned today against the cap is stored, not shown; Helminth resources stored,
    not shown; an absent pending-builds field reads as zero, not unknown.
  - F1: `item-graph/src/relics.rs` falls back to a display name; the recipe tree has no
    frontend caller of `item_graph_lookup`; `add_offer` has no production caller.
  - F11: subsumed frames as a count only; quests from the catalog, not `ExportKeys`.
  - F5: the parity tests accept 3 recorded differences from relics.py and 35 from plan.py.
- **Ground rules**
  - ✔ Fixed here: the Hyprland drawer read the feed and asked the compositor on the GTK
    thread. `poll` now runs on a worker thread and the GTK thread only draws (3 tests).
  - ✔ Inherited from upstream, unchanged: in Full mode the monitor refreshes the inventory
    when the game process appears and whenever the game logs "Inventory sync done", at most
    once per 15 s. It is not a timer, but nothing holds it back during a mission.
  - ✔ Every host the code contacts is on the access screen and in the README.
  - No drafts exist in `docs/companion/upstream/`; no CI has run on this branch, so Windows
    compatibility of upstream-bound pieces is unchecked.

## F6: vendor stock reaches the routes (2026-12-07, local)

- The audit's finding: `routes` planned with `stock: &[]`. `AppCore::set_vendor_stock` now takes
  F8's `now_feed::offers` and the shell calls it at every worldstate publish, before the event
  the Planner tab re-reads on, so Baro and Varzia are a route exactly while the last worldstate
  has them here. The Mods view's Where column gets the same stock. Regal Aya maps to
  `source_planner::REGAL_AYA`, the counter's stand-in path.
- One test on the fixture graph (no vendor route before, Baro for ducats and Varzia for Regal
  Aya after, none once the stock is empty again).
- On the eyes inventory with the worldstate cached on 2026-12-07 (16 offers, Baro away): 13
  Varzia routes where there were none, such as "(V) ~4 Aya at Varzia (Neo H5, ~4 cracks)" for
  the Epitaph Prime Blueprint, and items with no known source go from 180 to 174.
- **Open:** `live_total` is still empty (no live warframe.market orders are fetched). An offer
  can outlive its vendor by up to one worldstate refresh (5 minutes).

## F6/F13: live sell orders price the buy route (2026-12-07, local)

- The audit's finding: `routes` planned with `live_total: BTreeMap::new()`, and nothing ever
  fetched an order. Now:
  - `economy::refresh_offers` asks `/v2/orders/itemId/<id>/top` for up to a limit of the
    listings that are due (never asked, or older than an hour), in the plan's order. An item
    warframe.market does not list costs no request; one nobody in game sells is filed as empty so
    it is not asked again within the hour; a 429 stops the batch and leaves the rest due.
  - `MarketQuoteCache::fresh_offers` gives the lots still young enough to call live.
  - `AppCore::set_live_offers` and `market_need_paths`; `routes` fills `Prices.live_total` with
    `economy::executable_cost` for each need's own count (whole lots, never a per-unit quotient).
  - Shell command `refresh_live_prices`: the player's press only, never a timer; off the UI
    thread; 60 listings a press (about 20 s at the shared pacer's three a second, and a reward
    screen lookup made meanwhile interleaves, waiting one extra slot per request); no token
    sent. `get_planner_view` reads the cache each time, so a price survives a restart and stops
    counting as live after an hour.
  - Routes tab: "Refresh live prices". One press works through every due listing, a batch at a
    time, re-reading the plan after each and saying how far it is; the button reads "Stop
    asking" meanwhile and the other controls stay usable. A 429, an unreachable server, a
    batch that asked nothing, or leaving the page ends it.
- Tests: 2 in `app-core/tests/planner_view.rs` (one copy takes the single 9p order and not half
  a lot of two; two copies take the lot of two at 14p over 9p + 12p; orders that cannot fill
  the count are no price), 2 in `economy/tests/market.rs` on a fake transport, 1 in
  `economy/tests/cache.rs`, 2 in the frontend.
- *(verify)* settled: `/v2/orders/itemId/<id>/top` answers with `data.sell[]` carrying
  `platinum`, `perTrade`, `quantity`, `visible` and `user.status`, as the parser expects
  (read once by hand on 2026-12-07 for Vasto Prime Blueprint: five sell orders, three in game).
- Run headless on the seeded account against the real API: the first batch asked 60 of 333 due
  listings in about 20 s, and Acceltra Prime Receiver went from "Buy ~5p" to "Buy 4p live · ~5p
  daily".
- **Open:** riven auctions and the riven catalog are still never fetched. The Mods view's Where
  column gets no live price (its cards are not in the asked set). `buy_verdict` still has no
  caller, so nothing yet says "buy this instead of farming".

## F17/F9/F8: the overlay and the now feed follow the goal list (2026-12-07, local)

- The audit's finding, confirmed in the code: `plan_inputs` planned for `goals.first()`, and F3
  appends a new goal after the default completion goal, so a pinned target steered neither the
  overlay's cards nor the fissure ranking. Only the Planner tab's wishlist section saw it.
- `relic_planner::Wants::in_priority` folds a goal list into one weighting: a part belongs to
  the first goal naming it (as `wishlist::rank`), and each goal's weights sit a factor of 10^6
  above the next goal's, so the score orders by the first goal, then the next. A relic's
  `chance` stays the chance of any part on the list.
- `PlanInputs::steering` resolves the list as the tab does (`wishlist::resolve`: finished
  targets dropped, completion last) and returns that weighting with its relic plan, or F5's own
  when one goal is open. `now_inputs` and the overlay worker (`overlay_plan.rs`) read it.
- Tests: `relic-planner/tests/plan.rs` (a 2 % chance at the pinned part outranks 50.66 % of
  fallback parts; equal pinned chance is decided by the fallback; one goal is unscaled) and
  `app-core/tests/now_inputs.rs` on the fixture graph (Axi A5 before Lith Q3 for completion;
  Lith Q3 first once Bronco Prime is pinned; both still listed).
- **Open:** a max-value goal (G4) on the list steers neither the overlay nor the feed; the
  completion fallback stands in. The Planner tab's Refining and Farm sections still plan for the
  first stored goal.

## F9/F5: the picker shows refining and holds vaulted relics back (2026-12-07, local)

- The player's rule, said while playing: a vaulted relic is not run down unrefined, and the
  relic lines should show the upgrade. The Planner tab's Relics table already had it (chance as
  held → chance after the trace plan, a "Refine?" column, a Vaulted mark); the overlay's picker
  and next-relic cards showed the chance as held and nothing else.
- `overlay_contexts::cards::PlanRelic` now carries `vaulted` and F5's advice for the relic
  (`Refine`: to which refinement, traces, whether the traces held cover it now, chance after),
  filled by `adapt::plan_from` from `RelicPlan::refining.advice` (`Refine` verdict first, else
  `Later`). Both default to absent, so the Python planner's plan reads as before and the parity
  tests are unchanged.
- Cards:
  - A relic line marks a vaulted relic "(V)" and shows "13% → 23%" when refining raises it.
  - A REFINE row: "Meso V1 to Flawless first: 50 traces (60 held)" for the first listed relic F5
    refines now; else "Meso V1 is vaulted: keep it for Flawless (50 traces, 20 held)" for a
    vaulted relic waiting on traces.
  - `best_relics` puts a vaulted relic that waits on traces behind every relic that can be run
    now, so the picker and the next-relic card do not tell the player to burn it.
  - The older TIP ("refine X to Radiant" when 100 traces are held) is dropped for F5's plans:
    it ignored the trace plan. It still shows for the Python planner's plan.
- Tests: 2 in `overlay-contexts/tests/adapt.rs`, numbers worked out in the test (Flawless is
  F5's step for the fixture: 0.20 points a trace against 0.16 and 0.17).
- Rendered through the Hyprland drawer on a headless compositor: four rows, two wrap, nothing
  clipped.
- **Open, the player's call:** F5 refines by the best chance per trace, as relics.py does, which
  is often Flawless. It never takes a vaulted relic straight to Radiant because traces are
  plentiful. The fissure ranking in the now feed still values a relic as held.

## Ground rule (under 1 % CPU): the monitor no longer rescans /proc every poll (2026-12-07, local)

- Measured on the player's machine while he played: the `game-monitor` thread made about 10,700
  read calls and read 3.8 MB a second, 5 to 6 % of a core. Every 100 ms poll ran
  `LinuxProc::discover` (every process's `comm`, then the game's `maps`) and
  `inventory_log_path` (the game's `environ`, `exe` and `maps` again). The loop is upstream's
  (`dc98655`), so the installed 0.14.0 does the same.
- `monitor.rs`: a discovery is reused for `DISCOVERY_INTERVAL` (2 s), and a found EE.log path is
  kept for its process; a path not found yet is looked for once per interval. The log tail is
  still read every poll, so reward timing is unchanged; the game appearing or exiting is seen up
  to 2 s later.
- That took the thread from 10,700 reads a second to about 450, and from 5 to 6 % of a core to
  about 3 %. The rest was `record_log_monitor_ready` on every poll: it answers with
  `current_view()`, which loads the collection from the database, and the monitor discards the
  answer (also upstream's). `LogHealthPacer` now writes an unchanged state once per 5 s and a
  change at once.
- Tests: 3 unit tests in `monitor.rs` (`Paced`, `LogPathCache`, `LogHealthPacer`).
- Development load: the four checks and the release build were niced but ran on all 16 threads
  and pushed the load average to 14 while the player was in a mission. They now run at the
  lowest priority on eight threads. In the idle scheduling class the suite starved:
  upstream's `a_size_refused_read_is_not_a_closed_screen` (`tests/reward_recognition.rs`)
  failed once there and passed three times of three at normal class, so it is timing-sensitive
  under load, not broken by this change.

## F9: the pick is shown before the picker, not after it (2026-12-07, local)

- The player, in an endless fissure: "it doesn't show me which relics to pick". Measured with
  a watcher on the feed and on the drawer's layer: the picker card was drawn (right edge,
  852x305) from 21:21:50 to 21:21:59, when the log already had his choice, and until then the
  reward card stayed at top centre over the picker for 17 s. EE.log is written late (about
  7.5 s, `docs/research`), so a card that waits for the picker's log line comes as the picker
  ends. The reward cards are read off the screen, in real time.
- `cards.rs`:
  - The reward card has NEXT rows: the two best relics for the fissure's era, with the same
    vaulted and refining marks as the picker.
  - `REWARD_ON_SCREEN` (12 s after the cards were read) and `REWARD_UNREAD_ON_SCREEN` (8 s
    after the log's open line was read, when they were not; timed on the overlay's own clock,
    since the screen's `since` is the log's): past these the reward screen is over
    whatever the log says, and the card becomes the next-relic card on the new
    `Surface::Right`, which the Hyprland drawer places where the picker card goes, clear of
    the picker's tabs and search box.
  - A reward screen whose cards were not read (a start mid-mission, a failed read) shows the
    next-relic card instead of nothing. This differs from the Python overlay on purpose; two
    parity tests now accept a next-relic card there.
- Tests: 2 in `overlay-contexts/tests/adapt.rs`, 1 in the drawer's.
- Also seen live the same evening: the reward card itself works ("REWARD · CARD 2 OF 4 · TAKE
  Chroma Prime Blueprint", five seconds into the screen) when the planner has run since before
  the round's relics loaded. A restart mid-mission loses that round's relic list (upstream
  reads EE.log from its end on attach), so it shows no TAKE line for that round.
- **Open:** not yet seen live. The twelve seconds assume the public-squad fifteen-second
  reward timer.

## F9: relic uses survive a restart of the app (2026-12-07, local)

- The player: "it doesn't keep track of what I used". The director's relic uses lived only in
  memory, so each restart of the app during a fissure run forgot the relics cracked since the
  last inventory read: the app log showed Neo A16 ×2, ×1 after a use, then ×2 again after a
  restart.
- `cards.rs`: `Director::uses()` and `set_uses()`. A use from before the plan's `synced` is
  dropped, since the plan's count already lacks it; uses loaded before the plan arrives are
  judged when it does.
- `overlay_feed.rs`: the worker keeps the uses in `overlay-relic-uses.json` beside the feed
  (versioned, written atomically only when they change). A missing, unreadable or newer file
  reads as no uses.
- Tests: `relic_uses_can_be_carried_over_a_restart` (adapt.rs) and
  `a_cracked_relic_stays_counted_over_a_restart` (a second worker on the same directory, with
  the log re-read from its start, still counts the use once).
- **Open:** the counts start from the plan's inventory snapshot; until a Full-mode Refresh,
  uses from before this build are not known.

## Start in the background (2026-12-07, local)

- Seen live on Hyprland: restarting the app mapped its main window, which tiled onto the game's
  workspace and pushed the floating Warframe window 330 px above the screen.
- The main window now starts hidden; `run()`'s setup shows it unless the app was started with
  `--background`. A second start (single instance) still shows it. The NVIDIA relaunch keeps
  the arguments, so the flag survives it.
- Checked: the four checks. The restart path itself is not yet seen live.
## F9: NEXT stays at the right edge through the picker (2026-12-07, local)

- Replayed the client fixture with the reported overlay timing. Before the fix, NEXT moved
  right just after 8 s and disappeared at seconds 9–16 when a simulated interim results
  context suppressed the card. The replay reproduces the gap, but the live context is unknown.
  A second replay delays the picker beyond the old 12 s post-close timeout.
- The reward, NEXT, and picker cards now share the right-edge slot. The first reward signal
  (EE.log open or OCR read) starts NEXT. A successful OCR read adds TAKE, even if EE.log has
  not caught up. The transition to the picker keeps the same relic recommendation as CRACK.
  The equip event ends the recommendation. Extraction or loading also ends it if no picker
  follows.
- The OCR worker already reports two unreadable reads after a successful read. The planner
  feed now uses that signal to remove TAKE while NEXT stays visible; a recovered read restores
  TAKE. The signal does not identify the selected reward. In the fixture, the log's selection
  countdown and shutdown have the same timestamp. Neither gives an earlier pickup signal.
- **Checked:** all 85 overlay-context tests, scoped Clippy, and all 16 drawer tests passed.
  `cargo fmt --all --check` and `pnpm check` passed. Workspace Clippy and workspace tests
  both stopped before building the app because `pkg-config` could not find `gdk-3.0`.
  The orb also lacks the Python GTK bindings for native rendering. On a Debian build host,
  the workspace checks and the drawer need:

  ```sh
  sudo apt-get install --no-install-recommends build-essential libwebkit2gtk-4.1-dev \
    libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev \
    libpipewire-0.3-dev libclang-dev libgbm-dev libegl-dev libwayland-dev libxcb1-dev \
    tesseract-ocr tesseract-ocr-eng python3-gi-cairo gir1.2-gtk-3.0 gir1.2-gtklayershell-0.1
  ```

- **Open:** confirm the timing over a live game. The card cannot appear until one of the two
  reward signals arrives. Tracking parts already taken needs a signal that identifies the
  selected card. `gets reward` is the local roll, not that signal: in all six client fixture
  rounds it precedes selection completion by about 15 s (1575.601 versus 1590.621 in the replayed
  round). The OCR reader uses that path to check whether the read includes the local roll.
## F9: the Rust drawer supports Hyprland and Sway (2026-12-07)

- TennoScope starts the drawer on the first successful feed write and stops it when the feed
  worker stops. The drawer uses Wayland layer shell and system fonts, with no Python helper,
  bundled fonts, or new system libraries.
- Hyprland and Sway IPC identify the focused game window and its output. The card hides when
  the game loses focus or the feed is older than 15 seconds. Other compositors are unsupported
  unless the drawer is run in preview mode with `--always`.
- The drawer reads the feed and queries IPC on a separate thread. Identical cards do not
  redraw. The surface uses the overlay layer, an empty input region, no keyboard focus, and
  exclusive zone −1. Card slots scale by output height.
- Verified on headless Sway with a fullscreen XWayland fixture: all eight card kinds render,
  clicks inside the card reach the window underneath, changing focus hides the card, and moving
  the window between outputs moves and rescales the card. The card expired even while a test
  feed blocked the reader. Also verified feed deletion and `--always`. The standalone drawer used
  0.04% of one core with a steady card and 0.18% with alternating cards in the orb.
- Hyprland has unit coverage based on recorded IPC replies. Live Hyprland and a real game
  session are still open. The orb lacks WebKit's helper at its system path, so the live Sway
  run used the standalone drawer rather than launching the Tauri window.
- Passed `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, and `pnpm check` in `app`.

## Inventory refresh only out of a mission (2026-12-07, local)

- Seen live in Full mode: the app, restarted at an endless fissure's relic picker, ran its
  attach refresh (process memory read and inventory fetch) right there. AGENTS.md forbids a
  refresh mid-mission until F15 clears it.
- The feed worker now publishes where the player is (`LocationSlot`, from its EE.log state;
  unknown while the log is being restored). The monitor's automatic refreshes, on attach and
  on "Inventory sync done", go through `RefreshHold`: held in a mission, while loading or when
  the place is unknown, and run once in the Orbiter, a dojo, a relay or the menu. The Refresh
  button is unchanged. In practice the log's sync marker only comes after a mission anyway
  (the player's log: 7 markers, none between fissure rounds), so this mainly stops the attach
  refresh.
- Test: `an_automatic_refresh_waits_until_the_mission_is_over`.
## F6/F12/F13: Wiki source fallback and Economy quotes (2026-12-07)

- Orders → Economy compares the platinum cost of buying all missing copies in live lots with
  expected farm runs at the player's plat/run rate. Daily prices are flagged as estimates and
  cannot beat a farm route. The sell list shows open order counts and recent trade volume;
  owned rivens show auction asking prices for the weapon and similar rolls, not completed sales.
- **Refresh market data** reads public listings through the same warframe.market pacer as the
  Routes refresh. It checks up to 20 buy listings, 12 order books, and 3 riven weapons per press.
  A request failure or rate limit stops the batch without clearing the last cached answers.
  Cached order books are aggregate counts; quotes hold prices and roll data, not sellers.
- **Look up missing sources on wiki** checks up to eight pages per press in Routes (Every source)
  or Mods, only for unambiguous items without a primary route. Results stay in the local cache
  and load on startup. Mods show the credited hint or **No known source**. Host and licence are
  disclosed in setup and the README. Neither lookup runs on a timer or ships wiki content.
- Checked Rust planner and economy behavior in the affected crates, and the built frontend in
  Chromium with synthetic IPC. Separately smoke-tested the public listings, auction search, and
  wiki fetch against the live hosts without an account. No game or live inventory was used.
- `cargo fmt --all --check`, `pnpm check` (411 frontend tests and 7 Node tests), and `pnpm build`
  passed. `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`
  both stopped at `gdk-sys`: `pkg-config` could not find `gdk-3.0` (Debian/Ubuntu: `libgtk-3-dev`).
  The native Tauri window and IPC remain unverified in this orb.
## F2, F3, F11, F14: planner view audit follow-up (2026-12-07)

- Settings can hide/unhide planner items and replace or clear owned and building counts,
  including zero. It writes only the planner file. Hidden targets stay in the saved goal list
  but do not reserve parts or drive recommendations; ingredients still appear in visible recipes.
- Mastery names the subsumed frames and lists stored Helminth resources. A missing reading is
  shown separately from an empty list or zero balance.
- Resets shows standing earned against the daily cap, including opposed syndicates without
  spend recommendations. Earned standing stays unknown when the sync predates the reset.
  Manual checklist marks persist in the planner file for that activity's reset period and can be
  undone; completion observed from inventory takes precedence. Glast shows nine weeks of UTC
  reroll dates when the timer is known, without predicting bonuses. Items with unknown balances
  stay in the existing separate sale section, not in Buy now.
- Built the frontend and inspected Settings, the Planner goal editor, Mastery and Resets in
  Chromium with synthetic IPC responses. No real account data or game session was used.
- `cargo fmt --all --check` and `pnpm check` passed, as did tests (273 passed, 9 ignored) and
  Clippy for `app-core`, `completion`, `planner-resets`, `planner-state` and `progression`.
  `cargo test --workspace` and
  `cargo clippy --workspace --all-targets -- -D warnings` both stopped at `gdk-sys` because this
  orb lacks the `gdk-3.0` development library (`sudo apt install libgtk-3-dev` on Debian/Ubuntu).
  Native Tauri verification remains open; see `packaging/README.md` for the full prerequisites.
## F9 and F10: goal-aware cards and Foundry claims (2026-12-07)

- F10: The Foundry and Orbiter cards read the same Foundry view as `FoundryPanel`. They show
  finished builds before what to start. Known deadlines turn into claim advice on the overlay's
  clock while the card is open, without an inventory refresh. A missing deadline is not a claim.
  A claim or a new build still needs a new stored snapshot to be reflected.
- F9: The host and client EE.log fixtures contain no reactant pickup count. The mission card
  says "collect reactant to open it" without a number. No new game reads.
- F9: TAKE follows the first goal that the reward serves, with completion last. NEXT and the
  picker keep F5's priority plan for part goals. When Max Value is on the list, they use the
  Wishlist's expected value at held refinements in the chosen currency, including relics that
  don't drop a missing part. The overlay reranks when the price or ducat table arrives or changes.
  These changes do not alter reward, NEXT, or picker timing. F8's fissure ranking is unchanged.
- Fixture tests failed before the fixes and pass after them. The native card renderer was checked
  at 1080p using the replayed cards. A live game test is still open.
- `cargo fmt --all --check` and `pnpm check` passed. Clippy and tests passed for `app-core`,
  `overlay-contexts`, `foundry`, `wishlist`, and `relic-planner` (337 tests passed, 5 ignored).
  `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` both stopped
  at `gdk-sys`: `pkg-config` could not find `gdk-3.0`. On Debian, the missing development package
  is available via `sudo apt-get install --no-install-recommends libgtk-3-dev`.
