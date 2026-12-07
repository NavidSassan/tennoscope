//! F17 behaviour from the spec: G5 walks the goal list in priority order with G1 as the fallback
//! and drops finished targets; G4 values a run in plat, ducats or both. Expected numbers are worked
//! out by hand in the comments, not taken from the code.

use std::collections::HashMap;

use planner_state::{GearType, ItemPath};

use wishlist::{
    Ducats, Economy, Goal, GoalEntry, Held, ItemState, PlannerState, Prices, Refinement, Relic,
    Reward, Values, Want, rank, resolve, reward_value, run_value,
};

fn relic(path: &str, name: &str, rewards: &[(Option<&str>, [f64; 4])]) -> Relic {
    Relic {
        path: path.to_owned(),
        name: name.to_owned(),
        vaulted: false,
        locations: Vec::new(),
        rewards: rewards
            .iter()
            .map(|(p, chances)| Reward {
                path: p.map(str::to_owned),
                name: p.unwrap_or("Forma Blueprint").to_owned(),
                chances: *chances,
            })
            .collect(),
    }
}

fn parts(weights: &[(&str, f64)]) -> Want {
    Want::Parts(weights.iter().map(|(p, w)| ((*p).to_owned(), *w)).collect())
}

fn held(entries: &[(&str, [u32; 4])]) -> Held {
    entries.iter().map(|(p, h)| ((*p).to_owned(), *h)).collect()
}

const EMPTY_PRICES: fn() -> Prices = HashMap::new;
const EMPTY_DUCATS: fn() -> Ducats = HashMap::new;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn order(ranked: &[wishlist::WishRelic]) -> Vec<&str> {
    ranked.iter().map(|r| r.name.as_str()).collect()
}

// ---- G5: resolve --------------------------------------------------------------------------------

fn target(path: &str) -> Goal {
    Goal::Target {
        item: ItemPath::new(path.to_owned()).unwrap(),
    }
}

/// The goal list as F3 stores it: `goals` in order, with F3's default Completion kept only when
/// `goals` starts with it. Goal ids only come from F3, so the list is built through a real file.
fn stored(goals: &[Goal]) -> (tempfile::TempDir, Vec<GoalEntry>) {
    let dir = tempfile::tempdir().unwrap();
    let mut state = PlannerState::open(&dir.path().join("planner.sqlite3")).unwrap();
    let completion = state.goals().unwrap()[0].id;
    for goal in goals.iter().filter(|g| **g != Goal::Completion) {
        state.add_goal(goal.clone()).unwrap();
    }
    if goals.first() != Some(&Goal::Completion) {
        state.remove_goal(completion).unwrap();
    }
    let list = state.goals().unwrap();
    assert_eq!(
        list.iter().map(|e| &e.goal).collect::<Vec<_>>(),
        goals.iter().collect::<Vec<_>>()
    );
    (dir, list)
}

#[test]
fn finished_targets_leave_the_list_and_g1_is_appended() {
    let warframe = Goal::NextOfType {
        gear: GearType::Warframe,
    };
    let (_dir, list) = stored(&[
        target("/X"),
        target("/Y"),
        warframe.clone(),
        target("/Z"),
        target("/Unknown"),
    ]);
    let state = |path: &str| match path {
        "/X" => Some(ItemState::Built),
        // Still in the Foundry: not finished until it is built.
        "/Y" => Some(ItemState::Building),
        "/Z" => Some(ItemState::Mastered),
        _ => None,
    };
    let resolved = resolve(&list, state);
    assert_eq!(resolved.finished, vec![list[0].id, list[3].id]);
    assert_eq!(
        resolved.goals,
        vec![target("/Y"), warframe, target("/Unknown"), Goal::Completion]
    );
    assert!(resolved.fallback);
}

