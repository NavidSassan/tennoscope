//! F5's inputs from the real data: F1's relic table, F4's sets report and the inventory rows.
//!
//! Everything is keyed by path. The relic key is F1's `drop_path()` (the Intact path, or the only
//! path of a relic that cannot be refined).

use std::collections::HashMap;

use completion::{SetsReport, State};
use item_graph::{Chances, ItemGraph, Source};

use crate::{Held, Location, NeededItem, NeededPart, Prices, Refinement, Relic, Reward};

/// Void Traces in the inventory.
pub const VOID_TRACES: &str = "/Lotus/Types/Items/MiscItems/VoidTearDrop";

fn refinement(r: item_graph::Refinement) -> Refinement {
    match r {
        item_graph::Refinement::Intact => Refinement::Intact,
        item_graph::Refinement::Exceptional => Refinement::Exceptional,
        item_graph::Refinement::Flawless => Refinement::Flawless,
        item_graph::Refinement::Radiant => Refinement::Radiant,
    }
}

/// Every relic in F1's table, vaulted as F1 decides it (the official drop tables first).
pub fn relics(graph: &ItemGraph) -> Vec<Relic> {
    graph
        .relics()
        .iter()
        .map(|r| Relic {
            path: r.drop_path(),
            name: r.base.clone(),
            vaulted: r.vaulted,
            rewards: r
                .rewards
                .iter()
                .map(|w| Reward {
                    path: w.path.clone(),
                    name: w.name.clone(),
                    // A relic that cannot be refined (Requiem Eterna) has one chance; the same
                    // chance at every refinement means no step ever gains, so it is never refined.
                    chances: match w.chances {
                        Chances::Refinements(c) => c,
                        Chances::Unrefinable(c) => [c; 4],
                    },
                })
                .collect(),
            locations: farm_routes(graph, &r.drop_path()),
        })
        .collect()
}

/// Where an Intact relic drops, best first: F1's sources for the relic's own path (the official
/// drop tables where they are loaded, so a relic WFCD wrongly calls vaulted still has its
/// missions and a vaulted one has none), spelled as WFCD spells a location.
///
/// At equal chance the earlier rotation leads (B is reached before C); after that the location,
/// descending, which is the order plan.py's sorted tuples give.
fn farm_routes(graph: &ItemGraph, path: &str) -> Vec<Location> {
    let mut routes: Vec<(Option<char>, Location)> = graph
        .sources(path)
        .into_iter()
        .filter_map(|source| {
            let (place, rotation, chance) = match source {
                Source::Mission {
                    node,
                    mission_type,
                    rotation,
                    chance,
                    ..
                } => (format!("{node} ({mission_type})"), rotation, chance),
                Source::Bounty {
                    place,
                    bounty,
                    rotation,
                    chance,
                    ..
                } => (format!("{place} ({bounty})"), rotation, chance),
                Source::Activity {
                    name,
                    rotation,
                    chance,
                    ..
                } => (name, rotation, chance),
                Source::Other {
                    location, chance, ..
                } => (location, None, chance),
                _ => return None,
            };
            let location = match rotation {
                Some(letter) => format!("{place}, Rotation {letter}"),
                None => place,
            };
            Some((rotation, Location { chance, location }))
        })
        .collect();
    routes.sort_by(|(a_rotation, a), (b_rotation, b)| {
        b.chance
            .total_cmp(&a.chance)
            .then_with(|| a_rotation.cmp(b_rotation))
            .then_with(|| b.location.cmp(&a.location))
    });
    routes.into_iter().map(|(_, route)| route).collect()
}

/// The items you neither own nor mastered (F4's NotStarted, SomeParts and AllParts), in F4's
/// order, each with its missing leaves (expanded masterable ingredients) and copies still short.
/// `kind` is F4's gear type in lower case (`warframe`, `primary`, ...), the key a next-of-type
/// goal names it by.
pub fn needs(report: &SetsReport) -> Vec<NeededItem> {
    report
        .sets
        .iter()
        .filter(|s| {
            matches!(
                s.state,
                State::NotStarted | State::SomeParts | State::AllParts
            )
        })
        .map(|s| NeededItem {
            path: s.path.clone(),
            kind: gear_name(s.gear),
            // Weighted scoring's ×1.5 follows plan.py (`have_n > 0`): anything held in the
            // expansion starts the item, also parts that cover a whole ingredient weapon and so
            // are neither a top-level part nor a missing leaf. F4's `started` is sets.py's
            // listing rule, which ignores an ingredient weapon.
            started: s.progress > 0.0,
            missing: s
                .missing_leaves
                .iter()
                .map(|p| NeededPart {
                    path: p.path.clone(),
                    held_as: p.held_as.clone(),
                    copies: p.needed.saturating_sub(p.held).max(1),
                })
                .collect(),
        })
        .collect()
}

fn gear_name(gear: completion::Gear) -> String {
    format!("{gear:?}").to_lowercase()
}

/// Relics held, from inventory rows (item path, quantity). Rows that are not relics are skipped.
pub fn held<'a>(graph: &ItemGraph, rows: impl IntoIterator<Item = (&'a str, u32)>) -> Held {
    let mut held = Held::new();
    for (id, quantity) in rows {
        if quantity == 0 {
            continue;
        }
        let Some(decoded) = graph.decode_relic(id) else {
            continue;
        };
        let Some(relic) = decoded
            .base
            .as_deref()
            .and_then(|base| graph.relics().by_base(base))
        else {
            continue;
        };
        let at = decoded.refinement.map_or(Refinement::Intact, refinement);
        held.entry(relic.drop_path()).or_default()[at.index()] += quantity;
    }
    held
}

/// Plat prices by part path, from prices by display name (`collection-prices.json`): each relic
/// reward takes the price of its own name, as plan.py looks it up.
pub fn prices(graph: &ItemGraph, by_name: &HashMap<String, f64>) -> Prices {
    let mut prices = Prices::new();
    for reward in graph.relics().iter().flat_map(|r| &r.rewards) {
        if let (Some(path), Some(price)) = (&reward.path, by_name.get(&reward.name)) {
            prices.insert(path.clone(), *price);
        }
    }
    prices
}

/// The whole F5 plan from the real data, for the Planner tab and the overlay: `rows` are the
/// latest snapshot's inventory rows (item path, quantity), `None` when there is no snapshot yet
/// (then nothing is held and no traces are planned). `prices_by_name` is
/// `collection-prices.json`'s `prices`.
pub fn plan_from(
    graph: &ItemGraph,
    report: &SetsReport,
    rows: Option<&[(&str, u32)]>,
    goal: &crate::Goal,
    scoring: crate::Scoring,
    prices_by_name: &HashMap<String, f64>,
) -> crate::RelicPlan {
    let relics = relics(graph);
    let prices = prices(graph, prices_by_name);
    let wants = crate::Wants::new(&needs(report), goal, scoring, &prices, &relics);
    let rows = rows.unwrap_or_default();
    let held = held(graph, rows.iter().copied());
    let void_traces = (!rows.is_empty()).then(|| {
        rows.iter()
            .filter(|(id, _)| *id == VOID_TRACES)
            .map(|(_, q)| q)
            .sum()
    });
    crate::plan(&relics, &wants, &held, void_traces, &prices)
}
