# Warframe companion: goal and requirements

2026-12-06 · This document stands on its own. The background, covering upstream TennoScope, Navid's fork and Dominik's Python tool, is in the status report "Warframe planner: where things stand and what to build".

✅ means checked in the code or against the live service on 2026-12-06. *(verify)* marks details nobody has checked yet. A ticked box means TennoScope 0.14.0 already does it.

Review notes with proposed amendments are in [review-notes.md](review-notes.md). Where they conflict with this file, the player decides.

## Goal

One app tells you **what to do next in Warframe**, for anything in the game: what to run, which card to pick, what to build, buy, sell, level and spend. With it, you never need the in-game inventory, the wiki or warframe.market to decide.

- **App:** TennoScope, extended in Navid's fork. Pieces useful to every player are upstream candidates: proposals only, filed only with explicit permission.
- **Data:** your real inventory and the live game.
- **Safety:** it only reads. It never plays for you.

## The finished product

- **Warframe starts:** TennoScope starts too and syncs. The Orbiter line shows, for example: *"Axi Survival fissure, 41 min left: Axi S21 Radiant, 64% for a part you need · Baro has Primed Chamber, which you lack · Gauss Prime is ready in the Foundry."*
- **Relic picker:** your relics are ranked for your goal.
- **In a mission:** the overlay shows what the equipped relic can drop that you need.
- **Reward screen:** the best of the four cards for your goal is highlighted.
- **After the mission:** you see what changed and the next run.
- **Planner tab:** every item you're missing, each with its cheapest route, such as *"12p · ~9 runs of Axi S21 · 1 Aya at Varzia · 3 days of Dojo research"*.
- **Every week:** a checklist of resets you haven't done, and the standing you're about to waste.

## Ground rules for every feature

- [ ] Read-only. Never write to the game or automate input, and never read more process memory than Full mode already does.
- [ ] Respect TennoScope's access modes. Each feature states the lowest mode it needs and stays hidden below it.
- [ ] Never store, show or send other players' names or IDs.
- [ ] Match items by internal game path (`/Lotus/...`), never by display name.
- [ ] Cache every data source locally, show when it was last updated, and keep working offline from the cache.
- [ ] Never refresh the inventory on a timer. At most once per mission, and only after F15 clears it.
- [ ] Keep planner state in its own file, not in `tennoscope.sqlite3`.
- [ ] Never bundle wiki content. Fetch it at runtime and credit it (see Data sources).
- [ ] No upstream issues or PRs without explicit permission. Anything every TennoScope user benefits from is marked "Upstream candidate" and prepared locally.
- [ ] Write tests first and use Conventional Commits. Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `pnpm check`.
- [ ] Name every new network host on the access screen and in the README.
- [ ] Linux under Wine/Proton only: no Windows work or testing in the fork, and no Steam Deck target. Anything prepared for upstream must still pass upstream's Windows CI. OCR reads only the English game client.

## Data sources

