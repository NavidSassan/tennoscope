//! F12's section of the planner view, end to end: a sync recorded in the planner file and F1's
//! graph go through `plan_inputs()` into `PlannerView.mods`.

use std::path::Path;
use std::sync::Arc;

use app_core::AppCore;
use app_core::planner_state::{AccountRecord, Currencies};
use item_graph::{Exports, ItemGraph};
use local_store::SnapshotMeta;
use serde_json::{Value, json};
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const SERRATION: &str = "/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod";
const FLAWED_SERRATION: &str = "/Lotus/Upgrades/Mods/Rifle/Beginner/WeaponDamageAmountModBeginner";
const STORMBRINGER: &str = "/Lotus/Upgrades/Mods/Rifle/WeaponElectricityDamageMod";
const MERCILESS: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/PrimaryDamageOnKill";

/// WFCD's own spelling of three cards, Flawed Serration included, as F1 reads them.
fn graph() -> Arc<ItemGraph> {
    let catalog = json!([
        {"uniqueName": FLAWED_SERRATION, "name": "Serration", "category": "Mods",
         "type": "Primary Mod", "rarity": "Uncommon", "fusionLimit": 3, "tradable": true},
        {"uniqueName": SERRATION, "name": "Serration", "category": "Mods", "type": "Primary Mod",
         "rarity": "Uncommon", "fusionLimit": 10, "tradable": true},
        {"uniqueName": STORMBRINGER, "name": "Stormbringer", "category": "Mods",
         "type": "Primary Mod", "rarity": "Uncommon", "fusionLimit": 5, "tradable": true},
        {"uniqueName": MERCILESS, "name": "Primary Merciless", "category": "Arcanes",
         "type": "Primary Arcane", "rarity": "Rare", "tradable": true,
         "levelStats": [{}, {}, {}, {}, {}, {}]},
    ]);
    let relics = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../item-graph/tests/fixtures/fixture-relics.json"),
    )
    .expect("relics");
    Arc::new(
        ItemGraph::from_exports(Exports {
            catalog: &serde_json::to_vec(&catalog).expect("catalog"),
            relics: &relics,
            recipes: None,
            drop_tables: None,
        })
        .expect("graph"),
    )
}

fn entry(path: &str, name: &str, category: Category, quantity: u32) -> InventoryEntry {
    InventoryEntry::new(
        CatalogItem::new(ItemId::new(path).expect("id"), name, category).expect("item"),
        quantity,
    )
}

fn mods(core: &AppCore) -> Value {
    serde_json::to_value(core.planner_view().expect("planner view")).expect("serialises")["mods"]
        .clone()
}

#[test]
fn the_mods_section_plans_from_the_recorded_sync_and_the_graph() {
    let dir = tempfile::tempdir().expect("dir");
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    // Nothing recorded and no graph: not computed, which the tab shows as such.
    assert_eq!(mods(&core)["available"], false);

    let inventory = InventorySnapshot::coherent(vec![
        // Flawed Serration does not hold Serration.
        entry(FLAWED_SERRATION, "Serration", Category::Mod, 2),
        entry(
            &format!("{STORMBRINGER}#2"),
            "Stormbringer",
            Category::Mod,
            1,
        )
        .with_rank(2, Some(5))
        .with_equipped(Some(1)),
        entry(MERCILESS, "Primary Merciless", Category::Arcane, 11),
    ])
    .expect("coherent");
    let account = AccountRecord {
        currencies: Currencies {
            endo: Some(12_000),
            ..Currencies::default()
        },
        ..AccountRecord::default()
    };
    record(
        &mut core,
        &SnapshotMeta::fake("synced").expect("meta"),
        &inventory,
        &account,
    )
    .expect("recorded");
    assert_eq!(mods(&core)["available"], false, "no graph yet");

    core.set_item_graph(graph());
    let view = mods(&core);
    assert_eq!(view["available"], true);
    let missing: Vec<_> = view["missing"]
        .as_array()
        .expect("missing")
        .iter()
        .map(|card| card["path"].as_str().expect("path"))
        .collect();
    assert_eq!(missing, [SERRATION]);
    // 20 × (2⁵ − 2²) Endo for ranks 3 to 5 of an uncommon mod, against the Endo the sync read.
    assert_eq!(
        view["upgrade_total"],
        json!({ "endo": 560, "credits": 27_048 })
    );
    assert_eq!(view["endo"], 12_000);
    assert_eq!(view["credits"], Value::Null);
    assert_eq!(view["arcanes"][0]["copies"], 11);
    assert_eq!(view["arcanes"][0]["state"], "short");
    assert!(
        view["observed_at"].is_i64(),
        "every figure is dated to its sync"
    );

    // Companion and Overlay, and a downgrade from Full, read no inventory: the section still
    // plans from the stored sync, dated to it, and nothing reads the game to fill it.
    let observed = view["observed_at"].clone();
    core.set_reads_inventory(false);
    let saved = mods(&core);
    assert_eq!(saved["available"], true);
    assert_eq!(saved["observed_at"], observed);
    assert_eq!(saved["endo"], 12_000);
}

/// The tab's Where column is F6's one-line route. Nothing filled it, so every missing card
/// read "–" although the graph knew the syndicate that sells it.
#[test]
fn a_missing_card_says_where_to_get_it() {
    const ABATING_LINK: &str = "/Lotus/Powersuits/Trinity/LinkAugmentCard";
    let catalog = json!([
        {"uniqueName": ABATING_LINK, "name": "Abating Link", "category": "Mods",
         "type": "Warframe Mod", "rarity": "Rare", "fusionLimit": 3, "tradable": true,
         "drops": [{"location": "Steel Meridian, General", "chance": 100, "type": "Abating Link"}]},
        {"uniqueName": SERRATION, "name": "Serration", "category": "Mods", "type": "Primary Mod",
         "rarity": "Uncommon", "fusionLimit": 10, "tradable": true},
    ]);
    let graph = Arc::new(
        ItemGraph::from_exports(Exports {
            catalog: &serde_json::to_vec(&catalog).expect("catalog"),
            relics: b"[]",
            recipes: None,
            drop_tables: None,
        })
        .expect("graph"),
    );
    let dir = tempfile::tempdir().expect("dir");
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    let inventory = InventorySnapshot::coherent(vec![entry(
        MERCILESS,
        "Primary Merciless",
        Category::Arcane,
        1,
    )])
    .expect("coherent");
    record(
        &mut core,
        &SnapshotMeta::fake("synced").expect("meta"),
        &inventory,
        &AccountRecord::default(),
    )
    .expect("recorded");
    core.set_item_graph(graph);
    let view = mods(&core);
    let card = |path: &str| {
        view["missing"]
            .as_array()
            .expect("missing")
            .iter()
            .find(|card| card["path"] == path)
            .unwrap_or_else(|| panic!("{path} is missing"))
            .clone()
    };
    let summary = card(ABATING_LINK)["summary"].clone();
    assert!(
        summary
            .as_str()
            .is_some_and(|s| s.contains("Steel Meridian")),
        "{summary}"
    );
    // A card the graph has no source for stays unknown, not invented.
    assert_eq!(card(SERRATION)["summary"], Value::Null);
}

#[test]
fn without_a_stored_sync_the_section_is_not_computed_in_any_mode() {
    let dir = tempfile::tempdir().expect("dir");
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    core.set_item_graph(graph());
    core.set_reads_inventory(false);
    let view = mods(&core);
    assert_eq!(view["available"], false);
    assert_eq!(view["missing"], json!([]));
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