#[test]
fn a_pin_on_the_default_list_outranks_g1() {
    // F3's default is [Completion]; a pinned goal is appended after it. G1 must move last, or it
    // claims every part the pin wants.
    let (_dir, list) = stored(&[Goal::Completion, target("/X"), Goal::MaxValue]);
    let resolved = resolve(&list, |_| Some(ItemState::SomeParts));
    assert_eq!(
        resolved.goals,
        vec![target("/X"), Goal::MaxValue, Goal::Completion]
    );
    assert!(resolved.finished.is_empty());
    assert!(!resolved.fallback);

    // And in the ranking: /x is the pin's part and also G1's; the pin gets it.
    let relics = vec![
        relic("/A", "Axi A1", &[(Some("/x"), [2.0, 4.0, 6.0, 10.0])]),
        relic(
            "/B",
            "Lith B1",
            &[(Some("/other"), [25.33, 23.33, 20.0, 16.67])],
        ),
    ];
    let held = held(&[("/A", [1, 0, 0, 0]), ("/B", [1, 0, 0, 0])]);
    // One Want per resolved goal, in the resolved order, so score indices match the goals.
    let wants: Vec<Want> = resolved
        .goals
        .iter()
        .map(|goal| match goal {
            Goal::Target { .. } => parts(&[("/x", 1.0)]),
            Goal::MaxValue => Want::Value,
            Goal::Completion => parts(&[("/x", 1.0), ("/other", 1.0)]),
            Goal::NextOfType { .. } => unreachable!("not on this list"),
        })
        .collect();
    let (p, d) = (EMPTY_PRICES(), EMPTY_DUCATS());
    let values = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };
    let ranked = rank(&relics, &held, &wants, &values);
    assert_eq!(order(&ranked), vec!["Axi A1", "Lith B1"]);
    assert_eq!(ranked[0].scores.len(), resolved.goals.len());
    // Unpriced parts are worth nothing to G4, so B serves only the G1 fallback.
    assert_eq!(resolved.goals[ranked[0].serves], target("/X"));
    assert_eq!(resolved.goals[ranked[1].serves], Goal::Completion);
}

#[test]
fn a_list_of_only_finished_targets_falls_back_to_g1() {
    let (_dir, list) = stored(&[target("/X")]);
    let resolved = resolve(&list, |_| Some(ItemState::Mastered));
    assert_eq!(resolved.goals, vec![Goal::Completion]);
    assert_eq!(resolved.finished, vec![list[0].id]);
    assert!(resolved.fallback);
}

// ---- Wishlist ranking ---------------------------------------------------------------------------

#[test]
fn a_higher_goal_beats_any_amount_of_a_lower_one() {
    // A gives 2% at goal 0; B gives 25.33% of a part weighted 100 at goal 1. Priority wins.
    let relics = vec![
        relic(
            "/B",
            "Lith B1",
            &[(Some("/y"), [25.33, 23.33, 20.0, 16.67])],
        ),
        relic("/A", "Neo A1", &[(Some("/x"), [2.0, 4.0, 6.0, 10.0])]),
    ];
    let held = held(&[("/A", [1, 0, 0, 0]), ("/B", [3, 0, 0, 0])]);
    let wants = vec![parts(&[("/x", 1.0)]), parts(&[("/y", 100.0)])];
    let (p, d) = (EMPTY_PRICES(), EMPTY_DUCATS());
    let values = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };

    let ranked = rank(&relics, &held, &wants, &values);
    assert_eq!(order(&ranked), vec!["Neo A1", "Lith B1"]);
    assert_eq!(ranked[0].serves, 0);
    assert_eq!(ranked[1].serves, 1);
    assert!(close(ranked[0].scores[0], 0.02) && close(ranked[0].scores[1], 0.0));
    assert!(close(ranked[1].scores[0], 0.0) && close(ranked[1].scores[1], 25.33));
}

#[test]
fn the_same_drops_in_another_order_still_tie_on_the_first_goal() {
    // Both pay 10% + 16.67% + 16.67% = 43.34% for goal 0, summed in a different order, which
    // differs in the last float bits. Only "Neo P1" advances goal 1, so it must rank first.
    let three = |order: [&'static str; 3]| -> Vec<(Option<&'static str>, [f64; 4])> {
        let chance = |p: &str| if p == "/r" { 10.0 } else { 16.67 };
        order
            .iter()
            .map(|p| (Some(*p), [0.0, 0.0, 0.0, chance(p)]))
            .collect()
    };
    let mut q = three(["/u1", "/u2", "/r"]);
    q.push((Some("/g2"), [0.0, 0.0, 0.0, 20.0]));
    let relics = vec![
        relic("/O", "Axi O1", &three(["/r", "/u1", "/u2"])),
        relic("/P", "Neo P1", &q),
    ];
    let held = held(&[("/O", [0, 0, 0, 1]), ("/P", [0, 0, 0, 1])]);
    let wants = vec![
        parts(&[("/r", 1.0), ("/u1", 1.0), ("/u2", 1.0)]),
        parts(&[("/g2", 1.0)]),
    ];
    let (p, d) = (EMPTY_PRICES(), EMPTY_DUCATS());
    let values = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };

    let ranked = rank(&relics, &held, &wants, &values);
    assert_eq!(order(&ranked), vec!["Neo P1", "Axi O1"]);
    // Swapping the input order must not change the answer.
    let swapped: Vec<_> = relics.into_iter().rev().collect();
    assert_eq!(
        order(&rank(&swapped, &held, &wants, &values)),
        vec!["Neo P1", "Axi O1"]
    );
}

