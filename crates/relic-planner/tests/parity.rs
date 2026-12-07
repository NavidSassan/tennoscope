//! Parity with Dominik's planner (plan.py) on the scrubbed DB copy, with its optional weighted
//! scoring. Fixtures are cut by `tests/fixtures/cut_fixtures.py` from a run of
//! `tests/fixtures/dump_reference.py`; see the fixture README in STATUS.md.
//!
//! plan.py's ranking ignores Void Traces (it only tips "refine"), so these run with traces
//! unknown: nothing is refined and every relic is ranked at the refinement it is held at.
//! `navid_*` tests check the default chance ranking and the trace plan against Navid's
//! relics.py on the same copy, fed with relics.py's own needed parts so they test F5 alone.

use std::collections::HashMap;

use relic_planner::{
    Goal, Held, Location, NeededItem, NeededPart, Prices, Refinement, Relic, Reward, Scoring,
    Verdict, Wants, plan,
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

#[derive(Deserialize)]
struct Expected {
    part_weight: HashMap<String, f64>,
    crack: Vec<ExpCrack>,
    farm: Vec<ExpFarm>,
    summary_crack: Vec<SummaryCrack>,
}

#[derive(Deserialize)]
struct ExpCrack {
    name: String,
    chance: f64,
    score: f64,
    #[serde(rename = "use")]
    use_refinement: String,
    p_rad: f64,
    n: u32,
    use_best_held: String,
    score_best_held: f64,
}

#[derive(Deserialize)]
struct ExpFarm {
    name: String,
    chance: f64,
    score: f64,
    owned: u32,
    #[serde(rename = "where")]
    location: String,
}

#[derive(Deserialize)]
struct SummaryCrack {
    relic: String,
    p: f64,
    p_rad: f64,
    last: bool,
}

fn load<T: for<'de> Deserialize<'de>>(name: &str) -> T {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn refinement(name: &str) -> Refinement {
    match name {
        "Intact" => Refinement::Intact,
        "Exceptional" => Refinement::Exceptional,
        "Flawless" => Refinement::Flawless,
        "Radiant" => Refinement::Radiant,
        other => panic!("unknown refinement {other}"),
    }
}

struct Fixture {
    relics: Vec<Relic>,
    needs: Vec<NeededItem>,
    held: Held,
    prices: Prices,
    expected: Expected,
}

fn fixture() -> Fixture {
    let relics: Vec<FixRelic> = load("relics.json");
    let needs: FixNeeds = load("needs.json");
    Fixture {
        relics: relics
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
            .collect(),
        needs: needs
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
            .collect(),
        held: needs.held_relics,
        prices: needs.prices,
        expected: load("expected-weighted.json"),
    }
}

const EPS: f64 = 1e-9;

/// Names grouped into runs of equal score, in order. plan.py breaks ties by DB row order, which
/// a path-keyed planner doesn't reproduce, so order is compared between tie groups only.
fn tie_groups<'a>(rows: impl Iterator<Item = (&'a str, f64)>) -> Vec<Vec<&'a str>> {
    let mut groups: Vec<(f64, Vec<&str>)> = Vec::new();
    for (name, score) in rows {
        match groups.last_mut() {
            Some((s, names)) if (*s - score).abs() < EPS => names.push(name),
            _ => groups.push((score, vec![name])),
        }
    }
    groups
        .into_iter()
        .map(|(_, mut names)| {
            names.sort_unstable();
            names
        })
        .collect()
}

#[test]
fn weights_match_plan_py_by_path() {
    let f = fixture();
    let wants = Wants::new(
        &f.needs,
        &Goal::Completion,
        Scoring::Weighted,
        &f.prices,
        &f.relics,
    );
    let mut checked = 0;
    for reward in f.relics.iter().flat_map(|r| &r.rewards) {
        let path = reward.path.as_deref().unwrap();
        let want = f.expected.part_weight.get(&reward.name).copied();
        let got = wants.weight(path);
        assert!(
            match (got, want) {
                (Some(g), Some(w)) => (g - w).abs() < EPS,
                (None, None) => true,
                _ => false,
            },
            "{}: got {got:?}, plan.py {want:?}",
            reward.name
        );
        checked += usize::from(want.is_some());
    }
    assert!(checked > 100, "only {checked} weighted rewards checked");
}

