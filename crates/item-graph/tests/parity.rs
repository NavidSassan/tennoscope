//! Parity with the Python planner (`plan.relic_tables`, `plan.PartMatcher`, `plan.part_ids`,
//! `plan.dedup_items`, `wfdata.decode_relic_path`, `wfdata.Catalog.name_of`) on fixtures cut from
//! the real exports. `tests/fixtures/expected.json` is the planner's own output on the same cut,
//! written by `tests/fixtures/cut_fixtures.py`; nothing in it was typed by hand.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use item_graph::{EXPAND_DEPTH, ItemGraph, PartNode, Refinement, ResourceNeed};
use serde_json::{Value, json};

/// The planner's shapes, rebuilt from the graph, so one structural comparison covers them all.
fn python_shape(graph: &ItemGraph, items: impl IntoIterator<Item = String>) -> Value {
    let groups: Vec<Value> = graph
        .masterable_groups(&BTreeSet::new())
        .iter()
        .map(|group| json!([group.pick, group.members]))
        .collect();

    let mut out_items = serde_json::Map::new();
    for path in items {
        let slots = graph.slots(&path).unwrap();
        let (parts, all_resources) = graph.parts(&path, EXPAND_DEPTH, &|_| 0).unwrap();
        out_items.insert(
            path.clone(),
            json!({
                "slots": slots.parts.iter().map(|slot| json!([slot.path, slot.need])).collect::<Vec<_>>(),
                "resources": resources(&slots.resources),
                "part_ids": slots.parts.iter()
                    .map(|slot| (slot.path.clone(), json!(graph.part_ids(&slot.path))))
                    .collect::<serde_json::Map<_, _>>(),
                "parts": parts.iter().map(part_json).collect::<Vec<_>>(),
                "all_resources": resources(&all_resources),
            }),
        );
    }

    let mut relic_info = serde_json::Map::new();
    let mut relic_locations = serde_json::Map::new();
    let mut drops_from: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for relic in graph.relics().iter() {
        let rewards: serde_json::Map<_, _> = relic
            .rewards
            .iter()
            .map(|reward| {
                (
                    reward.name.clone(),
                    json!([
                        reward.rarity,
                        reward.chance(Refinement::Intact),
                        reward.chance(Refinement::Radiant)
                    ]),
                )
            })
            .collect();
        relic_info.insert(
            relic.base.clone(),
            json!({"vaulted": relic.vaulted, "rewards": rewards}),
        );
        if !relic.locations.is_empty() {
            relic_locations.insert(
                relic.base.clone(),
                json!(
                    relic
                        .locations
                        .iter()
                        .map(|location| json!([location.chance, location.location]))
                        .collect::<Vec<_>>()
                ),
            );
        }
        for reward in &relic.rewards {
            drops_from
                .entry(reward.name.as_str())
                .or_default()
                .push(relic.base.as_str());
        }
    }

    json!({
        "masterable_groups": groups,
        "items": out_items,
        "relic_info": relic_info,
        "relic_locations": relic_locations,
        "drops_from": drops_from,
    })
}

fn resources(needs: &[ResourceNeed]) -> Value {
    json!(
        needs
            .iter()
            .map(|need| json!([need.name, need.path, need.count]))
            .collect::<Vec<_>>()
    )
}

fn part_json(part: &PartNode) -> Value {
    json!({
        "label": part.label,
        "short": part.short,
        "uid": part.path,
        "need": part.need,
        "ids": part.held_as,
        "sub": part.sub,
        "sub_res": resources(&part.sub_resources),
        "subparts": part.subparts.iter().map(part_json).collect::<Vec<_>>(),
    })
}

/// Structural equality that compares numbers by value: the planner writes `13` and `13.0` for
/// the same chance depending on where it came from.
fn assert_same(path: &str, actual: &Value, expected: &Value) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => {
            assert_eq!(a.as_f64(), b.as_f64(), "{path}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: {actual} vs {expected}");
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                assert_same(&format!("{path}[{index}]"), a, b);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let keys_a: BTreeSet<_> = a.keys().collect();
            let keys_b: BTreeSet<_> = b.keys().collect();
            assert_eq!(keys_a, keys_b, "{path}");
            for key in keys_a {
                assert_same(&format!("{path}.{key}"), &a[key], &b[key]);
            }
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}

fn check_against(graph: &ItemGraph, expected: &Value) {
    let items = expected["items"].as_object().unwrap().keys().cloned();
    let actual = python_shape(graph, items);
    for key in [
        "masterable_groups",
        "items",
        "relic_info",
        "relic_locations",
        "drops_from",
    ] {
        assert_same(key, &actual[key], &expected[key]);
    }

    for pair in expected["decode"].as_array().unwrap() {
        let input = pair[0].as_str().unwrap();
        let actual = graph.decode_relic(input).map(|decoded| {
            json!({
                "uid": decoded.path,
                "tier": decoded.tier,
                "era": decoded.era,
                "internal": decoded.internal,
                "refinement": decoded.refinement.map(Refinement::name),
                "name": decoded.name,
                "base": decoded.base,
                "intact_uid": decoded.intact_path,
                "vaulted": decoded.vaulted,
                "source": decoded.source.map(|source| source.name()),
            })
        });
        assert_same(
            &format!("decode {input}"),
            &actual.unwrap_or(Value::Null),
            &pair[1],
        );
    }

    for (path, name) in expected["name_of"].as_object().unwrap() {
        assert_same(
            &format!("name_of {path}"),
            &json!(graph.name_of(path)),
            name,
        );
    }
}

#[test]
fn matches_the_python_planner_on_the_cut_fixtures() {
    check_against(&common::graph(), &common::expected());
}

/// The same comparison on the whole of the real exports. Needs `ITEM_GRAPH_REAL_DATA`; see
/// `common::real_data_dir`.
#[test]
#[ignore = "needs the real exports in ITEM_GRAPH_REAL_DATA"]
fn matches_the_python_planner_on_the_full_exports() {
    let dir = common::real_data_dir().expect("set ITEM_GRAPH_REAL_DATA");
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    let graph = ItemGraph::from_exports(item_graph::Exports {
        catalog: &read("catalog-generation.json"),
        relics: &read("relic-generation.json"),
        recipes: Some(&read("ExportRecipes_en.json")),
    })
    .unwrap();
    let expected: Value = serde_json::from_slice(&read("expected-full.json")).unwrap();
    check_against(&graph, &expected);
}
