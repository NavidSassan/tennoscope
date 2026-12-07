#!/usr/bin/env python3
"""Draws TennoScope's planner cards over Warframe on Hyprland (and other wlroots compositors).

TennoScope writes the one card to show to `overlay-feed.json` in its data directory. A Tauri
window cannot sit above a fullscreen game on Hyprland, so this small layer-shell program draws
that card instead. It only reads that file and asks Hyprland which window is focused: it never
reads the game, its log or its memory, never takes focus, and passes every click through.

Needs python3-gobject, GTK 3 and gtk-layer-shell (the `GtkLayerShell` typelib).

    tennoscope_overlay.py [--feed PATH] [--always]

`--always` draws without asking Hyprland whether Warframe is focused (for trying it out).
"""

import json
import os
import socket
import sys
import threading
import time

FEED_VERSION = 1
FEED_FILE = "overlay-feed.json"
APP_ID = "io.github.deftera186.tennoscope"
# TennoScope rewrites the feed at least every 5 s while it is live.
STALE_AFTER = 15.0
GAME_CLASS = "steam_app_230410"
POLL_MS = 500

KINDS = ("picker", "equipped", "loading", "mission", "orbiter", "foundry", "reward", "next")

# Where each kind of card goes, as fractions of the screen height (1080 = 1.0 scale). A kind not
# listed here goes where the feed's `surface` says. Measured on 2560x1440 screenshots:
# - the relic picker's tabs, refinement filter and search box sit under the top-centre slot, and
#   its grid fills the left 60%, so its card goes to the right edge below the minimap's corner;
# - the ESC menu's squad bar and loadout lists fill the top of the Orbiter, so the Orbiter card
#   goes to the bottom centre, between the chat and the abilities, and narrow enough to fit
#   between the menu's list and its Nightwave widgets.
SLOT_OF_KIND = {"picker": "right", "orbiter": "bottom"}
SLOTS = {
    "top": {"top": 0.075, "max_width": 0.85},
    "left": {"top": 0.445, "left": 0.022, "max_width": 0.40},
    "right": {"top": 0.29, "right": 0.06, "max_width": 0.60},
    "bottom": {"bottom": 0.04, "max_width": 0.55},
}


def feed_path():
    data = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")
    return os.path.join(data, APP_ID, FEED_FILE)


def read_card(path, now):
    """The card a live feed asks for: {"kind", "surface", "title", "rows": [(label, markup)]}.

    None when there is nothing to draw: no file, a half-written file, a feed version this reader
    does not know, a feed TennoScope stopped writing, or no card."""
    try:
        with open(path, encoding="utf-8") as handle:
            feed = json.load(handle)
    except (OSError, ValueError):
        return None
    if not isinstance(feed, dict) or feed.get("version") != FEED_VERSION:
        return None
    written_at = feed.get("written_at")
    if not isinstance(written_at, (int, float)) or now - written_at > STALE_AFTER:
        return None
    card = feed.get("card")
    if not isinstance(card, dict):
        return None
    rows = [
        (str(row.get("label", "")), str(row.get("markup", "")))
        for row in card.get("rows") or []
        if isinstance(row, dict)
    ]
    if not rows:
        return None
    return {
        "kind": str(card.get("kind", "")),
        "surface": str(card.get("surface", "top")),
        "title": str(card.get("title", "")),
        "rows": rows,
    }


