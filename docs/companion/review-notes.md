# Review notes on requirements.md

2026-12-06. Proposed amendments from a review against the code, the live data and an audit of the
Python reference layer. The player has the final say on each one. Until one is accepted, treat it as
a constraint to respect, not a change to the scope.

## Amendments

1. **Multiplayer is the top requirement.** Add a ground rule: every feature works in a squad, as
   host and as client, in public groups and in radshares. Nothing may stall the game or touch its
   networking.
   - EE.log differs between host and client. As host, the reward lines may cover every player,
     so "your own relic roll" is ambiguous (unverified).
   - The Python `eelog.py` already separates the two cases, and its fixtures cover the client and
     a synthetic host.
   - Give the overlay and any polling a budget: under 1% CPU, no blocking I/O on the UI thread.
2. **No desktop notifications.** The player rejected them as too big. Drop the F8 item
   "Optional desktop notifications" and the F10 "notification when a build is ready"; use overlay
   cards instead.
3. **Squad relics: show them, don't rank by them.** F5 ignores squadmates' relics when ranking
   what to run, which is right. The picker card still shows the squad's relics, and a radshare
   mode is useful. That keeps F5 consistent with F16.
4. **Gear XP is not stored today.** TennoScope decodes `XPInfo` into its mastery facts but never
   writes it to the database; `rank`, `max_rank` and `equipped` are NULL for every
   frame/weapon/companion row. Mark the F2 line "mods and ranks, XP" as mods only. Gear XP needs
   an upstream change (persist XP per item, stacked on #36's schema).
5. **F2 depends on upstream.** The maintainer's privacy stance makes a raw inventory dump
   unlikely to be merged. Propose a narrow allowlist of account sections instead (PlayerLevel,
   Missions, PlayerSkills, Affiliations, InfestedFoundry, currencies), each nullable. Fallback if
   the PRs stall: carry them in the fork; the planner degrades gracefully when fields are missing.
6. **F9 is the riskiest item.** The Python overlay is a native Wayland layer-shell surface: it
   sits above fullscreen games, passes clicks through and never takes focus. TennoScope's overlay
   is a Tauri window built around X11 and KWin. On Hyprland and other wlroots compositors, a Tauri
   window cannot reliably stay on top, pass clicks through or position itself.
   - Start F9 with a spike: does TennoScope's overlay work on Hyprland as a layer surface, or
     through XWayland, and how?
   - Keep the Python overlay as the Linux/Hyprland path until the port matches it there. Its
     retirement is a parity criterion, not a date.
7. **Wiki cache.** Fetching at runtime and crediting the wiki is right. The local cache is fine;
   it must never be committed or bundled.

## Gaps

- **Streaming readability.** The player streams through Sunshine to an NVIDIA Shield. Cards must
  stay readable at TV distance after 4:2:0 compression. The current 15px body text at 1080p is
  on the small side.
- **Collection items:** Lich/Sister weapon collection, progenitor elements and bonus %, and Archon
  shards. F11 covers the Helminth but not shards.
- **The Python layer as the reference.** `~/warframe-planner` (branch `tracker`, `planner/`) is
  about 7,800 lines with 263 tests and sanitized real-log fixtures: host/client picker timings,
  squad joins and Omnia fissures. Port its fixtures into Rust parity tests instead of rediscovering
  the edge cases. Its audit findings already cover these traps:
  - match parts by path;
  - built Component vs Blueprint ids;
  - nested masterables (Vasto Prime in Akvasto Prime);
  - duplicate catalog names (Grimoire);
  - Beginner mod variants;
  - Varzia naming;
  - stale caches;
  - DB locking: TennoScope writes with DELETE+INSERT under a rollback journal. Keep read
    transactions to milliseconds.

## Recommended answers to the open decisions

- **G4:** selectable (plat for buying, ducats for Baro).
- **Plat-weighted scoring:** an option within G1, not its own goal.
- **Wishlist:** only after F17. Ship G1–G3 first.
- **Duo planner:** yes, after F8. Cheap once item paths are exchanged.
- **Wiki fetching in the fork:** acceptable as runtime-fetch-plus-credit; never bundled.
- **Overlay port:** decided by the F9 Hyprland spike (amendment 6).
