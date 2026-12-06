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
