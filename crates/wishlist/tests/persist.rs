//! G5 against F3's real planner file: finished targets leave the stored list, stay gone after the
//! file is reopened, and the list never ends up empty. A fresh file keeps the G1–G3 default.

use planner_state::{GearType, Goal, ItemPath, PlannerState};
use wishlist::{ItemState, sync_goals};

fn target(path: &str) -> Goal {
    Goal::Target {
        item: ItemPath::new(path.to_owned()).unwrap(),
    }
}

fn stored(file: &std::path::Path) -> Vec<Goal> {
    PlannerState::open(file)
        .unwrap()
        .goals()
        .unwrap()
        .into_iter()
        .map(|entry| entry.goal)
        .collect()
}

#[test]
fn a_fresh_file_plans_for_completion_and_prunes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("planner.sqlite3");
    let mut state = PlannerState::open(&file).unwrap();

    let resolved = sync_goals(&mut state, |_| Some(ItemState::Mastered)).unwrap();
    assert_eq!(resolved.goals, vec![Goal::Completion]);
    assert!(resolved.finished.is_empty());
    assert!(!resolved.fallback);
    drop(state);
    assert_eq!(stored(&file), vec![Goal::Completion]);
}

#[test]
fn finished_targets_are_removed_and_stay_removed_after_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("planner.sqlite3");
    let mut state = PlannerState::open(&file).unwrap();
    let done = state.add_goal(target("/Lotus/Done")).unwrap();
    state.add_goal(target("/Lotus/Open")).unwrap();
    state
        .add_goal(Goal::NextOfType {
            gear: GearType::Warframe,
        })
        .unwrap();
    state.add_goal(Goal::MaxValue).unwrap();

    let item_state = |path: &str| match path {
        "/Lotus/Done" => Some(ItemState::Mastered),
        // Still in the Foundry: stays on the list.
        "/Lotus/Open" => Some(ItemState::Building),
        _ => None,
    };
    let resolved = sync_goals(&mut state, item_state).unwrap();
    assert_eq!(resolved.finished, vec![done]);
    assert_eq!(
        resolved.goals,
        vec![
            target("/Lotus/Open"),
            Goal::NextOfType {
                gear: GearType::Warframe
            },
            Goal::MaxValue,
            Goal::Completion,
        ]
    );
    drop(state);

    // Reopened: the stored list lost the finished target and kept the rest in order.
    assert_eq!(
        stored(&file),
        vec![
            Goal::Completion,
            target("/Lotus/Open"),
            Goal::NextOfType {
                gear: GearType::Warframe
            },
            Goal::MaxValue,
        ]
    );
    // A second sync finds nothing more to do.
    let mut state = PlannerState::open(&file).unwrap();
    assert!(
        sync_goals(&mut state, item_state)
            .unwrap()
            .finished
            .is_empty()
    );
}

#[test]
fn finishing_the_only_goal_leaves_g1_instead_of_an_empty_list() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("planner.sqlite3");
    let mut state = PlannerState::open(&file).unwrap();
    let only = state.add_goal(target("/Lotus/Only")).unwrap();
    let completion = state.goals().unwrap()[0].id;
    state.remove_goal(completion).unwrap();
    assert_eq!(stored(&file), vec![target("/Lotus/Only")]);

    let resolved = sync_goals(&mut state, |_| Some(ItemState::Built)).unwrap();
    assert_eq!(resolved.finished, vec![only]);
    assert_eq!(resolved.goals, vec![Goal::Completion]);
    drop(state);
    assert_eq!(stored(&file), vec![Goal::Completion]);
}
