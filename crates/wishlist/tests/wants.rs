//! The resolved goal list maps to one `Want` per goal, in order, through F5's real `Wants`, so a
//! relic's `scores[i]` and `serves` always index the goal the player sees.

use planner_state::{GearType, ItemPath, Scoring};
use relic_planner::{NeededItem, NeededPart};
use wishlist::{Goal, Prices, Relic, Want, gear_kind, wants};

fn item(path: &str, gear: GearType, parts: &[&str]) -> NeededItem {
    NeededItem {
        path: path.to_owned(),
        kind: gear_kind(gear).to_owned(),
        started: false,
        missing: parts
            .iter()
            .map(|p| NeededPart {
                path: (*p).to_owned(),
                held_as: vec![(*p).to_owned()],
                copies: 1,
            })
            .collect(),
    }
}

fn weights(want: &Want) -> Vec<&str> {
    match want {
        Want::Parts(w) => {
            let mut paths: Vec<&str> = w.keys().map(String::as_str).collect();
            paths.sort_unstable();
            paths
        }
        Want::Value => vec!["<value>"],
    }
}

#[test]
fn each_goal_wants_its_own_parts_in_list_order() {
    let needs = vec![
        item("/Lotus/Frame", GearType::Warframe, &["/f1", "/f2"]),
        item("/Lotus/Gun", GearType::Primary, &["/g1"]),
    ];
    let goals = vec![
        Goal::Target {
            item: ItemPath::new("/Lotus/Gun".to_owned()).unwrap(),
        },
        Goal::MaxValue,
        Goal::NextOfType {
            gear: GearType::Warframe,
        },
        Goal::Completion,
    ];
    let relics: Vec<Relic> = Vec::new();
    let got = wants(&goals, &needs, Scoring::Chance, &Prices::new(), &relics);
    assert_eq!(got.len(), goals.len());
    assert_eq!(weights(&got[0]), vec!["/g1"]);
    assert_eq!(weights(&got[1]), vec!["<value>"]);
    assert_eq!(weights(&got[2]), vec!["/f1", "/f2"]);
    assert_eq!(weights(&got[3]), vec!["/f1", "/f2", "/g1"]);
}

#[test]
fn weighted_scoring_reaches_f5() {
    // F5's weighting: an unpriced part is worth 10, ×2 as the item's last missing part.
    let needs = vec![item("/Lotus/Gun", GearType::Primary, &["/g1"])];
    let got = wants(
        &[Goal::Completion],
        &needs,
        Scoring::Weighted,
        &Prices::new(),
        &[],
    );
    let Want::Parts(w) = &got[0] else {
        panic!("parts")
    };
    assert_eq!(w["/g1"], 20.0);
}

#[test]
fn gear_kind_is_f3s_wire_spelling() {
    for gear in [GearType::Warframe, GearType::Archmelee, GearType::Misc] {
        assert_eq!(serde_json::to_value(gear).unwrap(), gear_kind(gear));
    }
}
