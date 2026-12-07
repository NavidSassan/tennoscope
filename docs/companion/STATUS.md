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
