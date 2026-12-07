//! The planner's own file, driven through its public API. TennoScope's side is upstream's real
//! `SqliteStore` (schema v6), committing first as app-core does, never a hand-written imitation.

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::time::Instant;

use local_store::{SnapshotInstant, SnapshotMeta, SqliteStore};
use planner_state::{
    AccountRecord, CorrectionValue, Currencies, Economy, FoundryBuild, GearType, Goal, GoalEntry,
    Helminth, InstalledShard, ItemPath, NemesisWeapon, NodeProgress, PartnerNeeds, PlannerError,
    PlannerState, Recorded, Riven, Scoring, Settings, SnapshotId, SnapshotInfo, Sources, Standing,
    SyncId, SyncRecord, path_in, session_baseline,
};
use rusqlite::Connection;
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const LOGIN: i64 = 1_796_582_749; // 2026-12-06 18:45:49 UTC, the Python fixture's login
const VOIDRIG: &str = "/Lotus/Powersuits/EntratiMech/NechroTech";
const SYDON: &str = "/Lotus/Weapons/Grineer/Melee/GrnTrident/GrnTridentWeapon";
const SERRATION: &str = "/Lotus/Upgrades/Mods/Rifle/Serration";
const GAUSS_BP: &str = "/Lotus/Types/Recipes/WarframeRecipes/GaussPrimeBlueprint";
const KUVA: &str = "/Lotus/Types/Items/MiscItems/Kuva";

fn entry(id: &str, name: &str, category: Category, quantity: u32) -> InventoryEntry {
    InventoryEntry::new(
        CatalogItem::new(ItemId::new(id).unwrap(), name, category).unwrap(),
        quantity,
    )
}

/// A small account: gear, a mod held unranked and at rank 5, a blueprint with a copy building.
fn base_entries() -> Vec<InventoryEntry> {
    vec![
        entry(VOIDRIG, "Voidrig", Category::Frame, 1),
        entry(SYDON, "Sydon", Category::Weapon, 1),
        entry(SERRATION, "Serration", Category::Mod, 2),
        entry(&format!("{SERRATION}#5"), "Serration", Category::Mod, 1).with_rank(5, Some(10)),
        entry(GAUSS_BP, "Gauss Prime Blueprint", Category::Blueprint, 1).with_pending(Some(1)),
        entry(KUVA, "Kuva", Category::Resource, 1000),
    ]
}

fn with_kuva(kuva: u32) -> Vec<InventoryEntry> {
    let mut entries = base_entries();
    replace(&mut entries, entry(KUVA, "Kuva", Category::Resource, kuva));
    entries
}

fn replace(entries: &mut Vec<InventoryEntry>, replacement: InventoryEntry) {
    let id = replacement.item.id.as_str().to_owned();
    entries.retain(|entry| entry.item.id.as_str() != id);
    entries.push(replacement);
}

fn account(mastery_rank: u32) -> AccountRecord {
    AccountRecord {
        mastery_rank: Some(mastery_rank),
        ..AccountRecord::default()
    }
}

/// What app-core holds after TennoScope's commit: the decoded response and a fresh sync id.
struct Sync {
    sync_id: SyncId,
    audit_rowid: i64,
    meta: SnapshotMeta,
    inventory: InventorySnapshot,
    account: AccountRecord,
}

impl Sync {
    fn record(&self) -> SyncRecord<'_> {
        SyncRecord {
            sync_id: self.sync_id.clone(),
            audit_rowid: Some(self.audit_rowid),
            meta: &self.meta,
            inventory: &self.inventory,
            account: &self.account,
        }
    }
}

/// TennoScope's own sync, committed first. The F3 write is a separate step the caller takes or,
/// to model a failure or an upstream-only sync, does not take.
fn upstream_sync(
    store: &mut SqliteStore,
    entries: Vec<InventoryEntry>,
    account: AccountRecord,
    observed_at: i64,
) -> Sync {
    let meta = SnapshotMeta::new(
        SnapshotInstant::from_unix_seconds(observed_at).unwrap(),
        "unknown".to_owned(),
        "warframe-memory".to_owned(),
    )
    .unwrap();
    let inventory = InventorySnapshot::coherent(entries).unwrap();
    store.replace_collection(&inventory, &meta).unwrap();
    Sync {
        sync_id: SyncId::fresh(),
        // Audit ids count up from 1 and are never deleted, so the count is the new row's id.
        audit_rowid: store.audit_count().unwrap() as i64,
        meta,
        inventory,
        account,
    }
}

fn stored(outcome: Recorded) -> SnapshotId {
    match outcome {
        Recorded::Stored(id) => id,
        other => panic!("expected a new snapshot, got {other:?}"),
    }
}

struct Dirs {
    _temp: tempfile::TempDir,
    app_data: PathBuf,
}

impl Dirs {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app_data = temp.path().join("io.github.deftera186.tennoscope");
        fs::create_dir_all(&app_data).unwrap();
        Self {
            _temp: temp,
            app_data,
        }
    }

    fn tennoscope(&self) -> PathBuf {
        self.app_data.join("tennoscope.sqlite3")
    }

    fn planner(&self) -> PathBuf {
        path_in(&self.app_data)
    }

    fn store(&self) -> SqliteStore {
        SqliteStore::open(&self.tennoscope()).unwrap()
    }
}

fn path(value: &str) -> ItemPath {
    ItemPath::new(value).unwrap()
}

fn goals(state: &PlannerState) -> Vec<Goal> {
    state
        .goals()
        .unwrap()
        .into_iter()
        .map(|entry| entry.goal)
        .collect()
}

#[test]
fn the_file_sits_next_to_tennoscopes_database_under_its_own_name() {
    let dirs = Dirs::new();
    assert_eq!(
        dirs.planner(),
        dirs.app_data.join("tennoscope-planner.sqlite3")
    );
    assert_ne!(dirs.planner(), dirs.tennoscope());
    PlannerState::open(&dirs.planner()).unwrap();
    assert!(dirs.planner().is_file());
    assert!(
        !dirs.tennoscope().exists(),
        "opening the planner never creates TennoScope's file"
    );
}

