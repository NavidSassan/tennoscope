//! The one pipeline every planner feature reads: the latest stored sync (F3), F1's item graph, F4's
//! sets and F5's relic plan for the top goal. F7's views, F8's Now feed, F9's overlay, F13 and F17
//! consume [`PlanInputs`]; none builds its own chain, so they can't disagree about what is needed.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use completion::{Holding, Holdings, SetsReport};
use item_graph::ItemGraph;
use planner_state::{Correction, CorrectionValue, GearType, Goal, GoalEntry, Settings, SyncView};
use relic_planner::{Held, NeededItem, Prices, RelicPlan, Wants, adapt};
use warframe_domain::Category;

use crate::AppCore;

/// Void Traces as the inventory stores them.
const VOID_TRACES: &str = "/Lotus/Types/Items/MiscItems/VoidTearDrop";

/// Why there is no plan yet. Each is a state the player can see change, not an error.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanUnavailable {
    /// F3's file is not open.
    NoPlannerFile,
    /// No inventory sync has been stored in the planner file yet.
    NoSync,
    /// The planner file is open but could not be read; reopening or a new sync may fix it.
    PlannerUnreadable,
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

/// The one weighting and relic plan the overlay and the now feed follow.
pub struct Steering<'a> {
    pub wants: std::borrow::Cow<'a, Wants>,
    pub plan: std::borrow::Cow<'a, RelicPlan>,
    /// Also carries G4, which the overlay ranks separately with the Wishlist value model.
    pub(crate) goals: Vec<Goal>,
}

impl PlanInputs {
    /// What steers the overlay's cards and the now feed: the whole goal list in priority order
    /// when it holds more than one open goal (F17, as the Planner tab's wishlist ranks), and
    /// F5's plan for the single goal otherwise.
    ///
    /// The list is resolved as the tab resolves it: finished targets dropped, completion last
    /// as the fallback. A max-value goal names no part, so it stays in `goals` but does not
    /// contribute to `wants` or the F5 `plan`.
    pub fn steering(&self) -> Steering<'_> {
        use std::borrow::Cow;
        let resolved = wishlist::resolve(&self.goals, |path| {
            self.sets
                .sets
                .iter()
                .find(|set| set.path == path)
                .map(|set| set.state)
        });
        if resolved.goals.len() == 1
            && self
                .goals
                .first()
                .is_none_or(|entry| entry.goal == Goal::Completion)
        {
            return Steering {
                wants: Cow::Borrowed(&self.wants),
                plan: Cow::Borrowed(&self.relic_plan),
                goals: resolved.goals,
            };
        }
        let scoring = match self.settings.scoring {
            planner_state::Scoring::Chance => relic_planner::Scoring::Chance,
            planner_state::Scoring::Weighted => relic_planner::Scoring::Weighted,
        };
        let wants = Wants::in_priority(
            resolved
                .goals
                .iter()
                .filter(|goal| **goal != Goal::MaxValue)
                .map(|goal| {
                    Wants::new(
                        &self.needs,
                        &relic_goal(goal),
                        scoring,
                        &self.prices,
                        &self.relics,
                    )
                })
                .collect(),
        );
        let plan = relic_planner::plan(
            &self.relics,
            &wants,
            &self.held,
            self.void_traces,
            &self.prices,
        );
        Steering {
            wants: Cow::Owned(wants),
            plan: Cow::Owned(plan),
            goals: resolved.goals,
        }
    }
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
        let unreadable = |_| PlanUnavailable::PlannerUnreadable;
        let sync = planner
            .latest_sync()
            .map_err(unreadable)?
            .ok_or(PlanUnavailable::NoSync)?;
        let settings = planner.settings().map_err(unreadable)?;
        let mut goals = planner.goals().map_err(unreadable)?;
        goals.retain(
            |entry| !matches!(&entry.goal, Goal::Target { item } if settings.hidden.contains(item)),
        );
        let corrections = planner.corrections().map_err(unreadable)?;

        let holdings = holdings(&sync, &corrections, &graph);
        let hidden: std::collections::BTreeSet<_> = settings
            .hidden
            .iter()
            .map(|item| item.as_str().to_owned())
            .collect();
        let mut sets = completion::sets_excluding(&graph, &holdings, hidden.clone());
        // F4 leaves the shortfall unknown; F2's wallet from the same sync settles it. Each set
        // is measured against the whole balance, as sets.py does.
        if let Some(balance) = sync.account.currencies.credits {
            for set in &mut sets.sets {
                set.credits_short = Some(set.credits_needed.saturating_sub(balance));
            }
        }
        let mut needs = adapt::needs(&sets);
        if !hidden.is_empty() {
            for item in &mut needs {
                item.missing.retain(|part| {
                    !hidden.contains(&part.path)
                        && part.held_as.iter().all(|path| !hidden.contains(path))
                });
            }
        }
        let relics = adapt::relics(&graph);
        let held = held(&relics, &holdings);
        // Known when the sync carries the row or the player stated the count (Owned(0) included).
        let traces_known = sync.rows.contains_key(VOID_TRACES)
            || corrections.iter().any(|correction| {
                correction.item.as_str() == VOID_TRACES
                    && matches!(correction.value, CorrectionValue::Owned(_))
            });
        let void_traces = traces_known.then(|| holdings.quantity(VOID_TRACES));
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