#[test]
fn a_tie_on_one_goal_is_broken_by_the_next() {
    // Same 11% at goal 0; only "Neo Z1" also advances goal 1, so it ranks first despite its name.
    let relics = vec![
        relic("/L", "Lith A1", &[(Some("/x"), [11.0, 13.0, 17.0, 20.0])]),
        relic(
            "/N",
            "Neo Z1",
            &[
                (Some("/x"), [11.0, 13.0, 17.0, 20.0]),
                (Some("/y"), [2.0, 4.0, 6.0, 10.0]),
            ],
        ),
    ];
    let held = held(&[("/L", [1, 0, 0, 0]), ("/N", [1, 0, 0, 0])]);
    let wants = vec![parts(&[("/x", 1.0)]), parts(&[("/y", 1.0)])];
    let (p, d) = (EMPTY_PRICES(), EMPTY_DUCATS());
    let values = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };

    let ranked = rank(&relics, &held, &wants, &values);
    assert_eq!(order(&ranked), vec!["Neo Z1", "Lith A1"]);
}

#[test]
fn a_part_wanted_by_two_goals_counts_only_for_the_higher_one() {
    // /x is goal 0's; goal 1 also lists it at weight 50 but must not score it again.
    let relics = vec![relic(
        "/E",
        "Axi E1",
        &[
            (Some("/x"), [10.0, 10.0, 10.0, 10.0]),
            (Some("/y"), [20.0, 20.0, 20.0, 20.0]),
        ],
    )];
    let held = held(&[("/E", [1, 0, 0, 0])]);
    let wants = vec![parts(&[("/x", 1.0)]), parts(&[("/x", 50.0), ("/y", 1.0)])];
    let (p, d) = (EMPTY_PRICES(), EMPTY_DUCATS());
    let values = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };

    let ranked = rank(&relics, &held, &wants, &values);
    assert!(close(ranked[0].scores[0], 0.1));
    assert!(
        close(ranked[0].scores[1], 0.2),
        "got {}",
        ranked[0].scores[1]
    );
}

#[test]
fn the_best_held_refinement_is_used() {
    // A common part drops less often at Radiant (25.33% → 16.67%), a rare one more (2% → 10%).
    let relics = vec![
        relic(
            "/F",
            "Lith F1",
            &[(Some("/c"), [25.33, 23.33, 20.0, 16.67])],
        ),
        relic("/G", "Meso G1", &[(Some("/r"), [2.0, 4.0, 6.0, 10.0])]),
        relic("/H", "Neo H1", &[(Some("/r"), [2.0, 4.0, 6.0, 10.0])]),
    ];
    let held = held(&[
        ("/F", [1, 0, 0, 1]),
        ("/G", [1, 0, 0, 1]),
        ("/H", [0, 0, 2, 0]),
    ]);
    let wants = vec![parts(&[("/c", 1.0), ("/r", 1.0)])];
    let (p, d) = (EMPTY_PRICES(), EMPTY_DUCATS());
    let values = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };

    let ranked = rank(&relics, &held, &wants, &values);
    let by_name: HashMap<_, _> = ranked.iter().map(|r| (r.name.as_str(), r)).collect();
    assert_eq!(by_name["Lith F1"].use_refinement, Refinement::Intact);
    assert_eq!(by_name["Meso G1"].use_refinement, Refinement::Radiant);
    assert_eq!(by_name["Neo H1"].use_refinement, Refinement::Flawless);
    assert_eq!(by_name["Neo H1"].held, [0, 0, 2, 0]);
    // 0.2533 (F, Intact) > 0.10 (G, Radiant) > 0.06 (H, Flawless).
    assert_eq!(order(&ranked), vec!["Lith F1", "Meso G1", "Neo H1"]);
}