#[test]
fn a_fresh_file_holds_one_completion_goal_and_default_settings() {
    let dirs = Dirs::new();
    let state = PlannerState::open(&dirs.planner()).unwrap();
    assert_eq!(goals(&state), vec![Goal::Completion]);
    assert_eq!(
        state.settings().unwrap(),
        Settings {
            sources: Sources::Everything,
            scoring: Scoring::Chance,
            economy: Economy::Both,
            hidden: Default::default(),
        }
    );
    assert!(state.corrections().unwrap().is_empty());
    assert!(state.snapshots().unwrap().is_empty());
}

#[test]
fn goals_are_a_prioritised_list_that_survives_reopening() {
    let dirs = Dirs::new();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let target = Goal::Target {
        item: path(VOIDRIG),
    };
    let next = Goal::NextOfType {
        gear: GearType::Primary,
    };
    state.add_goal(target.clone()).unwrap();
    let next_id = state.add_goal(next.clone()).unwrap();
    assert_eq!(
        goals(&state),
        vec![Goal::Completion, target.clone(), next.clone()]
    );

    state.move_goal(next_id, 0).unwrap();
    assert_eq!(
        goals(&state),
        vec![next.clone(), Goal::Completion, target.clone()]
    );
    // Past the end means last, so a caller dragging to the bottom need not know the length.
    state.move_goal(next_id, 99).unwrap();
    assert_eq!(
        goals(&state),
        vec![Goal::Completion, target.clone(), next.clone()]
    );

    let completion = state.goals().unwrap()[0].id;
    assert!(state.remove_goal(completion).unwrap());
    assert!(!state.remove_goal(completion).unwrap());
    drop(state);

    let state = PlannerState::open(&dirs.planner()).unwrap();
    assert_eq!(goals(&state), vec![target, next]);
}

#[test]
fn a_goal_already_on_the_list_is_refused() {
    let dirs = Dirs::new();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let target = Goal::Target {
        item: path(VOIDRIG),
    };
    state.add_goal(target.clone()).unwrap();
    assert!(matches!(
        state.add_goal(target),
        Err(PlannerError::DuplicateGoal)
    ));
    assert!(matches!(
        state.add_goal(Goal::Completion),
        Err(PlannerError::DuplicateGoal)
    ));
    assert_eq!(state.goals().unwrap().len(), 2);
}

#[test]
fn items_are_named_by_internal_path_only() {
    assert!(ItemPath::new(VOIDRIG).is_ok());
    for bad in [
        "Voidrig",
        "",
        "  /Lotus/X",
        "/Lotus/Upgrades/Mods/Rifle/Serration#5",
    ] {
        assert!(
            matches!(ItemPath::new(bad), Err(PlannerError::InvalidItemPath(_))),
            "{bad:?} must be refused"
        );
    }
}

#[test]
fn settings_and_hidden_items_survive_reopening() {
    let dirs = Dirs::new();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    state.set_sources(Sources::RelicsOnly).unwrap();
    state.set_scoring(Scoring::Weighted).unwrap();
    state.set_economy(Economy::Ducats).unwrap();
    state.hide_item(&path(SYDON)).unwrap();
    state.hide_item(&path(VOIDRIG)).unwrap();
    state.hide_item(&path(VOIDRIG)).unwrap();
    assert!(state.unhide_item(&path(SYDON)).unwrap());
    assert!(!state.unhide_item(&path(SYDON)).unwrap());
    drop(state);

    let state = PlannerState::open(&dirs.planner()).unwrap();
    assert_eq!(
        state.settings().unwrap(),
        Settings {
            sources: Sources::RelicsOnly,
            scoring: Scoring::Weighted,
            economy: Economy::Ducats,
            hidden: [path(VOIDRIG)].into_iter().collect(),
        }
    );
}

#[test]
fn a_correction_replaces_the_previous_one_for_the_same_item_and_field() {
    let dirs = Dirs::new();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    // building.txt's "2x Gauss Prime Blueprint", then one of the two builds is claimed.
    state
        .set_correction(&path(GAUSS_BP), CorrectionValue::Building(2), None, LOGIN)
        .unwrap();
    state
        .set_correction(
            &path(GAUSS_BP),
            CorrectionValue::Building(1),
            Some("one claimed"),
            LOGIN + 60,
        )
        .unwrap();
    state
        .set_correction(&path(SYDON), CorrectionValue::Mastered(true), None, LOGIN)
        .unwrap();
    state
        .set_correction(&path(SYDON), CorrectionValue::Owned(0), None, LOGIN)
        .unwrap();
    assert!(
        state
            .clear_correction(&path(SYDON), CorrectionValue::Owned(0).field())
            .unwrap()
    );
    drop(state);

    let state = PlannerState::open(&dirs.planner()).unwrap();
    let corrections = state.corrections().unwrap();
    let summary: Vec<_> = corrections
        .iter()
        .map(|c| (c.item.as_str(), c.value, c.note.as_deref(), c.set_at))
        .collect();
    // Ordered by path, then field.
    assert_eq!(
        summary,
        vec![
            (
                GAUSS_BP,
                CorrectionValue::Building(1),
                Some("one claimed"),
                LOGIN + 60
            ),
            (SYDON, CorrectionValue::Mastered(true), None, LOGIN),
        ]
    );
}

#[test]
fn the_last_goal_cannot_be_removed() {
    let dirs = Dirs::new();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let only = state.goals().unwrap()[0].id;
    assert!(matches!(
        state.remove_goal(only),
        Err(PlannerError::LastGoal)
    ));
    assert_eq!(goals(&state), vec![Goal::Completion]);
}

