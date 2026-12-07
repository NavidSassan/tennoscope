#![allow(dead_code)]

use std::path::PathBuf;

use completion::{Holding, Holdings, SetProgress, State};
use item_graph::{Exports, ItemGraph};

pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The catalog cut. No relic tables: sets.py reads none, and F4's own relic fields have their
/// own tests.
pub fn graph() -> ItemGraph {
    let catalog = std::fs::read(fixture("fixture-catalog.json")).unwrap();
    ItemGraph::from_exports(Exports {
        catalog: &catalog,
        relics: b"[]",
        recipes: None,
        drop_tables: None,
    })
    .unwrap()
}

/// The inventory cut as TennoScope 0.14.0 stores it: schema v5, so no `pending` column.
pub fn holdings() -> Holdings {
    let rows: Vec<(String, String, u32, u32)> =
        serde_json::from_slice(&std::fs::read(fixture("fixture-inventory.json")).unwrap()).unwrap();
    let mut holdings = Holdings::default();
    for (path, category, quantity, mastered) in rows {
        let category = serde_json::from_value(serde_json::Value::String(category)).unwrap();
        holdings.add(
            &path,
            Holding {
                quantity,
                mastered: mastered == 1,
                category: Some(category),
                pending: None,
            },
        );
    }
    holdings
}

/// One row as sets.py prints it.
pub fn sets_py_row(set: &SetProgress) -> serde_json::Value {
    let building = set.state == State::Building;
    serde_json::json!({
        "parts": if building { "-".to_owned() } else { format!("{}/{}", set.parts_held, set.parts_needed) },
        "name": set.name,
        "type": set.category,
        "vaulted": set.vaulted,
        "status": match set.state {
            State::Building => "building",
            State::Built => "owned",
            State::Mastered => "mastered",
            _ => "",
        },
        "missing_parts": if building { vec![] } else {
            set.missing_parts
                .iter()
                .map(|part| match part.needed - part.held {
                    1 => part.name.clone(),
                    n => format!("{} x{n}", part.name),
                })
                .collect::<Vec<_>>()
        },
        "missing_ingredients": if building { vec![] } else {
            set.missing_resources
                .iter()
                .map(|res| format!("{} x{}", res.name, thousands(res.needed - res.held)))
                .collect::<Vec<_>>()
        },
    })
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Row by row, so a failure names the first row that differs instead of printing both lists.
pub fn assert_rows(ours: &[serde_json::Value], want: &[serde_json::Value]) {
    for (i, (a, b)) in ours.iter().zip(want).enumerate() {
        assert_eq!(a, b, "row {i}");
    }
    assert_eq!(ours.len(), want.len(), "row count");
}
