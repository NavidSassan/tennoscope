//! F10 wiring: the Foundry view from the engines that own its inputs.
//!
//! Everything is read through [`AppCore::plan_inputs`](crate::AppCore::plan_inputs):
//! - Foundry builds and the wallet come only from the planner's own file (F3), the latest sync's
//!   account fields. TennoScope's database is never asked for account fields.
//! - Set progress, Foundry copies, sub-build resources and credits come from F4's sets in the
//!   same inputs.
//! - Where to farm a short resource comes from F6's source planner, fed with F1's drop sources.
//!
//! Everything here is a pure function of its arguments.

use std::collections::BTreeMap;

use completion::State;
use foundry::{ActiveBuild, Catalog, Farm, FarmOption, FoundryInput, FoundryView, SetState};
use item_graph::ItemGraph;
use source_planner::{ItemFacts, Need, PlanInput, Prices, Route, Sources};

use crate::PlanInputs;

struct GraphCatalog<'a>(&'a ItemGraph);

impl Catalog for GraphCatalog<'_> {
    fn name(&self, path: &str) -> Option<String> {
        self.0.name_of(path)
    }

    fn result(&self, recipe: &str) -> Option<String> {
        if let Some(r) = self.0.recipe(recipe) {
            return Some(r.result.clone());
        }
        // Without DE's recipe export, a Warframe component blueprint is still the catalog's
        // `...Component` of the same stem (plan.py `part_ids`).
        let component = format!("{}Component", recipe.strip_suffix("Blueprint")?);
        self.0.name_of(&component).map(|_| component)
    }
}

fn set_state(state: State) -> SetState {
    match state {
        State::NotStarted => SetState::NotStarted,
        State::SomeParts => SetState::SomeParts,
        State::AllParts => SetState::AllParts,
        State::Building => SetState::Building,
        State::Built => SetState::Built,
        State::Mastered => SetState::Mastered,
    }
}

fn set_progress(set: &completion::SetProgress) -> foundry::SetProgress {
    foundry::SetProgress {
        path: set.path.clone(),
        name: set.name.clone(),
        state: set_state(set.state),
        parts_held: f64::from(set.parts_held),
        parts_needed: f64::from(set.parts_needed),
        // plan.py's "one part away" counts expanded leaves, not top-level parts.
        missing_parts: set
            .missing_leaves
            .iter()
            .map(|p| foundry::MissingPart {
                path: p.path.clone(),
                name: p.name.clone(),
                held: p.held,
                needed: p.needed,
            })
            .collect(),
        build_resources: set
            .build_resources
            .iter()
            .map(|r| foundry::ResourceNeed {
                path: r.path.clone(),
                name: r.name.clone(),
                held: r.held,
                needed: r.needed,
            })
            .collect(),
        credits_needed: set.credits_needed,
        to_build: set.to_build.clone(),
        blueprint: set.blueprint.clone(),
        awaiting: set.awaiting.clone(),
    }
}

/// F1's drop sources in F6's input shape. Only drops plan runs; the other kinds (vendors,
/// syndicates, relics) are F6's to map and say nothing about which mission to run.
fn drop_source(source: item_graph::Source) -> Option<source_planner::Source> {
    use item_graph::Source as G;
    use source_planner::Source as S;
    Some(match source {
        G::Mission {
            node,
            mission_type,
            rotation,
            chance,
            quantity,
        } => S::Mission {
            node,
            mission_type,
            rotation,
            chance,
            quantity,
        },
        G::Bounty {
            place,
            bounty,
            rotation,
            stage,
            chance,
            quantity,
        } => S::Bounty {
            place,
            bounty,
            rotation,
            stage,
            chance,
            quantity,
        },
        G::Activity {
            name,
            rotation,
            chance,
            quantity,
        } => S::Activity {
            name,
            rotation,
            chance,
            quantity,
        },
        G::Enemy {
            enemy,
            chance,
            quantity,
        } => S::Enemy {
            enemy,
            chance,
            quantity,
        },
        G::Other {
            location,
            chance,
            quantity,
        } => S::Other {
            location,
            chance,
            quantity,
        },
        _ => return None,
    })
}