#[test]
fn goals_and_settings_cross_the_ipc_boundary_in_the_tabs_wire_shape() {
    let dirs = Dirs::new();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let wire: Vec<Goal> = serde_json::from_str(
        r#"[{"kind":"target","item":"/Lotus/Powersuits/EntratiMech/NechroTech","name":"Voidrig"},
            {"kind":"next_of_type","gear":"archmelee"},
            {"kind":"max_value"}]"#,
    )
    .unwrap();
    for goal in wire {
        state.add_goal(goal).unwrap();
    }
    let entries: Vec<GoalEntry> = state.goals().unwrap();
    assert_eq!(
        serde_json::to_value(&entries).unwrap(),
        serde_json::json!([
            {"id": entries[0].id, "goal": {"kind": "completion"}},
            {"id": entries[1].id, "goal": {"kind": "target", "item": VOIDRIG}},
            {"id": entries[2].id, "goal": {"kind": "next_of_type", "gear": "archmelee"}},
            {"id": entries[3].id, "goal": {"kind": "max_value"}},
        ])
    );
    assert_eq!(
        serde_json::to_value(state.settings().unwrap()).unwrap(),
        serde_json::json!({
            "sources": "everything",
            "scoring": "chance",
            "economy": "both",
            "hidden": []
        })
    );
    // A display name where a path belongs is refused at the boundary, not stored.
    assert!(serde_json::from_str::<Goal>(r#"{"kind":"target","item":"Voidrig"}"#).is_err());
    assert_eq!(
        serde_json::from_str::<Sources>(r#""relics_only""#).unwrap(),
        Sources::RelicsOnly
    );
}

#[test]
fn a_sync_is_stored_whole_with_its_own_observation_time() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let sync = upstream_sync(&mut store, base_entries(), account(27), LOGIN + 20);
    let tennoscope_before = fs::read(dirs.tennoscope()).unwrap();

    let id = stored(state.record_sync(&sync.record()).unwrap());
    let view = state.latest_sync().unwrap().unwrap();
    assert_eq!(
        view.info,
        SnapshotInfo {
            id,
            sync_id: sync.sync_id.clone(),
            audit_rowid: Some(1),
            observed_at: LOGIN + 20,
            game_build: "unknown".to_owned(),
            source: "warframe-memory".to_owned(),
            item_count: 6,
        }
    );
    assert_eq!(view.account, account(27));
    assert_eq!(view.rows.len(), 6);
    let ranked = &view.rows[&format!("{SERRATION}#5")];
    assert_eq!((ranked.quantity, ranked.rank), (1, Some(5)));
    let blueprint = &view.rows[GAUSS_BP];
    assert_eq!(
        (blueprint.category, blueprint.quantity, blueprint.pending),
        (Category::Blueprint, 1, Some(1))
    );
    assert_eq!(
        view.rows[KUVA].pending, None,
        "unknown stays apart from zero"
    );
    assert_eq!(state.load_sync(id).unwrap(), view);
    assert_eq!(
        fs::read(dirs.tennoscope()).unwrap(),
        tennoscope_before,
        "the planner never touches TennoScope's file"
    );
}

#[test]
fn unknown_known_empty_and_zero_account_fields_stay_apart() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let full = AccountRecord {
        mastery_rank: Some(0),
        syndicates: Some(vec![
            Standing {
                tag: "CephalonSudaSyndicate".to_owned(),
                standing: 0,
                title: Some(0),
            },
            Standing {
                tag: "RedVeilSyndicate".to_owned(),
                standing: -5_000,
                title: Some(-1),
            },
        ]),
        daily_standing_left: Some(BTreeMap::from([("DailyAffiliationSolaris".to_owned(), 0)])),
        nodes: Some(vec![
            NodeProgress {
                tag: "SolNode1".to_owned(),
                completes: 3,
                steel_path: Some(false),
            },
            NodeProgress {
                tag: "SolNode2".to_owned(),
                completes: 1,
                steel_path: None,
            },
        ]),
        intrinsics: Some(BTreeMap::new()),
        helminth: Some(Helminth {
            subsumed: Some(vec!["/Lotus/Powersuits/Excalibur/Excalibur".to_owned()]),
            resources: Some(BTreeMap::from([(
                "/Lotus/Types/Items/MiscItems/Bile".to_owned(),
                0,
            )])),
            xp: Some(3),
        }),
        // Two copies of one recipe building at once, one without a known finish time.
        foundry_builds: Some(vec![
            FoundryBuild {
                recipe: GAUSS_BP.to_owned(),
                completes_at_ms: Some(1_796_600_000_000),
            },
            FoundryBuild {
                recipe: GAUSS_BP.to_owned(),
                completes_at_ms: None,
            },
        ]),
        currencies: Currencies {
            credits: Some(0),
            platinum: Some(u64::try_from(i64::MAX).unwrap()),
            platinum_free: None,
            endo: Some(12_345),
            regal_aya: None,
        },
        // Junctions and nodes are separate lists even when a tag appears in both.
        junctions: Some(vec![NodeProgress {
            tag: "SolNode1".to_owned(),
            completes: 1,
            steel_path: Some(true),
        }]),
        affinity: Some(BTreeMap::from([
            (SYDON.to_owned(), 450_000),
            (VOIDRIG.to_owned(), 0),
        ])),
        // Order and duplicate stat tags are kept as the game lists them.
        rivens: Some(vec![
            Riven {
                path: "/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare".to_owned(),
                compat: Some("/Lotus/Weapons/Tenno/LongGuns/TnQuadSniper".to_owned()),
                level: Some(8),
                rerolls: Some(12),
                buffs: vec![
                    ("WeaponCritChanceMod".to_owned(), 101_234),
                    ("WeaponDamageAmountMod".to_owned(), 99_000),
                ],
                curses: vec![("WeaponZoomFovMod".to_owned(), -3)],
            },
            Riven {
                path: "/Lotus/Upgrades/Mods/Randomized/LotusPistolRandomModRare".to_owned(),
                compat: None,
                level: None,
                rerolls: None,
                buffs: vec![],
                curses: vec![],
            },
        ]),
        quests: Some(BTreeMap::from([
            ("/Lotus/Types/Keys/VorsPrizeQuestKeyChain".to_owned(), Some(true)),
            ("/Lotus/Types/Keys/NewWarQuest/NewWarQuestKeyChain".to_owned(), Some(false)),
            ("/Lotus/Types/Keys/ArchwingQuest/ArchwingQuestKeyChain".to_owned(), None),
        ])),
        // Two copies of one path, one with an unreadable fingerprint.
        nemesis_weapons: Some(vec![
            NemesisWeapon {
                path: "/Lotus/Weapons/Grineer/KuvaLich/LongGuns/Karak/KuvaKarak".to_owned(),
                element: Some("InnateHeatDamage".to_owned()),
                value: Some(60),
            },
            NemesisWeapon {
                path: "/Lotus/Weapons/Grineer/KuvaLich/LongGuns/Karak/KuvaKarak".to_owned(),
                element: None,
                value: None,
            },
        ]),
        incarnon_evolution: Some(BTreeMap::from([
            ("/Lotus/Weapons/Tenno/Pistol/LatoPrime".to_owned(), Some(0)),
            ("/Lotus/Weapons/Tenno/Pistol/BoltoPrime".to_owned(), None),
        ])),
        incarnon_installed: Some(BTreeMap::from([
            ("/Lotus/Weapons/Tenno/Pistol/LatoPrime".to_owned(), Some(true)),
            ("/Lotus/Weapons/Tenno/Pistol/BoltoPrime".to_owned(), Some(false)),
            ("/Lotus/Weapons/Tenno/Melee/Skana".to_owned(), None),
        ])),
        installed_shards: Some(vec![
            InstalledShard {
                suit: VOIDRIG.to_owned(),
                color: Some("ACC_RED".to_owned()),
                upgrade: Some("/Lotus/Upgrades/Invigorations/ArchonCrystalUpgrades/ArchonCrystalUpgradeWarframeStrength".to_owned()),
            },
            InstalledShard {
                suit: VOIDRIG.to_owned(),
                color: None,
                upgrade: None,
            },
        ]),
        // A week with every part read; `known_empty` below has a Circuit with no tier picked.
        weekly: warframe_domain::WeeklyProgress {
            last_sortie: Some("aaaaaaaaaaaaaaaaaaaa0001".to_owned()),
            last_archon_hunt: Some("aaaaaaaaaaaaaaaaaaaa0009".to_owned()),
            netracells: Some(warframe_domain::NetracellProgress {
                used: 3,
                resets_at_ms: 1_797_206_400_000,
                deep_archimedea_unlocked: Some(false),
                temporal_archimedea_unlocked: None,
            }),
            circuit: Some(vec![warframe_domain::CircuitProgress {
                tier: warframe_domain::Tier::SteelPath,
                earned: 3_000,
                claimed: 1_200,
                top_xp: None,
                expires_at_ms: Some(1_797_206_400_000),
            }]),
            descendia: Some(vec![warframe_domain::DescendiaProgress {
                tier: warframe_domain::Tier::Normal,
                floor_claimed: 12,
                top_floor: Some(21),
                expires_at_ms: 1_797_206_400_000,
            }]),
        },
    };
    let known_empty = AccountRecord {
        syndicates: Some(vec![]),
        nodes: Some(vec![]),
        foundry_builds: Some(vec![]),
        helminth: Some(Helminth {
            subsumed: Some(vec![]),
            resources: Some(BTreeMap::new()),
            xp: Some(0),
        }),
        junctions: Some(vec![]),
        affinity: Some(BTreeMap::new()),
        rivens: Some(vec![]),
        quests: Some(BTreeMap::new()),
        nemesis_weapons: Some(vec![]),
        incarnon_evolution: Some(BTreeMap::new()),
        incarnon_installed: Some(BTreeMap::new()),
        installed_shards: Some(vec![]),
        weekly: warframe_domain::WeeklyProgress {
            circuit: Some(vec![]),
            ..warframe_domain::WeeklyProgress::default()
        },
        ..AccountRecord::default()
    };
    // {XP: 3} alone: the Helminth is known, what it subsumed and holds is not.
    let xp_only = AccountRecord {
        helminth: Some(Helminth {
            subsumed: None,
            resources: None,
            xp: Some(3),
        }),
        ..AccountRecord::default()
    };
    for (index, account) in [full, known_empty, xp_only, AccountRecord::default()]
        .into_iter()
        .enumerate()
    {
        let sync = upstream_sync(&mut store, base_entries(), account, LOGIN + index as i64);
        let id = stored(state.record_sync(&sync.record()).unwrap());
        assert_eq!(state.load_sync(id).unwrap().account, sync.account);
    }
}

