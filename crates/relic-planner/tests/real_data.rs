//! F5 end to end on the real data: F1's item graph, F4's sets report and the inventory of the
//! scrubbed DB copy, against relics.py and plan.py. Ignored: the catalog is 79 MB and not
//! committed. Run with `RELIC_PLANNER_REAL_DATA=DIR cargo test -p relic-planner -- --ignored`,
//! where DIR holds `catalog-generation.json`, `relic-generation.json`, `collection-prices.json`,
//! `drop-tables.json` (the official drop tables, `all.json`) and `inventory.json` (rows
//! `[item_id, category, quantity, mastered]` read from the DB copy).
//!
//! Every difference from the two tools is listed in `real-data-deltas.json` with its cause and
//! must match exactly: a new difference fails, and so does one that disappears. Order is checked
//! separately: the relics without a delta must keep the tool's order (between plan.py's groups of
//! equal score, whose inner order is DB row order).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use completion::{Holding, Holdings};
use item_graph::{Exports, ItemGraph};
use relic_planner::{Goal, RelicPlan, Scoring, Verdict, Wants, adapt, plan};
use serde::Deserialize;
use serde_json::{Value, json};

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("RELIC_PLANNER_REAL_DATA").expect("RELIC_PLANNER_REAL_DATA"))
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn fixture<T: for<'de> Deserialize<'de>>(name: &str) -> T {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

struct Data {
    graph: ItemGraph,
    rows: Vec<(String, String, u32, u32)>,
    prices: HashMap<String, f64>,
}

fn data() -> Data {
    let graph = ItemGraph::from_exports(Exports {
        catalog: &read("catalog-generation.json"),
        relics: &read("relic-generation.json"),
        recipes: None,
        drop_tables: Some(&read("drop-tables.json")),
    })
    .unwrap();
    let rows = serde_json::from_slice(&read("inventory.json")).unwrap();
    let doc: Value = serde_json::from_slice(&read("collection-prices.json")).unwrap();
    let prices = serde_json::from_value(doc["prices"].clone()).unwrap();
    Data {
        graph,
        rows,
        prices,
    }
}

fn run(d: &Data, scoring: Scoring, traces: bool) -> RelicPlan {
    let mut holdings = Holdings::default();
    for (path, category, quantity, mastered) in &d.rows {
        holdings.add(
            path,
            Holding {
                quantity: *quantity,
                mastered: *mastered == 1,
                category: Some(serde_json::from_value(Value::String(category.clone())).unwrap()),
                pending: None,
            },
        );
    }
    let report = completion::sets(&d.graph, &holdings);
    let rows: Vec<(&str, u32)> = d.rows.iter().map(|r| (r.0.as_str(), r.2)).collect();
    // plan.py ranks without the trace plan: no rows for traces means traces unknown there.
    let mut p = adapt::plan_from(
        &d.graph,
        &report,
        Some(&rows),
        &Goal::Completion,
        scoring,
        &d.prices,
    );
    if !traces {
        let relics = adapt::relics(&d.graph);
        let prices = adapt::prices(&d.graph, &d.prices);
        let wants = Wants::new(
            &adapt::needs(&report),
            &Goal::Completion,
            scoring,
            &prices,
            &relics,
        );
        p = plan(
            &relics,
            &wants,
            &adapt::held(&d.graph, rows.iter().copied()),
            None,
            &prices,
        );
    }
    p
}

fn percent(chance: f64) -> f64 {
    (chance * 100.0).round_ties_even()
}

fn verdict(v: Verdict) -> &'static str {
    match v {
        Verdict::Refine => "Refine",
        Verdict::Later => "Later",
        Verdict::No => "No",
    }
}

