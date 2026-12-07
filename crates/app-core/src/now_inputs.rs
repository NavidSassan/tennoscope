//! The Now feed's inputs (F8), from F7's [`PlanInputs`]: the goal's needs, the held relics'
//! values, the currencies the feed prices offers in, and F1's graph as the feed's catalog.
//!
//! Everything comes from F3's planner file through the shared pipeline, never from
//! `tennoscope.sqlite3`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use item_graph::{ItemGraph, Source, part_name};
use now_feed::{
    AYA_PATH, Activity, ActivityDrop, DUCATS_PATH, Holdings, ItemRef, Need, Needs, RelicDrop,
    RelicInfo, RelicValue, relic_base_path,
};

use planner_state::Goal;

use crate::PlanInputs;

/// The feed's own inputs, from the planner's.
pub struct NowInputs {
    pub needs: Needs,
    pub relics: Vec<RelicValue>,
    pub holdings: Holdings,
    pub catalog: GraphCatalog,
}

pub fn now_inputs(inputs: &PlanInputs) -> NowInputs {
    let graph = &inputs.graph;
    // The whole goal list when it is one (F17), F5's single goal otherwise.
    let steering = inputs.steering();
    let listed = matches!(steering.wants, std::borrow::Cow::Owned(_));
    let mut needs: Vec<Need> = steering
        .wants
        .iter()
        .map(|(path, weight)| {
            let parent = graph.parent_of(path);
            Need {
                path: path.to_owned(),
                name: graph.name_of(path).unwrap_or_else(|| path.to_owned()),
                item: parent.map(|item| ItemRef {
                    path: item.path.clone(),
                    name: item.name.clone(),
                }),
                weight,
                resource: false,
                activities: activities(graph, path),
            }
        })
        .collect();
    // A resource or a whole item weighs what the goal's least wanted part does: an offer of
    // it is worth showing, and never outranks a part.
    let floor = needs
        .iter()
        .map(|need| need.weight)
        .filter(|weight| *weight > 0.0)
        .fold(f64::INFINITY, f64::min);
    let floor = if floor.is_finite() { floor } else { 1.0 };
    let whole = |path: &str, name: String, resource: bool| Need {
        path: path.to_owned(),
        name,
        item: None,
        weight: floor,
        resource,
        activities: activities(graph, path),
    };

    // What the goal's builds still lack, summed over its items with the stock subtracted once:
    // an invasion paying Fieldron is only news when Fieldron is short.
    let in_goal: BTreeSet<&str> = steering.wants.items().collect();
    let mut resources: BTreeMap<&str, (&str, u64)> = BTreeMap::new();
    for set in &inputs.sets.sets {
        if !in_goal.contains(set.path.as_str()) {
            continue;
        }
        for resource in &set.build_resources {
            resources
                .entry(&resource.path)
                .or_insert((&resource.name, 0))
                .1 += resource.needed;
        }
    }
    for (path, (name, needed)) in resources {
        if needed > u64::from(inputs.holdings.quantity(path)) {
            needs.push(whole(
                path,
                graph.name_of(path).unwrap_or_else(|| name.to_owned()),
                true,
            ));
        }
    }

    // Items bought or dropped whole (a syndicate's Vaykor, Baro's Prisma weapon) have no parts,
    // so the item is the need. They belong to completion, or to a goal that names one.
    for path in inputs.sets.whole_items() {
        let wanted = match inputs.goals.first().map(|entry| &entry.goal) {
            // A list always ends in the completion fallback, which wants them.
            _ if listed => true,
            None | Some(Goal::Completion | Goal::MaxValue) => true,
            Some(Goal::Target { item }) => item.as_str() == path,
            Some(Goal::NextOfType { .. }) => false,
        };
        if wanted && let Some(name) = graph.name_of(path) {
            needs.push(whole(path, name, false));
        }
    }

    let relics = steering
        .plan
        .ranked
        .iter()
        .map(|ranked| {
            let index = ranked.use_refinement.index();
            RelicValue {
                name: ranked.name.clone(),
                refinement: format!("{:?}", ranked.use_refinement),
                chance: ranked.chance[index],
                value: ranked.score[index],
                parts: ranked
                    .rewards
                    .iter()
                    .filter(|reward| reward.needed)
                    .filter_map(|reward| reward.path.clone())
                    .collect(),
            }
        })
        .collect();

    // A path missing from a stored sync is zero held in that sync (F3).
    let rows = &inputs.sync.rows;
    let count = |path: &str| u64::from(rows.get(path).map_or(0, |row| row.quantity));
    let mut relic_counts: HashMap<String, u32> = HashMap::new();
    for (id, row) in rows {
        if let Some(base) = relic_base_path(id) {
            *relic_counts.entry(base).or_default() += row.quantity;
        }
    }
    let holdings = Holdings {
        aya: Some(count(AYA_PATH)),
        regal_aya: inputs.sync.account.currencies.regal_aya,
        ducats: Some(count(DUCATS_PATH)),
        relics: relic_counts,
    };

    NowInputs {
        needs: Needs::new(needs),
        relics,
        holdings,
        catalog: GraphCatalog::new(Arc::clone(graph)),
    }
}

