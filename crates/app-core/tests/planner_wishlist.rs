//! F17 through the app's own path: the tab's commands with the tab's JSON shapes, on a real
//! planner file that is reopened between steps.

use app_core::AppCore;
use serde_json::{Value, json};
use wishlist::ItemState;

fn open(dir: &std::path::Path) -> AppCore {
    let mut core = AppCore::in_memory().expect("in-memory core");
    core.open_planner(dir).expect("planner file opens");
    core
}

fn view(core: &AppCore) -> Value {
    serde_json::to_value(core.planner_view().expect("planner view")).expect("serialises")
}

fn kinds(view: &Value) -> Vec<String> {
    view["goals"]
        .as_array()
        .expect("goals")
        .iter()
        .map(|entry| entry["goal"]["kind"].as_str().expect("kind").to_owned())
        .collect()
}

#[test]
fn a_fresh_planner_file_keeps_the_g1_default() {
    let dir = tempfile::tempdir().expect("temp dir");
    let view = view(&open(dir.path()));
    assert_eq!(kinds(&view), ["completion"]);
    assert_eq!(
        view["settings"],
        json!({ "sources": "everything", "scoring": "chance", "economy": "both" })
    );
    // Without the plan's inputs the section says so instead of showing an empty ranking.
    assert_eq!(view["wishlist"]["available"], false);
    assert_eq!(view["wishlist"]["active"], false);
}

#[test]
fn g4_and_its_currency_are_chosen_in_the_tab_and_survive_reopening() {
    let dir = tempfile::tempdir().expect("temp dir");
    {
        let mut core = open(dir.path());
        let goal =
            serde_json::from_value(json!({ "kind": "max_value" })).expect("tab's goal shape");
        core.add_planner_goal(goal).expect("G4 added");
        let economy = serde_json::from_value(json!("ducats")).expect("tab's economy shape");
        let after = serde_json::to_value(core.set_planner_economy(economy).expect("saved"))
            .expect("serialises");
        assert_eq!(after["settings"]["economy"], "ducats");
        // A second G4 is the same goal: F3 refuses it, so the list never ranks twice for it.
        let again = serde_json::from_value(json!({ "kind": "max_value" })).expect("goal");
        assert!(core.add_planner_goal(again).is_err());
    }
    let view = view(&open(dir.path()));
    assert_eq!(kinds(&view), ["completion", "max_value"]);
    assert_eq!(view["settings"]["economy"], "ducats");
    assert_eq!(view["settings"]["scoring"], "chance");
}

#[test]
fn a_finished_target_is_pruned_from_the_file_and_stays_gone() {
    let dir = tempfile::tempdir().expect("temp dir");
    {
        let mut core = open(dir.path());
        for goal in [
            json!({ "kind": "target", "item": "/Lotus/Done" }),
            json!({ "kind": "target", "item": "/Lotus/Building" }),
            json!({ "kind": "next_of_type", "gear": "primary" }),
        ] {
            core.add_planner_goal(serde_json::from_value(goal).expect("goal"))
                .expect("added");
        }
        let state = |path: &str| match path {
            "/Lotus/Done" => Some(ItemState::Mastered),
            "/Lotus/Building" => Some(ItemState::Building),
            _ => None,
        };
        assert_eq!(core.prune_finished_goals(state).expect("pruned").len(), 1);
        assert!(core.prune_finished_goals(state).expect("pruned").is_empty());
    }
    let view = view(&open(dir.path()));
    assert_eq!(kinds(&view), ["completion", "target", "next_of_type"]);
    assert_eq!(view["goals"][1]["goal"]["item"], "/Lotus/Building");
}

#[test]
fn pruning_without_the_planner_file_does_nothing() {
    let mut core = AppCore::in_memory().expect("in-memory core");
    assert!(
        core.prune_finished_goals(|_| Some(ItemState::Built))
            .expect("no-op")
            .is_empty()
    );
}
