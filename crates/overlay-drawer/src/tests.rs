use std::fs;

use serde_json::{Value, json};

use crate::{
    ipc::{hypr_output, sway_output},
    model::{Output, Slot, poll, read_card},
};

const NOW: f64 = 1_800_000_000.0;
const GAME: &str = "steam_app_230410";

fn feed() -> Value {
    json!({"version": 1, "written_at": NOW, "context": "relic_picker", "card": {
        "kind": "picker", "surface": "top", "title": "RELIC · ANY ERA",
        "rows": [{"label": "CRACK", "markup": "<b>Axi C5</b> 64%", "text": "Axi C5 64%"}]
    }})
}

#[test]
fn feed_expires_after_fifteen_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("overlay-feed.json");
    fs::write(&path, feed().to_string()).unwrap();
    let (card, _) = read_card(&path, NOW + 15.0).unwrap();
    assert_eq!(card.kind, "picker");
    assert_eq!(card.rows[0].label, "CRACK");
    assert_eq!(card.rows[0].markup, "<b>Axi C5</b> 64%");
    assert!(read_card(&path, NOW + 15.001).is_none());
}

#[test]
fn missing_invalid_future_version_and_empty_feeds_have_no_card() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("overlay-feed.json");
    assert!(read_card(&path, NOW).is_none());
    fs::write(&path, r#"{"version": 1, "card""#).unwrap();
    assert!(read_card(&path, NOW).is_none());
    for (route, value) in [
        ("/version", json!(2)),
        ("/written_at", json!("today")),
        ("/card", Value::Null),
        ("/card/rows", json!([])),
    ] {
        let mut changed = feed();
        *changed.pointer_mut(route).unwrap() = value;
        fs::write(&path, changed.to_string()).unwrap();
        assert!(read_card(&path, NOW).is_none(), "{route}");
    }
}

#[test]
fn polling_only_asks_about_focus_when_there_is_a_card_and_it_is_required() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("overlay-feed.json");
    fn unexpected() -> Option<String> {
        panic!("asked the compositor")
    }
    assert!(poll(&path, false, NOW, unexpected).is_none());
    fs::write(&path, feed().to_string()).unwrap();
    assert!(poll(&path, false, NOW, || None).is_none());
    let frame = poll(&path, false, NOW, || Some("DP-2".into())).unwrap();
    assert_eq!(frame.output, Output::Named("DP-2".into()));
    let frame = poll(&path, true, NOW, unexpected).unwrap();
    assert_eq!(frame.output, Output::First);
    assert!(poll(&path, true, NOW + 16.0, unexpected).is_none());
}

