//! The Sets, Relics and Refining sections of the Planner tab, mapped from [`PlanInputs`]. F4's and
//! F5's own types carry more than the tab reads (and F5's are not serialisable), so each section
//! has its row type here, in the shape `app/src/planner.fixture.json` pins.

use completion::{Gear, RelicStatus, State};
use item_graph::ItemGraph;
use relic_planner::{Rarity, Refinement, Verdict};
use serde::Serialize;

use crate::PlanInputs;

#[derive(Clone, Debug, Serialize)]
pub struct PartNeed {
    path: String,
    name: String,
    held: u32,
    needed: u32,
    /// An ingredient weapon (2× Bronco Prime for Akbronco Prime), not a plain component.
    masterable: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResourceNeed {
    path: String,
    name: String,
    held: u64,
    needed: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Named {
    path: String,
    name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SetRow {
    path: String,
    name: String,
    gear: Gear,
    prime: bool,
    vaulted: bool,
    relic_status: Option<RelicStatus>,
    mastery_rank: Option<u32>,
    state: State,
    parts_held: u32,
    parts_needed: u32,
    missing_parts: Vec<PartNeed>,
    /// Short over the whole build left (the main recipe and every component held only as a
    /// blueprint or not at all), so "ready to build" means the build can start.
    missing_resources: Vec<ResourceNeed>,
    credits_needed: u64,
    credits_short: Option<u64>,
    /// Parts counted as held only because they are building in the Foundry.
    awaiting: Vec<Named>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RarityView {
    Common,
    Uncommon,
    Rare,
}

#[derive(Clone, Debug, Serialize)]
pub struct RewardRow {
    path: Option<String>,
    name: String,
    rarity: RarityView,
    chances: [f64; 4],
    needed: bool,
    last_part: bool,
    vaulted_only: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RankedRow {
    path: String,
    name: String,
    vaulted: bool,
    held: [u32; 4],
    #[serde(rename = "use")]
    use_refinement: &'static str,
    run_refinement: &'static str,
    chance: [f64; 4],
    /// The score at `run_refinement`, the one F5 sorts by.
    score: f64,
    last_part: bool,
    radshare: f64,
    rewards: Vec<RewardRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FarmRow {
    path: String,
    name: String,
    chance: f64,
    score: f64,
    held: u32,
    #[serde(rename = "where")]
    location: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RefineRow {
    relic_path: String,
    relic_name: String,
    verdict: &'static str,
    from: &'static str,
    to: Option<&'static str>,
    copies: u32,
    traces: u32,
    chance_before: f64,
    chance_after: f64,
    score_before: f64,
    score_after: f64,
}

fn refinement(value: Refinement) -> &'static str {
    match value {
        Refinement::Intact => "intact",
        Refinement::Exceptional => "exceptional",
        Refinement::Flawless => "flawless",
        Refinement::Radiant => "radiant",
    }
}

fn name_of(graph: &ItemGraph, path: &str) -> String {
    graph.name_of(path).unwrap_or_else(|| path.to_owned())
}

pub fn sets(inputs: &PlanInputs) -> Vec<SetRow> {
    let graph = &inputs.graph;
    inputs
        .sets
        .sets
        .iter()
        .map(|set| SetRow {
            path: set.path.clone(),
            name: set.name.clone(),
            gear: set.gear,
            prime: set.prime,
            vaulted: set.vaulted,
            relic_status: set.relic_status,
            mastery_rank: set.mastery_rank,
            state: set.state,
            parts_held: set.parts_held,
            parts_needed: set.parts_needed,
            missing_parts: set
                .missing_parts
                .iter()
                .map(|part| PartNeed {
                    path: part.path.clone(),
                    name: part.name.clone(),
                    held: part.held,
                    needed: part.needed,
                    masterable: graph.item(&part.path).is_some_and(|item| item.masterable),
                })
                .collect(),
            missing_resources: set
                .build_resources
                .iter()
                .filter(|resource| resource.held < resource.needed)
                .map(|resource| ResourceNeed {
                    path: resource.path.clone(),
                    name: resource.name.clone(),
                    held: resource.held,
                    needed: resource.needed,
                })
                .collect(),
            credits_needed: set.credits_needed,
            credits_short: set.credits_short,
            awaiting: set
                .awaiting
                .iter()
                .map(|path| Named {
                    path: path.clone(),
                    name: name_of(graph, path),
                })
                .collect(),
        })
        .collect()
}

pub fn relics(inputs: &PlanInputs) -> Vec<RankedRow> {
    inputs
        .relic_plan
        .ranked
        .iter()
        .map(|relic| RankedRow {
            path: relic.path.clone(),
            name: relic.name.clone(),
            vaulted: relic.vaulted,
            held: relic.held,
            use_refinement: refinement(relic.use_refinement),
            run_refinement: refinement(relic.run_refinement),
            chance: relic.chance,
            score: relic.score[relic.run_refinement.index()],
            last_part: relic.last_part,
            radshare: relic.radshare,
            rewards: relic
                .rewards
                .iter()
                .map(|reward| RewardRow {
                    path: reward.path.clone(),
                    name: reward.name.clone(),
                    rarity: match reward.rarity {
                        Rarity::Common => RarityView::Common,
                        Rarity::Uncommon => RarityView::Uncommon,
                        Rarity::Rare => RarityView::Rare,
                    },
                    chances: reward.chances,
                    needed: reward.needed,
                    last_part: reward.last_part,
                    vaulted_only: reward.vaulted_only,
                })
                .collect(),
        })
        .collect()
}

/// Unvaulted relics worth farming that you hold none of. F5 lists every one with its held
/// count, as plan.py does; a held relic is on the crack list, so the tab leaves it out here.
pub fn farm(inputs: &PlanInputs) -> Vec<FarmRow> {
    inputs
        .relic_plan
        .farm
        .iter()
        .filter(|relic| relic.held == 0)
        .map(|relic| FarmRow {
            path: relic.path.clone(),
            name: relic.name.clone(),
            chance: relic.chance,
            score: relic.score,
            held: relic.held,
            location: relic.location.clone(),
        })
        .collect()
}

pub fn refining(inputs: &PlanInputs) -> Vec<RefineRow> {
    inputs
        .relic_plan
        .refining
        .advice
        .iter()
        .map(|advice| RefineRow {
            relic_path: advice.path.clone(),
            relic_name: advice.name.clone(),
            verdict: match advice.verdict {
                Verdict::Refine => "refine",
                Verdict::Later => "later",
                Verdict::No => "no",
            },
            from: refinement(advice.from),
            to: advice.to.map(refinement),
            copies: advice.copies,
            traces: advice.traces,
            chance_before: advice.chance_before,
            chance_after: advice.chance_after,
            score_before: advice.score_before,
            score_after: advice.score_after,
        })
        .collect()
}
