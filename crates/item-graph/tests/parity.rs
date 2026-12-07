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
    // relic_tables covers only relics with refinements (Requiem Eterna has none).
    for relic in graph.relics().iter().filter(|relic| relic.refinable) {
        let rewards: serde_json::Map<_, _> = relic
            .rewards
            .iter()
            .map(|reward| {
                (
                    reward.name.clone(),
                    json!([
                        reward.table_rarity,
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

/// The relics whose vaulted flag the official drop tables overrule in the planner's table: the
/// conflicts relic-generation.json calls unvaulted although no mission or bounty drops them,
/// and Axi C13, which the item catalog calls vaulted although missions still drop it. Each must
/// differ from the planner and every other relic must agree, so the list is exact.
const OVERRULED_IN_CUT: [&str; 4] = ["Axi C13", "Axi S20", "Lith K12", "Lith Q3"];

fn check_against(graph: &ItemGraph, expected: &Value, overruled: &[&str]) {
    let items = expected["items"].as_object().unwrap().keys().cloned();
    let mut actual = python_shape(graph, items);
    let mut differing = BTreeSet::new();
    for (base, info) in actual["relic_info"].as_object_mut().unwrap() {
        let planner = &expected["relic_info"][base]["vaulted"];
        if &info["vaulted"] != planner {
            differing.insert(base.clone());
            info["vaulted"] = planner.clone();
        }
    }
    assert_eq!(
        differing,
        overruled.iter().map(|base| (*base).to_owned()).collect(),
        "relics whose vaulted flag the drop tables overrule"
    );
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
                // Requiem Eterna is not in relic_info; WFCD flags it vaulted, yet Kuva Siphons drop it.
                "vaulted": if decoded.base.as_deref().is_some_and(|base| {
                    overruled.contains(&base) || base == "Requiem Eterna Relic"
                }) {
                    pair[1]["vaulted"].clone()
                } else {
                    json!(decoded.vaulted)
                },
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
        // The planner's store_to_uid strips /StoreItems/ anywhere, so it cannot name DE's real
        // /Lotus/Types/StoreItems/ items (glyphs, Simaris consumables). The graph must.
        if path.starts_with("/Lotus/Types/StoreItems/") && name.is_null() {
            assert!(graph.name_of(path).is_some(), "{path}");
            continue;
        }
        assert_same(
            &format!("name_of {path}"),
            &json!(graph.name_of(path)),
            name,
        );
    }
}

/// The planner's displayed relic rewards (`summary.json` `relics[].rewards`: name, the rarity
/// it derives from the Intact chance, and all four chances) for every relic in `displayed`.
/// A relic the planner shows no rewards for is its known gap (Requiem Eterna: it reads "Relic"
/// as a refinement) and is checked separately.
fn check_displayed(graph: &ItemGraph, displayed: &Value) {
    let mut compared = 0;
    for (base, rows) in displayed.as_object().unwrap() {
        let rows = rows.as_array().unwrap();
        if rows.is_empty() {
            continue;
        }
        let relic = graph
            .relics()
            .by_base(base)
            .unwrap_or_else(|| panic!("{base}"));
        let actual: BTreeMap<&str, Value> = relic
            .rewards
            .iter()
            .map(|reward| {
                let chances: Vec<f64> = Refinement::ALL
                    .iter()
                    .map(|refinement| reward.chance(*refinement).unwrap())
                    .collect();
                (
                    reward.name.as_str(),
                    json!([
                        reward.name,
                        reward.rarity,
                        chances[0],
                        chances[1],
                        chances[2],
                        chances[3]
                    ]),
                )
            })
            .collect();
        let expected: BTreeMap<&str, Value> = rows
            .iter()
            .map(|row| (row[0].as_str().unwrap(), row.clone()))
            .collect();
        assert_same(
            &format!("displayed {base}"),
            &json!(actual),
            &json!(expected),
        );
        compared += 1;
    }
    assert!(compared > 0);
}

#[test]
fn matches_the_python_planner_on_the_cut_fixtures() {
    let graph = common::graph();
    check_against(&graph, &common::expected(), &OVERRULED_IN_CUT);
    let displayed: Value =
        serde_json::from_slice(&common::fixture("expected-displayed.json")).unwrap();
    check_displayed(&graph, &displayed);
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
        drop_tables: Some(&read("drop-tables.json")),
    })
    .unwrap();
    let expected: Value = serde_json::from_slice(&read("expected-full.json")).unwrap();
    // The 15 Intact conflicts between the two WFCD files, all absent from the drop tables, and
    // Axi C13 (see OVERRULED_IN_CUT).
    check_against(
        &graph,
        &expected,
        &[
            "Axi C13", "Axi S20", "Axi T13", "Lith A12", "Lith K12", "Lith Q3", "Lith T14",
            "Meso K8", "Meso L5", "Meso V15", "Meso X1", "Neo C8", "Neo C9", "Neo T11", "Neo V11",
            "Neo Y1",
        ],
    );
    // Every relic the planner showed on the real account, from its own summary.json.
    let summary: Value = serde_json::from_slice(&read("summary.json")).unwrap();
    let displayed: serde_json::Map<String, Value> = summary["relics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|relic| {
            (
                relic["base"].as_str().unwrap().to_owned(),
                relic["rewards"].clone(),
            )
        })
        .collect();
    check_displayed(&graph, &Value::Object(displayed));
    // plan.py's resource "where", from the catalog description's Location line.
    let locations: BTreeMap<String, String> =
        serde_json::from_slice(&read("expected-locations.json")).unwrap();
    let actual: BTreeMap<String, String> = graph
        .items()
        .filter_map(|item| Some((item.path.clone(), item.location.clone()?)))
        .collect();
    assert!(locations.len() > 100);
    assert_eq!(actual, locations);
}

/// The review's probes on the whole exports: every DE blueprint has a tree, every relic's drop
/// path has its drop locations, Requiem Eterna is a relic, and the drop tables join.
#[test]
#[ignore = "needs the real exports in ITEM_GRAPH_REAL_DATA"]
fn full_exports_answer_every_path_query() {
    let dir = common::real_data_dir().expect("set ITEM_GRAPH_REAL_DATA");
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    let recipes_doc = read("ExportRecipes_en.json");
    let graph = ItemGraph::from_exports(item_graph::Exports {
        catalog: &read("catalog-generation.json"),
        relics: &read("relic-generation.json"),
        recipes: Some(&recipes_doc),
        drop_tables: Some(&read("drop-tables.json")),
    })
    .unwrap();

    let doc: Value = serde_json::from_slice(&recipes_doc).unwrap();
    let blueprints: Vec<&str> = doc["ExportRecipes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|recipe| recipe["uniqueName"].as_str().unwrap())
        .collect();
    let without_tree: Vec<_> = blueprints
        .iter()
        .filter(|path| graph.recipe_tree(path).is_none())
        .collect();
    assert!(
        without_tree.is_empty(),
        "{} {:?}",
        without_tree.len(),
        &without_tree[..5.min(without_tree.len())]
    );
    let chassis = graph
        .recipe_tree("/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint")
        .unwrap();
    assert!(!chassis.sources.is_empty() && !chassis.recipes.is_empty());

    // With the official tables, an unvaulted relic has its current routes and a vaulted one
    // none: WFCD's stale locations are no farm routes.
    let mut wrong = Vec::new();
    for relic in graph.relics().iter() {
        let routes = graph.sources(&relic.drop_path());
        if relic.vaulted != routes.is_empty() {
            wrong.push((relic.base.clone(), relic.vaulted, routes.len()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    let axi_s20 = graph.relics().by_base("Axi S20").unwrap();
    assert!(!axi_s20.locations.is_empty());
    assert!(graph.sources(&axi_s20.drop_path()).is_empty());
    let axi_c13 = graph.relics().by_base("Axi C13").unwrap();
    assert!(
        graph
            .sources(&axi_c13.drop_path())
            .iter()
            .any(|source| matches!(source, item_graph::Source::Mission { .. }))
    );
    // The relic's own item reports the decided flag, not WFCD's.
    for base in ["Axi C13", "Requiem Eterna Relic", "Axi S20"] {
        let relic = graph.relics().by_base(base).unwrap();
        assert_eq!(
            graph.item(&relic.drop_path()).and_then(|item| item.vaulted),
            Some(relic.vaulted),
            "{base}"
        );
    }
    // Ergo Glast's Tenet exclusives are no Sister weapons; Tenet Tetra is.
    for name in [
        "Tenet Ferrox",
        "Tenet Livia",
        "Tenet Agendus",
        "Tenet Exec",
        "Tenet Grigori",
    ] {
        for path in graph.paths_named(name) {
            assert!(
                !graph
                    .sources(path)
                    .iter()
                    .any(|source| matches!(source, item_graph::Source::Adversary { .. })),
                "{name}"
            );
        }
    }
    let tetra = graph.paths_named("Tenet Tetra");
    assert!(tetra.iter().any(|path| graph.sources(path).contains(
        &item_graph::Source::Adversary {
            kind: item_graph::Adversary::SisterOfParvos
        }
    )));

    let eterna = graph.relics().by_base("Requiem Eterna Relic").unwrap();
    assert!(!eterna.refinable);
    assert_eq!(eterna.rewards.len(), 8);
    assert!(eterna.rewards.iter().all(|reward| reward.path.is_some()));

    // Bounties drop relics too; they join to the Intact path, with their stage.
    let a16 = graph.relics().by_base("Neo A16").unwrap();
    assert!(
        graph
            .sources(&a16.drop_path())
            .iter()
            .any(|source| matches!(source, item_graph::Source::Bounty { stage: Some(_), .. }))
    );

    // Vaulting by the drop tables: Axi S20 is in none of them, Axi C13 still drops from
    // missions. The parts below kept (V) only because the tables overrule relic-generation.json
    // (STATUS.md, F1, lists them); every other relic that drops them is vaulted too.
    assert!(graph.relics().by_base("Axi S20").unwrap().vaulted);
    assert!(!graph.relics().by_base("Axi C13").unwrap().vaulted);
    for name in [
        "Epitaph Prime Barrel",
        "Quassus Prime Blade",
        "Quassus Prime Blueprint",
        "Quassus Prime Handle",
        "Trumna Prime Barrel",
        "Trumna Prime Blueprint",
        "Trumna Prime Receiver",
        "Trumna Prime Stock",
        "Xaku Prime Blueprint",
        "Xaku Prime Chassis Blueprint",
        "Xaku Prime Neuroptics Blueprint",
        "Xaku Prime Systems Blueprint",
    ] {
        let path = graph
            .relics()
            .iter()
            .flat_map(|relic| &relic.rewards)
            .find(|reward| reward.name == name)
            .and_then(|reward| reward.path.clone())
            .unwrap_or_else(|| panic!("{name}"));
        assert_eq!(
            graph.vault_status(&path),
            item_graph::VaultStatus::Vaulted,
            "{name}"
        );
    }

    // Component names shared by two paths are visible to callers that key text by name.
    assert_eq!(
        graph.canonical_paths_named("Boot Trophy Blueprint").len(),
        2
    );
    assert!(graph.paths_named("Boot Trophy Blueprint").is_empty());
    assert!(graph.canonical_paths_named("No Such Thing").is_empty());

    let report = graph.drop_table_join();
    eprintln!("drop-table join: {report:?}");
    assert!(report.joined > report.unknown + report.ambiguous);
}