#[test]
fn ranking_matches_plan_py_crack() {
    let f = fixture();
    let wants = Wants::new(
        &f.needs,
        &Goal::Completion,
        Scoring::Weighted,
        &f.prices,
        &f.relics,
    );
    let p = plan(&f.relics, &wants, &f.held, None, &f.prices);
    let exp = &f.expected.crack;
    assert_eq!(p.ranked.len(), exp.len());
    assert!(
        exp.len() > 50,
        "fixture has only {} ranked relics",
        exp.len()
    );

    let by_name: HashMap<_, _> = p.ranked.iter().map(|r| (r.name.as_str(), r)).collect();
    for e in exp {
        let r = by_name
            .get(e.name.as_str())
            .unwrap_or_else(|| panic!("{} not ranked", e.name));
        let py_use = refinement(&e.use_refinement).index();
        assert!(
            (r.chance[py_use] - e.chance).abs() < EPS,
            "{} chance",
            e.name
        );
        assert!((r.score[py_use] - e.score).abs() < EPS, "{} score", e.name);
        assert!(
            (r.chance[3] - e.p_rad).abs() < EPS,
            "{} radiant chance",
            e.name
        );
        assert_eq!(r.held.iter().sum::<u32>(), e.n, "{} copies", e.name);
        // The one deliberate deviation: run the best-scoring held refinement.
        assert_eq!(
            r.use_refinement,
            refinement(&e.use_best_held),
            "{} use",
            e.name
        );
        assert!((r.score[r.use_refinement.index()] - e.score_best_held).abs() < EPS);
    }
    let mut want: Vec<_> = exp
        .iter()
        .map(|e| (e.name.as_str(), e.score_best_held))
        .collect();
    want.sort_by(|a, b| b.1.total_cmp(&a.1));
    let got = p
        .ranked
        .iter()
        .map(|r| (r.name.as_str(), r.score[r.use_refinement.index()]));
    assert_eq!(tie_groups(got), tie_groups(want.into_iter()));
}

#[test]
fn top_three_match_summary_json() {
    let f = fixture();
    let wants = Wants::new(
        &f.needs,
        &Goal::Completion,
        Scoring::Weighted,
        &f.prices,
        &f.relics,
    );
    let p = plan(&f.relics, &wants, &f.held, None, &f.prices);
    for (got, want) in p.ranked.iter().zip(&f.expected.summary_crack) {
        assert_eq!(got.name, want.relic);
        let i = got.use_refinement.index();
        assert_eq!(
            (got.chance[i] * 100.0).round_ties_even(),
            want.p,
            "{}",
            want.relic
        );
        assert_eq!(
            (got.chance[3] * 100.0).round_ties_even(),
            want.p_rad,
            "{}",
            want.relic
        );
        assert_eq!(got.last_part, want.last, "{} last part", want.relic);
    }
}

#[test]
fn farm_matches_plan_py() {
    let f = fixture();
    let wants = Wants::new(
        &f.needs,
        &Goal::Completion,
        Scoring::Weighted,
        &f.prices,
        &f.relics,
    );
    let p = plan(&f.relics, &wants, &f.held, None, &f.prices);
    let exp = &f.expected.farm;
    assert_eq!(p.farm.len(), exp.len());
    let by_name: HashMap<_, _> = p.farm.iter().map(|r| (r.name.as_str(), r)).collect();
    for e in exp {
        let r = by_name
            .get(e.name.as_str())
            .unwrap_or_else(|| panic!("{} not in farm", e.name));
        assert!((r.chance - e.chance).abs() < EPS, "{} chance", e.name);
        assert!((r.score - e.score).abs() < EPS, "{} score", e.name);
        assert_eq!(r.held, e.owned, "{} held", e.name);
        assert_eq!(
            r.location.as_deref().unwrap_or(""),
            e.location,
            "{} location",
            e.name
        );
    }
    let got = p.farm.iter().map(|r| (r.name.as_str(), r.score));
    let want = exp.iter().map(|e| (e.name.as_str(), e.score));
    assert_eq!(tie_groups(got), tie_groups(want));
}

#[derive(Deserialize)]
struct NavidNeeds {
    needed: Vec<String>,
    /// Relics with a current mission or bounty drop location in the official drop tables.
    dropped: Vec<String>,
    void_traces: u32,
}

#[derive(Deserialize)]
struct NavidExpected {
    rows: Vec<NavidRow>,
    traces_left: u32,
}

#[derive(Deserialize)]
struct NavidRow {
    name: String,
    count: u32,
    refinement: String,
    chance_before: f64,
    chance_after: f64,
    verdict: String,
    to: Option<String>,
    copies: u32,
    traces: u32,
    /// Needed parts at the refinement it is run at: (part path, chance %, (V)).
    parts: Vec<(String, f64, bool)>,
}