#[test]
fn a_retry_with_the_same_sync_id_changes_nothing() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let sync = upstream_sync(&mut store, base_entries(), account(27), LOGIN + 20);
    let id = stored(state.record_sync(&sync.record()).unwrap());
    assert_eq!(
        state.record_sync(&sync.record()).unwrap(),
        Recorded::AlreadyStored(id)
    );
    // The id decides, not the content: a retry never rewrites a stored snapshot.
    let other = account(28);
    let mut retry = sync.record();
    retry.account = &other;
    assert_eq!(
        state.record_sync(&retry).unwrap(),
        Recorded::AlreadyStored(id)
    );
    assert_eq!(state.snapshots().unwrap().len(), 1);
    assert_eq!(state.load_sync(id).unwrap().account, account(27));
}

#[test]
fn an_f3_failure_after_tennoscopes_commit_keeps_the_last_complete_snapshot_until_the_retry() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let first = upstream_sync(&mut store, with_kuva(1000), account(26), LOGIN + 20);
    stored(state.record_sync(&first.record()).unwrap());

    // TennoScope commits the second sync; the planner file is held by another writer, so the F3
    // write after it fails.
    let second = upstream_sync(&mut store, with_kuva(1300), account(27), LOGIN + 600);
    let blocker = Connection::open(dirs.planner()).unwrap();
    blocker.execute_batch("BEGIN EXCLUSIVE;").unwrap();
    assert!(state.record_sync(&second.record()).is_err());
    blocker.execute_batch("ROLLBACK;").unwrap();

    // The main sync stands; the planner still shows the whole first sync, with its own time.
    assert_eq!(
        store
            .load_collection()
            .unwrap()
            .quantity(&ItemId::new(KUVA).unwrap()),
        1300
    );
    let shown = state.latest_sync().unwrap().unwrap();
    assert_eq!(shown.info.sync_id, first.sync_id);
    assert_eq!(shown.info.observed_at, LOGIN + 20);
    assert_eq!(shown.rows[KUVA].quantity, 1000);
    assert_eq!(shown.account, account(26));
    assert_eq!(state.snapshots().unwrap().len(), 1);

    stored(state.record_sync(&second.record()).unwrap());
    let shown = state.latest_sync().unwrap().unwrap();
    assert_eq!(
        (
            shown.info.observed_at,
            shown.rows[KUVA].quantity,
            shown.account.mastery_rank
        ),
        (LOGIN + 600, 1300, Some(27))
    );
}

