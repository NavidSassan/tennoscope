//! The wishlist section of the Planner tab: one call from the stored list and settings to what the
//! tab shows. `active` says when the tab must show this ranking instead of F5's single-goal one.

use std::collections::HashMap;

use planner_state::{Economy, GearType, ItemPath, PlannerState, Scoring, Settings};
use relic_planner::{NeededItem, NeededPart};
use wishlist::{Goal, ItemState, PlanData, Relic, Reward, gear_kind, view};

fn part(path: &str) -> NeededPart {
    NeededPart {
        path: path.to_owned(),
        held_as: vec![path.to_owned()],
        copies: 1,
    }
}

fn need(path: &str, parts: &[&str]) -> NeededItem {
    NeededItem {
        path: path.to_owned(),
        kind: gear_kind(GearType::Primary).to_owned(),
        started: false,
        missing: parts.iter().map(|p| part(p)).collect(),
    }
}

fn relic(path: &str, name: &str, rewards: &[(&str, f64)]) -> Relic {
    Relic {
        path: path.to_owned(),
        name: name.to_owned(),
        vaulted: false,
        rewards: rewards
            .iter()
            .map(|(p, c)| Reward {
                path: Some((*p).to_owned()),
                name: (*p).to_owned(),
                chances: [*c; 4],
            })
            .collect(),
        locations: Vec::new(),
    }
}

fn target(path: &str) -> Goal {
    Goal::Target {
        item: ItemPath::new(path.to_owned()).unwrap(),
    }
}

struct Fixture {
    needs: Vec<NeededItem>,
    relics: Vec<Relic>,
    held: wishlist::Held,
    prices: wishlist::Prices,
    ducats: wishlist::Ducats,
}

fn fixture() -> Fixture {
    Fixture {
        needs: vec![need("/Lotus/Gun", &["/gun"]), need("/Lotus/Bow", &["/bow"])],
        relics: vec![
            // Lith G1 drops the pinned gun's part; Meso B1 the bow's at a higher chance; Neo V1
            // only a part nobody needs, worth 30p.
            relic("/G", "Lith G1", &[("/gun", 2.0)]),
            relic("/B", "Meso B1", &[("/bow", 25.33)]),
            relic("/V", "Neo V1", &[("/rich", 50.0)]),
        ],
        held: HashMap::from([
            ("/G".to_owned(), [1, 0, 0, 0]),
            ("/B".to_owned(), [1, 0, 0, 0]),
            ("/V".to_owned(), [1, 0, 0, 0]),
        ]),
        prices: HashMap::from([("/rich".to_owned(), 30.0)]),
        ducats: HashMap::new(),
    }
}

fn data(f: &Fixture) -> PlanData<'_> {
    PlanData {
        needs: &f.needs,
        relics: &f.relics,
        held: &f.held,
        prices: &f.prices,
        ducats: &f.ducats,
    }
}

fn names(v: &wishlist::WishlistView) -> Vec<&str> {
    v.relics.iter().map(|r| r.name.as_str()).collect()
}

fn list(goals: &[Goal]) -> (tempfile::TempDir, Vec<planner_state::GoalEntry>) {
    let dir = tempfile::tempdir().unwrap();
    let mut state = PlannerState::open(&dir.path().join("planner.sqlite3")).unwrap();
    for goal in goals {
        state.add_goal(goal.clone()).unwrap();
    }
    let entries = state.goals().unwrap();
    (dir, entries)
}

#[test]
fn the_default_list_is_g1_and_not_active() {
    let f = fixture();
    let (_dir, entries) = list(&[]);
    let v = view(&entries, &Settings::default(), &data(&f), |_| None);
    assert!(v.available);
    assert!(!v.active, "a lone G1 keeps F5's own ranking on screen");
    assert_eq!(v.goals, vec![Goal::Completion]);
    // G1 wants both parts; Meso B1's 25.33% beats Lith G1's 2%. Neo V1 serves nothing.
    assert_eq!(names(&v), vec!["Meso B1", "Lith G1"]);
}

