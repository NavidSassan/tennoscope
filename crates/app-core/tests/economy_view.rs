use std::collections::BTreeMap;
use std::sync::Arc;

use app_core::{AppCore, EconomyInputs};
use economy::{EconomyMode, MarketQuoteCache, OwnedRiven, Trade, TradeLine};
use local_store::SnapshotMeta;
use warframe_acquisition::{CatalogIndex, PriceTable};
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const STRING: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/PrimeBowString";
const GRIP: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/PrimeBowGrip";
const VEILED: &str = "/Lotus/Upgrades/Mods/Randomized/RawRifleRandomMod";

const CATALOG: &[u8] = br#"[
  {"uniqueName":"/Lotus/Weapons/Tenno/Bows/PrimeHuntingBow","name":"Paris Prime","type":"Bow","category":"Primary",
   "components":[
     {"uniqueName":"/Lotus/Types/Recipes/Weapons/WeaponParts/PrimeBowString","name":"String","tradable":true,"ducats":15,"primeSellingPrice":15},
     {"uniqueName":"/Lotus/Types/Recipes/Weapons/WeaponParts/PrimeBowGrip","name":"Grip","tradable":true,"ducats":45,"primeSellingPrice":45}]}
]"#;

/// A daily dump shaped like relics.run's: closed medians with their volume.
const DUMP: &[u8] = br#"{
  "Paris Prime String":[{"order_type":"closed","median":2,"volume":40}],
  "Paris Prime Grip":[{"order_type":"closed","median":3,"volume":12}],
  "Rifle Riven Mod (Veiled)":[{"order_type":"closed","median":55,"volume":9}]
}"#;

fn item(id: &str, name: &str, category: Category, quantity: u32) -> InventoryEntry {
    InventoryEntry::new(
        CatalogItem::new(ItemId::new(id).unwrap(), name, category).unwrap(),
        quantity,
    )
}

fn core() -> AppCore {
    let mut core = AppCore::in_memory().unwrap();
    core.apply_inventory_snapshot(
        InventorySnapshot::coherent(vec![
            item(STRING, "Paris Prime String", Category::PrimePart, 3),
            item(GRIP, "Paris Prime Grip", Category::PrimePart, 1),
            item(VEILED, "Rifle Riven Mod", Category::Mod, 1),
        ])
        .unwrap(),
        SnapshotMeta::fake("build").unwrap(),
    )
    .unwrap();
    let catalog = CatalogIndex::from_wfcd_json(CATALOG).unwrap();
    core.set_collection_ducats(Arc::new(catalog.ducat_table()));
    core.set_mastery_catalog(Arc::new(catalog));
    core.set_collection_prices(Arc::new(
        PriceTable::from_dump_json(DUMP, "2026-12-05").unwrap(),
    ));
    core
}

fn inputs<'a>(
    reserved: Option<&'a BTreeMap<String, u32>>,
    quotes: &'a MarketQuoteCache,
) -> EconomyInputs<'a> {
    EconomyInputs {
        reserved,
        mode: None,
        plat_per_run: None,
        stored_trades: None,
        session_trades: &[],
        rivens: None,
        quotes,
        now_unix: 1_796_600_000,
    }
}

/// Without F4's allocation, nothing can be called spare: the section waits rather than listing the
/// whole collection as sellable.
#[test]
fn the_sell_list_waits_for_the_completion_engine() {
    let quotes = MarketQuoteCache::default();
    let view = serde_json::to_value(core().economy_view(&inputs(None, &quotes)).unwrap()).unwrap();
    assert_eq!(view["sell"]["state"], "waiting_for_completion");
    assert!(view["sell"]["list"].is_null());
    // The planner file is not open either: the default mode is shown and marked unsaved.
    assert_eq!(view["mode"], "both");
    assert_eq!(view["settings_stored"], false);
}

