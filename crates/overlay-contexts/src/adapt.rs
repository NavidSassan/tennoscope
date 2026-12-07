//! The planner's real outputs as the overlay's [`Plan`]: F5's relic plan and wants, as F7's
//! `AppCore::plan_inputs` computes them. Paths join; names are only for the cards.

use std::collections::{BTreeMap, HashMap};

use completion::{SetProgress, State};
use relic_planner::{Held, Rarity, Refinement, Relic, RelicPlan, RewardView, Verdict, Wants};

use crate::cards::{Closest, PartInfo, Plan, PlanRelic, Refine, RewardRow};
use crate::eelog::ProjectedRelic;

/// What [`plan_from`] reads, borrowed from F7's `PlanInputs`.
pub struct PlannerInput<'a> {
    /// F1's relic table in F5's shape (every relic, held or not).
    pub relics: &'a [Relic],
    pub plan: &'a RelicPlan,
    pub wants: &'a Wants,
    /// Plat by part path.
    pub prices: &'a HashMap<String, f64>,
    /// Unix seconds of the sync the plan was computed from.
    pub synced: Option<f64>,
    /// F4's sets in the report's order (closest to done first).
    pub sets: &'a [SetProgress],
}

fn reward_row(v: &RewardView) -> RewardRow {
    let [a, b, c, d] = v.chances.map(|x| x * 100.0);
    RewardRow(v.name.clone(), rarity_name(v.rarity).to_owned(), a, b, c, d)
}

fn relic_refs(held: [u32; 4]) -> BTreeMap<String, u32> {
    Refinement::ALL
        .iter()
        .zip(held)
        .filter(|(_, n)| *n > 0)
        .map(|(rf, n)| (refinement_name(*rf).to_owned(), n))
        .collect()
}

fn relic_era(name: &str) -> String {
    name.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn refinement_name(r: Refinement) -> &'static str {
    match r {
        Refinement::Intact => "Intact",
        Refinement::Exceptional => "Exceptional",
        Refinement::Flawless => "Flawless",
        Refinement::Radiant => "Radiant",
    }
}

fn rarity_name(r: Rarity) -> &'static str {
    match r {
        Rarity::Common => "Common",
        Rarity::Uncommon => "Uncommon",
        Rarity::Rare => "Rare",
    }
}

/// The Closest row shows this many sets, as plan.py's summary does.
const CLOSEST_SETS: usize = 3;

/// Where a missing part comes from: a relic you hold, else one that still drops, else a trade
/// (plan.py's `via`).
fn via(part: &str, input: &PlannerInput<'_>) -> Option<String> {
    let drops = |relic: &&Relic| relic.rewards.iter().any(|reward| reward.name == part);
    let held = input
        .plan
        .ranked
        .iter()
        .find(|ranked| ranked.rewards.iter().any(|reward| reward.name == part))
        .map(|ranked| ranked.name.clone());
    held.or_else(|| {
        input
            .relics
            .iter()
            .filter(|relic| !relic.vaulted)
            .find(drops)
            .map(|relic| relic.name.clone())
    })
    .or_else(|| Some("trade".to_owned()))
}

/// Leveling and closest-set advice still come from F4. Foundry starts and claims come from F10.
fn fill_progress(plan: &mut Plan, input: &PlannerInput<'_>) {
    plan.level = input
        .sets
        .iter()
        .filter(|set| set.state == State::Built)
        .map(|set| set.name.clone())
        .collect();
    plan.level.sort();
    plan.closest = input
        .sets
        .iter()
        .filter(|set| set.state == State::SomeParts)
        .take(CLOSEST_SETS)
        .map(|set| Closest {
            name: set.name.clone(),
            missing: set
                .missing_leaves
                .iter()
                .map(|part| {
                    // "Kronen Prime Blade" under "Kronen Prime" reads "Blade".
                    part.name
                        .strip_prefix(set.name.as_str())
                        .map(str::trim)
                        .filter(|short| !short.is_empty())
                        .unwrap_or(&part.name)
                        .to_owned()
                })
                .collect(),
            via: set
                .missing_leaves
                .iter()
                .map(|part| via(&part.name, input))
                .collect(),
        })
        .collect();
}

/// F5's advice for one relic: the stack to refine now if there is one, else one worth refining
/// once the traces allow. F5 gives a row per held stack, so a relic can have several.
fn refine_for(plan: &RelicPlan, relic_path: &str) -> Option<Refine> {
    let rows = || {
        plan.refining
            .advice
            .iter()
            .filter(move |advice| advice.path == relic_path)
    };
    let pick = |verdict: Verdict| {
        rows().find_map(|advice| {
            let to = advice.to.filter(|_| advice.verdict == verdict)?;
            Some(Refine {
                to: refinement_name(to).to_owned(),
                traces: advice.traces,
                now: verdict == Verdict::Refine,
                p: advice.chance_after * 100.0,
            })
        })
    };
    pick(Verdict::Refine).or_else(|| pick(Verdict::Later))
}