#[test]
fn unheld_relics_and_relics_that_serve_no_goal_are_left_out() {
    let relics = vec![
        relic("/U", "Axi U1", &[(Some("/x"), [10.0, 10.0, 10.0, 10.0])]),
        relic(
            "/N",
            "Axi N1",
            &[(Some("/other"), [10.0, 10.0, 10.0, 10.0])],
        ),
        relic("/K", "Axi K1", &[(Some("/x"), [10.0, 10.0, 10.0, 10.0])]),
    ];
    let held = held(&[
        ("/U", [0, 0, 0, 0]),
        ("/N", [1, 0, 0, 0]),
        ("/K", [1, 0, 0, 0]),
    ]);
    let wants = vec![parts(&[("/x", 1.0)])];
    let (p, d) = (EMPTY_PRICES(), EMPTY_DUCATS());
    let values = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };

    assert_eq!(
        order(&rank(&relics, &held, &wants, &values)),
        vec!["Axi K1"]
    );
}

// ---- G4: value per run --------------------------------------------------------------------------

fn value_tables() -> (Prices, Ducats) {
    let prices = HashMap::from([("/p".to_owned(), 20.0), ("/q".to_owned(), 3.0)]);
    let ducats = HashMap::from([
        ("/p".to_owned(), 100),
        ("/q".to_owned(), 100),
        ("/r".to_owned(), 45),
    ]);
    (prices, ducats)
}

#[test]
fn a_reward_is_worth_the_selected_currency() {
    let (p, d) = value_tables();
    let both = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };
    let plat = Values {
        economy: Economy::Platinum,
        ..both
    };
    let ducats = Values {
        economy: Economy::Ducats,
        ..both
    };
    // Both: max(plat, ducats ÷ 10).
    assert!(close(reward_value("/p", &both), 20.0));
    assert!(close(reward_value("/q", &both), 10.0));
    assert!(close(reward_value("/r", &both), 4.5));
    assert!(close(reward_value("/r", &plat), 0.0));
    assert!(close(reward_value("/q", &plat), 3.0));
    assert!(close(reward_value("/p", &ducats), 100.0));
    assert!(close(reward_value("/missing", &ducats), 0.0));
}

#[test]
fn run_value_sums_chance_times_worth_at_each_refinement() {
    let (p, d) = value_tables();
    let v = relic(
        "/V",
        "Axi V1",
        &[
            (Some("/p"), [2.0, 4.0, 6.0, 10.0]),
            (Some("/q"), [25.33, 23.33, 20.0, 16.67]),
            (Some("/r"), [25.33, 23.33, 20.0, 16.67]),
            (None, [47.34, 49.34, 54.0, 56.66]),
        ],
    );
    let both = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };
    let rv = run_value(&v, &both);
    // Intact: plat 0.02·20 + 0.2533·3 = 1.1599; ducats 0.02·100 + 0.2533·100 + 0.2533·45 = 38.7285;
    // value 0.02·20 + 0.2533·10 + 0.2533·4.5 = 4.07285.
    assert!(close(rv.plat[0], 1.1599), "{:?}", rv.plat);
    assert!(close(rv.ducats[0], 38.7285), "{:?}", rv.ducats);
    assert!(close(rv.value[0], 4.07285), "{:?}", rv.value);
    // Radiant: plat 0.1·20 + 0.1667·3 = 2.5001; value 2 + 1.667 + 0.75015 = 4.41715.
    assert!(close(rv.plat[3], 2.5001));
    assert!(close(rv.value[3], 4.41715));
    // Platinum: value is plat; Ducats: value is ducats.
    let plat = run_value(
        &v,
        &Values {
            economy: Economy::Platinum,
            ..both
        },
    );
    assert_eq!(plat.value, plat.plat);
    let duc = run_value(
        &v,
        &Values {
            economy: Economy::Ducats,
            ..both
        },
    );
    assert_eq!(duc.value, duc.ducats);
}

#[test]
fn g4_ranks_by_the_selected_currency() {
    // J pays plat (0.1 × 50p = 5p, 1.5 ducats); K pays ducats (0.2533 × 2p ≈ 0.51p, 25.33 ducats).
    let relics = vec![
        relic("/J", "Lith J1", &[(Some("/a"), [10.0, 10.0, 10.0, 10.0])]),
        relic(
            "/K",
            "Meso K1",
            &[(Some("/b"), [25.33, 25.33, 25.33, 25.33])],
        ),
    ];
    let held = held(&[("/J", [1, 0, 0, 0]), ("/K", [1, 0, 0, 0])]);
    let prices = HashMap::from([("/a".to_owned(), 50.0), ("/b".to_owned(), 2.0)]);
    let ducats = HashMap::from([("/a".to_owned(), 15), ("/b".to_owned(), 100)]);
    let wants = vec![Want::Value];
    let both = Values {
        prices: &prices,
        ducats: &ducats,
        economy: Economy::Both,
    };

    // Both: J 0.1·50 = 5 against K 0.2533·10 = 2.533.
    assert_eq!(
        order(&rank(&relics, &held, &wants, &both)),
        vec!["Lith J1", "Meso K1"]
    );
    let plat = Values {
        economy: Economy::Platinum,
        ..both
    };
    assert_eq!(
        order(&rank(&relics, &held, &wants, &plat)),
        vec!["Lith J1", "Meso K1"]
    );
    let duc = Values {
        economy: Economy::Ducats,
        ..both
    };
    let ranked = rank(&relics, &held, &wants, &duc);
    assert_eq!(order(&ranked), vec!["Meso K1", "Lith J1"]);
    assert!(close(ranked[0].scores[0], 25.33));
    assert!(close(ranked[0].plat[0], 0.5066));
}