#[test]
fn with_the_reserved_map_spare_parts_are_listed_with_price_ducats_and_volume() {
    let quotes = MarketQuoteCache::default();
    let reserved = BTreeMap::from([(STRING.to_owned(), 1), (GRIP.to_owned(), 1)]);
    let view = core()
        .economy_view(&inputs(Some(&reserved), &quotes))
        .unwrap();
    let json = serde_json::to_value(&view).unwrap();
    assert_eq!(json["sell"]["state"], "ready");
    let rows = json["sell"]["list"]["rows"].as_array().unwrap();
    // The grip's one copy is reserved; two strings are spare.
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["path"], STRING);
    assert_eq!(rows[0]["spare"], 2);
    assert_eq!(rows[0]["platinum"], 2);
    assert_eq!(rows[0]["ducats"], 15);
    assert_eq!(rows[0]["verdict"], "sell");
    let liquidity = &json["sell"]["liquidity"][STRING];
    assert_eq!(liquidity["monthly_trades"], 40 * 30);
    assert_eq!(json["freshness"]["prices_dump"], "2026-12-05");
}

#[test]
fn the_selected_mode_and_rate_come_from_the_planner_file() {
    let quotes = MarketQuoteCache::default();
    let reserved = BTreeMap::new();
    let mut inputs = inputs(Some(&reserved), &quotes);
    inputs.mode = Some(EconomyMode::Ducats);
    inputs.plat_per_run = Some(2.5);
    let json = serde_json::to_value(core().economy_view(&inputs).unwrap()).unwrap();
    assert_eq!(json["mode"], "ducats");
    assert_eq!(json["settings_stored"], true);
    assert_eq!(json["plat_per_run"], 2.5);
    // Ducats mode orders by ducats × spare. One grip (45) and three strings (3 × 15) tie at 45,
    // and a tie falls back to the name.
    let rows = json["sell"]["list"]["rows"].as_array().unwrap();
    let order: Vec<&str> = rows
        .iter()
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    assert_eq!(order, [GRIP, STRING]);
    assert!(rows.iter().all(|row| row["verdict"] == "ducats"));
    assert_eq!(json["sell"]["list"]["yield_ducats"], 90);
}

#[test]
fn ledger_lines_carry_catalog_names_and_session_trades_are_marked_unsaved() {
    let quotes = MarketQuoteCache::default();
    let trade = Trade {
        key: "1796582749:471288".to_owned(),
        observed_unix: 1_796_583_220,
        offered: vec![TradeLine {
            path: STRING.to_owned(),
            quantity: 2,
        }],
        received: vec![],
        platinum_delta: 6,
    };
    let session = [trade];
    let mut inputs = inputs(None, &quotes);
    inputs.session_trades = &session;
    let json = serde_json::to_value(core().economy_view(&inputs).unwrap()).unwrap();
    assert_eq!(json["ledger"]["stored"], false);
    let row = &json["ledger"]["trades"][0];
    assert_eq!(row["offered"][0]["name"], "Paris Prime String");
    assert_eq!(row["offered"][0]["quantity"], 2);
    assert_eq!(row["platinum_delta"], 6);
}

#[test]
fn rivens_are_unknown_until_the_account_says_and_a_veiled_one_keeps_the_daily_price() {
    let quotes = MarketQuoteCache::default();
    let json = serde_json::to_value(core().economy_view(&inputs(None, &quotes)).unwrap()).unwrap();
    assert_eq!(json["rivens"]["known"], false);

    let owned = [OwnedRiven {
        path: VEILED.to_owned(),
        ..OwnedRiven::default()
    }];
    let mut inputs = inputs(None, &quotes);
    inputs.rivens = Some(&owned);
    let json = serde_json::to_value(core().economy_view(&inputs).unwrap()).unwrap();
    assert_eq!(json["rivens"]["known"], true);
    let row = &json["rivens"]["rows"][0];
    assert_eq!(row["veiled"], true);
    assert_eq!(row["daily"], 55);
    assert!(row["weapon"].is_null());
}

#[test]
fn cached_quotes_report_their_age() {
    let mut quotes = MarketQuoteCache::default();
    quotes.insert_offers(STRING, vec![], 1_796_600_000 - 7_200);
    let json = serde_json::to_value(core().economy_view(&inputs(None, &quotes)).unwrap()).unwrap();
    assert_eq!(json["freshness"]["quotes"]["age_secs"], 7_200);
    assert_eq!(json["freshness"]["quotes"]["stale"], true);
}
