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