/// F6's farm routes for each short resource: its one-line summary and every farm option, keyed
/// by place, activity and rotation (rotations of one node are different run cadences).
fn farm_routes(
    graph: &ItemGraph,
    shortfall: &[foundry::Shortfall],
    credits: Option<u64>,
) -> BTreeMap<String, Farm> {
    let needs: Vec<Need> = shortfall
        .iter()
        .map(|s| Need {
            path: s.path.clone(),
            count: u32::try_from(s.short).unwrap_or(u32::MAX),
            for_items: s.for_items.iter().map(|n| n.path.clone()).collect(),
            last: false,
        })
        .collect();
    let facts: BTreeMap<String, ItemFacts> = shortfall
        .iter()
        .map(|s| {
            let facts = ItemFacts {
                name: s.name.clone(),
                sources: graph
                    .sources(&s.path)
                    .into_iter()
                    .filter_map(drop_source)
                    .collect(),
                location: graph.item(&s.path).and_then(|item| item.location.clone()),
                ..ItemFacts::default()
            };
            (s.path.clone(), facts)
        })
        .collect();
    let routes = source_planner::plan(&PlanInput {
        needs: &needs,
        facts: &facts,
        holdings: &source_planner::Holdings {
            credits,
            ..source_planner::Holdings::default()
        },
        prices: &Prices::default(),
        stock: &[],
        sources: Sources::Everything,
    });
    routes
        .items
        .into_iter()
        .map(|item| {
            let options = item
                .routes
                .iter()
                .filter_map(|route| match route {
                    Route::Farm {
                        place,
                        activity,
                        rotation,
                        chance,
                        quantity,
                        ..
                    } => {
                        let mut label = place.clone();
                        if let Some(activity) = activity {
                            label.push_str(&format!(" ({activity})"));
                        }
                        if let Some(rotation) = rotation {
                            label.push_str(&format!(" rot {rotation}"));
                        }
                        Some(FarmOption {
                            place: label.clone(),
                            label,
                            per_run: chance * f64::from(*quantity),
                        })
                    }
                    _ => None,
                })
                .collect();
            let summary = (!item.summary.is_empty()).then_some(item.summary);
            (item.path, Farm { summary, options })
        })
        .collect()
}

/// The Foundry view for the Planner tab and the overlay, from the shared plan inputs: F4's sets
/// over the latest stored sync, and that sync's account fields (F3) for Foundry builds and the
/// wallet. Pure: the caller passes the clock.
pub fn foundry_view(inputs: &PlanInputs, now_ms: i64) -> FoundryView {
    let graph: &ItemGraph = &inputs.graph;
    // Only goals plan builds: masterable items, as plan.py. F4 also lists consumables and
    // crafts (Forma, Catalysts, alloys), which are always buildable and would bury the sets.
    let sets: Vec<foundry::SetProgress> = inputs
        .sets
        .sets
        .iter()
        .filter(|set| graph.item(&set.path).is_some_and(|item| item.masterable))
        .map(set_progress)
        .collect();
    let account = &inputs.sync.account;
    let builds: Option<Vec<ActiveBuild>> = account.foundry_builds.as_ref().map(|builds| {
        builds
            .iter()
            .map(|b| ActiveBuild {
                recipe: b.recipe.clone(),
                completes_at_ms: b.completes_at_ms,
            })
            .collect()
    });
    let credits = account.currencies.credits;
    let catalog = GraphCatalog(graph);
    let no_routes = BTreeMap::new();
    let input = |farm| FoundryInput {
        now_ms,
        builds: builds.as_deref(),
        sets: &sets,
        credits,
        farm,
        catalog: &catalog,
    };
    // The shortfall decides which resources need routes; the routes only add farm lines and the
    // mission plan, never change the shortfall, so a second pass with them is final.
    let first = foundry::view(&input(&no_routes));
    let farm = farm_routes(graph, &first.shortfall, credits);
    foundry::view(&input(&farm))
}

impl crate::AppCore {
    /// F10's view on the wall clock: a build that finished since the sync shows ready. Until the
    /// plan inputs exist (planner file, a stored sync, the item graph) it is not available.
    pub fn foundry_view(&self) -> FoundryView {
        let Ok(inputs) = self.plan_inputs() else {
            return FoundryView::default();
        };
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        foundry_view(&inputs, now_ms)
    }
}