#[test]
fn an_upstream_only_sync_leaves_no_snapshot_and_nothing_is_mixed() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let first = upstream_sync(&mut store, with_kuva(1000), account(26), LOGIN + 20);
    assert!(
        state.latest_sync().unwrap().is_none(),
        "missing is allowed: the planner does not read TennoScope to fill it"
    );
    stored(state.record_sync(&first.record()).unwrap());
    // A sync recorded only by TennoScope, say by a build without the planner.
    let _second = upstream_sync(&mut store, with_kuva(1300), account(27), LOGIN + 600);

    let shown = state.latest_sync().unwrap().unwrap();
    assert_eq!(
        (
            shown.info.audit_rowid,
            shown.info.observed_at,
            shown.rows[KUVA].quantity,
            shown.account.mastery_rank
        ),
        (Some(1), LOGIN + 20, 1000, Some(26))
    );
}

#[test]
fn a_late_retry_of_an_older_sync_does_not_become_the_latest() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let older = upstream_sync(&mut store, with_kuva(1000), account(26), LOGIN + 20);
    let newer = upstream_sync(&mut store, with_kuva(1300), account(27), LOGIN + 600);
    stored(state.record_sync(&newer.record()).unwrap());
    stored(state.record_sync(&older.record()).unwrap());
    let shown = state.latest_sync().unwrap().unwrap();
    assert_eq!(shown.info.sync_id, newer.sync_id);
    let order: Vec<_> = state
        .snapshots()
        .unwrap()
        .into_iter()
        .map(|snapshot| snapshot.observed_at)
        .collect();
    assert_eq!(order, vec![LOGIN + 20, LOGIN + 600]);
}

#[test]
fn a_section_that_names_an_entry_twice_fails_the_whole_record() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let node = NodeProgress {
        tag: "SolNode1".to_owned(),
        completes: 1,
        steel_path: None,
    };
    let account = AccountRecord {
        nodes: Some(vec![node.clone(), node]),
        ..AccountRecord::default()
    };
    let sync = upstream_sync(&mut store, base_entries(), account, LOGIN + 20);
    assert!(matches!(
        state.record_sync(&sync.record()),
        Err(PlannerError::InvalidRecord(_))
    ));
    assert!(state.snapshots().unwrap().is_empty());
}

#[test]
fn only_the_newest_snapshots_are_kept() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    state.set_retention(NonZeroUsize::new(3).unwrap());
    let mut ids = Vec::new();
    for index in 0..6 {
        let sync = upstream_sync(&mut store, base_entries(), account(27), LOGIN + index * 100);
        ids.push(stored(state.record_sync(&sync.record()).unwrap()));
    }
    let kept: Vec<_> = state
        .snapshots()
        .unwrap()
        .iter()
        .map(|snapshot| snapshot.audit_rowid)
        .collect();
    assert_eq!(kept, vec![Some(4), Some(5), Some(6)]);
    assert_eq!(state.load_sync(ids[3]).unwrap().rows.len(), 6);
    assert!(matches!(
        state.load_sync(ids[2]),
        Err(PlannerError::UnknownSnapshot)
    ));
    // The dropped snapshots' rows and account fields went with them.
    let leftover: i64 = Connection::open(dirs.planner())
        .unwrap()
        .query_row(
            "SELECT (SELECT count(*) FROM snapshot_row) + (SELECT count(*) FROM snapshot_account)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(leftover, 3 * 6 + 3);
}

#[test]
fn the_delta_between_two_syncs_counts_items_by_path_not_by_rank() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let first = upstream_sync(&mut store, base_entries(), account(27), LOGIN + 20);
    let from = stored(state.record_sync(&first.record()).unwrap());

    let mut after = base_entries();
    // Sydon mastered; Serration ranked from 2 unranked + 1 at R5 to 1 + R5 + R6 (still 3 copies);
    // the Gauss build claimed (the blueprint row gone); Kuva up 300.
    replace(
        &mut after,
        entry(SYDON, "Sydon", Category::Weapon, 1).with_mastered(true),
    );
    replace(&mut after, entry(SERRATION, "Serration", Category::Mod, 1));
    after.push(
        entry(&format!("{SERRATION}#6"), "Serration", Category::Mod, 1).with_rank(6, Some(10)),
    );
    after.retain(|entry| entry.item.id.as_str() != GAUSS_BP);
    replace(&mut after, entry(KUVA, "Kuva", Category::Resource, 1300));
    let second = upstream_sync(&mut store, after, account(27), LOGIN + 600);
    let to = stored(state.record_sync(&second.record()).unwrap());

    let delta = state.delta(from, to).unwrap();
    let summary: Vec<_> = delta
        .iter()
        .map(|change| {
            (
                change.item.as_str(),
                change
                    .before
                    .as_ref()
                    .map(|c| (c.quantity, c.pending, c.mastered)),
                change
                    .after
                    .as_ref()
                    .map(|c| (c.quantity, c.pending, c.mastered)),
            )
        })
        .collect();
    // Ordered by path. Serration is absent: a rank-up moves copies between rows, not in or out.
    assert_eq!(
        summary,
        vec![
            (KUVA, Some((1000, None, false)), Some((1300, None, false))),
            (GAUSS_BP, Some((1, Some(1), false)), None),
            (SYDON, Some((1, None, false)), Some((1, None, true))),
        ]
    );
    assert!(state.delta(to, to).unwrap().is_empty());
}

