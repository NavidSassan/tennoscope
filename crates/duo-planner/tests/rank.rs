//! Ranking my held relics by what both players need. Both players see both relic rolls on the
//! reward screen and each takes a copy of the card they pick, so a relic's duo value is my value
//! plus my partner's. Squad relics never change this ranking (review note 3).

use duo_planner::{CardValue, DuoRelic, HeldRelic, Picks, RelicValue, propose_picks, rank};

const COMMON: [f64; 4] = [0.2533, 0.2333, 0.20, 0.1667];
const UNCOMMON: [f64; 4] = [0.11, 0.13, 0.17, 0.20];
const NOTHING: RelicValue = RelicValue {
    chance: [0.0; 4],
    score: [0.0; 4],
};

fn by_chance(chance: [f64; 4]) -> RelicValue {
    RelicValue {
        chance,
        score: chance,
    }
}

fn flat(chance: f64, score: f64) -> RelicValue {
    RelicValue {
        chance: [chance; 4],
        score: [score; 4],
    }
}

fn relic(name: &str, held: [u32; 4], mine: RelicValue, partner: RelicValue) -> HeldRelic {
    HeldRelic {
        path: format!("/Lotus/Types/Game/Projections/{}", name.replace(' ', "")),
        name: name.to_owned(),
        held,
        mine,
        partner,
    }
}

fn names(ranked: &[DuoRelic]) -> Vec<&str> {
    ranked.iter().map(|r| r.name.as_str()).collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn the_refinement_follows_the_combined_score() {
    // Alone I'd run Intact (my common part); my partner's uncommon part tips it to Flawless.
    let alone = rank([relic("Axi C5", [1, 1, 1, 1], by_chance(COMMON), NOTHING)]);
    assert_eq!(alone[0].refinement, 0);

    let duo = rank([relic(
        "Axi C5",
        [1, 1, 1, 1],
        by_chance(COMMON),
        by_chance(UNCOMMON),
    )]);
    let top = &duo[0];
    assert_eq!(top.refinement, 2);
    assert!(close(top.score, 0.37));
    assert!(close(top.mine, 0.20));
    assert!(close(top.partner, 0.17));
    assert_eq!(top.held, [1, 1, 1, 1]);
    assert_eq!(top.path, "/Lotus/Types/Game/Projections/AxiC5");
}

#[test]
fn only_held_refinements_are_considered() {
    let duo = rank([relic(
        "Axi C5",
        [2, 0, 0, 1],
        by_chance(COMMON),
        by_chance(UNCOMMON),
    )]);
    // Flawless would score best, but only Intact (0.3633) and Radiant (0.3667) are held.
    assert_eq!(duo[0].refinement, 3);
}

#[test]
fn a_tie_runs_the_cheaper_refinement() {
    let duo = rank([relic("Lith B1", [0, 1, 0, 1], flat(0.5, 0.5), NOTHING)]);
    assert_eq!(duo[0].refinement, 1);
}

#[test]
fn either_players_need_ranks_a_relic_and_no_need_drops_it() {
    let ranked = rank([
        relic("Neo N2", [1, 0, 0, 0], NOTHING, flat(0.25, 0.25)),
        relic("Meso G5", [1, 0, 0, 0], NOTHING, NOTHING),
        relic("Lith A1", [0, 0, 0, 0], flat(0.9, 0.9), flat(0.9, 0.9)),
        relic("Axi C5", [1, 0, 0, 0], flat(0.10, 0.10), NOTHING),
    ]);
    assert_eq!(names(&ranked), ["Neo N2", "Axi C5"]);
    assert!(close(ranked[0].mine, 0.0));
    assert!(close(ranked[0].partner, 0.25));
}

#[test]
fn sorted_by_score_then_chance_then_name() {
    let ranked = rank([
        relic("Neo D1", [1, 2, 0, 0], flat(0.3, 1.0), flat(0.2, 1.0)),
        relic("Axi C1", [1, 0, 0, 0], flat(0.3, 1.0), flat(0.2, 1.0)),
        relic("Meso B1", [1, 0, 0, 0], flat(0.5, 1.0), flat(0.4, 1.0)),
        relic("Lith A1", [1, 0, 0, 0], flat(0.1, 2.0), flat(0.1, 1.0)),
        relic("Lith E1", [0, 0, 3, 0], flat(0.3, 1.0), flat(0.2, 1.0)),
    ]);
    // Lith A1 scores 3 on the lowest chance; Meso B1 wins the chance tie-break; the rest tie on
    // both, and copies held don't count (F5's order), so the name decides.
    assert_eq!(
        names(&ranked),
        ["Lith A1", "Meso B1", "Axi C1", "Lith E1", "Neo D1"]
    );
}

#[test]
fn without_a_partner_my_own_order_stands() {
    let mine = [
        relic("Axi C5", [4, 0, 0, 0], flat(0.64, 8.8), NOTHING),
        relic("Meso G5", [2, 0, 0, 0], flat(0.75, 6.1), NOTHING),
        relic("Neo N2", [1, 0, 0, 0], flat(0.27, 6.0), NOTHING),
    ];
    assert_eq!(names(&rank(mine)), ["Axi C5", "Meso G5", "Neo N2"]);
}

fn card(mine: Option<f64>, partner: Option<f64>) -> CardValue {
    CardValue { mine, partner }
}

#[test]
fn each_player_takes_the_card_worth_most_to_them() {
    let cards = [
        card(Some(10.0), None),
        card(Some(30.0), Some(5.0)),
        card(Some(30.0), None),
        card(None, Some(20.0)),
    ];
    // My tie between cards 1 and 2 goes to the first.
    assert_eq!(
        propose_picks(&cards),
        Picks {
            mine: Some(1),
            partner: Some(3),
        }
    );
}

#[test]
fn both_take_a_card_both_need() {
    // Each player gets their own copy of the card they pick, so nobody has to give way.
    let cards = [card(Some(5.0), Some(5.0)), card(Some(1.0), Some(1.0))];
    assert_eq!(
        propose_picks(&cards),
        Picks {
            mine: Some(0),
            partner: Some(0),
        }
    );
}

#[test]
fn no_needed_card_proposes_nothing() {
    assert_eq!(
        propose_picks(&[card(None, Some(2.0)), card(None, None)]),
        Picks {
            mine: None,
            partner: Some(0),
        }
    );
    assert_eq!(
        propose_picks(&[]),
        Picks {
            mine: None,
            partner: None,
        }
    );
}
