//! The decoded account reaches the planner's file field for field: zero stays zero, unknown stays
//! unknown and known-empty stays known-empty. A sync commits TennoScope's own database first, then
//! writes one planner snapshot from the same decoded response; the planner never decides whether
//! the sync counts.

use std::collections::BTreeMap;

use app_core::{AppCore, account_record};
use local_store::{SnapshotInstant, SnapshotMeta};
use planner_state::{PlannerState, Recorded, SyncId, SyncRecord};
use warframe_acquisition::{AcquisitionHealth, AcquisitionResult};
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
        weekly: warframe_domain::WeeklyProgress {
            last_sortie: Some("aaaaaaaaaaaaaaaaaaaa0001".to_owned()),
            netracells: Some(warframe_domain::NetracellProgress {
                used: 3,
                resets_at_ms: 1_797_206_400_000,
                deep_archimedea_unlocked: Some(true),
                temporal_archimedea_unlocked: None,
            }),
            circuit: Some(Vec::new()),
            ..warframe_domain::WeeklyProgress::default()
        },
        ..AccountProgress::default()
    }
}

#[test]
fn the_account_is_stored_field_for_field() {
    let directory = tempfile::tempdir().unwrap();
    let mut planner = PlannerState::open(&planner_state::path_in(directory.path())).unwrap();
    let inventory = snapshot(FRAME);
    let meta = meta();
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
    // The reset checklist's week, unknown parts and the known-empty Circuit included.
    assert_eq!(stored.weekly, account().weekly);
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

fn snapshot(id: &str) -> InventorySnapshot {
    InventorySnapshot::coherent(vec![InventoryEntry::new(
        CatalogItem::new(ItemId::new(id).unwrap(), id, Category::Frame).unwrap(),
        1,
    )])
    .unwrap()
}

fn meta() -> SnapshotMeta {
    SnapshotMeta::new(
        SnapshotInstant::parse_rfc_3339("2026-12-06T20:00:00Z").unwrap(),
        "build".into(),
        "warframe-memory".into(),
    )
    .unwrap()
}

fn result(id: &str) -> AcquisitionResult {
    AcquisitionResult::new(snapshot(id), AcquisitionHealth::successful())
        .unwrap()
        .with_account(account())
}

fn open(directory: &std::path::Path) -> AppCore {
    let mut core = AppCore::open(&directory.join("tennoscope.sqlite3")).unwrap();
    core.open_planner(directory)
        .expect("the planner file opens");
    core
}

fn latest(directory: &std::path::Path) -> planner_state::SyncView {
    PlannerState::open(&planner_state::path_in(directory))
        .unwrap()
        .latest_sync()
        .unwrap()
        .expect("a planner snapshot")
}

#[test]
fn a_sync_writes_one_planner_snapshot_from_the_same_response() {
    let directory = tempfile::tempdir().unwrap();
    let mut core = open(directory.path());
    // A fake session is not a sync: it writes TennoScope's audit row and nothing to the planner.
    core.apply_inventory_snapshot(snapshot("prior"), SnapshotMeta::fake("old").unwrap())
        .unwrap();
    core.finish_inventory_refresh(Ok((result(FRAME), meta())), None)
        .unwrap();
    drop(core);

    let sync = latest(directory.path());
    // The audit row this sync committed, after the fake session's first one.
    assert_eq!(sync.info.audit_rowid, Some(2));
    assert_eq!(sync.info.game_build, "build");
    assert_eq!(sync.rows.keys().collect::<Vec<_>>(), vec![FRAME]);
    // Zero stays zero and unknown stays unknown.
    assert_eq!(sync.account.mastery_rank, Some(0));
    assert_eq!(sync.account.currencies.endo, Some(0));
    assert_eq!(sync.account.currencies.credits, None);
    assert_eq!(sync.account.syndicates, None);
    assert_eq!(
        sync.account.affinity,
        Some(BTreeMap::from([(FRAME.to_owned(), 0)]))
    );
    assert_eq!(sync.account.junctions.unwrap()[0].steel_path, Some(true));
    let riven = &sync.account.rivens.unwrap()[0];
    assert_eq!((riven.level, riven.rerolls), (None, None));
}

/// Gear XP lives in the planner file only; TennoScope's rows for gear keep no rank.
#[test]
fn affinity_never_reaches_tennoscopes_database() {
    let directory = tempfile::tempdir().unwrap();
    let mut core = open(directory.path());
    core.finish_inventory_refresh(Ok((result(FRAME), meta())), None)
        .unwrap();
    drop(core);
    let main = rusqlite::Connection::open(directory.path().join("tennoscope.sqlite3")).unwrap();
    let tables: Vec<String> = main
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        tables,
        vec![
            "inventory",
            "market_credential",
            "snapshot_audit",
            "sqlite_sequence"
        ]
    );
    let rank: Option<i64> = main
        .query_row(
            "SELECT rank FROM inventory WHERE item_id = ?1",
            [FRAME],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rank, None);
}