/// The stored rows by base path, with F3's corrections applied as replacements: a correction is
/// what the player knows better than the sync, not an addition to it. A corrected path the sync
/// lacks gets a row of its own.
fn holdings(sync: &SyncView, corrections: &[Correction], graph: &ItemGraph) -> Holdings {
    let mut rows: BTreeMap<String, Holding> = BTreeMap::new();
    for (id, row) in &sync.rows {
        let holding = Holding {
            quantity: row.quantity,
            mastered: row.mastered,
            category: Some(row.category),
            pending: row.pending,
        };
        let entry = rows
            .entry(item_graph::base_id(id).to_owned())
            .or_insert(Holding {
                quantity: 0,
                mastered: false,
                category: None,
                pending: None,
            });
        entry.quantity += holding.quantity;
        entry.mastered |= holding.mastered;
        entry.category = entry.category.or(holding.category);
        entry.pending = match (entry.pending, holding.pending) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
        };
    }
    for correction in corrections {
        let path = correction.item.as_str();
        // A row only a correction creates has no schema-v5 ambiguity: nothing is building
        // unless a Building correction says so. The v5 guess stays for real synced rows.
        let row = rows.entry(path.to_owned()).or_insert_with(|| Holding {
            quantity: 0,
            mastered: false,
            category: Some(category_of(graph, path)),
            pending: Some(0),
        });
        match correction.value {
            CorrectionValue::Owned(count) => {
                row.quantity = count;
                // Without a pending count, F4 reads a part row at zero as one Foundry build
                // (schema v5). A player who says they hold none means none; a Building
                // correction (applied first: corrections come sorted by field) still counts.
                row.pending = row.pending.or(Some(0));
            }
            CorrectionValue::Building(count) => row.pending = Some(count),
            CorrectionValue::Mastered(mastered) => row.mastered = mastered,
        }
    }
    let mut holdings = Holdings::default();
    for (path, row) in rows {
        holdings.add(&path, row);
    }
    holdings
}

/// The inventory category for a corrected path no sync row carries. F4 only tells gear from
/// parts by it, so the gear kinds map to their own category and everything else to a part.
fn category_of(graph: &ItemGraph, path: &str) -> Category {
    use completion::Gear;
    let gear = graph
        .item(path)
        .and_then(|item| Gear::from_category(&item.category));
    match gear {
        Some(Gear::Warframe) => Category::Frame,
        Some(Gear::Pet | Gear::Sentinel) => Category::Companion,
        Some(Gear::Archwing) => Category::Vehicle,
        Some(Gear::Misc) | None if item_graph::is_blueprint_path(path) => Category::Blueprint,
        Some(Gear::Misc) | None if path.starts_with("/Lotus/Types/Recipes/") => Category::PrimePart,
        Some(Gear::Misc) | None => Category::Resource,
        Some(_) => Category::Weapon,
    }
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

/// The key F5's adapter gives F4's gear types, for a next-of-type goal.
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
