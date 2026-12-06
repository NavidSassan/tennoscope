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

## F14. Resets, standing and vendors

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
- On rebase onto F2, F3 and F8: the weekly decoder and its F3 migration, the `reset_mark`
  migration, the switch from `report::world_from_warframestat` to F8's typed `now-feed` world,
  the conversion into F1's `Source::Vendor`, and the hosts in F1's list.
- The Tauri command and the Resets view.
