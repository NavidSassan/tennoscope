//! F5 behaviour from requirements.md, on hand-built relics whose numbers are worked out here.

use relic_planner::{
    Goal, Held, Location, NeededItem, NeededPart, Prices, Rarity, Refinement, Relic, Reward,
    Scoring, Verdict, Wants, expected_runs, plan, squad,
};

const COMMON: [f64; 4] = [25.33, 23.33, 20.0, 16.67];
const UNCOMMON: [f64; 4] = [11.0, 13.0, 17.0, 20.0];
const RARE: [f64; 4] = [2.0, 4.0, 6.0, 10.0];

fn bp(part: &str) -> String {
    format!("/Lotus/Types/Recipes/Test/{part}Blueprint")
}

fn relic(name: &str, vaulted: bool, rewards: &[(&str, [f64; 4])]) -> Relic {
    Relic {
        path: format!(
            "/Lotus/Types/Game/Projections/{}Bronze",
            name.replace(' ', "")
        ),
        name: name.to_owned(),
        vaulted,
        rewards: rewards
            .iter()
            .map(|(part, chances)| Reward {
                path: Some(bp(part)),
                name: format!("{part} Blueprint"),
                chances: *chances,
            })
            .collect(),
        locations: vec![],
    }
}

/// Six rewards like a real relic: the named parts plus filler nobody needs.
fn relic6(name: &str, vaulted: bool, common: &str, uncommon: &str, rare: &str) -> Relic {
    relic(
        name,
        vaulted,
        &[
            (common, COMMON),
            (&format!("{name}Filler1"), COMMON),
            (&format!("{name}Filler2"), COMMON),
            (uncommon, UNCOMMON),
            (&format!("{name}Filler3"), UNCOMMON),
            (rare, RARE),
        ],
    )
}

fn part(name: &str) -> NeededPart {
    NeededPart {
        path: format!("/Lotus/Types/Recipes/Test/{name}Component"),
        held_as: vec![
            format!("/Lotus/Types/Recipes/Test/{name}Component"),
            bp(name),
        ],
        copies: 1,
    }
}

fn item(path: &str, kind: &str, started: bool, parts: &[&str]) -> NeededItem {
    NeededItem {
        path: format!("/Lotus/Items/{path}"),
        kind: kind.to_owned(),
        started,
        missing: parts.iter().map(|p| part(p)).collect(),
    }
}

fn held(entries: &[(&Relic, [u32; 4])]) -> Held {
    entries.iter().map(|(r, c)| (r.path.clone(), *c)).collect()
}

fn wants(needs: &[NeededItem], relics: &[Relic]) -> Wants {
    Wants::new(
        needs,
        &Goal::Completion,
        Scoring::Chance,
        &Prices::new(),
        relics,
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn chance_is_the_summed_chance_of_needed_parts_at_each_refinement() {
    let r = relic6("Axi T1", false, "Gun", "Unused", "Helm");
    let relics = vec![r.clone()];
    let needs = vec![item("Gun", "Primary", false, &["Gun", "Helm"])];
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &held(&[(&r, [1, 0, 0, 0])]),
        Some(0),
        &Prices::new(),
    );

    let ranked = &p.ranked[0];
    let want = [0.2733, 0.2733, 0.26, 0.2667];
    for (got, want) in ranked.chance.iter().zip(want) {
        assert!(close(*got, want), "{:?}", ranked.chance);
    }
    assert_eq!(ranked.score, ranked.chance, "default scoring is the chance");
    let needed: Vec<_> = ranked
        .rewards
        .iter()
        .filter(|w| w.needed)
        .map(|w| w.name.as_str())
        .collect();
    assert_eq!(needed, ["Gun Blueprint", "Helm Blueprint"]);
}

#[test]
fn rewards_match_needs_by_path_not_by_name() {
    // Same display name as the needed part, different path: never a match.
    let mut r = relic6("Axi T1", false, "Gun", "Unused", "Helm");
    r.rewards[0].path = Some("/Lotus/Types/Recipes/Other/GunBlueprint".to_owned());
    let relics = vec![r.clone()];
    let needs = vec![item("Gun", "Primary", false, &["Gun"])];
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &held(&[(&r, [1, 0, 0, 0])]),
        Some(0),
        &Prices::new(),
    );
    assert!(p.ranked.is_empty(), "{:?}", p.ranked);

    // A reward without a resolved path never matches either.
    r.rewards[0].path = None;
    let relics = vec![r.clone()];
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &held(&[(&r, [1, 0, 0, 0])]),
        Some(0),
        &Prices::new(),
    );
    assert!(p.ranked.is_empty());
}