/// relics.py's rows and ours, as comparable JSON keyed by relic name.
fn navid_deltas(p: &RelicPlan) -> BTreeMap<String, Value> {
    let exp: Value = fixture("expected-navid.json");
    let want_order: Vec<String> = exp["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_owned())
        .collect();
    let deltas = navid_rows(p);
    let got_order: Vec<String> = p.ranked.iter().map(|r| r.name.clone()).collect();
    let keep = |names: &[String]| -> Vec<String> {
        names
            .iter()
            .filter(|n| !deltas.contains_key(*n))
            .cloned()
            .collect()
    };
    assert_eq!(keep(&got_order), keep(&want_order), "relics.py order");
    deltas
}

fn navid_rows(p: &RelicPlan) -> BTreeMap<String, Value> {
    let exp: Value = fixture("expected-navid.json");
    let mut want = BTreeMap::new();
    for r in exp["rows"].as_array().unwrap() {
        let name = r["name"].as_str().unwrap().to_owned();
        let mut parts: Vec<Value> = r["parts"].as_array().unwrap().clone();
        parts.sort_by_key(|p| p[0].as_str().unwrap().to_owned());
        want.insert(
            name,
            json!({
                "chance": [r["chance_before"], r["chance_after"]],
                "advice": [r["verdict"], r["to"], r["copies"], r["traces"]],
                "parts": parts,
            }),
        );
    }
    let mut got = BTreeMap::new();
    for r in &p.ranked {
        let a = p
            .refining
            .advice
            .iter()
            .find(|a| a.path == r.path && a.from == r.use_refinement)
            .unwrap();
        let run = r.run_refinement.index();
        let mut parts: Vec<Value> = r
            .rewards
            .iter()
            .filter(|w| w.needed)
            .map(|w| json!([w.path, percent(w.chances[run]), w.vaulted_only]))
            .collect();
        parts.sort_by_key(|p| p[0].as_str().unwrap().to_owned());
        got.insert(
            r.name.clone(),
            json!({
                "chance": [percent(r.chance[r.use_refinement.index()]), percent(r.chance[run])],
                "advice": [verdict(a.verdict), a.to.map(|t| format!("{t:?}")), a.copies, a.traces],
                "parts": parts,
            }),
        );
    }
    diff(&want, &got)
}

/// plan.py's weighted crack and farm lists and ours, keyed by relic name. Order is compared as
/// the 0-based position among plan.py's equal-score groups (ties follow DB row order there).
fn dominik_deltas(p: &RelicPlan) -> BTreeMap<String, Value> {
    let exp: Value = fixture("expected-weighted.json");
    let round = |x: f64| (x * 1e6).round() / 1e6;
    let mut want = BTreeMap::new();
    for c in exp["crack"].as_array().unwrap() {
        want.insert(
            format!("crack {}", c["name"].as_str().unwrap()),
            json!({"chance": round(c["chance"].as_f64().unwrap()),
                   "score": round(c["score_best_held"].as_f64().unwrap())}),
        );
    }
    for f in exp["farm"].as_array().unwrap() {
        want.insert(
            format!("farm {}", f["name"].as_str().unwrap()),
            json!({"chance": round(f["chance"].as_f64().unwrap()),
                   "score": round(f["score"].as_f64().unwrap()),
                   "where": f["where"]}),
        );
    }
    let mut got = BTreeMap::new();
    for r in &p.ranked {
        let i = r.use_refinement.index();
        got.insert(
            format!("crack {}", r.name),
            json!({"chance": round(r.chance[i]), "score": round(r.score[i])}),
        );
    }
    for f in &p.farm {
        got.insert(
            format!("farm {}", f.name),
            json!({"chance": round(f.chance), "score": round(f.score),
                   "where": f.location.clone().unwrap_or_default()}),
        );
    }
    let deltas = diff(&want, &got);
    let groups = |rows: Vec<(String, f64)>| -> Vec<Vec<String>> {
        let mut out: Vec<(f64, Vec<String>)> = Vec::new();
        for (name, score) in rows.into_iter().filter(|(n, _)| !deltas.contains_key(n)) {
            match out.last_mut() {
                Some((s, names)) if (*s - score).abs() < 1e-9 => names.push(name),
                _ => out.push((score, vec![name])),
            }
        }
        out.into_iter()
            .map(|(_, mut names)| {
                names.sort();
                names
            })
            .collect()
    };
    let exp_rows = |list: &str, score: &str| -> Vec<(String, f64)> {
        exp[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let name = format!("{list} {}", r["name"].as_str().unwrap());
                (name, r[score].as_f64().unwrap())
            })
            .collect()
    };
    let mut crack = exp_rows("crack", "score_best_held");
    crack.sort_by(|a, b| b.1.total_cmp(&a.1));
    let ours_crack = p
        .ranked
        .iter()
        .map(|r| {
            (
                format!("crack {}", r.name),
                r.score[r.run_refinement.index()],
            )
        })
        .collect();
    assert_eq!(groups(ours_crack), groups(crack), "plan.py crack order");
    let ours_farm = p
        .farm
        .iter()
        .map(|f| (format!("farm {}", f.name), f.score))
        .collect();
    assert_eq!(
        groups(ours_farm),
        groups(exp_rows("farm", "score")),
        "plan.py farm order"
    );
    deltas
}

