//! F10 on the scrubbed real DB copy and catalogs (the eyes bundle), through `plan_inputs`, against
//! plan.py's `summary.json`. Run with `FOUNDRY_EYES_DIR=DIR cargo test -p app-core --test
//! planner_foundry_real -- --ignored`, where DIR holds `tennoscope-copy.sqlite3`,
//! `catalog-generation.json`, `relic-generation.json` and `summary.json`. The copy is opened
//! read-only and is schema v5 (no `pending`, no account fields), so builds and wallet are unknown.
//!
//! plan.py is a reference, not the oracle: F10 also counts credits and sub-build resources. So the
//! test pins what must agree (the sets with every part held) and that readiness is never looser.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use app_core::AppCore;
use app_core::planner_foundry::foundry_view;
use app_core::planner_state::AccountRecord;
use item_graph::{Exports, ItemGraph};
use local_store::SnapshotMeta;
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const NOW: i64 = 1_765_000_000_000;

#[test]
#[ignore = "needs FOUNDRY_EYES_DIR"]
fn eyes_db_matches_plan_py_ready_sets() {
    let dir = PathBuf::from(std::env::var("FOUNDRY_EYES_DIR").expect("FOUNDRY_EYES_DIR"));
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    let db = rusqlite::Connection::open_with_flags(
        dir.join("tennoscope-copy.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut rows = db
        .prepare("SELECT item_id, name, category, quantity, mastered FROM inventory")
        .unwrap();
    let entries: Vec<InventoryEntry> = rows
        .query_map([], |row| {
            let category: String = row.get(2)?;
            let category: Category =
                serde_json::from_value(serde_json::Value::String(category)).unwrap();
            let item = CatalogItem::new(
                ItemId::new(row.get::<_, String>(0)?).unwrap(),
                row.get::<_, String>(1)?,
                category,
            )
            .unwrap();
            Ok(InventoryEntry::new(item, row.get(3)?).with_mastered(row.get::<_, i64>(4)? == 1))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();

    let planner_dir = tempfile::tempdir().unwrap();
    let mut core = AppCore::in_memory().unwrap();
    core.open_planner(planner_dir.path()).unwrap();
    record(
        &mut core,
        &SnapshotMeta::fake("eyes").unwrap(),
        &InventorySnapshot::coherent(entries).unwrap(),
        &AccountRecord::default(),
    )
    .unwrap();
    core.set_item_graph(Arc::new(
        ItemGraph::from_exports(Exports {
            catalog: &read("catalog-generation.json"),
            relics: &read("relic-generation.json"),
            recipes: None,
            drop_tables: None,
        })
        .unwrap(),
    ));
    let v = foundry_view(&core.plan_inputs().expect("plan inputs"), NOW);

    let names = |list: &[foundry::NextBuild]| -> BTreeSet<String> {
        list.iter().map(|b| b.name.clone()).collect()
    };
    let ready = names(&v.ready);
    let blocked = names(&v.blocked);
    let waiting = names(&v.waiting);
    let planned: BTreeSet<String> = ready
        .iter()
        .chain(&blocked)
        .chain(&waiting)
        .cloned()
        .collect();
    let summary: serde_json::Value = serde_json::from_slice(&read("summary.json")).unwrap();
    let py =
        |key: &str| -> BTreeSet<String> { serde_json::from_value(summary[key].clone()).unwrap() };
    println!("ready   ours {ready:?}\n        py   {:?}", py("ready_now"));
    println!(
        "blocked ours {blocked:?}\n        py   {:?}",
        py("ready_blocked")
    );
    println!("waiting ours {waiting:?}");
    for s in &v.shortfall {
        println!(
            "short {} {} ({} sets) {:?}",
            s.name,
            s.short,
            s.for_items.len(),
            s.farm
        );
    }
    println!("card {:?}", foundry::card(&v, NOW));
    // A resource with no drop list still says where it is: the catalog's "Location:" line.
    let cells = v
        .shortfall
        .iter()
        .find(|s| s.name == "Orokin Cell")
        .expect("Orokin Cell is short");
    assert_eq!(
        cells.farm.as_deref(),
        Some(format!("{}× Ceres, Saturn, and Deimos", cells.short).as_str())
    );

    assert_eq!(planned, py("ready"), "the same sets have every part held");
    assert!(ready.is_subset(&py("ready_now")), "{ready:?}");
    let garuda = v.ready.iter().find(|b| b.name == "Garuda").expect("Garuda");
    assert!(
        garuda.start.iter().any(|s| s.name == "Garuda Neuroptics"),
        "{:?}",
        garuda.start
    );
}

/// Stores a sync with a chosen account record in the planner file, the row F7's spine writes
/// after TennoScope's commit, so a test controls the account fields directly.
fn record(
    core: &mut AppCore,
    meta: &SnapshotMeta,
    inventory: &InventorySnapshot,
    account: &app_core::planner_state::AccountRecord,
) -> Result<app_core::planner_state::Recorded, app_core::planner_state::PlannerError> {
    core.planner_mut()
        .expect("planner file")
        .record_sync(&app_core::planner_state::SyncRecord {
            sync_id: app_core::planner_state::SyncId::fresh(),
            audit_rowid: None,
            meta,
            inventory,
            account,
        })
}