#[test]
fn hyprland_uses_only_the_active_xwayland_windows_monitor() {
    // Trimmed recordings: hyprwm/Hyprland#3428 (current window) and #13420 (monitors).
    // The game case changes only the app class, XWayland flag, and output assignment.
    let other = br#"{"monitor":0,"class":"firefox","initialClass":"firefox","xwayland":false}"#;
    let active = br#"{"monitor":1,"class":"steam_app_230410","initialClass":"steam_app_230410","xwayland":true}"#;
    let monitors =
        br#"[{"id":0,"name":"eDP-2","x":317,"y":1080},{"id":1,"name":"DP-8","x":0,"y":0}]"#;
    assert_eq!(
        hypr_output(active, || Some(monitors.to_vec())),
        Some("DP-8".into())
    );
    assert_eq!(
        hypr_output(active, || Some(br#"[{"id":0,"name":"DP-1"}]"#.to_vec())),
        None
    );
    for inactive in [other.as_slice(), b"{}", b"null", b"{"] {
        assert_eq!(
            hypr_output(inactive, || panic!("no monitor request needed")),
            None
        );
    }
}

#[test]
fn sway_finds_xwayland_and_native_focus_in_tiled_and_floating_nodes() {
    for (kind, children) in [("xwayland", "floating_nodes"), ("wayland", "nodes")] {
        let game = if kind == "xwayland" {
            json!({"focused": true, "app_id": null, "window_properties": {"class": GAME}})
        } else {
            json!({"focused": true, "app_id": GAME})
        };
        let mut workspace = json!({"type": "workspace"});
        workspace[children] = json!([game]);
        let mut tree = json!({"type": "root", "nodes": [
            {"type": "output", "name": "DP-1", "nodes": [{"focused": false, "app_id": GAME}]},
            {"type": "output", "name": "DP-2", "nodes": [workspace]}
        ]});
        assert_eq!(
            sway_output(&serde_json::to_vec(&tree).unwrap()),
            Some("DP-2".into())
        );
        tree["nodes"][1]["nodes"][0][children][0]["focused"] = json!(false);
        tree["nodes"][0]["nodes"][0] = json!({"focused": true, "app_id": "terminal"});
        assert_eq!(sway_output(&serde_json::to_vec(&tree).unwrap()), None);
    }
}

fn overlaps(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn rect(slot: Slot, width: i32, height: i32) -> (i32, i32, i32, i32) {
    let card_width = slot.max_width;
    let card_height = 201;
    let x = slot.left.unwrap_or_else(|| {
        slot.right
            .map_or((width - card_width) / 2, |r| width - r - card_width)
    });
    let y = slot
        .top
        .unwrap_or_else(|| height - slot.bottom.unwrap() - card_height);
    (x, y, x + card_width, y + card_height)
}

#[test]
fn widest_picker_and_early_next_card_clear_the_search_row_and_grid() {
    let picker = Slot::new("picker", "top", 2560, 1440);
    let card = rect(picker, 2560, 1440);
    assert!(!overlaps(card, (120, 190, 1560, 250)), "{card:?}");
    assert!(!overlaps(card, (120, 250, 1540, 1320)), "{card:?}");
    assert_eq!(Slot::new("next", "right", 2560, 1440), picker);
    assert_ne!(Slot::new("next", "top", 2560, 1440), picker);
}

#[test]
fn widest_orbiter_card_clears_the_menu_squad_list_and_lower_corners() {
    let card = rect(Slot::new("orbiter", "top", 2560, 1440), 2560, 1440);
    for keep_out in [
        (120, 55, 1910, 340),
        (1795, 1100, 2440, 1370),
        (330, 400, 870, 1280),
    ] {
        assert!(!overlaps(card, keep_out), "{card:?}");
    }
    assert!(card.0 >= 640 && card.2 <= 1920, "{card:?}");
}

#[test]
fn no_kind_or_surface_uses_the_minimap_corner() {
    for kind in [
        "picker", "equipped", "loading", "mission", "orbiter", "foundry", "reward", "next",
    ] {
        for surface in ["top", "left", "right", "bottom"] {
            let card = rect(Slot::new(kind, surface, 2560, 1440), 2560, 1440);
            assert!(
                !overlaps(card, (2040, 0, 2560, 400)),
                "{kind} {surface}: {card:?}"
            );
        }
    }
}

#[test]
fn mission_stays_below_the_objective_and_unknown_kinds_follow_the_surface() {
    let mission = Slot::new("mission", "left", 1920, 1080);
    assert_eq!((mission.left, mission.top), (Some(23), Some(480)));
    assert_eq!(Slot::new("future-kind", "left", 1920, 1080), mission);
    let small = Slot::new("loading", "top", 1920, 1080);
    let large = Slot::new("loading", "top", 3840, 2160);
    assert_eq!(large.top, small.top.map(|n| n * 2));
    assert_eq!(large.max_width, small.max_width * 2);
}

#[test]
fn portrait_side_cards_do_not_cross_the_centre_line() {
    let picker = rect(Slot::new("picker", "top", 1080, 1920), 1080, 1920);
    let mission = rect(Slot::new("mission", "left", 1080, 1920), 1080, 1920);
    assert!(picker.0 >= 540, "{picker:?}");
    assert!(mission.2 <= 540, "{mission:?}");
}