#[test]
fn only_held_relics_that_drop_a_needed_part_are_ranked() {
    let a = relic6("Lith A1", false, "Gun", "X1", "X2");
    let b = relic6("Lith B1", false, "Y1", "Y2", "Y3");
    let c = relic6("Lith C1", false, "Gun", "Z1", "Z2");
    let relics = vec![a.clone(), b.clone(), c.clone()];
    let needs = vec![item("Gun", "Primary", false, &["Gun"])];
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &held(&[(&a, [2, 0, 0, 0]), (&b, [5, 0, 0, 0]), (&c, [0, 0, 0, 0])]),
        Some(0),
        &Prices::new(),
    );
    let names: Vec<_> = p.ranked.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Lith A1"]);
    assert_eq!(p.ranked[0].held, [2, 0, 0, 0]);
}

#[test]
fn default_ranking_is_by_chance_and_weighted_ranking_is_optional() {
    // P: a cheap common of an unstarted item with two missing parts.
    // Q: the expensive rare that is the last part of a started item.
    let p_relic = relic6("Meso P1", false, "Cheap", "X1", "X2");
    let q_relic = relic6("Meso Q1", false, "Y1", "Y2", "Dear");
    let relics = vec![p_relic.clone(), q_relic.clone()];
    let needs = vec![
        item("CheapGun", "Primary", false, &["Cheap", "NotInRelics"]),
        item("DearGun", "Primary", true, &["Dear"]),
    ];
    let mut prices = Prices::new();
    prices.insert(bp("Cheap"), 2.0);
    prices.insert(bp("Dear"), 100.0);
    let h = held(&[(&p_relic, [1, 0, 0, 0]), (&q_relic, [1, 0, 0, 0])]);

    let chance = Wants::new(&needs, &Goal::Completion, Scoring::Chance, &prices, &relics);
    let names: Vec<_> = plan(&relics, &chance, &h, Some(0), &prices)
        .ranked
        .into_iter()
        .map(|r| r.name)
        .collect();
    assert_eq!(names, ["Meso P1", "Meso Q1"]);

    let weighted = Wants::new(
        &needs,
        &Goal::Completion,
        Scoring::Weighted,
        &prices,
        &relics,
    );
    // 2p is under the floor of 5; 100p ×1.5 (started) ×2 (last part).
    assert_eq!(weighted.weight(&bp("Cheap")), Some(5.0));
    assert_eq!(weighted.weight(&bp("Dear")), Some(300.0));
    let ranked = plan(&relics, &weighted, &h, Some(0), &prices).ranked;
    let names: Vec<_> = ranked.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Meso Q1", "Meso P1"]);
    assert!(close(ranked[0].score[0], 0.02 * 300.0));
    assert!(ranked[0].last_part);
    assert!(!ranked[1].last_part);
}

#[test]
fn weighted_price_defaults_and_the_highest_weight_wins() {
    let relics = vec![relic6("Neo W1", false, "Shared", "Unpriced", "Zero")];
    let needs = vec![
        item("A", "Melee", false, &["Shared", "Unpriced", "Zero"]),
        item("B", "Melee", true, &["Shared"]),
    ];
    let mut prices = Prices::new();
    prices.insert(bp("Shared"), 20.0);
    prices.insert(bp("Zero"), 0.0);
    let w = Wants::new(
        &needs,
        &Goal::Completion,
        Scoring::Weighted,
        &prices,
        &relics,
    );
    assert_eq!(
        w.weight(&bp("Unpriced")),
        Some(10.0),
        "no price counts as 10p"
    );
    assert_eq!(
        w.weight(&bp("Zero")),
        Some(10.0),
        "a 0p price counts as unknown, like plan.py"
    );
    // A: 20, B: 20 ×1.5 ×2 = 60.
    assert_eq!(w.weight(&bp("Shared")), Some(60.0));
    assert_eq!(w.weight(&bp("NotNeeded")), None);
}

#[test]
fn the_held_refinement_with_the_best_score_is_the_one_to_run() {
    let rare = relic6("Axi R1", false, "X1", "X2", "Rare");
    let common = relic6("Axi C1", false, "Common", "Y1", "Y2");
    let relics = vec![rare.clone(), common.clone()];
    let needs = vec![item("Gun", "Primary", false, &["Rare", "Common"])];
    let h = held(&[(&rare, [1, 0, 0, 1]), (&common, [1, 0, 0, 1])]);
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &h,
        Some(0),
        &Prices::new(),
    );
    let by_name = |n: &str| p.ranked.iter().find(|r| r.name == n).unwrap();
    assert_eq!(by_name("Axi R1").use_refinement, Refinement::Radiant);
    // A Radiant copy lowers a common's chance; plan.py would still run the Radiant one.
    assert_eq!(by_name("Axi C1").use_refinement, Refinement::Intact);
    let names: Vec<_> = p.ranked.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        ["Axi C1", "Axi R1"],
        "ranked by the score at the refinement in use"
    );
}