fn snapshot_at(id: i64, observed_at: i64) -> SnapshotInfo {
    SnapshotInfo {
        id: SnapshotId::from_raw(id),
        sync_id: SyncId::new(format!("sync-{id}")).unwrap(),
        audit_rowid: Some(id),
        observed_at,
        game_build: "unknown".to_owned(),
        source: "warframe-memory".to_owned(),
        item_count: 0,
    }
}

fn baseline_id(snapshots: &[SnapshotInfo], login: Option<i64>) -> Option<i64> {
    session_baseline(snapshots, login).map(|snapshot| snapshot.id.raw())
}

#[test]
fn the_session_baseline_follows_history_py() {
    // test_history.TestSession.test_baseline_rules, case for case.
    let login = 10_000;
    let previous = snapshot_at(1, 2_000);
    let login_sync = snapshot_at(2, login + 15);
    let later = snapshot_at(3, login + 900);
    let all = [previous.clone(), login_sync, later.clone()];
    assert_eq!(baseline_id(&all, Some(login)), Some(2));
    // The login sync was not recorded: measure from the last snapshot before login.
    assert_eq!(
        baseline_id(&[previous.clone(), later.clone()], Some(login)),
        Some(1)
    );
    // ... unless there is none, then from the first one after it.
    assert_eq!(
        baseline_id(std::slice::from_ref(&later), Some(login)),
        Some(3)
    );
    assert_eq!(baseline_id(&[previous], Some(login)), None);
    assert_eq!(baseline_id(&[], Some(login)), None);
    // Without a login time: the snapshot before the last gap of two hours.
    let gap = 2 * 3600;
    let spread = [
        snapshot_at(1, 0),
        snapshot_at(2, 100),
        snapshot_at(3, 100 + gap),
        snapshot_at(4, 200 + gap),
    ];
    assert_eq!(baseline_id(&spread, None), Some(2));
    assert_eq!(baseline_id(&spread[..2], None), Some(1));
}

#[test]
fn each_snapshot_keeps_the_name_and_category_it_was_recorded_with() {
    // Reviewer probe: a newer sync, then a late retry of an older one naming the same path
    // differently. Neither may rewrite what the other reads back.
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    const SAME: &str = "/Lotus/Types/Items/Renamed";
    let newer = upstream_sync(
        &mut store,
        vec![entry(SAME, "New", Category::Weapon, 1)],
        account(27),
        LOGIN + 600,
    );
    let older = upstream_sync(
        &mut store,
        vec![entry(SAME, "Old", Category::Resource, 1)],
        account(26),
        LOGIN + 20,
    );
    let newer_id = stored(state.record_sync(&newer.record()).unwrap());
    let older_id = stored(state.record_sync(&older.record()).unwrap());
    let latest = state.latest_sync().unwrap().unwrap();
    assert_eq!(latest.info.id, newer_id);
    let read = |id| {
        let row = state.load_sync(id).unwrap().rows[SAME].clone();
        (row.name, row.category)
    };
    assert_eq!(read(newer_id), ("New".to_owned(), Category::Weapon));
    assert_eq!(read(older_id), ("Old".to_owned(), Category::Resource));
    assert_eq!(
        (latest.rows[SAME].name.as_str(), latest.rows[SAME].category),
        ("New", Category::Weapon)
    );
}

#[test]
fn a_sync_older_than_a_full_retention_window_is_not_stored() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    state.set_retention(NonZeroUsize::new(1).unwrap());
    let older = upstream_sync(&mut store, with_kuva(1000), account(26), LOGIN + 20);
    let newer = upstream_sync(&mut store, with_kuva(1300), account(27), LOGIN + 600);
    let kept = stored(state.record_sync(&newer.record()).unwrap());
    // Repeated, it stays not retained: no id that never loads, no churn of snapshot ids.
    for _ in 0..2 {
        assert_eq!(
            state.record_sync(&older.record()).unwrap(),
            Recorded::NotRetained
        );
    }
    assert_eq!(state.snapshots().unwrap().len(), 1);
    assert_eq!(state.latest_sync().unwrap().unwrap().info.id, kept);
    // While the window is not full, an older sync is still welcome.
    state.set_retention(NonZeroUsize::new(5).unwrap());
    stored(state.record_sync(&older.record()).unwrap());
}

/// Two syncs in the same second, retention 1, written in either order, then the losing one
/// replayed: the kept snapshot is the same in both orders and the replay never resurrects.
#[test]
fn a_tie_at_the_retention_cutoff_is_settled_the_same_way_whichever_sync_came_first() {
    let mut winners = Vec::new();
    for low_first in [true, false] {
        let dirs = Dirs::new();
        let mut store = dirs.store();
        let mut state = PlannerState::open(&dirs.planner()).unwrap();
        state.set_retention(NonZeroUsize::new(1).unwrap());
        let mut low = upstream_sync(&mut store, with_kuva(1000), account(26), LOGIN + 20);
        let mut high = upstream_sync(&mut store, with_kuva(1300), account(27), LOGIN + 20);
        low.sync_id = SyncId::new("sync-a").unwrap();
        high.sync_id = SyncId::new("sync-b").unwrap();
        let (first, second) = if low_first {
            (&low, &high)
        } else {
            (&high, &low)
        };
        state.record_sync(&first.record()).unwrap();
        state.record_sync(&second.record()).unwrap();
        // Replay both, the evicted one included, twice.
        for _ in 0..2 {
            for sync in [&low, &high] {
                let outcome = state.record_sync(&sync.record()).unwrap();
                assert!(
                    matches!(outcome, Recorded::AlreadyStored(_) | Recorded::NotRetained),
                    "{outcome:?}"
                );
            }
        }
        let snapshots = state.snapshots().unwrap();
        assert_eq!(snapshots.len(), 1);
        let latest = state.latest_sync().unwrap().unwrap();
        assert_eq!(latest.info.id, snapshots[0].id);
        winners.push((latest.info.sync_id.clone(), latest.rows[KUVA].quantity));
    }
    assert_eq!(
        winners,
        vec![
            (SyncId::new("sync-b").unwrap(), 1300),
            (SyncId::new("sync-b").unwrap(), 1300)
        ]
    );
}