#[test]
fn g4_below_a_target_breaks_ties_among_relics_without_target_parts() {
    let relics = vec![
        relic("/T", "Axi T1", &[(Some("/target"), [2.0, 4.0, 6.0, 10.0])]),
        relic(
            "/C",
            "Lith C1",
            &[(Some("/cheap"), [50.0, 50.0, 50.0, 50.0])],
        ),
        relic("/R", "Neo R1", &[(Some("/rich"), [50.0, 50.0, 50.0, 50.0])]),
    ];
    let held = held(&[
        ("/T", [1, 0, 0, 0]),
        ("/C", [1, 0, 0, 0]),
        ("/R", [1, 0, 0, 0]),
    ]);
    let prices = HashMap::from([("/cheap".to_owned(), 1.0), ("/rich".to_owned(), 30.0)]);
    let d = EMPTY_DUCATS();
    let values = Values {
        prices: &prices,
        ducats: &d,
        economy: Economy::Platinum,
    };
    let wants = vec![parts(&[("/target", 1.0)]), Want::Value];

    let ranked = rank(&relics, &held, &wants, &values);
    assert_eq!(order(&ranked), vec!["Axi T1", "Neo R1", "Lith C1"]);
    assert_eq!(ranked[1].serves, 1);
}

// ---- Wire shapes shared with F3, F7 and F13 ------------------------------------------------------

#[test]
fn wire_shapes_match_the_agreed_contract() {
    assert_eq!(
        serde_json::to_value(Goal::MaxValue).unwrap(),
        serde_json::json!({"kind": "max_value"})
    );
    assert_eq!(
        serde_json::to_value(target("/Lotus/X")).unwrap(),
        serde_json::json!({"kind": "target", "item": "/Lotus/X"})
    );
    assert_eq!(
        serde_json::to_value(Economy::Platinum).unwrap(),
        serde_json::json!("platinum")
    );
    assert_eq!(Economy::default(), Economy::Both);

    let relics = vec![relic(
        "/G",
        "Meso G1",
        &[(Some("/r"), [2.0, 4.0, 6.0, 10.0])],
    )];
    let held = held(&[("/G", [0, 0, 0, 1])]);
    let (p, d) = (EMPTY_PRICES(), EMPTY_DUCATS());
    let values = Values {
        prices: &p,
        ducats: &d,
        economy: Economy::Both,
    };
    let ranked = rank(&relics, &held, &[parts(&[("/r", 1.0)])], &values);
    let json = serde_json::to_value(&ranked[0]).unwrap();
    assert_eq!(json["use"], "radiant");
    assert_eq!(json["serves"], 0);
}

#[test]
fn g4_does_not_count_a_part_a_higher_goal_keeps() {
    // /x is goal 0's part, so G4 below it must not value the run by selling /x (0.5 × 100p).
    let relics = vec![relic(
        "/W",
        "Axi W1",
        &[
            (Some("/x"), [50.0, 50.0, 50.0, 50.0]),
            (Some("/s"), [10.0, 10.0, 10.0, 10.0]),
        ],
    )];
    let held = held(&[("/W", [1, 0, 0, 0])]);
    let prices = HashMap::from([("/x".to_owned(), 100.0), ("/s".to_owned(), 7.0)]);
    let d = EMPTY_DUCATS();
    let values = Values {
        prices: &prices,
        ducats: &d,
        economy: Economy::Platinum,
    };

    let ranked = rank(
        &relics,
        &held,
        &[parts(&[("/x", 1.0)]), Want::Value],
        &values,
    );
    assert!(
        close(ranked[0].scores[1], 0.7),
        "got {}",
        ranked[0].scores[1]
    );
    // The run's own value still lists everything it pays.
    assert!(close(ranked[0].plat[0], 50.7));
}