#[test]
fn rewards_carry_rarity_from_the_intact_chance_and_radshare_odds() {
    let r = relic6("Lith R1", false, "X1", "X2", "Rare");
    let relics = vec![r.clone()];
    let needs = vec![item("Gun", "Primary", false, &["Rare"])];
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &held(&[(&r, [0, 0, 0, 1])]),
        Some(0),
        &Prices::new(),
    );
    let ranked = &p.ranked[0];
    let rarities: Vec<_> = ranked.rewards.iter().map(|w| w.rarity).collect();
    assert_eq!(
        rarities,
        [
            Rarity::Common,
            Rarity::Common,
            Rarity::Common,
            Rarity::Uncommon,
            Rarity::Uncommon,
            Rarity::Rare
        ]
    );
    assert!(close(ranked.rewards[5].chances[3], 0.10));
    // Four Radiant copies, any of the four rewards can be picked: 1 − 0.9⁴.
    assert!(close(ranked.radshare, 0.3439), "{}", ranked.radshare);
}

#[test]
fn farm_lists_unvaulted_relics_that_drop_a_needed_part_best_first() {
    let vaulted = relic6("Axi V1", true, "Gun", "X1", "X2");
    let mut far = relic6("Axi F1", false, "Y1", "Helm", "X3");
    far.locations = vec![
        Location {
            chance: 14.29,
            location: "Sedna/Hydron (Defense), Rotation C".into(),
        },
        Location {
            chance: 7.0,
            location: "Void/Mot (Survival), Rotation B".into(),
        },
    ];
    let near = relic6("Axi N1", false, "Gun", "Z1", "Z2");
    let useless = relic6("Axi U1", false, "W1", "W2", "W3");
    let relics = vec![vaulted.clone(), far.clone(), near.clone(), useless];
    let needs = vec![item("Gun", "Primary", false, &["Gun", "Helm"])];
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &held(&[(&far, [1, 0, 0, 2])]),
        Some(0),
        &Prices::new(),
    );
    let farm: Vec<_> = p.farm.iter().map(|f| (f.name.as_str(), f.held)).collect();
    assert_eq!(farm, [("Axi N1", 0), ("Axi F1", 3)]);
    assert!(close(p.farm[0].chance, 0.2533));
    assert!(close(p.farm[1].chance, 0.11));
    assert_eq!(
        p.farm[1].location.as_deref(),
        Some("Sedna/Hydron (Defense), Rotation C")
    );
    assert_eq!(p.farm[0].location, None);
}

#[test]
fn goal_target_counts_only_that_items_parts() {
    let r = relic6("Neo G1", false, "A", "B", "X");
    let relics = vec![r];
    let needs = vec![
        item("ItemA", "Primary", false, &["A"]),
        item("ItemB", "Primary", false, &["B"]),
    ];
    let w = Wants::new(
        &needs,
        &Goal::Target("/Lotus/Items/ItemB".into()),
        Scoring::Chance,
        &Prices::new(),
        &relics,
    );
    assert_eq!(w.weight(&bp("A")), None);
    assert_eq!(w.weight(&bp("B")), Some(1.0));

    // A target you already own (not among the needs) needs nothing.
    let w = Wants::new(
        &needs,
        &Goal::Target("/Lotus/Items/Owned".into()),
        Scoring::Chance,
        &Prices::new(),
        &relics,
    );
    assert_eq!(w.weight(&bp("A")), None);
    assert_eq!(w.weight(&bp("B")), None);
}

#[test]
fn goal_next_of_type_takes_the_first_item_of_that_kind_in_f4_order() {
    let relics = vec![relic6("Neo G1", false, "Frame", "Gun1", "Gun2")];
    let needs = vec![
        item("Frame", "Warframe", true, &["Frame"]),
        item("Gun1", "Primary", true, &["Gun1"]),
        item("Gun2", "Primary", false, &["Gun2"]),
    ];
    let w = Wants::new(
        &needs,
        &Goal::NextOfType("Primary".into()),
        Scoring::Chance,
        &Prices::new(),
        &relics,
    );
    assert_eq!(w.weight(&bp("Frame")), None);
    assert_eq!(w.weight(&bp("Gun1")), Some(1.0));
    assert_eq!(w.weight(&bp("Gun2")), None);
}