| Source | What it gives | Status | Terms and limits | Features |
| --- | --- | --- | --- | --- |
| **Warframe inventory endpoint** (`mobile.warframe.com`) | Your account | Used ✅ for equipment, resources, blueprints, Foundry builds, mods and ranks, XP. Not read yet: MR, standing, star chart, intrinsics, Helminth *(verify field names)* | Full mode only; read-only; no timer | F2, all |
| **EE.log** | Which screen is open, when the reward screen opens and closes, the squad's relics, your own relic roll | Used ✅ for the reward screen | Holds other players' names: discard them on read | F9, F15 |
| **Screen OCR** (Tesseract) | Reward cards, Ducat Kiosk | Used ✅ | English client only | F9 |
| **WFCD items** (`api.warframestat.us/items`) | Community item catalog: components, recipes, relic rewards, drops | Used ✅, but relic rewards by name only | Community data *(verify licence)* | F1 |
| **DE Public Export** (`content.warframe.com/PublicExport`) | DE's official game data: `ExportRecipes`, `ExportRegions` (star chart nodes), `ExportRelicArcane`, `ExportUpgrades`, `ExportWarframes`, `ExportWeapons`, `ExportSentinels`, `ExportKeys` (quests), `ExportSortieRewards`, `ExportDrones` and more | Not used; reachable ✅ | Official; changes with every patch | F1 |
| **Official drop tables** (`warframe.com/droptables`, parsed at `drops.warframestat.us/data/all.json`) | Mission rotations, relic odds per refinement, enemy drops, bounty rewards | Not used; reachable ✅ | Official source; the parse is community-run | F1, F5, F6 |
| **Worldstate** (`api.warframestat.us/pc`, parsed from DE's live feed) | Fissures, Baro, Varzia, invasions, Circuit choices, Archon Hunt, Steel Path, Nightwave, sortie, bounties, Darvo, arbitration, Kuva, cycles, calendar, events | Not used; all these fields present ✅ | DE's raw feed returned 403 from this test machine; try it from a home connection | F8, F14 |
| **warframe.market API** (v2) | Live orders, price statistics, your own orders, riven auctions | Used ✅ for your orders. Items carry `gameRef`, the internal path ✅, so matching by path works | Rate-limited; TennoScope already handles 429 ✅ | F6, F13 |
| **relics.run** | A daily plat price for every tradeable item | Used ✅ for Collection prices | One or two days behind | F6, F13 |
| **Warframe wiki** (`wiki.warframe.com`) | Acquisition text, vendor offers, mechanics, structured Lua data modules (such as `Module:Weapons/data` ✅) | Not used upstream; Dominik's tool uses it | **CC BY-NC-SA 3.0** ✅. The non-commercial clause conflicts with GPL: fetch on the player's machine, cache, credit, never ship it | F6, F14 |
| **The player** | Goals, wishlist, manual corrections | — | Stays local | F3 |

**Which source wins:** the inventory decides what you own. DE's Public Export and drop tables decide game facts, then WFCD, then the wiki. The worldstate decides what's available now. warframe.market and relics.run decide prices.

## Features in build order

The order follows what each feature needs:

1. **Phase A:** data.
2. **Phase B:** a core planner that replaces both Python tools.
3. **Phase C:** the live game and the overlay.
4. **Phase D:** the rest of the game.
5. **Phase E:** the risky and optional parts.

### Phase A: data foundation

### F1. Item graph: every item, recipe and source

**Why:** every plan answers two questions: what am I missing, and where do I get it? Today TennoScope only knows a relic's rewards by name ✅. **Upstream candidate.**

- [x] Download and cache the WFCD catalog
- [ ] Relic rewards with rarity and chance at Intact, Exceptional, Flawless and Radiant
- [ ] A vaulted flag per relic, and (V) per part when only vaulted relics drop it
- [ ] Mission sources: node, mission type, rotation and chance. Also bounty stages and enemy drops
- [ ] Recipes with every ingredient: sub-components, equipment used as an ingredient (2× Bronco Prime for Akbronco Prime), credits and build time *(verify that* *`ExportRecipes`* *carries both)*
- [ ] Non-drop sources as typed records, each with its cost: Market, Dojo research, syndicate offering (standing and rank), vendor (currency), Baro, Varzia, quest, invasion, Circuit, Nightwave, Kuva, Tenet and Coda *(verify the list is complete)*
- [ ] A documented merge rule (DE's export wins over WFCD), tested on real conflicts
- [ ] Index everything by internal path; use display names only in the UI
- [ ] Tests on fixtures cut from the real exports

**Done when:** for any item path, the app lists its full recipe tree and every source with odds or cost.

### F2. Account model: read the rest of the inventory

**Why:** MR, standing, the star chart, intrinsics and the Helminth unlock most of Phase D. **Upstream candidate.**

- [x] Equipment, resources, blueprints, Foundry builds, mods and ranks, XP
- [ ] A count of copies building in the Foundry, per blueprint (upstream PR #36, open)
- [ ] Mastery Rank and total mastery XP
- [ ] Standing and rank per syndicate, and standing earned today against the daily cap
- [ ] Star chart and Steel Path: completed nodes
- [ ] Intrinsics (Railjack, Drifter)
- [ ] Helminth: subsumed Warframes and stored resources
- [ ] Currencies identified by path: Void Traces, Aya, Regal Aya, ducats and vendor tokens
- [ ] Completion time per Foundry build
- [ ] Every new field nullable, with "unknown" kept apart from zero, as upstream does for its equipped count

**Done when:** each field appears after a sync, and the migration tests pass.

### F3. Planner state

**Why:** goals, the wishlist and history need storage that never conflicts with upstream's database. Upstream owns `tennoscope.sqlite3`'s schema versions (#36 already takes v6, and local-store refuses any version it doesn't know), so a fork-only version would claim a number upstream later uses for something else and the fork could no longer follow upstream's migrations. **Upstream:** fork.

- [ ] Its own SQLite file next to `tennoscope.sqlite3`, with its own schema version and migrations
- [ ] Goals stored as a prioritised list, so G1–G3 are a one-entry list and the wishlist (F17) needs no rewrite
- [ ] A snapshot of counts per sync, for "since last session"
- [ ] Settings: sources toggle, scoring model, hidden items
- [ ] Manual corrections, replacing `foundry.txt`

**Done when:** deleting the file resets only the planner, and TennoScope's database is untouched.

### Phase B: core planner (replaces both Python tools)

### F4. Completion engine

**Why:** this is the "which set is closest to done" answer, ported from `sets.py`.

- [ ] A state per item: not started, some parts, all parts, building, built or mastered
- [ ] Parts count as owned whether built or still a blueprint, including copies building in the Foundry
- [ ] Missing parts and missing resources per set, credits included
- [ ] Filters by type (Warframes, primaries, secondaries, melee, archguns, archmelee, archwings, pets, sentinels, misc) and by Prime or non-Prime
- [ ] Sets sorted by owned over needed parts, then fewest missing
- [ ] The same output as `sets.py` on the recorded database copies

**Done when:** that comparison passes in CI.

### F5. Relic and refinement planner

**Why:** this is "which relic to run, at which refinement", ported from `relics.py` and Dominik's scoring.

- [ ] A relic's chance is the summed chance of the parts you need, at each refinement
- [ ] Trace plan:
  - Costs 25, 50 and 100 traces from Intact; refining an already refined relic costs the difference.
  - Greedy by chance gained per trace, (V) parts first, within the traces you own.
- [ ] Advice per relic: "refine to X", "later" or "no"
- [ ] Goals:
  - G1: game completion.
  - G2: a specific target.
  - G3: the next new Warframe or weapon of a type.
- [ ] Optional scoring: weighted by plat, ×1.5 for a started set and ×2 for the last missing part
- [ ] Squadmates' relics ignored when ranking what to run
- [ ] The same ranking as `relics.py` and Dominik's tool on the same data

**Done when:** both comparisons pass.

### F6. Source planner: the cheapest route to every missing item

**Why:** this takes planning past Prime farming to anything in the game.

- [ ] Every route for each missing item:
  - Farm: expected runs = 1 ÷ chance, by rotation.
  - Buy: the lowest live sell order, plus the daily price.
  - Baro or Varzia: ducats or Aya, only while in stock.
  - Standing: syndicate offerings.
  - Research or build time.
- [ ] One summary line per item, such as "12p or ~9 runs". (V) parts flagged as buy candidates
- [ ] A sources toggle: relics only, or everything
- [ ] Wiki acquisition text as a fallback where no structured source exists: fetched at runtime and credited
- [ ] Resources and credits counted in every route

**Done when:** every missing item in the account shows at least one route, or is flagged as having no known source.

### F7. Planner tab

**Why:** the first thing a player uses (O1 in Navid's plan).

- [ ] A goal picker and the goal list
- [ ] Views for sets, relics, refining and routes
- [ ] Data freshness per source
- [ ] Each view readable in about 15 seconds
- [ ] Navid's scripts retired

**Done when:** Navid and Dominik use it instead of their scripts for a week.

### Phase C: live game

### F8. "Now" feed from the worldstate

**Why:** many things are only possible now: fissures, Baro, invasions and weekly rotations.

- [ ] Fetch every few minutes, cache, and count timers down locally
- [ ] Fissures ranked by your relics' value for the goal × mission speed, preferring Omnia on ties. Include Steel Path fissures and Void Storms
- [ ] Baro and Varzia stock matched against your needs and the ducats or Aya you hold
- [ ] Invasions that pay out parts you need
- [ ] Circuit weekly choices matched against Warframes and Incarnons you lack
- [ ] Archon Hunt, Steel Path, Nightwave, sortie, Darvo, arbitration and bounties matched against your needs
- [ ] Optional desktop notifications

**Done when:** the feed shows only entries that serve the goal, each with its time left.

### F9. Overlay contexts

**Why:** this is how you avoid alt-tabbing. Ports Dominik's overlay into TennoScope's overlay system.

- [x] Reward screen: values and owned or missing marks per card. Ducat Kiosk overlay
- [ ] Detect the current screen from EE.log: relic picker, in mission, reward screen, Orbiter, Foundry, loading
- [ ] Reward screen: highlight the best of the four cards for the goal (O2)
- [ ] After the reward screen: the next relic to run (O3)
- [ ] Relic picker: your relics ranked, Omnia fissures marked "any era"
- [ ] In mission: what the equipped relic can drop that you need, and the reactant
- [ ] Orbiter: the NOW line from F8
- [ ] Placement:
  - Never top-right, where the minimap is.
  - Scaled to the screen height.
  - Hidden on alt-tab.
  - Clicks pass through.
- [ ] Dominik's Python overlay retired

**Done when:** a full fissure run on Linux needs no alt-tab.

### F10. Foundry manager

- [ ] A notification when a build is ready
- [ ] The next builds, split into ready and short on resources
- [ ] The total resource shortfall across near-complete builds, each with where to farm it (F6)
- [ ] "The next three missions cover X"

**Done when:** the Foundry never sits idle without the app saying what to start.

### Phase D: the rest of the game

### F11. Mastery and progression

- [x] Mastery tab, unmastered items first
- [ ] MR progress: XP to the next rank and XP left per category
- [ ] "Owned but not mastered: level these"
- [ ] Star chart and Steel Path nodes not done, with the mastery XP each gives
- [ ] Intrinsics progress
- [ ] Modular items (Zaws, Kitguns, Amps, K-Drives, MOAs, Hounds), counted by the parts that give mastery *(verify the rules)*
- [ ] Helminth: what's subsumed, what to feed next, and "don't sell this frame, it isn't subsumed yet"
- [ ] Incarnon adapters owned and evolved *(verify the data)*
- [ ] Quests not done (`ExportKeys`)

**Done when:** every mastery source in the game shows done or not done.

### F12. Mods and arcanes

- [ ] Missing mods, with augments for your Warframes first, each with sources
- [ ] Equipped mods not at max rank, with the Endo and credits to finish them
- [ ] Arcanes: copies held toward max rank
- [x] Copies worth selling: the 2+ copies, unequipped, unranked and minimum price filters

### F13. Economy

- [x] Collection prices, Ducat Kiosk, managing your warframe.market orders
- [ ] Sell list: spare Prime parts no goal needs, with sell vs ducats
- [ ] Buy list: goal items cheaper to buy than to farm, with live lowest orders
- [ ] Liquidity per item: open orders and recent volume
- [ ] A trade ledger *(verify a source: inventory diffs or market history)*
- [ ] Rivens: owned rivens with auction prices

### F14. Resets, standing and vendors

- [ ] Standing cap left per syndicate today, and what to spend full standing on (relic packs, mods)
- [ ] Void Trace cap warning: near the cap, spend rather than save *(verify the cap formula)*
- [ ] A weekly checklist: Archon Hunt, Steel Path, Nightwave, Circuit, sortie, Netracells, Archimedea and similar, marked done where the data allows
- [ ] Rotating vendors: Teshin, the Circuit and Ergo Glast, including a 9-week forecast *(verify which ones the live feed lacks)*
- [ ] "Buy now with what you hold" across vendors

### Phase E: risky or optional

### F15. Pick detection and checking after the mission

**Gate:** none of this starts until the first two items are done.

- [ ] Find why "Refresh inventory" lags the game mid-mission
- [ ] Finish the live tests:
  - Which card was picked on reward screen 3.
  - The inventory difference after the mission.
  - A deliberate pick of a squadmate's card.
  - What you receive when you don't pick.
- [ ] O4: read your own name under a card just before the screen closes; fall back to your own relic roll
- [ ] O5: one inventory refresh after the mission, compared with the picks; warn on a mismatch
- [ ] Discard every other name the moment it's read

### F16. Duo planner

**Why:** when Navid and Dominik play together, running a relic both need parts from doubles their chances.

- [ ] Export the parts you need as item paths only, with no names or IDs
- [ ] Import your partner's list
- [ ] Rank relics by combined value, and propose who takes which card

### F17. Wishlist mode and max efficiency

- [ ] G5: the goal list in priority order, G1 as the fallback, and a finished target leaves the list
- [ ] G4: plat, ducats or both per run, selectable

## Dropped on purpose

- OCR of the profile mastery page: F2 reads the same data from the inventory.
- OCR of the mission objective panel: only if EE.log can't say what's needed.
- Anything that writes to the game, automates input or reads more process memory than Full mode.

## Open decisions

- [ ] G4: plat, ducats, or selectable?
- [ ] Plat-weighted scoring: a G1 option or its own goal?
- [ ] Wishlist as the default mode when F7 ships, or only after F17?
- [ ] Duo planner: build it?
- [ ] Is runtime wiki fetching acceptable in the fork, given its non-commercial licence?
- [ ] Who ports the overlay (F9), and when does each Python tool retire?
