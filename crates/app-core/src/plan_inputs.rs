//! The one pipeline every planner feature reads: the latest stored sync (F3), F1's item graph, F4's
//! sets and F5's relic plan for the top goal. F7's views, F8's Now feed, F9's overlay, F13 and F17
//! consume [`PlanInputs`]; none builds its own chain, so they can't disagree about what is needed.

use std::collections::HashMap;
use std::sync::Arc;

use completion::{Holding, Holdings, SetsReport, State};
use item_graph::{Chances, ItemGraph};
use planner_state::{GearType, Goal, GoalEntry, Settings, SyncView};
use relic_planner::{Held, NeededItem, NeededPart, Prices, RelicPlan, Wants};

use crate::AppCore;

/// Void Traces as the inventory stores them.
const VOID_TRACES: &str = "/Lotus/Types/Items/MiscItems/VoidTearDrop";

/// Why there is no plan yet. Each is a state the player can see change, not an error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanUnavailable {
    /// F3's file is not open.
    NoPlannerFile,
    /// No inventory sync has been stored in the planner file yet.
    NoSync,
    /// F1's item graph is still loading, or failed to load.
    NoGraph,
}

pub struct PlanInputs {
    pub graph: Arc<ItemGraph>,
    /// The latest stored sync: `info.observed_at`, the inventory rows and the account fields.
    pub sync: SyncView,
    pub holdings: Holdings,
    /// F4 over the whole catalog; `.needs()`, `.reserved()` and `.sets` (each with its `state`).
    pub sets: SetsReport,
    /// Items neither owned nor mastered, with their missing parts, in F4's order.
    pub needs: Vec<NeededItem>,
    /// F1's relic table in F5's shape; relics that can't be refined are left out.
    pub relics: Vec<relic_planner::Relic>,
    /// Held relics by Intact path, copies per refinement.
    pub held: Held,
    /// `None` when the sync carries no Void Traces row.
    pub void_traces: Option<u32>,
    /// Plat by part path, from the daily price table, for every relic reward with a price.
    pub prices: Prices,
    /// Ducats by part path, for every relic reward the catalog gives ducats for.
    pub ducats: HashMap<String, u32>,
    pub goals: Vec<GoalEntry>,
    pub settings: Settings,
    /// F5's weights for `goals[0]` under `settings.scoring`. A max-value goal plans for
    /// completion here; F17 ranks by value itself.
    pub wants: Wants,
    pub relic_plan: RelicPlan,
}

impl AppCore {
    /// F1's graph, once its loader has built it. Replaces any earlier one.
    pub fn set_item_graph(&mut self, graph: Arc<ItemGraph>) {
        self.item_graph = Some(graph);
    }

    pub fn plan_inputs(&self) -> Result<PlanInputs, PlanUnavailable> {
        let planner = self
            .planner
            .as_ref()
            .ok_or(PlanUnavailable::NoPlannerFile)?;
        let graph = self.item_graph.clone().ok_or(PlanUnavailable::NoGraph)?;
        // A file that can't be read plans nothing, as an empty one does.
        let sync = planner
            .latest_sync()
            .ok()
            .flatten()
            .ok_or(PlanUnavailable::NoSync)?;
        let goals = planner
            .goals()
            .map_err(|_| PlanUnavailable::NoPlannerFile)?;
        let settings = planner
            .settings()
            .map_err(|_| PlanUnavailable::NoPlannerFile)?;

        let holdings = holdings(&sync);
        let sets = completion::sets(&graph, &holdings);
        let needs = needed_items(&sets);
        let relics: Vec<relic_planner::Relic> = graph.relics().iter().filter_map(relic).collect();
        let held = held(&relics, &holdings);
        let void_traces = sync
            .rows
            .contains_key(VOID_TRACES)
            .then(|| holdings.quantity(VOID_TRACES));
        let (prices, ducats) = self.part_values(&relics);
        let goal = goals
            .first()
            .map_or(relic_planner::Goal::Completion, |entry| {
                relic_goal(&entry.goal)
            });
        let scoring = match settings.scoring {
            planner_state::Scoring::Chance => relic_planner::Scoring::Chance,
            planner_state::Scoring::Weighted => relic_planner::Scoring::Weighted,
        };
        let wants = Wants::new(&needs, &goal, scoring, &prices, &relics);
        let relic_plan = relic_planner::plan(&relics, &wants, &held, void_traces, &prices);
        Ok(PlanInputs {
            graph,
            sync,
            holdings,
            sets,
            needs,
            relics,
            held,
            void_traces,
            prices,
            ducats,
            goals,
            settings,
            wants,
            relic_plan,
        })
    }

