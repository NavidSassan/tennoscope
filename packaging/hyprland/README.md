# Planner cards over the game on Hyprland

On Hyprland and other wlroots compositors a Tauri window cannot stay above a fullscreen game, pass
clicks through or place itself. TennoScope therefore writes the one planner card to show to
`overlay-feed.json` in its data directory, and `tennoscope_overlay.py` draws it as a layer-shell
surface.

It reads that one file and asks Hyprland which window is focused. It never reads the game, its
log or its memory, never takes focus, passes every click through, and uses no network.

## Run it

It needs `python3-gobject`, GTK 3 and `gtk-layer-shell` (the `GtkLayerShell` typelib).

```bash
python3 packaging/hyprland/tennoscope_overlay.py
```

- `--feed PATH` reads another feed, for a TennoScope with its own data directory.
- `--always` draws without asking Hyprland whether Warframe is focused, to try it out.

TennoScope writes the feed only while Warframe runs and the access mode is Overlay or Full.

## Where the cards go

Margins and widths are fractions of the screen height, so 1080p is scale 1.0. The table is
`SLOTS` and `SLOT_OF_KIND` in the script.

| Card | Slot | Why |
| --- | --- | --- |
| Relic picker | right edge, 29% down | The picker's tabs, refinement filter and search box are top-centre and its grid fills the left 60% |
| Orbiter | bottom centre | The ESC menu's squad bar and loadout lists fill the top |
| In mission, equipped relic | left edge, below the objective | As the feed asks |
| Loading, reward, next relic, Foundry | top centre, 7.5% down | As the feed asks |

No slot is in the top-right corner, where the minimap is.

## Tests

```bash
python3 -I -m unittest discover -s packaging/hyprland
```
