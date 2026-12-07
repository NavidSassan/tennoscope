use std::collections::BTreeMap;
use std::sync::Arc;

use app_core::{AppCore, EconomyInputs, PlanUnavailable, SellBasis};
use economy::{EconomyMode, MarketQuoteCache, OwnedRiven, Trade, TradeLine};
use local_store::SnapshotMeta;
use planner_state::{
    AccountRecord, Economy, Riven, SnapshotId, SnapshotInfo, SnapshotRow, SyncId, SyncView,
};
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

fn row(name: &str, category: Category, quantity: u32) -> SnapshotRow {
    SnapshotRow {
        name: name.to_owned(),
        category,
        quantity,
        mastered: false,
        rank: None,
        max_rank: None,
        equipped: None,
        pending: None,
    }
}

/// The stored sync F4 allocated over. It holds one string fewer than the collection on purpose:
/// spare is counted from this sync, not from whatever the collection says now.
fn sync() -> SyncView {
    SyncView {
        info: SnapshotInfo {
            id: SnapshotId::from_raw(1),
            sync_id: SyncId::new("test").unwrap(),
            audit_rowid: None,
            observed_at: 1_796_599_000,
            game_build: "build".to_owned(),
            source: "fake".to_owned(),
            item_count: 2,
        },
        account: AccountRecord::default(),
        rows: BTreeMap::from([
            (
                STRING.to_owned(),
                row("Paris Prime String", Category::PrimePart, 3),
            ),
            (
                GRIP.to_owned(),
                row("Paris Prime Grip", Category::PrimePart, 1),
            ),
        ]),
    }
}

fn inputs<'a>(
    sell: Result<SellBasis<'a>, PlanUnavailable>,
    quotes: &'a MarketQuoteCache,
) -> EconomyInputs<'a> {
    EconomyInputs {
        sell,
        mode: None,
        plat_per_run: None,
        stored_trades: None,
        session_trades: &[],
        rivens: None,
        quotes,
        now_unix: 1_796_600_000,
    }
}

/// Without F4's allocation, nothing can be called spare: the section says which input is missing
/// rather than listing the whole collection as sellable.
#[test]
fn the_sell_list_says_why_there_is_no_plan() {
    let quotes = MarketQuoteCache::default();
    for (why, state) in [
        (PlanUnavailable::NoPlannerFile, "no_planner_file"),
        (PlanUnavailable::NoSync, "no_sync"),
        (PlanUnavailable::NoGraph, "no_graph"),
    ] {
        let view =
            serde_json::to_value(core().economy_view(&inputs(Err(why), &quotes)).unwrap()).unwrap();
        assert_eq!(view["sell"]["state"], state);
        assert!(view["sell"]["list"].is_null());
    }
    let view = serde_json::to_value(
        core()
            .economy_view(&inputs(Err(PlanUnavailable::NoGraph), &quotes))
            .unwrap(),
    )
    .unwrap();
    assert!(view["sell"]["list"].is_null());
    // The planner file is not open either: the default mode is shown and marked unsaved.
    assert_eq!(view["mode"], "both");
    assert_eq!(view["settings_stored"], false);
}

#[test]
fn with_the_reserved_map_spare_parts_are_listed_with_price_ducats_and_volume() {
    let mut quotes = MarketQuoteCache::default();
    quotes.insert_order_book(
        STRING,
        economy::OrderBookDepth {
            buy_orders: 13,
            buy_ingame: 3,
            sell_orders: 28,
            sell_ingame: 9,
            sell_units: 42,
        },
        1_796_599_000,
    );
    let reserved = BTreeMap::from([(STRING.to_owned(), 1), (GRIP.to_owned(), 1)]);
    let sync = sync();
    let basis = SellBasis {
        reserved: &reserved,
        sync: &sync,
    };
    let view = core().economy_view(&inputs(Ok(basis), &quotes)).unwrap();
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
    assert_eq!(liquidity["book"]["buy_ingame"], 3);
    assert_eq!(liquidity["book"]["sell_orders"], 28);
    assert_eq!(json["freshness"]["prices_dump"], "2026-12-05");
}

