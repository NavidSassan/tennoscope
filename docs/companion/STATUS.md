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