fn diff(want: &BTreeMap<String, Value>, got: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    want.keys()
        .chain(got.keys())
        .filter(|k| want.get(*k) != got.get(*k))
        .map(|k| (k.clone(), json!({"tool": want.get(k), "ours": got.get(k)})))
        .collect()
}

#[test]
#[ignore = "needs RELIC_PLANNER_REAL_DATA"]
fn real_data_deltas_are_the_audited_ones() {
    let d = data();
    let navid_plan = run(&d, Scoring::Chance, true);
    let exp: Value = fixture("expected-navid.json");
    let left = exp["traces_left"].as_u64().unwrap() as u32;
    let held = navid_plan.refining.traces_held.unwrap();
    assert_eq!(held, 489, "Void Traces on the DB copy");
    assert_eq!(
        navid_plan.refining.traces_planned,
        held - left,
        "traces planned, as relics.py"
    );
    let navid = navid_deltas(&navid_plan);
    let dominik = dominik_deltas(&run(&d, Scoring::Weighted, false));
    let got = json!({"navid": navid, "dominik": dominik});
    if let Ok(out) = std::env::var("RELIC_PLANNER_DELTAS_OUT") {
        std::fs::write(out, serde_json::to_string_pretty(&got).unwrap()).unwrap();
    }
    // The audited file adds a `cause` to each delta; the comparison ignores it.
    let mut want: Value = fixture("real-data-deltas.json");
    for tool in ["navid", "dominik"] {
        for delta in want[tool].as_object_mut().unwrap().values_mut() {
            delta.as_object_mut().unwrap().remove("cause");
        }
    }
    assert_eq!(got["navid"], want["navid"], "relics.py deltas");
    assert_eq!(got["dominik"], want["dominik"], "plan.py deltas");
}

/// relics.py marks 86 distinct parts (V) among the 119 it shows on the copy
/// (`expected-navid.json`). F1's `vault_status` and F5's per-reward mark must agree on each.
#[test]
#[ignore = "needs RELIC_PLANNER_REAL_DATA"]
fn vaulted_parts_match_relics_py() {
    let d = data();
    let exp: Value = fixture("expected-navid.json");
    let mut navid: BTreeMap<String, bool> = BTreeMap::new();
    for row in exp["rows"].as_array().unwrap() {
        for part in row["parts"].as_array().unwrap() {
            navid.insert(
                part[0].as_str().unwrap().to_owned(),
                part[2].as_bool().unwrap(),
            );
        }
    }
    assert_eq!(navid.len(), 119);
    assert_eq!(navid.values().filter(|v| **v).count(), 86);
    let p = run(&d, Scoring::Chance, true);
    let ours: BTreeMap<String, bool> = p
        .ranked
        .iter()
        .flat_map(|r| &r.rewards)
        .filter(|w| w.needed)
        .map(|w| (w.path.clone().unwrap(), w.vaulted_only))
        .collect();
    let mismatches: Vec<_> = navid
        .iter()
        .filter(|(path, v)| {
            let f1 = d.graph.vault_status(path) == item_graph::VaultStatus::Vaulted;
            f1 != **v || ours.get(*path) != Some(*v)
        })
        .map(|(path, v)| (path, v, d.graph.vault_status(path), ours.get(path)))
        .collect();
    assert!(
        mismatches.is_empty(),
        "(path, relics.py, F1, F5): {mismatches:#?}"
    );
}