fn percent(chance: f64) -> f64 {
    // relics.py prints `{:.0f}` of a percent sum; the sums here are never at .5.
    (chance * 100.0).round_ties_even()
}

fn navid_plan() -> (relic_planner::RelicPlan, NavidExpected, u32) {
    let mut f = fixture();
    let needs: NavidNeeds = load("navid-needs.json");
    // relics.py's needed parts, so this tests F5 alone. Vaulted follows the lead's rule (F1 owns
    // it): unvaulted if and only if the official drop tables list a current drop location.
    for r in &mut f.relics {
        r.vaulted = !needs.dropped.contains(&r.name);
    }
    let vaulted = |name: &str| f.relics.iter().find(|r| r.name == name).unwrap().vaulted;
    // Relic-generation.json calls these unvaulted, the newer catalog vaulted; no drop location.
    for name in ["Axi S20", "Lith A12", "Meso L5", "Neo T11", "Neo Y1"] {
        assert!(vaulted(name), "{name}");
    }
    assert!(!vaulted("Axi S21") && !vaulted("Neo A16"));
    let wants = Wants::from_paths(needs.needed, Scoring::Chance, &Prices::new(), &f.relics);
    let p = plan(
        &f.relics,
        &wants,
        &f.held,
        Some(needs.void_traces),
        &Prices::new(),
    );
    (p, load("expected-navid.json"), needs.void_traces)
}

#[test]
fn navid_ranking_matches_relics_py() {
    let (p, exp, _) = navid_plan();
    assert!(exp.rows.len() > 80, "only {} rows", exp.rows.len());
    let got: Vec<_> = p.ranked.iter().map(|r| r.name.as_str()).collect();
    let want: Vec<_> = exp.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(got, want);
    for (r, e) in p.ranked.iter().zip(&exp.rows) {
        let from = refinement(&e.refinement);
        assert_eq!(r.held[from.index()], e.count, "{} copies", e.name);
        assert_eq!(
            percent(r.chance[from.index()]),
            e.chance_before,
            "{} before",
            e.name
        );
        assert_eq!(
            percent(r.chance[r.run_refinement.index()]),
            e.chance_after,
            "{} after",
            e.name
        );
        // Each needed part's chance at the run refinement and its own (V) mark.
        let got: HashMap<_, _> = r
            .rewards
            .iter()
            .filter(|w| w.needed)
            .map(|w| {
                let chance = percent(w.chances[r.run_refinement.index()]);
                (w.path.clone().unwrap(), (chance, w.vaulted_only))
            })
            .collect();
        let want: HashMap<_, _> = e
            .parts
            .iter()
            .map(|(p, c, v)| (p.clone(), (*c, *v)))
            .collect();
        assert_eq!(got, want, "{} parts", e.name);
    }
}

#[test]
fn navid_trace_plan_matches_relics_py() {
    let (p, exp, traces) = navid_plan();
    assert_eq!(p.refining.traces_planned, traces - exp.traces_left);
    let advice: HashMap<_, _> = p
        .refining
        .advice
        .iter()
        .map(|a| ((a.name.as_str(), a.from), a))
        .collect();
    // One row per held stack, as relics.py.
    assert_eq!(advice.len(), exp.rows.len());
    for e in &exp.rows {
        let a = advice[&(e.name.as_str(), refinement(&e.refinement))];
        let verdict = match a.verdict {
            Verdict::Refine => "Refine",
            Verdict::Later => "Later",
            Verdict::No => "No",
        };
        assert_eq!(verdict, e.verdict, "{} verdict", e.name);
        assert_eq!(a.from, refinement(&e.refinement), "{} from", e.name);
        assert_eq!(a.to, e.to.as_deref().map(refinement), "{} to", e.name);
        assert_eq!(
            (a.copies, a.traces),
            (e.copies, e.traces),
            "{} copies, traces",
            e.name
        );
    }
    let refined: Vec<_> = p
        .refining
        .advice
        .iter()
        .take_while(|a| a.verdict == Verdict::Refine)
        .map(|a| a.name.as_str())
        .collect();
    // All four drop a (V) part; by gain per trace: +16%, +12%, +11%, +10% for 50 traces.
    assert_eq!(
        refined,
        ["Neo Z11", "Lith H1", "Neo K7", "Axi A1"],
        "greedy order"
    );
}
