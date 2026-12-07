//! With nothing from a partner the duo ranking is F5's own `plan(..).ranked` (no trace plan),
//! on F5's fixtures cut from the scrubbed DB copy.

use std::collections::HashMap;

use duo_planner::rank_held;
use relic_planner::{
    Goal, Held, Location, NeededItem, NeededPart, Prices, Relic, Reward, Scoring, Wants, plan,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct FixRelic {
    path: String,
    name: String,
    vaulted: bool,
    rewards: Vec<FixReward>,
    locations: Vec<(f64, String)>,
}

#[derive(Deserialize)]
struct FixReward {
    path: Option<String>,
    name: String,
    chances: [f64; 4],
}

#[derive(Deserialize)]
struct FixNeeds {
    items: Vec<FixItem>,
    held_relics: HashMap<String, [u32; 4]>,
    prices: HashMap<String, f64>,
}

#[derive(Deserialize)]
struct FixItem {
    path: String,
    kind: String,
    parts_held: f64,
    missing: Vec<FixPart>,
}

#[derive(Deserialize)]
struct FixPart {
    path: String,
    ids: Vec<String>,
    need: u32,
    have: u32,
}

fn load<T: for<'de> Deserialize<'de>>(name: &str) -> T {
    let path = format!(
        "{}/../relic-planner/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn fixture() -> (Vec<Relic>, Vec<NeededItem>, Held, Prices) {
    let relics: Vec<FixRelic> = load("relics.json");
    let needs: FixNeeds = load("needs.json");
    let relics = relics
        .into_iter()
        .map(|r| Relic {
            path: r.path,
            name: r.name,
            vaulted: r.vaulted,
            rewards: r
                .rewards
                .into_iter()
                .map(|w| Reward {
                    path: w.path,
                    name: w.name,
                    chances: w.chances,
                })
                .collect(),
            locations: r
                .locations
                .into_iter()
                .map(|(chance, location)| Location { chance, location })
                .collect(),
        })
        .collect();
    let items = needs
        .items
        .into_iter()
        .map(|i| NeededItem {
            path: i.path,
            kind: i.kind,
            started: i.parts_held > 0.0,
            missing: i
                .missing
                .into_iter()
                .map(|p| NeededPart {
                    path: p.path,
                    held_as: p.ids,
                    copies: p.need - p.have,
                })
                .collect(),
        })
        .collect();
    (relics, items, needs.held_relics, needs.prices)
}

#[test]
fn without_a_partner_the_ranking_is_f5s() {
    let (relics, needs, held, prices) = fixture();
    for scoring in [Scoring::Chance, Scoring::Weighted] {
        let mine = Wants::new(&needs, &Goal::Completion, scoring, &prices, &relics);
        let nobody = Wants::from_paths(Vec::<String>::new(), scoring, &prices, &relics);
        let f5 = plan(&relics, &mine, &held, None, &prices).ranked;
        let duo = rank_held(&relics, &mine, &nobody, &held);
        assert!(f5.len() > 50, "only {} ranked", f5.len());
        let f5_rows: Vec<_> = f5
            .iter()
            .map(|r| (r.path.as_str(), r.use_refinement.index()))
            .collect();
        let duo_rows: Vec<_> = duo
            .iter()
            .map(|r| (r.path.as_str(), r.refinement))
            .collect();
        assert_eq!(duo_rows, f5_rows, "{scoring:?}");
        for (d, f) in duo.iter().zip(&f5) {
            let i = f.use_refinement.index();
            assert!((d.score - f.score[i]).abs() < 1e-9, "{}", d.name);
            assert!((d.mine - f.chance[i]).abs() < 1e-9, "{}", d.name);
            assert_eq!(d.partner, 0.0);
        }
    }
}

#[test]
fn a_partner_with_my_needs_doubles_every_score_and_keeps_the_order() {
    let (relics, needs, held, prices) = fixture();
    let mine = Wants::new(&needs, &Goal::Completion, Scoring::Chance, &prices, &relics);
    let twin = Wants::from_paths(
        mine.iter().map(|(p, _)| p.to_owned()),
        Scoring::Chance,
        &prices,
        &relics,
    );
    let nobody = Wants::from_paths(Vec::<String>::new(), Scoring::Chance, &prices, &relics);
    let alone = rank_held(&relics, &mine, &nobody, &held);
    let duo = rank_held(&relics, &mine, &twin, &held);
    assert_eq!(
        duo.iter().map(|r| &r.path).collect::<Vec<_>>(),
        alone.iter().map(|r| &r.path).collect::<Vec<_>>()
    );
    for (d, a) in duo.iter().zip(&alone) {
        assert!((d.score - 2.0 * a.score).abs() < 1e-9, "{}", d.name);
    }
}

#[test]
fn a_partner_alone_can_put_a_relic_on_the_list() {
    let (relics, _, held, prices) = fixture();
    let nobody = Wants::from_paths(Vec::<String>::new(), Scoring::Chance, &prices, &relics);
    // Some held relic's first reward, needed by the partner only.
    let (relic, reward) = relics
        .iter()
        .filter(|r| held.get(&r.path).is_some_and(|c| c.iter().any(|n| *n > 0)))
        .find_map(|r| {
            r.rewards
                .iter()
                .find_map(|w| w.path.clone())
                .map(|p| (r, p))
        })
        .unwrap();
    let partner = Wants::from_paths([reward], Scoring::Chance, &prices, &relics);
    let duo = rank_held(&relics, &nobody, &partner, &held);
    assert!(
        duo.iter()
            .any(|r| r.path == relic.path && r.mine == 0.0 && r.partner > 0.0)
    );
    assert!(duo.iter().all(|r| r.partner > 0.0));
}

#[test]
fn the_order_does_not_depend_on_input_order_when_scores_differ_by_noise() {
    // The reviewer's case: each step is below F5's 1e-12 tie tolerance, but C beats A by more.
    // A pairwise tolerance is not transitive, so it used to give ABC, BCA or CAB.
    let relic = |name: &str, part: &str| Relic {
        path: format!("/Lotus/Types/Game/Projections/{name}"),
        name: name.to_owned(),
        vaulted: false,
        rewards: vec![Reward {
            path: Some(part.to_owned()),
            name: part.to_owned(),
            chances: [25.0; 4],
        }],
        locations: vec![],
    };
    let parts = ["/Lotus/PartA", "/Lotus/PartB", "/Lotus/PartC"];
    let relics = [
        relic("A", parts[0]),
        relic("B", parts[1]),
        relic("C", parts[2]),
    ];
    let prices: Prices = parts
        .iter()
        .zip([8.0, 8.0 + 3e-12, 8.0 + 6e-12])
        .map(|(p, price)| (p.to_string(), price))
        .collect();
    let held: Held = relics
        .iter()
        .map(|r| (r.path.clone(), [1, 0, 0, 0]))
        .collect();
    let mine = Wants::from_paths(parts.map(String::from), Scoring::Weighted, &prices, &relics);
    let nobody = Wants::from_paths(Vec::<String>::new(), Scoring::Weighted, &prices, &relics);

    let mut orders = std::collections::BTreeSet::new();
    for rotation in 0..3 {
        let mut input = relics.to_vec();
        input.rotate_left(rotation);
        let ranked = rank_held(&input, &mine, &nobody, &held);
        orders.insert(ranked.iter().map(|r| r.name.clone()).collect::<Vec<_>>());
        input.reverse();
        let ranked = rank_held(&input, &mine, &nobody, &held);
        orders.insert(ranked.iter().map(|r| r.name.clone()).collect::<Vec<_>>());
    }
    assert_eq!(orders.len(), 1, "{orders:?}");
}
