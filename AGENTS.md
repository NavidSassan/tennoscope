# AGENTS.md: Warframe companion (branch `feat/planner`)

This is a worktree of NavidSassan/tennoscope, a fork of Deftera186/tennoscope (Rust + Tauri +
TypeScript). Branch `feat/planner` sits on `feat/store-foundry-builds` (upstream PR #36: Foundry
`pending` column, schema v6). Keep PR #36 itself unchanged.

## Read first, in this order

1. `docs/companion/requirements.md`: the goal, ground rules, data sources and features F1–F17.
   This is the spec.
2. `docs/companion/review-notes.md`: amendments. Respect them as constraints until the player
   rejects one.
3. `CONTRIBUTING.md`: upstream's rules and the four checks.
4. `docs/research/`: upstream's own findings (reward screen, EE.log, memory reader). Read the
   relevant file before touching that area.

## Reference implementation (read-only, never edit)

`~/src/tennoscope-navid/planner/` (branch `tracker`) is Dominik's working Python layer: about
7,800 lines and 263 tests. It runs live on this machine, as the overlay daemon and through
`~/warframe-planner`. Use it as the behaviour reference and port its fixtures
(`planner/tests/fixtures/`) into Rust parity tests. Its `AGENTS.md` lists the traps it already
solved. Never edit, restart or kill anything in it. Navid's `sets.py`/`relics.py` live on his
machine; their behaviour is described in the requirements.

## Hard rules (account safety and the player's requirements)

- **Nothing that could get the account banned.** Read-only everywhere. No input automation, no
  writes to the game, and no memory reads beyond what Full mode already does.
- **Multiplayer first.** Every feature works as host and as client, in public squads and
  radshares. Nothing may stall the game or touch its networking. Overlay and polling: under 1% CPU,
  no blocking I/O on the UI thread.
- **Never refresh the inventory on a timer**, and never mid-mission until F15 clears it.
- **Other players' names and IDs**: discard on read. Never log, store, commit or send them.
  Fixtures use placeholders (`TestTenno`, `SquadmateB`, ids `aaaaaaaaaaaaaaaaaaaa000N`).
- **No desktop notifications.** Use overlay cards.
- **Overlay placement:** never top-right (minimap). Also avoid top-left (objective), bottom-right
  (abilities), bottom-left (chat) and the centre. Scale by screen height (1080 = 1.0). Hide when
  Warframe isn't focused. Clicks pass through.
- **The real TennoScope data dir is off limits for dev builds.** The installed app is upstream
  0.14.0 (rpm `tenno-scope`, schema v5; audited 2026-12-06). A dev build with a newer schema
  would migrate it, and the installed app would then refuse the database. Run dev builds isolated:
  `XDG_DATA_HOME=/var/tmp/tennoscope-dev pnpm tauri dev`. Read the real
  `~/.local/share/io.github.deftera186.tennoscope/` only through a copy, and never touch the
  `market_credential` table.
- **Wiki content** is CC BY-NC-SA: fetch at runtime, cache locally, credit it. Never commit or
  bundle it.
- **Never install system packages or use sudo.** If something is missing, stop and write the
  exact command in your report.
- **Never push, open PRs or file issues.** Upstream work is prepared as local `pr/<topic>`
  branches from `upstream/main`, with a drafted issue/PR text in `docs/companion/upstream/`.

## Workflow

- Tests first. Conventional Commits, lowercase subject. Comments explain why.
- Every commit passes: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  `cd app && pnpm check`. Live tests stay `#[ignore]`d.
- One feature per branch off `feat/planner` (`feat/planner-f1-item-graph`, ...), merged back
  with `--no-ff` once green. Parallel agents work in separate worktrees under
  `~/src/tennoscope-wt/<branch>`, never in this directory or in `~/src/tennoscope-navid`.
- Planner state goes in its own versioned file, never in `tennoscope.sqlite3` (F3).
- Name every new network host on the access screen and in the README.
- Record progress in `docs/companion/STATUS.md`: per feature, what was done, which checks passed,
  what's open, and anything marked *(verify)* that you settled, with the evidence.