#[test]
fn equipped_and_max_rank_round_trip_with_unknown_apart_from_zero() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let entries = vec![
        entry("/Lotus/Upgrades/Mods/A", "A", Category::Mod, 1),
        entry("/Lotus/Upgrades/Mods/B", "B", Category::Mod, 1)
            .with_rank(0, Some(0))
            .with_equipped(Some(0)),
        entry("/Lotus/Upgrades/Mods/C", "C", Category::Mod, 1)
            .with_rank(3, Some(10))
            .with_equipped(Some(2)),
    ];
    let sync = upstream_sync(&mut store, entries, account(27), LOGIN + 20);
    let id = stored(state.record_sync(&sync.record()).unwrap());
    let rows = state.load_sync(id).unwrap().rows;
    let got: Vec<_> = ["A", "B", "C"]
        .iter()
        .map(|name| {
            let row = &rows[&format!("/Lotus/Upgrades/Mods/{name}")];
            (row.max_rank, row.equipped)
        })
        .collect();
    assert_eq!(
        got,
        vec![(None, None), (Some(0), Some(0)), (Some(10), Some(2))]
    );
}

#[test]
fn moving_and_removing_goals_from_two_handles_keeps_a_valid_list() {
    let dirs = Dirs::new();
    let mut first = PlannerState::open(&dirs.planner()).unwrap();
    let mut second = PlannerState::open(&dirs.planner()).unwrap();
    let target = first
        .add_goal(Goal::Target {
            item: path(VOIDRIG),
        })
        .unwrap();
    let completion = first.goals().unwrap()[0].id;
    // Each handle sees two goals and removes a different one; the second removal must see the
    // first under its write lock and refuse to empty the list.
    assert!(first.remove_goal(completion).unwrap());
    assert!(matches!(
        second.remove_goal(target),
        Err(PlannerError::LastGoal)
    ));
    second.move_goal(target, 5).unwrap();
    assert_eq!(
        goals(&first),
        vec![Goal::Target {
            item: path(VOIDRIG)
        }]
    );
}

#[test]
fn deleting_the_file_resets_only_the_planner() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let sync = upstream_sync(&mut store, base_entries(), account(27), LOGIN + 20);
    stored(state.record_sync(&sync.record()).unwrap());
    state
        .add_goal(Goal::Target {
            item: path(VOIDRIG),
        })
        .unwrap();
    state.set_scoring(Scoring::Weighted).unwrap();
    state.hide_item(&path(SYDON)).unwrap();
    state
        .set_correction(&path(GAUSS_BP), CorrectionValue::Building(2), None, LOGIN)
        .unwrap();
    drop(state);
    drop(store);
    let collection_before = dirs.store().load_collection().unwrap();
    let bytes_before = fs::read(dirs.tennoscope()).unwrap();

    // The player deletes the file by hand, as the spec's "done when" describes.
    fs::remove_file(dirs.planner()).unwrap();

    let state = PlannerState::open(&dirs.planner()).unwrap();
    assert_eq!(goals(&state), vec![Goal::Completion]);
    assert_eq!(state.settings().unwrap(), Settings::default());
    assert!(state.corrections().unwrap().is_empty());
    assert!(state.snapshots().unwrap().is_empty());
    assert!(state.latest_sync().unwrap().is_none());

    assert_eq!(fs::read(dirs.tennoscope()).unwrap(), bytes_before);
    let store = dirs.store();
    assert_eq!(store.load_collection().unwrap(), collection_before);
    assert_eq!(store.audit_count().unwrap(), 1);
}

#[test]
fn tennoscopes_database_is_never_opened_as_a_planner_file() {
    let dirs = Dirs::new();
    let mut store = dirs.store();
    upstream_sync(&mut store, base_entries(), account(27), LOGIN + 20);
    drop(store);
    let before = fs::read(dirs.tennoscope()).unwrap();
    assert!(matches!(
        PlannerState::open(&dirs.tennoscope()),
        Err(PlannerError::NotAPlannerFile)
    ));
    assert_eq!(fs::read(dirs.tennoscope()).unwrap(), before);
}

#[test]
fn a_file_from_a_newer_planner_is_refused_untouched() {
    let dirs = Dirs::new();
    PlannerState::open(&dirs.planner()).unwrap();
    Connection::open(dirs.planner())
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    let before = fs::read(dirs.planner()).unwrap();
    assert!(matches!(
        PlannerState::open(&dirs.planner()),
        Err(PlannerError::UnsupportedVersion(99))
    ));
    assert_eq!(fs::read(dirs.planner()).unwrap(), before);
}

#[test]
fn a_file_that_is_not_a_database_is_reported_not_overwritten() {
    let dirs = Dirs::new();
    fs::write(dirs.planner(), b"not sqlite at all, just some bytes").unwrap();
    assert!(PlannerState::open(&dirs.planner()).is_err());
    assert_eq!(
        fs::read(dirs.planner()).unwrap(),
        b"not sqlite at all, just some bytes"
    );
}