/// R1: vaulted, its rare is a (V) part; every step gains 0.0008 per trace.
/// R2: unvaulted uncommon; per trace from Intact: Exceptional 0.0008, Flawless 0.0012,
/// Radiant 0.0009; Flawless→Radiant 0.0006. R3: a needed common, which refining only lowers.
/// F17's list in one weighting: a pinned target comes before the completion fallback however
/// small its chance, and a part both goals name counts once, for the first.
#[test]
fn a_goal_list_ranks_for_the_first_goal_before_the_next() {
    // Lith A1: the pinned Helm as its rare (2 %) and nothing else needed.
    // Lith B1: two fallback parts as commons (50.66 %) and no pinned part.
    // Lith C1: the pinned Helm as its rare, plus one fallback common.
    let a = relic6("Lith A1", false, "NobodyA", "NobodyB", "Helm");
    let b = relic6("Lith B1", false, "Gun", "NobodyC", "NobodyD");
    let b = Relic {
        rewards: {
            let mut rewards = b.rewards.clone();
            rewards[1].path = Some(bp("Blade"));
            rewards
        },
        ..b
    };
    let c = relic6("Lith C1", false, "Gun", "NobodyE", "Helm");
    let relics = vec![a.clone(), b.clone(), c.clone()];
    let needs = vec![
        item("Frame", "Warframe", false, &["Helm"]),
        item("Gun", "Primary", false, &["Gun"]),
        item("Blade", "Melee", false, &["Blade"]),
    ];
    let one = |goal: &Goal| Wants::new(&needs, goal, Scoring::Chance, &Prices::new(), &relics);
    let target = Goal::Target("/Lotus/Items/Frame".to_owned());
    let stock = held(&[(&a, [1, 0, 0, 0]), (&b, [1, 0, 0, 0]), (&c, [1, 0, 0, 0])]);

    // Completion alone: the two commons win, as F5 always ranked.
    let alone = plan(
        &relics,
        &one(&Goal::Completion),
        &stock,
        Some(0),
        &Prices::new(),
    );
    let names = |p: &relic_planner::RelicPlan| -> Vec<String> {
        p.ranked.iter().map(|r| r.name.clone()).collect()
    };
    assert_eq!(names(&alone), ["Lith B1", "Lith C1", "Lith A1"]);

    // The list [Frame, completion]: any chance at the Helm outranks every fallback part, and
    // between two relics with the same Helm chance the fallback part decides.
    let list = Wants::in_priority(vec![one(&target), one(&Goal::Completion)]);
    let listed = plan(&relics, &list, &stock, Some(0), &Prices::new());
    assert_eq!(names(&listed), ["Lith C1", "Lith A1", "Lith B1"]);

    // What a relic is worth to the player is still its chance of any part on the list.
    let c_ranked = &listed.ranked[0];
    assert!(close(c_ranked.chance[0], 0.2733), "{:?}", c_ranked.chance);
    let b_ranked = &listed.ranked[2];
    assert!(close(b_ranked.chance[0], 0.5066), "{:?}", b_ranked.chance);

    // Every goal's parts are needs, items are listed once in list order, and the last-part
    // flag of either goal survives.
    for part in ["Helm", "Gun", "Blade"] {
        assert!(list.weight(&bp(part)).is_some(), "{part}");
        assert!(list.is_last(&bp(part)), "{part}");
    }
    assert!(list.weight(&bp("Helm")).unwrap() > 1000.0 * list.weight(&bp("Gun")).unwrap());
    assert_eq!(
        list.items().collect::<Vec<_>>(),
        [
            "/Lotus/Items/Frame",
            "/Lotus/Items/Gun",
            "/Lotus/Items/Blade"
        ]
    );

    // A list of one goal is that goal's own weighting, unscaled.
    let single = Wants::in_priority(vec![one(&Goal::Completion)]);
    assert_eq!(single.weight(&bp("Helm")), Some(1.0));
}

fn trace_fixture() -> (Vec<Relic>, Vec<NeededItem>) {
    let r1 = relic6("Axi R1", true, "X1", "X2", "Vaulted");
    let r2 = relic6("Axi R2", false, "Y1", "Open", "Y2");
    let r3 = relic6("Axi R3", false, "Common", "Z1", "Z2");
    let needs = vec![item(
        "Gun",
        "Primary",
        false,
        &["Vaulted", "Open", "Common"],
    )];
    (vec![r1, r2, r3], needs)
}