    /// Plat and ducats per reward path. Daily prices are keyed by listing name, so each part path
    /// goes through the name the relic table spells it with.
    fn part_values(&self, relics: &[relic_planner::Relic]) -> (Prices, HashMap<String, u32>) {
        let mut prices = Prices::new();
        let mut ducats = HashMap::new();
        for reward in relics.iter().flat_map(|relic| &relic.rewards) {
            let Some(path) = &reward.path else { continue };
            if let Some(price) = self
                .prices
                .as_ref()
                .and_then(|table| table.price_for(&reward.name))
            {
                prices.insert(path.clone(), f64::from(price));
            }
            if let Some(value) = self.ducats.as_ref().and_then(|table| table.get(path)) {
                ducats.insert(path.clone(), value);
            }
        }
        (prices, ducats)
    }
}

fn holdings(sync: &SyncView) -> Holdings {
    let mut holdings = Holdings::default();
    for (id, row) in &sync.rows {
        holdings.add(
            id,
            Holding {
                quantity: row.quantity,
                mastered: row.mastered,
                category: Some(row.category),
                pending: row.pending,
            },
        );
    }
    holdings
}

/// F4's unfinished items in F5's shape: `missing_leaves`, so a short masterable ingredient is
/// replaced by its own missing parts, as F5's `NeededItem` documents.
fn needed_items(sets: &SetsReport) -> Vec<NeededItem> {
    sets.sets
        .iter()
        .filter(|set| {
            matches!(
                set.state,
                State::NotStarted | State::SomeParts | State::AllParts
            )
        })
        .map(|set| NeededItem {
            path: set.path.clone(),
            kind: gear_key(set.gear).to_owned(),
            started: set.started,
            missing: set
                .missing_leaves
                .iter()
                .filter(|part| part.needed > part.held)
                .map(|part| NeededPart {
                    path: part.path.clone(),
                    held_as: part.held_as.clone(),
                    copies: part.needed - part.held,
                })
                .collect(),
        })
        .collect()
}

/// F1's relic in F5's shape, keyed by its Intact path. A relic that can't be refined (Requiem)
/// drops no part a goal needs and has no refinement to plan, so it is left out.
fn relic(relic: &item_graph::Relic) -> Option<relic_planner::Relic> {
    if !relic.refinable {
        return None;
    }
    Some(relic_planner::Relic {
        path: relic.drop_path(),
        name: relic.base.clone(),
        vaulted: relic.vaulted,
        rewards: relic
            .rewards
            .iter()
            .map(|reward| relic_planner::Reward {
                path: reward.path.clone(),
                name: reward.name.clone(),
                chances: match reward.chances {
                    Chances::Refinements(chances) => chances,
                    Chances::Unrefinable(chance) => [chance; 4],
                },
            })
            .collect(),
        locations: relic
            .locations
            .iter()
            .map(|location| relic_planner::Location {
                chance: location.chance,
                location: location.location.clone(),
            })
            .collect(),
    })
}

/// Copies of each relic per refinement, read by the refinement paths F1 knows for it.
fn held(relics: &[relic_planner::Relic], holdings: &Holdings) -> Held {
    let mut held = Held::new();
    for relic in relics {
        let Some(stem) = relic
            .path
            .strip_suffix(item_graph::Refinement::Intact.path_suffix())
        else {
            continue;
        };
        let counts = item_graph::Refinement::ALL
            .map(|refinement| holdings.quantity(&format!("{stem}{}", refinement.path_suffix())));
        if counts.iter().any(|count| *count > 0) {
            held.insert(relic.path.clone(), counts);
        }
    }
    held
}

fn relic_goal(goal: &Goal) -> relic_planner::Goal {
    match goal {
        Goal::Completion | Goal::MaxValue => relic_planner::Goal::Completion,
        Goal::Target { item } => relic_planner::Goal::Target(item.as_str().to_owned()),
        Goal::NextOfType { gear } => {
            relic_planner::Goal::NextOfType(gear_type_key(*gear).to_owned())
        }
    }
}

/// F5 matches G3 by the gear string F4's sets carry; both sides name it the same way here.
fn gear_key(gear: completion::Gear) -> &'static str {
    use completion::Gear;
    match gear {
        Gear::Warframe => "warframe",
        Gear::Primary => "primary",
        Gear::Secondary => "secondary",
        Gear::Melee => "melee",
        Gear::Archgun => "archgun",
        Gear::Archmelee => "archmelee",
        Gear::Archwing => "archwing",
        Gear::Pet => "pet",
        Gear::Sentinel => "sentinel",
        Gear::Misc => "misc",
    }
}

fn gear_type_key(gear: GearType) -> &'static str {
    match gear {
        GearType::Warframe => "warframe",
        GearType::Primary => "primary",
        GearType::Secondary => "secondary",
        GearType::Melee => "melee",
        GearType::Archgun => "archgun",
        GearType::Archmelee => "archmelee",
        GearType::Archwing => "archwing",
        GearType::Pet => "pet",
        GearType::Sentinel => "sentinel",
        GearType::Misc => "misc",
    }
}
