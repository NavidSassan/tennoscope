//! Parity with plan.py's allocation on the full recorded data. Ignored: the full catalog is
//! 79 MB and not committed. Run with `COMPLETION_REAL_DATA=DIR cargo test -p completion --
//! --ignored`, where DIR holds `catalog-generation.json`, `relic-generation.json`,
//! `inventory.json` (rows as in `fixtures/fixture-inventory.json`), `plan-alloc.json`
//! (plan.py's `allocate_needs` result and `needed_groups` on the same DB copy) and
//! `plan-lists.json` (from the locals of plan.py's `main`, as paths: `to_get`, `started` in its
//! order, `ready` = `ready_all`, and `closest` = the items of `summary["closest"]`).

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use completion::{Holding, Holdings, State};
use item_graph::{Exports, ItemGraph};

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("COMPLETION_REAL_DATA").expect("COMPLETION_REAL_DATA"))
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).unwrap()
}

fn holdings() -> Holdings {
    let rows: Vec<(String, String, u32, u32)> =
        serde_json::from_slice(&read("inventory.json")).unwrap();
    let mut holdings = Holdings::default();
    for (path, category, quantity, mastered) in rows {
        holdings.add(
            &path,
            Holding {
                quantity,
                mastered: mastered == 1,
                category: Some(
                    serde_json::from_value(serde_json::Value::String(category)).unwrap(),
                ),
                pending: None,
            },
        );
    }
    holdings
}

#[test]
#[ignore = "needs COMPLETION_REAL_DATA"]
fn reserved_and_needs_match_plan_py() {
    let graph = ItemGraph::from_exports(Exports {
        catalog: &read("catalog-generation.json"),
        relics: &read("relic-generation.json"),
        recipes: None,
        drop_tables: None,
    })
    .unwrap();
    let holdings = holdings();
    let report = completion::sets(&graph, &holdings);
    let want: serde_json::Value = serde_json::from_slice(&read("plan-alloc.json")).unwrap();
    let reserved: BTreeMap<String, u32> = serde_json::from_value(want["reserved"].clone()).unwrap();
    let ours = report.reserved();
    let diff: Vec<_> = ours
        .keys()
        .chain(reserved.keys())
        .filter(|k| ours.get(*k) != reserved.get(*k))
        .map(|k| (k, ours.get(k), reserved.get(k)))
        .collect();
    assert!(diff.is_empty(), "(path, ours, plan.py): {diff:#?}");

    // Every group plan.py still needs after allocation is a Need with the same count.
    let groups: BTreeMap<String, u32> =
        serde_json::from_value(want["needed_groups"].clone()).unwrap();
    let needs: BTreeMap<String, u32> = report
        .needs()
        .into_iter()
        .map(|need| (need.path, need.count))
        .collect();
    let mut expected = BTreeMap::new();
    for (group, need) in groups {
        let ids = graph.part_ids(&group);
        let mut rem = need;
        for id in &ids {
            rem = rem.saturating_sub(reserved.get(id).copied().unwrap_or(0));
            rem = rem.saturating_sub(holdings.building(id));
        }
        if rem > 0 {
            expected.insert(group, rem);
        }
    }
    assert_eq!(needs, expected);
}

/// plan.py's `started`, `ready` and `closest` against F4's states on the same population:
/// masterable goals neither mastered nor owned (plan.py's `to_get`). `plan-lists.json` holds
/// those lists as paths. Every difference is declared here and in STATUS.md.
#[test]
#[ignore = "needs COMPLETION_REAL_DATA"]
fn started_ready_and_closest_match_plan_py() {
    let graph = ItemGraph::from_exports(Exports {
        catalog: &read("catalog-generation.json"),
        relics: &read("relic-generation.json"),
        recipes: None,
        drop_tables: None,
    })
    .unwrap();
    let report = completion::sets(&graph, &holdings());
    let want: serde_json::Value = serde_json::from_slice(&read("plan-lists.json")).unwrap();
    let list = |key: &str| -> Vec<String> { serde_json::from_value(want[key].clone()).unwrap() };
    let to_get = list("to_get");
    let in_pop = |set: &&completion::SetProgress| to_get.contains(&set.path);
    let with = |state: State| -> Vec<String> {
        report
            .sets
            .iter()
            .filter(in_pop)
            .filter(|set| set.state == state)
            .map(|set| set.path.clone())
            .collect()
    };
    let diff = |ours: &[String], theirs: &[String]| -> (Vec<String>, Vec<String>) {
        (
            ours.iter()
                .filter(|p| !theirs.contains(p))
                .cloned()
                .collect(),
            theirs
                .iter()
                .filter(|p| !ours.contains(p))
                .cloned()
                .collect(),
        )
    };
    let name = |p: &String| graph.item(p).unwrap().name.clone();
    let names = |v: Vec<String>| v.iter().map(name).collect::<Vec<_>>();

    let (extra, missing) = diff(&with(State::SomeParts), &list("started"));
    assert_eq!((names(extra), names(missing)), (vec![], vec![]), "started");

    let (extra, missing) = diff(&with(State::AllParts), &list("ready"));
    assert_eq!((names(extra), names(missing)), (vec![], vec![]), "ready");

    let closest: Vec<String> = report
        .sets
        .iter()
        .filter(in_pop)
        .filter(|set| set.state == State::SomeParts)
        .take(3)
        .map(|set| set.path.clone())
        .collect();
    assert_eq!(names(closest), names(list("closest")), "closest");
}