fn advice(
    relics: &[Relic],
    needs: &[NeededItem],
    h: &Held,
    traces: Option<u32>,
) -> Vec<(String, Verdict, Refinement, Option<Refinement>, u32, u32)> {
    plan(relics, &wants(needs, relics), h, traces, &Prices::new())
        .refining
        .advice
        .into_iter()
        .map(|a| (a.name, a.verdict, a.from, a.to, a.copies, a.traces))
        .collect()
}

#[test]
fn trace_plan_puts_vaulted_parts_first_then_chance_per_trace() {
    use Refinement::*;
    let (relics, needs) = trace_fixture();
    let h = held(&[
        (&relics[0], [1, 0, 0, 0]),
        (&relics[1], [1, 0, 0, 0]),
        (&relics[2], [1, 0, 0, 0]),
    ]);

    // 100 traces: R2's Flawless has the better ratio, but R1 drops a (V) part.
    let a = advice(&relics, &needs, &h, Some(100));
    assert_eq!(
        a,
        [
            (
                "Axi R1".into(),
                Verdict::Refine,
                Intact,
                Some(Radiant),
                1,
                100
            ),
            (
                "Axi R2".into(),
                Verdict::Later,
                Intact,
                Some(Flawless),
                0,
                50
            ),
            ("Axi R3".into(), Verdict::No, Intact, None, 0, 0),
        ]
    );

    // 150: then R2 to Flawless, its best gain per trace.
    let a = advice(&relics, &needs, &h, Some(150));
    assert_eq!(
        a[1],
        (
            "Axi R2".into(),
            Verdict::Refine,
            Intact,
            Some(Flawless),
            1,
            50
        )
    );

    // 200: each copy is refined once, so R2 stops at Flawless and 50 traces stay unspent.
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &h,
        Some(200),
        &Prices::new(),
    );
    let r2 = &p.refining.advice[1];
    assert_eq!(
        (r2.verdict, r2.from, r2.to, r2.copies, r2.traces),
        (Verdict::Refine, Intact, Some(Flawless), 1, 50)
    );
    assert!(close(r2.score_before, 0.11) && close(r2.score_after, 0.17));
    assert_eq!(p.refining.traces_planned, 150);
    assert_eq!(p.refining.traces_held, Some(200));
    // Ranked at the refinement each relic is run at after refining: R3 0.2533, R2 0.17, R1 0.10.
    let order: Vec<_> = p
        .ranked
        .iter()
        .map(|r| (r.name.as_str(), r.run_refinement))
        .collect();
    assert_eq!(
        order,
        [
            ("Axi R3", Intact),
            ("Axi R2", Flawless),
            ("Axi R1", Radiant)
        ]
    );
    assert!(p.refining.advice[0].vaulted_part && !r2.vaulted_part);
}

#[test]
fn trace_plan_refines_copies_within_the_budget() {
    use Refinement::*;
    let (relics, needs) = trace_fixture();
    // Three Intact R2: the second copy to Flawless (0.0012) beats the first one on to Radiant.
    let h = held(&[(&relics[1], [3, 0, 0, 0])]);
    let a = advice(&relics, &needs, &h, Some(120));
    assert_eq!(
        a,
        [(
            "Axi R2".into(),
            Verdict::Refine,
            Intact,
            Some(Flawless),
            2,
            100
        )]
    );
}

#[test]
fn refining_an_already_refined_relic_costs_the_difference() {
    use Refinement::*;
    let (relics, needs) = trace_fixture();
    // Exceptional → Flawless: +0.04 for 25 traces beats Exceptional → Radiant (+0.07 for 75).
    let h = held(&[(&relics[1], [0, 1, 0, 0])]);
    let a = advice(&relics, &needs, &h, Some(25));
    assert_eq!(
        a,
        [(
            "Axi R2".into(),
            Verdict::Refine,
            Exceptional,
            Some(Flawless),
            1,
            25
        )]
    );
}

#[test]
fn unknown_traces_refine_nothing() {
    use Refinement::*;
    let (relics, needs) = trace_fixture();
    let h = held(&[(&relics[0], [1, 0, 0, 0])]);
    let p = plan(&relics, &wants(&needs, &relics), &h, None, &Prices::new());
    assert_eq!(p.refining.traces_held, None);
    assert_eq!(p.refining.traces_planned, 0);
    let a = &p.refining.advice[0];
    assert_eq!(
        (a.verdict, a.to, a.copies, a.traces),
        (Verdict::Later, Some(Radiant), 0, 100)
    );
}

