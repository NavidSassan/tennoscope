use app_core::mods_view;
use mods_planner::{ArcaneState, ModCatalog};
use planner_state::{
    AccountRecord, Currencies, SnapshotId, SnapshotInfo, SnapshotRow, SyncId, SyncView,
};
use serde_json::json;
use warframe_acquisition::PriceTable;
use warframe_domain::Category;

const SERRATION: &str = "/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod";
const STORMBRINGER: &str = "/Lotus/Upgrades/Mods/Rifle/WeaponElectricityDamageMod";
const MERCILESS: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/PrimaryDamageOnKill";

fn catalog() -> ModCatalog {
    let items = json!([
        {"uniqueName": SERRATION, "name": "Serration", "category": "Mods", "type": "Primary Mod",
         "rarity": "Uncommon", "fusionLimit": 10, "tradable": true},
        {"uniqueName": STORMBRINGER, "name": "Stormbringer", "category": "Mods",
         "type": "Primary Mod", "rarity": "Uncommon", "fusionLimit": 5, "tradable": true},
        {"uniqueName": MERCILESS, "name": "Primary Merciless", "category": "Arcanes",
         "type": "Primary Arcane", "rarity": "Rare", "tradable": true,
         "levelStats": [{}, {}, {}, {}, {}, {}]},
    ]);
    ModCatalog::from_wfcd_json(&serde_json::to_vec(&items).unwrap()).unwrap()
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

fn sync(rows: Vec<(&str, SnapshotRow)>, currencies: Currencies) -> SyncView {
    SyncView {
        info: SnapshotInfo {
            id: SnapshotId::from_raw(1),
            sync_id: SyncId::new("sync-1").unwrap(),
            audit_rowid: None,
            observed_at: 1_796_000_000,
            game_build: "test".to_owned(),
            source: "test".to_owned(),
            item_count: u32::try_from(rows.len()).unwrap(),
        },
        account: AccountRecord {
            currencies,
            ..AccountRecord::default()
        },
        rows: rows
            .into_iter()
            .map(|(id, row)| (id.to_owned(), row))
            .collect(),
    }
}

#[test]
fn without_a_catalog_or_a_stored_sync_nothing_is_computed() {
    let catalog = catalog();
    let stored = sync(Vec::new(), Currencies::default());
    assert!(!mods_view(None, Some(&stored), None).available);
    let view = mods_view(Some(&catalog), None, None);
    assert!(!view.available);
    assert!(
        view.missing.is_empty(),
        "not computed is not \"nothing missing\""
    );
}

#[test]
fn the_stored_sync_feeds_every_list_and_the_wallet() {
    let catalog = catalog();
    let stored = sync(
        vec![
            (
                &format!("{STORMBRINGER}#2"),
                SnapshotRow {
                    rank: Some(2),
                    max_rank: Some(5),
                    equipped: Some(1),
                    ..row("Stormbringer", Category::Mod, 1)
                },
            ),
            (MERCILESS, row("Primary Merciless", Category::Arcane, 11)),
        ],
        Currencies {
            endo: Some(12_000),
            credits: Some(3_500_000),
            ..Currencies::default()
        },
    );
    let dump = r#"{"Serration": [{"order_type":"sell","median":9.0,"volume":30}]}"#;
    let prices = PriceTable::from_dump_json(dump.as_bytes(), "2026-12-06").unwrap();

    let view = mods_view(Some(&catalog), Some(&stored), Some(&prices));
    assert!(view.available);
    // Missing cards are priced by the daily table, through the card's name.
    let missing: Vec<_> = view
        .missing
        .iter()
        .map(|card| (card.name.as_str(), card.platinum))
        .collect();
    assert_eq!(missing, [("Serration", Some(9))]);
    // 20 × (2⁵ − 2²) Endo.
    assert_eq!(view.upgrades.len(), 1);
    assert_eq!(view.upgrade_total.endo, 560);
    assert_eq!(view.arcanes[0].copies, 11);
    assert_eq!(view.arcanes[0].state, ArcaneState::Short);
    assert_eq!((view.endo, view.credits), (Some(12_000), Some(3_500_000)));
}

#[test]
fn an_unknown_wallet_stays_unknown() {
    let catalog = catalog();
    let stored = sync(Vec::new(), Currencies::default());
    let view = mods_view(Some(&catalog), Some(&stored), None);
    assert!(view.available);
    assert_eq!((view.endo, view.credits), (None, None));
    assert!(view.missing.iter().all(|card| card.platinum.is_none()));
}
