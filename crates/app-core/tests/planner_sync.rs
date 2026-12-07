//! The decoded account reaches the planner's file field for field: zero stays zero, unknown stays
//! unknown and known-empty stays known-empty.

use std::collections::BTreeMap;

use app_core::account_record;
use local_store::{SnapshotInstant, SnapshotMeta};
use planner_state::{PlannerState, Recorded, SyncId, SyncRecord};
use warframe_domain::{
    AccountProgress, CatalogItem, Category, Currencies, InventoryEntry, InventorySnapshot, ItemId,
    NodeProgress, Riven,
};

const FRAME: &str = "/Lotus/Powersuits/Excalibur/Excalibur";

fn account() -> AccountProgress {
    AccountProgress {
        mastery_rank: Some(0),
        junctions: Some(vec![NodeProgress {
            tag: "EarthToMarsJunction".to_owned(),
            completes: 1,
            steel_path: Some(true),
        }]),
        nodes: Some(Vec::new()),
        affinity: Some(BTreeMap::from([(FRAME.to_owned(), 0)])),
        rivens: Some(vec![Riven {
            path: "/Lotus/Upgrades/Mods/Randomized/RawRifleRandomMod".to_owned(),
            compat: None,
            level: None,
            rerolls: None,
            buffs: vec![("WeaponCritChanceMod".to_owned(), -3)],
            curses: Vec::new(),
        }]),
        incarnon_installed: Some(BTreeMap::from([(FRAME.to_owned(), None)])),
        currencies: Currencies {
            endo: Some(0),
            ..Currencies::default()
        },
        ..AccountProgress::default()
    }
}

#[test]
fn the_account_is_stored_field_for_field() {
    let directory = tempfile::tempdir().unwrap();
    let mut planner = PlannerState::open(&planner_state::path_in(directory.path())).unwrap();
    let inventory = InventorySnapshot::coherent(vec![InventoryEntry::new(
        CatalogItem::new(ItemId::new(FRAME).unwrap(), FRAME, Category::Frame).unwrap(),
        1,
    )])
    .unwrap();
    let meta = SnapshotMeta::new(
        SnapshotInstant::parse_rfc_3339("2026-12-06T20:00:00Z").unwrap(),
        "build".into(),
        "warframe-memory".into(),
    )
    .unwrap();
    let recorded = planner
        .record_sync(&SyncRecord {
            sync_id: SyncId::fresh(),
            audit_rowid: Some(7),
            meta: &meta,
            inventory: &inventory,
            account: &account_record(&account()),
        })
        .unwrap();
    assert!(matches!(recorded, Recorded::Stored(_)));
    drop(planner);

    let sync = PlannerState::open(&planner_state::path_in(directory.path()))
        .unwrap()
        .latest_sync()
        .unwrap()
        .expect("a planner snapshot");
    let stored = sync.account;
    assert_eq!(sync.info.audit_rowid, Some(7));
    assert_eq!(stored.mastery_rank, Some(0));
    assert_eq!(stored.currencies.endo, Some(0));
    assert_eq!(stored.currencies.credits, None);
    assert_eq!(stored.syndicates, None);
    assert_eq!(stored.nodes, Some(Vec::new()));
    assert_eq!(stored.quests, None);
    assert_eq!(
        stored.affinity,
        Some(BTreeMap::from([(FRAME.to_owned(), 0)]))
    );
    assert_eq!(
        stored.incarnon_installed,
        Some(BTreeMap::from([(FRAME.to_owned(), None)]))
    );
    let junction = &stored.junctions.unwrap()[0];
    assert_eq!(
        (
            junction.tag.as_str(),
            junction.completes,
            junction.steel_path
        ),
        ("EarthToMarsJunction", 1, Some(true))
    );
    let riven = &stored.rivens.unwrap()[0];
    assert_eq!((riven.level, riven.rerolls), (None, None));
    assert_eq!(riven.buffs, vec![("WeaponCritChanceMod".to_owned(), -3)]);
}