#[test]
fn squad_relics_are_shown_for_any_relic_and_never_ranked() {
    let mine = relic6("Lith M1", false, "Gun", "X1", "X2");
    let theirs = relic6("Lith S1", true, "Y1", "Helm", "Gun");
    let relics = vec![mine.clone(), theirs.clone()];
    let needs = vec![item("Gun", "Primary", false, &["Gun", "Helm"])];
    let w = wants(&needs, &relics);
    let h = held(&[(&mine, [1, 0, 0, 0])]);
    let before = plan(&relics, &w, &h, Some(0), &Prices::new());

    let s = squad(
        &relics,
        &w,
        &[
            (theirs.path.clone(), Refinement::Radiant),
            ("/Lotus/Unknown".into(), Refinement::Intact),
        ],
    );
    assert_eq!(s.len(), 1, "unknown relic paths are skipped");
    assert_eq!(s[0].name, "Lith S1");
    assert_eq!(s[0].refinement, Refinement::Radiant);
    assert!(close(s[0].chance, 0.30));
    let needed: Vec<_> = s[0].needed.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(needed, ["Helm Blueprint", "Gun Blueprint"]);

    // The squad's relic isn't held, so it isn't ranked; the plan is the same as before.
    let after = plan(&relics, &w, &h, Some(0), &Prices::new());
    assert_eq!(before, after);
    assert!(after.ranked.iter().all(|r| r.name != "Lith S1"));
}

#[test]
fn bare_paths_get_the_price_rule_without_started_or_last_factors() {
    let relics = vec![relic6("Neo P1", true, "Dear", "Cheap", "Unpriced")];
    let mut prices = Prices::new();
    prices.insert(bp("Dear"), 100.0);
    prices.insert(bp("Cheap"), 2.0);
    let paths = [bp("Dear"), bp("Cheap"), bp("Unpriced")];
    let w = Wants::from_paths(paths.clone(), Scoring::Weighted, &prices, &relics);
    assert_eq!(w.weight(&bp("Dear")), Some(100.0));
    assert_eq!(w.weight(&bp("Cheap")), Some(5.0));
    assert_eq!(w.weight(&bp("Unpriced")), Some(10.0));
    let w = Wants::from_paths(paths, Scoring::Chance, &prices, &relics);
    assert_eq!(w.weight(&bp("Dear")), Some(1.0));
    assert!(!w.is_last(&bp("Dear")));
    assert_eq!(w.iter().count(), 3);
}

fn stacks(
    p: &relic_planner::RelicPlan,
) -> Vec<(Verdict, Refinement, Option<Refinement>, u32, u32)> {
    p.refining
        .advice
        .iter()
        .map(|a| (a.verdict, a.from, a.to, a.copies, a.traces))
        .collect()
}

#[test]
fn each_held_stack_gets_its_own_advice() {
    use Refinement::*;
    let (relics, needs) = trace_fixture();
    let needs = vec![NeededItem {
        missing: vec![part("Open")],
        ..needs[0].clone()
    }];
    // Exceptional→Flawless gains 4 points for 25, Intact→Flawless 6 for 50: both fit in 75.
    let h = held(&[(&relics[1], [1, 1, 0, 0])]);
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &h,
        Some(75),
        &Prices::new(),
    );
    assert_eq!(
        stacks(&p),
        [
            (Verdict::Refine, Exceptional, Some(Flawless), 1, 25),
            (Verdict::Refine, Intact, Some(Flawless), 1, 50),
        ]
    );
    assert_eq!(p.refining.traces_planned, 75);
    let a = &p.refining.advice[0];
    assert!(close(a.chance_before, 0.13) && close(a.chance_after, 0.17));
}

#[test]
fn a_relic_runs_at_its_best_copy_after_refining() {
    use Refinement::*;
    let (relics, needs) = trace_fixture();
    let needs = vec![NeededItem {
        missing: vec![part("Open")],
        ..needs[0].clone()
    }];
    // Intact→Flawless is planned (17%), but the held Radiant copy (20%) is still the best run.
    let h = held(&[(&relics[1], [1, 0, 0, 1])]);
    let p = plan(
        &relics,
        &wants(&needs, &relics),
        &h,
        Some(50),
        &Prices::new(),
    );
    assert_eq!(p.ranked[0].run_refinement, Radiant);
    assert_eq!(
        stacks(&p),
        [
            (Verdict::Refine, Intact, Some(Flawless), 1, 50),
            (Verdict::No, Radiant, None, 0, 0),
        ]
    );
    // Unknown traces spend nothing; the Radiant copy is still the one to run.
    let p = plan(&relics, &wants(&needs, &relics), &h, None, &Prices::new());
    assert_eq!(p.refining.traces_planned, 0);
    assert_eq!(p.ranked[0].run_refinement, Radiant);
    assert_eq!(
        stacks(&p)[0],
        (Verdict::Later, Intact, Some(Flawless), 0, 50)
    );
}

