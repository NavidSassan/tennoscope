"""Tests for the pure part of the Hyprland overlay drawer: which card the feed asks for, and where
it goes. Run with `python3 -I -m unittest discover -s packaging/hyprland`. No display is needed.
"""

import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import tennoscope_overlay as overlay  # noqa: E402

NOW = 1_800_000_000.0


def feed(kind="picker", surface="top", written_at=NOW, version=1, rows=None):
    return {
        "version": version,
        "written_at": written_at,
        "context": "relic_picker",
        "card": {
            "surface": surface,
            "kind": kind,
            "title": "RELIC · ANY ERA",
            "rows": rows
            if rows is not None
            else [{"label": "CRACK", "text": "Axi C5 64%", "markup": "<b>Axi C5</b> 64%"}],
        },
    }


def written(content):
    handle = tempfile.NamedTemporaryFile("w", suffix=".json", delete=False)
    handle.write(content if isinstance(content, str) else json.dumps(content))
    handle.close()
    return handle.name


class ReadCard(unittest.TestCase):
    def test_a_live_feed_gives_its_card(self):
        card = overlay.read_card(written(feed()), NOW + 3)
        self.assertEqual(card["kind"], "picker")
        self.assertEqual(card["rows"], [("CRACK", "<b>Axi C5</b> 64%")])

    def test_a_feed_tennoscope_stopped_writing_shows_nothing(self):
        # The heartbeat is 5 s; a feed older than three of them is a stopped TennoScope.
        self.assertIsNone(overlay.read_card(written(feed()), NOW + 16))

    def test_a_version_this_reader_does_not_know_shows_nothing(self):
        self.assertIsNone(overlay.read_card(written(feed(version=2)), NOW))

    def test_a_feed_without_a_card_shows_nothing(self):
        content = feed()
        content["card"] = None
        self.assertIsNone(overlay.read_card(written(content), NOW))

    def test_a_card_without_rows_shows_nothing(self):
        self.assertIsNone(overlay.read_card(written(feed(rows=[])), NOW))

    def test_a_half_written_or_missing_file_shows_nothing(self):
        self.assertIsNone(overlay.read_card(written('{"version": 1, "card"'), NOW))
        self.assertIsNone(overlay.read_card("/nonexistent/overlay-feed.json", NOW))


class Poll(unittest.TestCase):
    """`poll` is everything that touches the disk or the compositor; it runs off the GTK thread."""

    def setUp(self):
        self.asked = []
        self.answers = {}
        self.real = overlay.hypr
        overlay.hypr = lambda command: self.asked.append(command) or self.answers.get(command)

    def tearDown(self):
        overlay.hypr = self.real

    def test_no_card_means_nothing_to_draw_and_no_question_to_the_compositor(self):
        self.assertIsNone(overlay.poll("/nonexistent/overlay-feed.json", False, NOW))
        self.assertEqual(self.asked, [])

    def test_a_card_is_drawn_only_while_warframe_is_focused(self):
        path = written(feed())
        self.answers["activewindow"] = {"class": "kitty"}
        self.assertIsNone(overlay.poll(path, False, NOW))
        self.answers["activewindow"] = {"class": overlay.GAME_CLASS}
        self.answers["clients"] = [{"class": overlay.GAME_CLASS, "monitor": 1}]
        self.answers["monitors"] = [{"id": 0, "x": 0, "y": 0}, {"id": 1, "x": 2560, "y": 0}]
        card, origin = overlay.poll(path, False, NOW)
        self.assertEqual(card["kind"], "picker")
        self.assertEqual(origin, (2560, 0))

    def test_always_draws_without_asking_the_compositor(self):
        card, origin = overlay.poll(written(feed()), True, NOW)
        self.assertEqual(card["kind"], "picker")
        self.assertIsNone(origin)
        self.assertEqual(self.asked, [])