#[test]
fn a_pin_then_g4_ranks_for_the_pin_then_by_value() {
    let f = fixture();
    let (_dir, entries) = list(&[target("/Lotus/Gun"), Goal::MaxValue]);
    let settings = Settings {
        economy: Economy::Platinum,
        ..Settings::default()
    };
    let v = view(&entries, &settings, &data(&f), |_| None);
    assert!(v.active);
    assert_eq!(
        v.goals,
        vec![target("/Lotus/Gun"), Goal::MaxValue, Goal::Completion]
    );
    // The pin first; then G4: Neo V1 pays 0.5 × 30p = 15p; Meso B1's bow part is unpriced and
    // only G1 below wants it.
    assert_eq!(names(&v), vec!["Lith G1", "Neo V1", "Meso B1"]);
    let served: Vec<&Goal> = v.relics.iter().map(|r| &v.goals[r.serves]).collect();
    assert_eq!(
        served,
        vec![&target("/Lotus/Gun"), &Goal::MaxValue, &Goal::Completion]
    );
    assert!(v.relics.iter().all(|r| r.scores.len() == v.goals.len()));
}

#[test]
fn the_economy_setting_changes_g4() {
    let mut f = fixture();
    f.ducats.insert("/bow".to_owned(), 100);
    let (_dir, entries) = list(&[Goal::MaxValue]);
    // Remove G1 from the stored list: G4 alone, G1 the fallback.
    let only: Vec<_> = entries
        .into_iter()
        .filter(|e| e.goal == Goal::MaxValue)
        .collect();
    let plat = Settings {
        economy: Economy::Platinum,
        ..Settings::default()
    };
    let duc = Settings {
        economy: Economy::Ducats,
        ..Settings::default()
    };
    assert_eq!(names(&view(&only, &plat, &data(&f), |_| None))[0], "Neo V1");
    // 0.2533 × 100 ducats = 25.33 against Neo V1's 0 ducats.
    let v = view(&only, &duc, &data(&f), |_| None);
    assert_eq!(names(&v)[0], "Meso B1");
    assert!(v.fallback);
}

#[test]
fn weighted_scoring_reorders_within_g1() {
    // Weighted: an unpriced part is 10, ×2 as the item's last missing part, so both parts weigh
    // the same and the order is still by chance; a priced part changes it.
    let mut f = fixture();
    f.prices.insert("/gun".to_owned(), 2000.0);
    let (_dir, entries) = list(&[]);
    let chance = view(&entries, &Settings::default(), &data(&f), |_| None);
    assert_eq!(names(&chance), vec!["Meso B1", "Lith G1"]);
    let weighted = Settings {
        scoring: Scoring::Weighted,
        ..Settings::default()
    };
    // Lith G1: 0.02 × 2000 × 2 = 80 against Meso B1: 0.2533 × 10 × 2 = 5.07.
    assert_eq!(
        names(&view(&entries, &weighted, &data(&f), |_| None)),
        vec!["Lith G1", "Meso B1"]
    );
}

#[test]
fn a_finished_target_is_reported_and_not_planned_for() {
    let f = fixture();
    let (_dir, entries) = list(&[target("/Lotus/Gun")]);
    let v = view(&entries, &Settings::default(), &data(&f), |p| {
        (p == "/Lotus/Gun").then_some(ItemState::Built)
    });
    assert_eq!(v.finished, vec![entries[1].id]);
    assert_eq!(v.goals, vec![Goal::Completion]);
    assert!(!v.active);
}

#[test]
fn the_wire_shape_is_what_the_tab_reads() {
    let f = fixture();
    let (_dir, entries) = list(&[Goal::MaxValue]);
    let json =
        serde_json::to_value(view(&entries, &Settings::default(), &data(&f), |_| None)).unwrap();
    for key in [
        "available",
        "active",
        "finished",
        "fallback",
        "goals",
        "relics",
    ] {
        assert!(json.get(key).is_some(), "missing {key}");
    }
    assert_eq!(json["goals"][0], serde_json::json!({"kind": "max_value"}));
    let relic = &json["relics"][0];
    for key in [
        "path", "name", "vaulted", "held", "use", "serves", "scores", "plat", "ducats", "value",
    ] {
        assert!(relic.get(key).is_some(), "missing relic.{key}");
    }
    assert_eq!(
        serde_json::to_value(wishlist::WishlistView::default()).unwrap()["available"],
        false
    );
}