#[test]
fn traces_go_by_chance_gained_even_under_weighted_scoring() {
    // A needed 5p common and a needed 100p rare: refining raises the weighted score but not the
    // chance of a needed part (27.33% at Intact and Exceptional, then lower).
    let r = relic6("Axi W1", false, "Cheap", "X1", "Dear");
    let relics = vec![r.clone()];
    let needs = vec![item("Gun", "Primary", false, &["Cheap", "Dear"])];
    let mut prices = Prices::new();
    prices.insert(bp("Cheap"), 5.0);
    prices.insert(bp("Dear"), 100.0);
    let w = Wants::new(
        &needs,
        &Goal::Completion,
        Scoring::Weighted,
        &prices,
        &relics,
    );
    let p = plan(
        &relics,
        &w,
        &held(&[(&r, [1, 0, 0, 0])]),
        Some(100),
        &prices,
    );
    assert!(
        p.ranked[0].score[3] > p.ranked[0].score[0],
        "weighted score does rise"
    );
    assert_eq!(p.refining.traces_planned, 0);
    assert_eq!(stacks(&p), [(Verdict::No, Refinement::Intact, None, 0, 0)]);
}

#[test]
fn each_reward_carries_its_own_vaulted_mark() {
    // A: only the vaulted relic drops it. B: the open relic drops it too. C: the open relic
    // drops it under its other held-as path (the built component), so it isn't (V) either.
    let mut open = relic6("Lith O1", false, "B", "X1", "X2");
    open.rewards[1].path = Some("/Lotus/Types/Recipes/Test/CComponent".into());
    let vaulted = relic6("Lith V1", true, "A", "B", "C");
    let relics = vec![open, vaulted.clone()];
    let needs = vec![item("Gun", "Primary", false, &["A", "B", "C"])];
    let w = wants(&needs, &relics);
    let p = plan(
        &relics,
        &w,
        &held(&[(&vaulted, [1, 0, 0, 0])]),
        Some(0),
        &Prices::new(),
    );
    let marks: Vec<_> = p.ranked[0]
        .rewards
        .iter()
        .filter(|r| r.needed)
        .map(|r| (r.name.as_str(), r.vaulted_only))
        .collect();
    assert_eq!(
        marks,
        [
            ("A Blueprint", true),
            ("B Blueprint", false),
            ("C Blueprint", false)
        ]
    );
    assert!(
        !p.ranked[0]
            .rewards
            .iter()
            .any(|r| !r.needed && r.vaulted_only)
    );
    assert!(w.is_vaulted_only(&bp("A")) && !w.is_vaulted_only(&bp("C")));
}

#[test]
fn goal_next_of_type_takes_the_item_with_the_fewest_expected_runs() {
    // Gun1 comes first in F4's order but its one missing part drops at 2% (50 runs); Gun2's two
    // parts drop at 25.33% each (about 8 runs).
    let relics = vec![
        relic6("Neo G2", false, "Gun2a", "X1", "Gun1"),
        relic6("Neo G3", false, "Gun2b", "X2", "X3"),
    ];
    let needs = vec![
        item("Gun1", "Primary", true, &["Gun1"]),
        item("Gun2", "Primary", false, &["Gun2a", "Gun2b"]),
        item("Gun3", "Primary", false, &["NoRelic"]),
    ];
    let w = Wants::new(
        &needs,
        &Goal::NextOfType("Primary".into()),
        Scoring::Chance,
        &Prices::new(),
        &relics,
    );
    assert_eq!(w.weight(&bp("Gun1")), None);
    assert_eq!(w.weight(&bp("Gun2a")), Some(1.0));
    assert_eq!(w.weight(&bp("Gun2b")), Some(1.0));

    // With no estimate for any item (no relic drops them), F4's order decides.
    let needs = vec![
        item("Gun3", "Primary", false, &["NoRelic"]),
        item("Gun4", "Primary", false, &["NoRelic2"]),
    ];
    let w = Wants::new(
        &needs,
        &Goal::NextOfType("Primary".into()),
        Scoring::Chance,
        &Prices::new(),
        &relics,
    );
    assert_eq!(w.weight(&bp("NoRelic")), Some(1.0));
    assert_eq!(w.weight(&bp("NoRelic2")), None);
}

