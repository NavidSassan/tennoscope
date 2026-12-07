//! The Now feed's inputs (F8), from F7's [`PlanInputs`]: the goal's needs, the held relics'
//! values, the currencies the feed prices offers in, and F1's graph as the feed's catalog.
//!
//! Everything comes from F3's planner file through the shared pipeline, never from
//! `tennoscope.sqlite3`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use completion::State;
use item_graph::{ItemGraph, Source, part_name};
use now_feed::{
    AYA_PATH, Activity, ActivityDrop, DUCATS_PATH, Holdings, ItemRef, Need, Needs, RelicDrop,
    RelicInfo, RelicValue, relic_base_path,
};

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
    let mut needs: Vec<Need> = inputs
        .wants
        .iter()
        .map(|(path, weight)| {
            let parent = graph.parent_of(path);
            Need {
                path: path.to_owned(),
                name: need_name(graph, path),
                item: parent.map(|item| ItemRef {
                    path: item.path.clone(),
                    name: item.name.clone(),
                }),
                weight,
                activities: activities(graph, path),
            }
        })
        .collect();
    // Items with no parts at all (a Prisma weapon, a mod-like masterable) are wanted whole.
    for set in &inputs.sets.sets {
        if matches!(set.state, State::NotStarted) && set.parts_needed == 0 {
            needs.push(Need {
                path: set.path.clone(),
                name: set.name.clone(),
                item: None,
                weight: 1.0,
                activities: activities(graph, &set.path),
            });
        }
    }

    let relics = inputs
        .relic_plan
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

/// The part's name. Until DE's recipes are fetched the graph names a component but not the
/// blueprint that builds it (`…HelmetBlueprint` for `…HelmetComponent`); F1's `part_ids` still
/// ties the two, so the blueprint is named after its component.
fn need_name(graph: &ItemGraph, path: &str) -> String {
    if let Some(name) = graph.name_of(path) {
        return name;
    }
    graph
        .parent_of(path)
        .and_then(|item| {
            item.components
                .iter()
                .find(|component| {
                    component.path != path
                        && graph.part_ids(&component.path).iter().any(|id| id == path)
                })
                .map(|component| format!("{} Blueprint", part_name(&item.name, &component.name)))
        })
        .unwrap_or_else(|| path.to_owned())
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