/// A recorded copy of a real `tennoscope.sqlite3`, never the live file:
/// `PLANNER_TEST_DB=/path/to/copy cargo test -p planner-state -- --ignored`. The copy is read
/// read-only with plain SQL: the scrubbed copy in the handoff has no `market_credential` table,
/// so `SqliteStore::open` refuses it, and opening it that way would migrate it anyway.
#[test]
#[ignore = "needs PLANNER_TEST_DB pointing at a copy of a real TennoScope database"]
fn records_a_real_account_sized_sync() {
    let source = PathBuf::from(std::env::var("PLANNER_TEST_DB").expect("PLANNER_TEST_DB"));
    assert!(
        !source
            .to_string_lossy()
            .contains("io.github.deftera186.tennoscope"),
        "use a copy, never the live database"
    );
    let copy =
        Connection::open_with_flags(&source, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut statement = copy
        .prepare("SELECT item_id, name, category, quantity, mastered, rank FROM inventory")
        .unwrap();
    let entries: Vec<InventoryEntry> = statement
        .query_map([], |row| {
            let category: String = row.get(2)?;
            let category: Category =
                serde_json::from_value(serde_json::Value::String(category)).unwrap();
            let entry = entry(
                &row.get::<_, String>(0)?,
                &row.get::<_, String>(1)?,
                category,
                row.get(3)?,
            )
            .with_mastered(row.get(4)?);
            Ok(match row.get::<_, Option<u32>>(5)? {
                Some(rank) => entry.with_rank(rank, None),
                None => entry,
            })
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let count = entries.len();
    let dirs = Dirs::new();
    let mut store = dirs.store();
    let sync = upstream_sync(&mut store, entries, account(27), LOGIN + 20);
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    let started = Instant::now();
    let id = stored(state.record_sync(&sync.record()).unwrap());
    eprintln!("{count} rows recorded in {:?}", started.elapsed());
    let view = state.load_sync(id).unwrap();
    assert!(count > 100);
    assert_eq!(view.rows.len(), count);
    assert!(state.delta(id, id).unwrap().is_empty());
}

// ---- F16: the duo partner's needs ----------------------------------------------------------

fn parts(paths: &[&str]) -> std::collections::BTreeSet<ItemPath> {
    paths.iter().map(|p| path(p)).collect()
}

#[test]
fn a_partners_needs_are_kept_replaced_and_cleared() {
    let dirs = Dirs::new();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    assert_eq!(state.partner_needs().unwrap(), None);
    assert!(!state.clear_partner_needs().unwrap());

    state
        .set_partner_needs(&parts(&[SYDON, GAUSS_BP]), LOGIN)
        .unwrap();
    drop(state);
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    assert_eq!(
        state.partner_needs().unwrap(),
        Some(PartnerNeeds {
            parts: parts(&[SYDON, GAUSS_BP]),
            imported_at: LOGIN,
        })
    );

    // A new import replaces the whole list, not merges into it.
    state
        .set_partner_needs(&parts(&[KUVA]), LOGIN + 60)
        .unwrap();
    assert_eq!(
        state.partner_needs().unwrap(),
        Some(PartnerNeeds {
            parts: parts(&[KUVA]),
            imported_at: LOGIN + 60,
        })
    );

    // An empty import is a partner who needs nothing, not no partner.
    state.set_partner_needs(&parts(&[]), LOGIN + 120).unwrap();
    assert_eq!(
        state.partner_needs().unwrap(),
        Some(PartnerNeeds {
            parts: parts(&[]),
            imported_at: LOGIN + 120,
        })
    );

    assert!(state.clear_partner_needs().unwrap());
    assert_eq!(state.partner_needs().unwrap(), None);
}

#[test]
fn deleting_the_file_forgets_the_partner() {
    let dirs = Dirs::new();
    let mut state = PlannerState::open(&dirs.planner()).unwrap();
    state.set_partner_needs(&parts(&[SYDON]), LOGIN).unwrap();
    drop(state);
    fs::remove_file(dirs.planner()).unwrap();
    let state = PlannerState::open(&dirs.planner()).unwrap();
    assert_eq!(state.partner_needs().unwrap(), None);
}

fn trade(key: &str, observed_unix: i64) -> planner_state::TradeRecord {
    planner_state::TradeRecord {
        key: key.to_owned(),
        observed_unix,
        offered: vec![planner_state::TradeLineRecord {
            item: path("/Lotus/Weapons/Synoid/Heliocor"),
            quantity: 1,
        }],
        received: vec![
            planner_state::TradeLineRecord {
                item: path("/Lotus/Types/Recipes/WarframeRecipes/LavosPrimeHelmetBlueprint"),
                quantity: 1,
            },
            planner_state::TradeLineRecord {
                item: path("/Lotus/Types/Recipes/WarframeRecipes/StyanaxPrimeHelmetBlueprint"),
                quantity: 2,
            },
        ],
        platinum_delta: -15,
    }
}

#[test]
fn a_trade_is_stored_once_and_read_back_newest_first() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = PlannerState::open(&path_in(temp.path())).unwrap();
    assert!(
        state
            .record_trade(&trade("1796582749:471288", 1_796_583_220))
            .unwrap()
    );
    // The same key again, as a re-read of EE.log after a restart produces.
    assert!(
        !state
            .record_trade(&trade("1796582749:471288", 1_796_583_220))
            .unwrap()
    );
    assert!(
        state
            .record_trade(&trade("1796582749:900000", 1_796_583_649))
            .unwrap()
    );
    let stored = state.trades().unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].key, "1796582749:900000");
    assert_eq!(stored[1], trade("1796582749:471288", 1_796_583_220));
}

#[test]
fn a_negative_or_unreadable_plat_rate_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = PlannerState::open(&path_in(temp.path())).unwrap();
    assert!(state.set_buy_plat_per_run(Some(-1.0)).is_err());
    assert!(state.set_buy_plat_per_run(Some(f64::NAN)).is_err());
    state.set_buy_plat_per_run(Some(3.0)).unwrap();
    state.set_buy_plat_per_run(None).unwrap();
    assert_eq!(state.buy_plat_per_run().unwrap(), None);
}