#[test]
fn goal_next_of_type_keeps_f4_order_when_the_runs_are_equal_up_to_summation_noise() {
    // Both guns need three parts at 11%, 11% and 25.33%, so they take the same number of runs.
    // Summed in a different order the two floats differ in their last digit (the second comes
    // out smaller); that noise must not move GunB ahead of GunA, which F4 lists first.
    let relics = vec![relic(
        "Neo T1",
        false,
        &[
            ("A1", UNCOMMON),
            ("A2", COMMON),
            ("A3", UNCOMMON),
            ("B1", UNCOMMON),
            ("B2", UNCOMMON),
            ("B3", COMMON),
        ],
    )];
    let a = item("GunA", "Primary", false, &["A1", "A2", "A3"]);
    let b = item("GunB", "Primary", false, &["B1", "B2", "B3"]);
    let (runs_a, runs_b) = (
        expected_runs(&a, &relics).unwrap(),
        expected_runs(&b, &relics).unwrap(),
    );
    assert!(
        runs_b < runs_a && runs_a - runs_b < 1e-9,
        "{runs_a} {runs_b}"
    );
    let w = Wants::new(
        &[a, b],
        &Goal::NextOfType("Primary".into()),
        Scoring::Chance,
        &Prices::new(),
        &relics,
    );
    assert_eq!(w.weight(&bp("A1")), Some(1.0));
    assert_eq!(w.weight(&bp("B1")), None);
}

#[test]
fn goal_next_of_type_counts_every_missing_copy() {
    // A needs two copies of a 25.33% common (~7.9 runs), B one copy of another (~3.9 runs). A
    // comes first in F4's order; with copies ignored they would tie and A would win.
    let relics = vec![
        relic6("Lith C3", false, "Twice", "X1", "X2"),
        relic6("Lith C4", false, "Once", "X3", "X4"),
    ];
    let mut a = item("A", "Melee", false, &["Twice"]);
    a.missing[0].copies = 2;
    let needs = vec![a.clone(), item("B", "Melee", false, &["Once"])];
    assert!((expected_runs(&a, &relics).unwrap() - 2.0 / 0.2533).abs() < 1e-9);
    let w = Wants::new(
        &needs,
        &Goal::NextOfType("Melee".into()),
        Scoring::Weighted,
        &Prices::new(),
        &relics,
    );
    assert_eq!(w.weight(&bp("Twice")), None);
    assert!(w.weight(&bp("Once")).is_some());

    // Two copies are still one missing kind: the last part, ×2 under weighted scoring.
    let w = Wants::new(
        &needs[..1],
        &Goal::Completion,
        Scoring::Weighted,
        &Prices::new(),
        &relics,
    );
    assert!(w.is_last(&bp("Twice")));
    assert_eq!(w.weight(&bp("Twice")), Some(20.0));

    // No unvaulted relic drops it: unknown, never 0.
    assert_eq!(
        expected_runs(&item("C", "Melee", false, &["NoRelic"]), &relics),
        None
    );
}

#[test]
fn near_equal_scores_sort_the_same_whatever_the_input_order() {
    // Weighted scores 2, 2 + 7.5e-13 and 2 + 1.5e-12: a pairwise-ε tie rule is not transitive
    // and gave ABC, BCA or CAB by input order. On the 1e-9 grid all three tie, then go by name.
    let mk = |name: &str, extra: f64| {
        let mut r = relic6(
            name,
            false,
            &format!("{}Part", name.replace(' ', "")),
            "U",
            "R",
        );
        r.rewards[0].chances = [20.0 + extra, 0.0, 0.0, 0.0];
        r
    };
    let (a, b, c) = (
        mk("Lith A9", 0.0),
        mk("Lith B9", 7.5e-12),
        mk("Lith C9", 1.5e-11),
    );
    let needs = vec![item(
        "G",
        "Primary",
        false,
        &["LithA9Part", "LithB9Part", "LithC9Part"],
    )];
    for relics in [
        vec![a.clone(), b.clone(), c.clone()],
        vec![b.clone(), c.clone(), a.clone()],
        vec![c.clone(), a.clone(), b.clone()],
    ] {
        let h = held(&[(&a, [1, 0, 0, 0]), (&b, [1, 0, 0, 0]), (&c, [1, 0, 0, 0])]);
        let w = Wants::new(
            &needs,
            &Goal::Completion,
            Scoring::Weighted,
            &Prices::new(),
            &relics,
        );
        let names: Vec<_> = plan(&relics, &w, &h, None, &Prices::new())
            .ranked
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, ["Lith A9", "Lith B9", "Lith C9"]);
    }
}
