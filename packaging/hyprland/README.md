# Planner cards over the game on Hyprland and Sway

TennoScope starts its native Wayland drawer on Hyprland or Sway when it writes
`overlay-feed.json` in Overlay or Full access mode. Open TennoScope as usual. No Python script,
wrapper, additional library, or font installation is needed. If you used the old Python overlay,
disable its autostart so it does not draw a second card or start a second copy of TennoScope.

The drawer reads only the feed and the compositor's focus information. It draws one card on
the game's output with no keyboard focus and an empty input region, so clicks pass through.
It hides when another window is focused, when the feed has no card, or when the feed is more
than 15 seconds old. The drawer stops when TennoScope exits.

## Where the cards go

Margins and widths scale with the output height: 1080p is scale 1.0.

| Card | Slot | Why |
| --- | --- | --- |
| Relic picker | right edge, 29% down | The picker's tabs, refinement filter and search box are top-centre and its grid fills the left 60% |
| Orbiter | bottom centre | The ESC menu's squad bar and loadout lists fill the top |
| In mission | left edge, below the objective | As the feed asks |
| Equipped relic, loading, reward, Foundry | top centre, 7.5% down | As the feed asks |
| Next relic | right edge or top centre | The right slot keeps the picker clear when the card arrives early |

No slot is in the top-right corner, where the minimap is.

## Preview and test from source

To draw a live sample feed without Warframe in focus, run:

```bash
cargo run -p overlay-drawer --example draw -- --feed /path/to/overlay-feed.json --always
```

`--always` uses the first output and skips the compositor's focus check. It still needs Wayland
and layer-shell, and still hides missing and stale cards. Omit `--always` to use normal focus and
output selection. Other compositors hide the card in normal mode.

```bash
cargo test -p overlay-drawer
```