/// Reward tables of rotating activities that hold this path (F1's drop lists).
fn activities(graph: &ItemGraph, path: &str) -> Vec<ActivityDrop> {
    let mut out: Vec<ActivityDrop> = Vec::new();
    for source in graph.sources(path) {
        let Source::Activity { name, chance, .. } = source else {
            continue;
        };
        // Archon Hunt rewards appear only per boss as enemy drops; without this week's boss in
        // the record they cannot be proven, so they are not matched.
        let activity = match name.as_str() {
            "Sorties" => Activity::Sortie,
            "Arbitrations" => Activity::Arbitration,
            _ => continue,
        };
        match out.iter_mut().find(|held| held.activity == activity) {
            Some(held) => held.chance = Some(held.chance.unwrap_or(0.0).max(chance)),
            None => out.push(ActivityDrop {
                activity,
                chance: Some(chance),
            }),
        }
    }
    out
}

/// F1's graph as the feed's [`now_feed::Catalog`]: names of items and of their components
/// (the planner's `part_name` spelling), and relics by their Intact path.
pub struct GraphCatalog {
    names: HashMap<String, Vec<String>>,
    relics: BTreeMap<String, RelicInfo>,
}

impl GraphCatalog {
    pub fn new(graph: Arc<ItemGraph>) -> Self {
        let mut names: HashMap<String, Vec<String>> = HashMap::new();
        for item in graph.items() {
            let mut add = |name: String, path: &str| {
                let paths = names.entry(name).or_default();
                if !paths.iter().any(|held| held == path) {
                    paths.push(path.to_owned());
                }
            };
            add(item.name.clone(), &item.path);
            for component in &item.components {
                add(part_name(&item.name, &component.name), &component.path);
            }
        }
        let relics = graph
            .relics()
            .iter()
            .filter(|relic| relic.refinable)
            .map(|relic| {
                (
                    relic.drop_path(),
                    RelicInfo {
                        name: relic.base.clone(),
                        rewards: relic
                            .rewards
                            .iter()
                            .filter_map(|reward| {
                                Some(RelicDrop {
                                    path: reward.path.clone()?,
                                    chance: reward.base_chance(),
                                })
                            })
                            .collect(),
                    },
                )
            })
            .collect();
        Self { names, relics }
    }
}

impl now_feed::Catalog for GraphCatalog {
    fn paths_named(&self, name: &str) -> Vec<String> {
        self.names.get(name).cloned().unwrap_or_default()
    }
    fn relic(&self, intact_path: &str) -> Option<RelicInfo> {
        self.relics.get(intact_path).cloned()
    }
}