/// When TennoScope's commit fails, the planner gets nothing.
#[test]
fn a_failed_main_commit_writes_nothing_to_the_planner() {
    let directory = tempfile::tempdir().unwrap();
    let mut core = open(directory.path());
    let main = rusqlite::Connection::open(directory.path().join("tennoscope.sqlite3")).unwrap();
    main.execute_batch(
        "CREATE TRIGGER reject BEFORE INSERT ON inventory BEGIN SELECT RAISE(ABORT, 'no'); END;",
    )
    .unwrap();

    assert!(
        core.finish_inventory_refresh(Ok((result(FRAME), meta())), None)
            .is_err()
    );
    assert!(!core.planner_sync_pending());
    drop(core);
    let planner = PlannerState::open(&planner_state::path_in(directory.path())).unwrap();
    assert_eq!(planner.latest_sync().unwrap(), None);
}

/// When the planner write fails, the sync stands; a retry stores it once under the same id.
#[test]
fn a_failed_planner_write_keeps_the_sync_and_retries_once() {
    let directory = tempfile::tempdir().unwrap();
    let mut core = open(directory.path());
    let planner_file =
        rusqlite::Connection::open(planner_state::path_in(directory.path())).unwrap();
    planner_file
        .execute_batch(
            "CREATE TRIGGER reject BEFORE INSERT ON snapshot BEGIN SELECT RAISE(ABORT, 'no'); END;",
        )
        .unwrap();

    let view = core
        .finish_inventory_refresh(Ok((result(FRAME), meta())), None)
        .expect("the main sync stands");
    assert_eq!(view.collection().items()[0].id(), FRAME);
    assert!(core.planner_sync_pending());
    assert!(core.retry_planner_sync().is_err());
    assert!(core.planner_sync_pending());

    planner_file.execute_batch("DROP TRIGGER reject;").unwrap();
    assert!(matches!(
        core.retry_planner_sync(),
        Ok(Some(Recorded::Stored(_)))
    ));
    assert!(!core.planner_sync_pending());
    assert!(matches!(core.retry_planner_sync(), Ok(None)));
    drop(core);

    let planner = PlannerState::open(&planner_state::path_in(directory.path())).unwrap();
    let snapshots = planner.snapshots().unwrap();
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].audit_rowid, Some(1));
}

/// A planner file that cannot be opened turns the planner off; TennoScope runs as usual.
#[test]
fn an_unusable_planner_file_turns_the_planner_off() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(planner_state::path_in(directory.path()), b"not a database").unwrap();
    let mut core = AppCore::open(&directory.path().join("tennoscope.sqlite3")).unwrap();
    assert!(core.open_planner(directory.path()).is_err());
    assert!(core.planner().is_none());
    core.finish_inventory_refresh(Ok((result(FRAME), meta())), None)
        .expect("the sync works without a planner");
    assert!(!core.planner_sync_pending());
}