def rect(slot, width, height, card_w, card_h):
    """The rectangle a card of the given size takes in a slot (x0, y0, x1, y1)."""
    y0 = height - slot["bottom"] - card_h if slot["bottom"] is not None else slot["top"]
    if slot["left"] is not None:
        x0 = slot["left"]
    elif slot["right"] is not None:
        x0 = width - slot["right"] - card_w
    else:
        x0 = (width - card_w) // 2
    return (x0, y0, x0 + card_w, y0 + card_h)


def overlaps(a, b):
    return a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]


class Placement(unittest.TestCase):
    # Game UI measured on the player's 2560x1440 screenshots of 2026-12-07.
    PICKER_FILTER_ROW = (120, 190, 1560, 250)  # tabs, "Refinement" and the search box
    PICKER_GRID_AND_DETAILS = (120, 250, 1540, 1320)
    MENU_SQUAD_LOADOUTS = (120, 55, 1910, 340)  # the squad bar and loadout lists of the ESC menu
    MENU_NIGHTWAVE_WIDGETS = (1795, 1100, 2440, 1370)
    MENU_LIST = (330, 400, 870, 1280)  # "Navigation" down to "Exit game"

    def test_the_picker_card_stays_off_the_search_row_and_the_relic_grid(self):
        slot = overlay.placement("picker", "top", 2560, 1440)
        # The widest and tallest picker card seen: four rows.
        card = rect(slot, 2560, 1440, slot["max_width"], 201)
        self.assertFalse(overlaps(card, self.PICKER_FILTER_ROW), card)
        self.assertFalse(overlaps(card, self.PICKER_GRID_AND_DETAILS), card)

    def test_a_card_the_feed_sends_to_the_right_edge_sits_where_the_picker_card_does(self):
        # The next-relic card that stands in for the picker while EE.log is still late.
        next_card = overlay.placement("next", "right", 2560, 1440)
        picker = overlay.placement("picker", "top", 2560, 1440)
        self.assertEqual(next_card, picker)
        # Elsewhere the next-relic card stays where the feed says: top centre.
        self.assertEqual(overlay.placement("next", "top", 2560, 1440)["slot"], "top")

    def test_the_orbiter_card_stays_off_the_menu_and_the_squad_lists(self):
        slot = overlay.placement("orbiter", "top", 2560, 1440)
        card = rect(slot, 2560, 1440, slot["max_width"], 201)
        self.assertFalse(overlaps(card, self.MENU_SQUAD_LOADOUTS), card)
        self.assertFalse(overlaps(card, self.MENU_NIGHTWAVE_WIDGETS), card)
        self.assertFalse(overlaps(card, self.MENU_LIST), card)
        # Bottom-left is chat and bottom-right is abilities: the card stays in the middle third.
        self.assertGreaterEqual(card[0], 2560 // 4)
        self.assertLessEqual(card[2], 2560 * 3 // 4)

    def test_no_slot_is_in_the_top_right_where_the_minimap_is(self):
        minimap = (2560 - 520, 0, 2560, 400)
        for kind in overlay.KINDS:
            for surface in ("top", "left"):
                slot = overlay.placement(kind, surface, 2560, 1440)
                card = rect(slot, 2560, 1440, slot["max_width"], 201)
                self.assertFalse(overlaps(card, minimap), (kind, surface, card))

    def test_the_in_mission_cards_keep_the_left_edge_below_the_objective(self):
        slot = overlay.placement("mission", "left", 1920, 1080)
        self.assertEqual((slot["left"], slot["top"]), (23, 480))

    def test_margins_scale_with_the_screen_height(self):
        small = overlay.placement("loading", "top", 1920, 1080)
        large = overlay.placement("loading", "top", 3840, 2160)
        self.assertEqual(large["top"], small["top"] * 2)
        self.assertEqual(large["max_width"], small["max_width"] * 2)

    def test_an_unknown_kind_falls_back_to_the_surface_the_feed_names(self):
        self.assertEqual(
            overlay.placement("something_new", "left", 1920, 1080),
            overlay.placement("mission", "left", 1920, 1080),
        )


if __name__ == "__main__":
    unittest.main()
