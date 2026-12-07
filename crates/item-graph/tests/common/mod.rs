#![allow(dead_code)]

use std::path::{Path, PathBuf};

use item_graph::{Exports, ItemGraph};
use serde_json::Value;

pub fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

pub fn expected() -> Value {
    serde_json::from_slice(&fixture("expected.json")).unwrap()
}

/// The cut graph, with DE's recipes merged in the way the app builds it.
pub fn graph() -> ItemGraph {
    ItemGraph::from_exports(Exports {
        catalog: &fixture("fixture-catalog.json"),
        relics: &fixture("fixture-relics.json"),
        recipes: Some(&fixture("fixture-recipes.json")),
        drop_tables: Some(&fixture("fixture-drop-tables.json")),
    })
    .unwrap()
}

/// The cut graph from WFCD alone, as it is before DE's export has been fetched once.
pub fn wfcd_only_graph() -> ItemGraph {
    ItemGraph::from_exports(Exports {
        catalog: &fixture("fixture-catalog.json"),
        relics: &fixture("fixture-relics.json"),
        recipes: None,
        drop_tables: None,
    })
    .unwrap()
}

/// Where the full-data parity test finds the real exports and the planner's answers on them:
/// `catalog-generation.json`, `relic-generation.json`, `ExportRecipes_en.json`,
/// `drop-tables.json` (all.json), the planner's `summary.json`, and `expected-full.json` (written
/// by `cut_fixtures.py --full`).
pub fn real_data_dir() -> Option<PathBuf> {
    std::env::var_os("ITEM_GRAPH_REAL_DATA").map(PathBuf::from)
}