/// G5 part goals use F5's priority plan and trace advice. A list with G4 uses the Wishlist's
/// per-run ranking, which can include relics that drop no needed parts.
pub fn plan_for_goals(
    input: &PlannerInput<'_>,
    goals: &[wishlist::Want],
    held: &Held,
    values: &wishlist::Values<'_>,
) -> Plan {
    let mut plan = plan_from(input);
    for part in plan.parts.values_mut() {
        for path in &part.ids {
            if part.ducats.is_none() {
                part.ducats = values.ducats.get(path).copied().map(f64::from);
            }
            if let Some(priority) = goals
                .iter()
                .enumerate()
                .find_map(|(index, goal)| match goal {
                    wishlist::Want::Parts(parts) => {
                        parts.contains_key(path).then_some((index, None))
                    }
                    wishlist::Want::Value => {
                        let worth = wishlist::reward_value(path, values);
                        (worth > 0.0).then_some((index, Some(worth)))
                    }
                })
            {
                plan.reward_priorities.insert(path.clone(), priority);
            }
        }
    }

    if !goals.contains(&wishlist::Want::Value) {
        return plan;
    }
    let catalog: HashMap<_, _> = input.relics.iter().map(|r| (r.path.as_str(), r)).collect();
    let mut f5: HashMap<_, _> = input
        .plan
        .ranked
        .iter()
        .map(|r| r.path.as_str())
        .zip(std::mem::take(&mut plan.relics))
        .collect();
    let unit = match values.economy {
        wishlist::Economy::Platinum => "p",
        wishlist::Economy::Ducats => "d",
        wishlist::Economy::Both => "p equiv.",
    };
    plan.relics = wishlist::rank(input.relics, held, goals, values)
        .into_iter()
        .map(|wish| {
            let relic = catalog[wish.path.as_str()];
            let mut row = f5.remove(wish.path.as_str()).unwrap_or_else(|| PlanRelic {
                base: wish.name.clone(),
                era: relic_era(&wish.name),
                n: wish.held.iter().sum(),
                refs: relic_refs(wish.held),
                vaulted: wish.vaulted,
                rewards: relic_planner::reward_views(relic, input.wants)
                    .iter()
                    .map(reward_row)
                    .collect(),
                ..PlanRelic::default()
            });
            row.use_refinement = Some(refinement_name(wish.use_refinement).to_owned());
            row.p = relic_planner::relic_value(relic, input.wants).chance
                [wish.use_refinement.index()]
                * 100.0;
            if goals[wish.serves] == wishlist::Want::Value {
                let value = wish.scores[wish.serves];
                row.value_per_run = Some(format!("{value:.2}{unit}/run"));
                // F5's trace plan optimizes part drops, not return in the chosen currency.
                row.refine = None;
            }
            row
        })
        .collect();
    plan
}

/// The overlay's plan from F5's and F4's. Holdings of parts are unknown here (`have: None`); the
/// NOW line (`now`) is the caller's to set.
pub fn plan_from(input: &PlannerInput<'_>) -> Plan {
    let mut plan = Plan {
        synced: input.synced,
        void_traces: input.plan.refining.traces_held,
        traces_to_radiant: Some(Refinement::Radiant.traces_from_intact()),
        refine_known: true,
        ..Plan::default()
    };
    plan.relics = input
        .plan
        .ranked
        .iter()
        .map(|r| PlanRelic {
            base: r.name.clone(),
            era: relic_era(&r.name),
            n: r.held.iter().sum(),
            refs: relic_refs(r.held),
            use_refinement: Some(refinement_name(r.use_refinement).to_owned()),
            // Percent, as summary.json has it.
            p: r.chance[r.use_refinement.index()] * 100.0,
            p_rad: r.chance[Refinement::Radiant.index()] * 100.0,
            last: r.last_part,
            vaulted: r.vaulted,
            refine: refine_for(input.plan, &r.path),
            rewards: r.rewards.iter().map(reward_row).collect(),
            value_per_run: None,
        })
        .collect();
    for relic in input.relics {
        if let Some(projected) = ProjectedRelic::from_path(&relic.path) {
            plan.relic_names
                .insert(projected.stem(), relic.name.clone());
        }
        for reward in &relic.rewards {
            // A reward without a path joins nothing (F5 never matches it to a need either).
            let Some(path) = &reward.path else { continue };
            let need = input.wants.weight(path).is_some();
            if need {
                let names = plan.need_relics.entry(relic.name.clone()).or_default();
                if !names.contains(&reward.name) {
                    names.push(reward.name.clone());
                }
            }
            let part = plan
                .parts
                .entry(reward.name.clone())
                .or_insert_with(|| PartInfo {
                    have: None,
                    ..PartInfo::default()
                });
            part.need |= need;
            part.last |= input.wants.is_last(path);
            if part.plat.is_none() {
                part.plat = input.prices.get(path).copied();
            }
            if !part.ids.contains(path) {
                part.ids.push(path.clone());
            }
        }
    }
    fill_progress(&mut plan, input);
    plan
}