#[test]
fn the_selected_mode_and_rate_come_from_the_planner_file() {
    let quotes = MarketQuoteCache::default();
    let reserved = BTreeMap::new();
    let sync = sync();
    let basis = SellBasis {
        reserved: &reserved,
        sync: &sync,
    };
    let mut inputs = inputs(Ok(basis), &quotes);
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
    let mut inputs = inputs(Err(PlanUnavailable::NoGraph), &quotes);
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
    let json = serde_json::to_value(
        core()
            .economy_view(&inputs(Err(PlanUnavailable::NoGraph), &quotes))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["rivens"]["known"], false);

    let owned = [OwnedRiven {
        path: VEILED.to_owned(),
        ..OwnedRiven::default()
    }];
    let mut inputs = inputs(Err(PlanUnavailable::NoGraph), &quotes);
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
    let json = serde_json::to_value(
        core()
            .economy_view(&inputs(Err(PlanUnavailable::NoGraph), &quotes))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["freshness"]["quotes"]["age_secs"], 7_200);
    assert_eq!(json["freshness"]["quotes"]["stale"], true);
}

// ---- the wiring: everything read from a real planner file -----------------------------------

fn sell_trade(key: &str) -> Trade {
    Trade {
        key: key.to_owned(),
        observed_unix: 1_796_583_220,
        offered: vec![TradeLine {
            path: STRING.to_owned(),
            quantity: 2,
        }],
        received: vec![],
        platinum_delta: 6,
    }
}

fn with_planner(dir: &std::path::Path) -> AppCore {
    let mut core = core();
    core.open_planner(dir).unwrap();
    core
}

#[test]
fn without_the_planner_file_the_defaults_are_unsaved_and_nothing_is_recorded() {
    let mut core = core();
    let quotes = MarketQuoteCache::default();
    assert!(!core.record_trade(&sell_trade("1:1")).unwrap());
    let json = serde_json::to_value(
        core.planner_economy_view(&[sell_trade("1:1")], &quotes, 1_796_600_000)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["sell"]["state"], "no_planner_file");
    assert_eq!(json["settings_stored"], false);
    assert_eq!(json["ledger"]["stored"], false);
    assert_eq!(json["ledger"]["trades"][0]["unsaved"], true);
    assert_eq!(json["rivens"]["known"], false);
}

#[test]
fn the_planner_file_supplies_mode_rate_ledger_and_rivens() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_planner(dir.path());
    core.set_planner_economy(Economy::Ducats).unwrap();
    core.set_buy_plat_per_run(Some(2.5)).unwrap();
    assert!(core.record_trade(&sell_trade("1:1")).unwrap());
    assert!(
        !core.record_trade(&sell_trade("1:1")).unwrap(),
        "stored once"
    );

    // A stored sync with one veiled riven; no item graph, so there is still no plan.
    let meta = SnapshotMeta::fake("build").unwrap();
    let inventory = InventorySnapshot::coherent(vec![item(
        STRING,
        "Paris Prime String",
        Category::PrimePart,
        3,
    )])
    .unwrap();
    let account = AccountRecord {
        rivens: Some(vec![Riven {
            path: VEILED.to_owned(),
            compat: None,
            level: None,
            rerolls: None,
            buffs: vec![],
            curses: vec![],
        }]),
        ..AccountRecord::default()
    };
    record(&mut core, &meta, &inventory, &account).unwrap();

    let quotes = MarketQuoteCache::default();
    let session = [sell_trade("1:1"), sell_trade("1:2")];
    let json = serde_json::to_value(
        core.planner_economy_view(&session, &quotes, 1_796_600_000)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["sell"]["state"], "no_graph");
    assert_eq!(json["mode"], "ducats");
    assert_eq!(json["settings_stored"], true);
    assert_eq!(json["plat_per_run"], 2.5);
    assert_eq!(json["ledger"]["stored"], true);
    let trades = json["ledger"]["trades"].as_array().unwrap();
    assert_eq!(trades.len(), 2, "the stored trade is not listed twice");
    let unsaved: Vec<(&str, bool)> = trades
        .iter()
        .map(|row| {
            (
                row["key"].as_str().unwrap(),
                row["unsaved"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(unsaved, [("1:2", true), ("1:1", false)]);
    assert_eq!(json["rivens"]["known"], true);
    assert_eq!(json["rivens"]["rows"][0]["daily"], 55);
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