def placement(kind, surface, width, height):
    """Margins in pixels for a card of this kind: `top` or `bottom`, `left` or `right` (None =
    not anchored to that edge; neither left nor right = centred) and the widest it may get."""
    name = SLOT_OF_KIND.get(kind) or (surface if surface in SLOTS else "top")
    slot = SLOTS[name]

    def px(edge):
        return int(slot[edge] * height) if edge in slot else None

    max_width = int(slot["max_width"] * height)
    if px("left") is None and px("right") is None:
        # A centred card stays in the middle half: the corners belong to the game's HUD.
        max_width = min(max_width, width // 2)
    return {
        "slot": name,
        "top": px("top"),
        "bottom": px("bottom"),
        "left": px("left"),
        "right": px("right"),
        "max_width": max_width,
    }


def hypr(command):
    """One Hyprland IPC request, as JSON. None when Hyprland is not there or does not answer."""
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    signature = os.environ.get("HYPRLAND_INSTANCE_SIGNATURE")
    if not runtime or not signature:
        return None
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
            sock.settimeout(0.5)
            sock.connect(os.path.join(runtime, "hypr", signature, ".socket.sock"))
            sock.sendall(b"j/" + command.encode())
            chunks = []
            while True:
                chunk = sock.recv(65536)
                if not chunk:
                    break
                chunks.append(chunk)
        return json.loads(b"".join(chunks))
    except (OSError, ValueError):
        return None


def game_focused():
    window = hypr("activewindow")
    return isinstance(window, dict) and window.get("class") == GAME_CLASS


def game_monitor_origin():
    """Top-left corner of the monitor Warframe is on, or None."""
    clients, monitors = hypr("clients"), hypr("monitors")
    if not isinstance(clients, list) or not isinstance(monitors, list):
        return None
    game = next((c for c in clients if c.get("class") == GAME_CLASS), None)
    monitor = next((m for m in monitors if game and m.get("id") == game.get("monitor")), None)
    return (monitor["x"], monitor["y"]) if monitor else None


def poll(feed, always, now):
    """What to draw now: (card, the game monitor's origin or None), or None for nothing.

    Every read of the disk and every question to the compositor is in here, so the caller can
    run it off the GTK thread. The compositor is asked only while there is a card."""
    card = read_card(feed, now)
    if card is None:
        return None
    if always:
        return card, None
    if not game_focused():
        return None
    return card, game_monitor_origin()


INK, GOLD, FG = "rgba(9,11,16,0.86)", "#d9b45a", "#eef1f6"


def css_for(height):
    k = height / 1080

    def px(value):
        return f"{max(1, round(value * k))}px"

    return f"""
window {{ background: transparent; }}
.card {{ background-color: {INK}; border-top: {px(2)} solid {GOLD};
        border-left: 1px solid rgba(217,180,90,0.22); border-right: 1px solid rgba(217,180,90,0.22);
        border-bottom: 1px solid rgba(217,180,90,0.12);
        padding: {px(6)} {px(14)} {px(8)} {px(14)}; }}
.t, .k {{ color: {GOLD}; font-weight: 700; text-shadow: 0 0 {px(2)} rgba(0,0,0,0.95);
          font-family: "Rajdhani","Barlow Condensed","Roboto Condensed",sans-serif; }}
.t {{ font-size: {px(15)}; }}
.k {{ font-size: {px(14.5)}; }}
.v {{ color: {FG}; font-family: "Inter","Noto Sans",sans-serif; font-size: {px(18)};
      text-shadow: 0 0 {px(2)} rgba(0,0,0,0.95); }}
"""


def run(feed, always):
    import cairo
    import gi

    gi.require_version("Gdk", "3.0")
    gi.require_version("Gtk", "3.0")
    gi.require_version("GtkLayerShell", "0.1")
    from gi.repository import Gdk, GLib, Gtk, GtkLayerShell

    window = Gtk.Window()
    GtkLayerShell.init_for_window(window)
    GtkLayerShell.set_layer(window, GtkLayerShell.Layer.OVERLAY)
    GtkLayerShell.set_keyboard_mode(window, GtkLayerShell.KeyboardMode.NONE)
    GtkLayerShell.set_exclusive_zone(window, -1)
    GtkLayerShell.set_namespace(window, "tennoscope-overlay")
    window.set_app_paintable(True)
    visual = window.get_screen().get_rgba_visual()
    if visual:
        window.set_visual(visual)
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    box.get_style_context().add_class("card")
    window.add(box)
    # An empty input region: every click goes to the game.
    window.connect(
        "realize", lambda *_: window.get_window().input_shape_combine_region(cairo.Region(), 0, 0)
    )
    provider = Gtk.CssProvider()
    Gtk.StyleContext.add_provider_for_screen(
        window.get_screen(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
    )
    state = {"shown": None, "height": None}

    def monitor(origin):
        display = Gdk.Display.get_default()
        for index in range(display.get_n_monitors()):
            candidate = display.get_monitor(index)
            geometry = candidate.get_geometry()
            if origin is None or (geometry.x, geometry.y) == origin:
                return candidate
        return display.get_monitor(0)

    def label(markup, css_class):
        widget = Gtk.Label(xalign=0, valign=Gtk.Align.BASELINE)
        widget.set_markup(markup)
        widget.set_single_line_mode(True)
        widget.get_style_context().add_class(css_class)
        return widget

    def draw(card, origin):
        target = monitor(origin)
        geometry = target.get_geometry()
        slot = placement(card["kind"], card["surface"], geometry.width, geometry.height)
        key = (card["kind"], card["surface"], card["title"], tuple(card["rows"]), geometry.width,
               geometry.height)
        if key == state["shown"]:
            return
        state["shown"] = key
        if state["height"] != geometry.height:
            state["height"] = geometry.height
            provider.load_from_data(css_for(geometry.height).encode())
        GtkLayerShell.set_monitor(window, target)
        for edge, name in (
            (GtkLayerShell.Edge.TOP, "top"),
            (GtkLayerShell.Edge.BOTTOM, "bottom"),
            (GtkLayerShell.Edge.LEFT, "left"),
            (GtkLayerShell.Edge.RIGHT, "right"),
        ):
            GtkLayerShell.set_anchor(window, edge, slot[name] is not None)
            GtkLayerShell.set_margin(window, edge, slot[name] or 0)
        k = geometry.height / 1080
        for child in box.get_children():
            box.remove(child)
        if card["title"]:
            box.pack_start(label(GLib.markup_escape_text(card["title"]), "t"), False, False, 0)
        grid = Gtk.Grid(valign=Gtk.Align.START)
        grid.set_column_spacing(int(14 * k))
        grid.set_row_spacing(int(3 * k))
        grid.set_margin_top(int(3 * k))
        key_chars = max(len(row_label) for row_label, _ in card["rows"])
        # The value column takes what the slot leaves after the label column, the column gap
        # and the padding. GTK counts a character of the 18 px value font as about 10.6 px.
        value_px = slot["max_width"] - (key_chars * 9 + 14 + 30) * k
        chars = max(12, int(value_px / (10.6 * k)))
        # Every slot but the top one is narrow: a long row wraps onto a second line there
        # instead of losing its end.
        wraps = slot["slot"] != "top"
        for index, (row_label, markup) in enumerate(card["rows"]):
            grid.attach(label(GLib.markup_escape_text(row_label), "k"), 0, index, 1, 1)
            value = label(markup, "v")
            # An ellipsized label asks for almost no width on its own: ask for the text's
            # length, up to the slot's limit.
            value.set_width_chars(min(len(value.get_text()), chars))
            value.set_max_width_chars(chars)
            value.set_ellipsize(3)  # Pango.EllipsizeMode.END
            if wraps:
                value.set_single_line_mode(False)
                value.set_line_wrap(True)
                value.set_lines(2)
            grid.attach(value, 1, index, 1, 1)
        box.pack_start(grid, False, False, 0)
        # Layer-shell anchors are read when the surface maps: remap after moving it.
        window.hide()
        window.show_all()

    def show(found):
        if found:
            draw(*found)
        elif state["shown"] is not None:
            state["shown"] = None
            window.hide()  # unmapped: a hidden card costs the compositor nothing
        return False

    def watch():
        # The GTK thread only draws: the file and the compositor's socket are read here, so a
        # slow disk or a compositor that does not answer never stalls a frame.
        while True:
            GLib.idle_add(show, poll(feed, always, time.time()))
            time.sleep(POLL_MS / 1000)

    threading.Thread(target=watch, daemon=True).start()
    Gtk.main()


def main(argv):
    feed, always = feed_path(), False
    arguments = iter(argv)
    for argument in arguments:
        if argument == "--feed":
            feed = next(arguments, feed)
        elif argument == "--always":
            always = True
        else:
            print(__doc__.strip(), file=sys.stderr)
            return 2
    run(feed, always)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
