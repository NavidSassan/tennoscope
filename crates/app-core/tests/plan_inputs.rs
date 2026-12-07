//! The shared planner pipeline (`AppCore::plan_inputs`) on F1's fixture catalog and relic table,
//! and, ignored, on the scrubbed eyes DB copy with the full catalogs.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use app_core::planner_state::{AccountRecord, Goal, ItemPath};
use app_core::{AppCore, PlanUnavailable};
use item_graph::{Exports, ItemGraph};
use local_store::{SnapshotInstant, SnapshotMeta};
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const AXI_A5: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionMagNovaVaultBBronze";
const AXI_A5_RADIANT: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionMagNovaVaultBPlatinum";
const LITH_Q3: &str = "/Lotus/Types/Game/Projections/T1VoidProjectionStyanaxPrimeABronze";
const VASTO_BARREL: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/VastoPrimeBarrel";
const BRONCO_PRIME: &str = "/Lotus/Weapons/Tenno/Pistol/BroncoPrime";
const TRACES: &str = "/Lotus/Types/Items/MiscItems/VoidTearDrop";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../item-graph/tests/fixtures")
        .join(name)
}

fn fixture_graph() -> Arc<ItemGraph> {
    let catalog = std::fs::read(fixture("fixture-catalog.json")).expect("catalog");
    let relics = std::fs::read(fixture("fixture-relics.json")).expect("relics");
    Arc::new(
        ItemGraph::from_exports(Exports {
            catalog: &catalog,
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

/// Two Axi A5 (one Intact, one Radiant), one Lith Q3, a Vasto Prime Barrel and 100 traces.
fn inventory() -> InventorySnapshot {
    InventorySnapshot::coherent(vec![
        entry(AXI_A5, "Axi A5 Intact", Category::Relic, 1),
        entry(AXI_A5_RADIANT, "Axi A5 Radiant", Category::Relic, 1),
        entry(LITH_Q3, "Lith Q3 Intact", Category::Relic, 1),
        entry(VASTO_BARREL, "Vasto Prime Barrel", Category::PrimePart, 1),
        entry(TRACES, "Void Traces", Category::Resource, 100),
    ])
    .expect("coherent")
}

fn ranked(core: &AppCore) -> Vec<String> {
    let inputs = core
        .plan_inputs()
        .unwrap_or_else(|why| panic!("plan inputs: {why:?}"));
    inputs
        .relic_plan
        .ranked
        .iter()
        .map(|relic| relic.path.clone())
        .collect()
}

#[test]
fn each_missing_input_says_which_one() {
    let mut core = AppCore::in_memory().expect("core");
    assert_eq!(
        core.plan_inputs().err(),
        Some(PlanUnavailable::NoPlannerFile)
    );
    let dir = tempfile::tempdir().expect("dir");
    core.open_planner(dir.path()).expect("planner");
    core.set_item_graph(fixture_graph());
    assert_eq!(core.plan_inputs().err(), Some(PlanUnavailable::NoSync));

    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    let meta = SnapshotMeta::fake("synced").expect("meta");
    record(&mut core, &meta, &inventory(), &AccountRecord::default()).expect("recorded");
    assert_eq!(core.plan_inputs().err(), Some(PlanUnavailable::NoGraph));
}

#[test]
fn hiding_a_target_removes_it_from_sets_and_part_recommendations_until_unhidden() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = AppCore::in_memory().unwrap();
    core.open_planner(dir.path()).unwrap();
    core.set_item_graph(fixture_graph());
    // Akbronco's recipe also uses Bronco Prime. Finish that goal to isolate the hidden target.
    let inventory = InventorySnapshot::coherent(vec![
        entry(LITH_Q3, "Lith Q3 Intact", Category::Relic, 1),
        entry(
            "/Lotus/Weapons/Tenno/Akimbo/PrimeAkimboShotGun",
            "Akbronco Prime",
            Category::Weapon,
            1,
        )
        .with_mastered(true),
    ])
    .unwrap();
    record(
        &mut core,
        &SnapshotMeta::fake("synced").unwrap(),
        &inventory,
        &AccountRecord::default(),
    )
    .unwrap();
    assert_eq!(ranked(&core), [LITH_Q3]);
    let edit = |hidden| {
        serde_json::from_value(
            serde_json::json!({"kind":"visibility", "path":BRONCO_PRIME, "hidden":hidden}),
        )
        .unwrap()
    };
    core.edit_planner_item(edit(true), 1).unwrap();
    let plan = core.plan_inputs().unwrap();
    assert!(!plan.sets.sets.iter().any(|set| set.path == BRONCO_PRIME));
    assert!(
        !plan
            .sets
            .needs()
            .iter()
            .any(|need| need.for_items.iter().any(|path| path == BRONCO_PRIME))
    );
    assert!(ranked(&core).is_empty());
    core.edit_planner_item(edit(false), 2).unwrap();
    assert_eq!(ranked(&core), [LITH_Q3]);
}

#[test]
fn a_recorded_sync_plans_from_the_stored_rows_and_a_goal_change_reranks_after_reopen() {
    let dir = tempfile::tempdir().expect("dir");
    {
        let mut core = AppCore::in_memory().expect("core");
        core.open_planner(dir.path()).expect("planner");
        let meta = SnapshotMeta::fake("synced").expect("meta");
        record(&mut core, &meta, &inventory(), &AccountRecord::default()).expect("recorded");
        core.set_item_graph(fixture_graph());

        let inputs = core.plan_inputs().expect("inputs");
        assert_eq!(inputs.void_traces, Some(100));
        // Held per refinement, keyed by the Intact path: [intact, exceptional, flawless, radiant].
        assert_eq!(inputs.held.get(AXI_A5), Some(&[1, 0, 0, 1]));
        assert_eq!(inputs.held.get(LITH_Q3), Some(&[1, 0, 0, 0]));
        // The held barrel is not a need; the Vasto Prime's other parts are.
        let vasto = inputs
            .needs
            .iter()
            .find(|item| item.path.ends_with("/PrimeVastoPistol"))
            .expect("Vasto Prime is needed");
        assert!(vasto.started);
        assert!(vasto.missing.iter().all(|part| part.path != VASTO_BARREL));
        assert!(!vasto.missing.is_empty());
        assert_eq!(vasto.kind, "secondary");
        // Completion: both held relics drop something needed.
        let all = ranked(&core);
        assert!(
            all.contains(&AXI_A5.to_owned()) && all.contains(&LITH_Q3.to_owned()),
            "{all:?}"
        );

        let target = Goal::Target {
            item: ItemPath::new(BRONCO_PRIME).expect("path"),
        };
        let view =
            serde_json::to_value(core.add_planner_goal(target).expect("added")).expect("json");
        let id = serde_json::from_value(view["goals"][1]["id"].clone()).expect("id");
        core.move_planner_goal(id, 0).expect("moved");
    }
    // A fresh core on the same file: the goal came back from disk, and only Lith Q3 drops a
    // Bronco Prime part.
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    core.set_item_graph(fixture_graph());
    assert_eq!(ranked(&core), [LITH_Q3]);
}

/// Run with `PLAN_INPUTS_EYES=DIR cargo test -p app-core --test plan_inputs -- --ignored`, where
/// DIR holds `tennoscope-copy.sqlite3`, `catalog-generation.json` and `relic-generation.json`.
#[test]
#[ignore = "needs PLAN_INPUTS_EYES"]
fn the_eyes_db_plans_the_akbolto_prime_and_489_traces() {
    let eyes = PathBuf::from(std::env::var("PLAN_INPUTS_EYES").expect("PLAN_INPUTS_EYES"));
    let dir = tempfile::tempdir().expect("dir");
    // Read-only, as the Python tool reads it: the scrubbed copy is not a store TennoScope opens.
    let db = rusqlite::Connection::open_with_flags(
        eyes.join("tennoscope-copy.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("eyes db");
    let mut rows = db
        .prepare(
            "SELECT item_id, name, category, quantity, mastered, rank, max_rank FROM inventory",
        )
        .expect("query");
    let entries: Vec<InventoryEntry> = rows
        .query_map([], |row| {
            let category: String = row.get(2)?;
            let category: Category =
                serde_json::from_value(serde_json::Value::String(category)).expect("category");
            let mut entry = entry(
                &row.get::<_, String>(0)?,
                &row.get::<_, String>(1)?,
                category,
                row.get(3)?,
            )
            .with_mastered(row.get::<_, i64>(4)? == 1);
            if let Some(rank) = row.get::<_, Option<u32>>(5)? {
                entry = entry.with_rank(rank, row.get(6)?);
            }
            Ok(entry)
        })
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("rows");
    let snapshot = InventorySnapshot::coherent(entries).expect("coherent");
    let (observed, build, source): (String, String, String) = db
        .query_row(
            "SELECT observed_at, game_build, source FROM snapshot_audit ORDER BY id DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("audit row");
    let meta = SnapshotMeta::new(
        SnapshotInstant::from_unix_seconds(observed.parse().expect("unix seconds"))
            .expect("instant"),
        build,
        source,
    )
    .expect("meta");
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    record(&mut core, &meta, &snapshot, &AccountRecord::default()).expect("recorded");
    let catalog = std::fs::read(eyes.join("catalog-generation.json")).expect("catalog");
    let relics = std::fs::read(eyes.join("relic-generation.json")).expect("relics");
    core.set_item_graph(Arc::new(
        ItemGraph::from_exports(Exports {
            catalog: &catalog,
            relics: &relics,
            recipes: None,
            drop_tables: None,
        })
        .expect("graph"),
    ));

    let inputs = core.plan_inputs().expect("inputs");
    assert_eq!(inputs.void_traces, Some(489));
    assert!(!inputs.needs.is_empty());
    assert!(!inputs.relics.is_empty());
    assert!(!inputs.held.is_empty());
    assert!(!inputs.relic_plan.ranked.is_empty());
    let akbolto = inputs
        .sets
        .sets
        .iter()
        .find(|set| set.name == "Akbolto Prime")
        .expect("Akbolto Prime");
    assert_eq!((akbolto.parts_held, akbolto.parts_needed), (5, 6));
    // Every want is a path the duo file may carry: the export is my wants, checked.
    let unnamed: Vec<&str> = inputs
        .wants
        .iter()
        .map(|(path, _)| path)
        .filter(|path| inputs.graph.name_of(path).is_none())
        .collect();
    assert!(unnamed.is_empty(), "{unnamed:?}");
    core.duo_export().expect("duo export");
    if let Some(path) = std::env::var_os("PLANNER_VIEW_EYES_DUMP") {
        let view = serde_json::to_value(core.planner_view().expect("view")).expect("json");
        std::fs::write(path, view.to_string()).expect("dump");
    }
}

const VASTO_RECEIVER: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/VastoPrimeReceiver";

fn planned_core(dir: &Path, account: &AccountRecord) -> AppCore {
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir).expect("planner");
    let meta = SnapshotMeta::fake("synced").expect("meta");
    record(&mut core, &meta, &inventory(), account).expect("recorded");
    core.set_item_graph(fixture_graph());
    core
}

/// Seen in the running app: after a restart the goal read "/Lotus/Powersuits/Runner/Runner".
/// The mastery catalog only exists after a refresh; the item graph is there from the start.
#[test]
fn a_target_goal_is_named_before_any_refresh_loaded_the_catalog() {
    const VASTO_PRIME: &str = "/Lotus/Weapons/Tenno/Pistols/PrimeVasto/PrimeVastoPistol";
    let dir = tempfile::tempdir().expect("dir");
    let mut core = planned_core(dir.path(), &AccountRecord::default());
    let view = core
        .add_planner_goal(Goal::Target {
            item: ItemPath::new(VASTO_PRIME).expect("path"),
        })
        .expect("goal added");
    let view = serde_json::to_value(view).expect("json");
    let names: Vec<&serde_json::Value> = view["goals"]
        .as_array()
        .expect("goals")
        .iter()
        .map(|goal| &goal["target_name"])
        .collect();
    assert!(
        names.contains(&&serde_json::json!("Vasto Prime")),
        "{names:?}"
    );
}

fn vasto(inputs: &app_core::PlanInputs) -> &completion::SetProgress {
    inputs
        .sets
        .sets
        .iter()
        .find(|set| set.path.ends_with("/PrimeVastoPistol"))
        .expect("Vasto Prime")
}

/// Weighted scoring's ×1.5 goes to a started item. Two Vasto Prime Barrels cover both Vasto
/// Prime the Akvasto Prime takes: no top-level part and no missing leaf is held, and the item
/// is started all the same (plan.py: `have_n > 0`).
#[test]
fn parts_held_inside_an_ingredient_weapon_start_the_item() {
    const AKVASTO_PRIME: &str =
        "/Lotus/Weapons/Tenno/Pistols/PrimeVasto/AkPrimeVasto/AkPrimeVastoPistol";
    let started = |row: InventoryEntry| {
        let dir = tempfile::tempdir().expect("dir");
        let mut core = AppCore::in_memory().expect("core");
        core.open_planner(dir.path()).expect("planner");
        let rows = InventorySnapshot::coherent(vec![row]).expect("coherent");
        let meta = SnapshotMeta::fake("synced").expect("meta");
        record(&mut core, &meta, &rows, &AccountRecord::default()).expect("recorded");
        core.set_item_graph(fixture_graph());
        let inputs = core.plan_inputs().expect("inputs");
        inputs
            .needs
            .iter()
            .find(|item| item.path == AKVASTO_PRIME)
            .expect("Akvasto Prime needed")
            .started
    };
    let barrels = |count| {
        entry(
            VASTO_BARREL,
            "Vasto Prime Barrel",
            Category::PrimePart,
            count,
        )
    };
    assert!(started(barrels(2)));
    assert!(started(barrels(1)));
    assert!(!started(entry(
        TRACES,
        "Void Traces",
        Category::Resource,
        1
    )));
}

#[test]
fn a_correction_replaces_the_synced_value_even_for_a_path_the_sync_lacks() {
    use app_core::planner_state::CorrectionValue;
    let dir = tempfile::tempdir().expect("dir");
    let mut core = planned_core(dir.path(), &AccountRecord::default());
    let planner = core.planner_mut().expect("planner");
    // The synced barrel was sold; the receiver was bought after the sync.
    planner
        .set_correction(
            &ItemPath::new(VASTO_BARREL).expect("path"),
            CorrectionValue::Owned(0),
            None,
            1,
        )
        .expect("correction");
    planner
        .set_correction(
            &ItemPath::new(VASTO_RECEIVER).expect("path"),
            CorrectionValue::Owned(1),
            None,
            1,
        )
        .expect("correction");

    let inputs = core.plan_inputs().expect("inputs");
    assert_eq!(inputs.holdings.quantity(VASTO_BARREL), 0);
    assert_eq!(inputs.holdings.quantity(VASTO_RECEIVER), 1);
    let missing: Vec<&str> = vasto(&inputs)
        .missing_parts
        .iter()
        .map(|part| part.path.as_str())
        .collect();
    assert!(missing.contains(&VASTO_BARREL), "{missing:?}");
    assert!(!missing.contains(&VASTO_RECEIVER), "{missing:?}");
}

#[test]
fn the_synced_wallet_sets_the_credit_shortfall_and_unknown_stays_unknown() {
    let dir = tempfile::tempdir().expect("dir");
    let inputs = planned_core(dir.path(), &AccountRecord::default())
        .plan_inputs()
        .expect("inputs");
    assert_eq!(vasto(&inputs).credits_short, None);

    for (balance, expect_short) in [(0, true), (1_000_000_000, false)] {
        let dir = tempfile::tempdir().expect("dir");
        let mut account = AccountRecord::default();
        account.currencies.credits = Some(balance);
        let inputs = planned_core(dir.path(), &account)
            .plan_inputs()
            .expect("inputs");
        let set = vasto(&inputs);
        assert!(set.credits_needed > 0);
        let want = if expect_short { set.credits_needed } else { 0 };
        assert_eq!(set.credits_short, Some(want), "balance {balance}");
    }
}

#[test]
fn a_correction_only_row_is_known_not_a_legacy_foundry_guess() {
    use app_core::planner_state::CorrectionValue;
    let dir = tempfile::tempdir().expect("dir");
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    // No trace row and no barrel row in this sync.
    let synced =
        InventorySnapshot::coherent(vec![entry(AXI_A5, "Axi A5 Intact", Category::Relic, 1)])
            .expect("coherent");
    let meta = SnapshotMeta::fake("synced").expect("meta");
    record(&mut core, &meta, &synced, &AccountRecord::default()).expect("recorded");
    core.set_item_graph(fixture_graph());
    let planner = core.planner_mut().expect("planner");
    planner
        .set_correction(
            &ItemPath::new(TRACES).expect("path"),
            CorrectionValue::Owned(100),
            None,
            1,
        )
        .expect("correction");
    planner
        .set_correction(
            &ItemPath::new(VASTO_BARREL).expect("path"),
            CorrectionValue::Mastered(false),
            None,
            1,
        )
        .expect("correction");

    let inputs = core.plan_inputs().expect("inputs");
    // The player said how many traces they hold, so the count is known.
    assert_eq!(inputs.void_traces, Some(100));
    // A row that exists only because of a correction is not a schema-v5 row at quantity 0.
    assert_eq!(inputs.holdings.building(VASTO_BARREL), 0);
}

/// "Farm these" is for relics you hold none of; a held one is on the crack list above it. On
/// the real account the tab said to crack Neo A16 next and, beside it, to farm Neo A16 next.
#[test]
fn a_relic_you_hold_is_cracked_not_farmed() {
    // Axi C13 drops the Bronco Prime Barrel and has current missions in the drop tables.
    const AXI_C13: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionCitrinePrimeCBronze";
    let read = |name: &str| std::fs::read(fixture(name)).expect(name);
    let graph = Arc::new(
        ItemGraph::from_exports(Exports {
            catalog: &read("fixture-catalog.json"),
            relics: &read("fixture-relics.json"),
            recipes: None,
            drop_tables: Some(&read("fixture-drop-tables.json")),
        })
        .expect("graph"),
    );
    let farm_names = |held: Vec<InventoryEntry>| {
        let dir = tempfile::tempdir().expect("dir");
        let mut core = AppCore::in_memory().expect("core");
        core.open_planner(dir.path()).expect("planner");
        let rows = InventorySnapshot::coherent(held).expect("coherent");
        let meta = SnapshotMeta::fake("synced").expect("meta");
        record(&mut core, &meta, &rows, &AccountRecord::default()).expect("recorded");
        core.set_item_graph(Arc::clone(&graph));
        let view = serde_json::to_value(core.planner_view().expect("view")).expect("json");
        let farm = view["relics"]["farm"].as_array().expect("farm").clone();
        assert!(farm.iter().all(|relic| relic["held"] == 0), "{farm:?}");
        farm.iter()
            .map(|relic| relic["name"].as_str().expect("name").to_owned())
            .collect::<Vec<_>>()
    };
    let traces = || entry(TRACES, "Void Traces", Category::Resource, 1);
    let without = farm_names(vec![traces()]);
    assert!(without.contains(&"Axi C13".to_owned()), "{without:?}");
    let with = farm_names(vec![
        traces(),
        entry(AXI_C13, "Axi C13 Intact", Category::Relic, 1),
    ]);
    assert!(!with.contains(&"Axi C13".to_owned()), "{with:?}");
    assert_eq!(with.len() + 1, without.len());
}

#[test]
fn the_tab_gets_computed_sections_in_the_shape_it_is_tested_against() {
    let dir = tempfile::tempdir().expect("dir");
    let mut account = AccountRecord::default();
    account.currencies.credits = Some(0);
    let core = planned_core(dir.path(), &account);
    let view = serde_json::to_value(core.planner_view().expect("view")).expect("json");
    if let Some(path) = std::env::var_os("PLANNER_VIEW_DUMP") {
        std::fs::write(path, view.to_string()).expect("dump");
    }
    assert_eq!(view["plan_unavailable"], serde_json::Value::Null);
    for section in ["sets", "relics", "refining"] {
        assert_eq!(view[section]["available"], true, "{section}");
    }
    let fixture: serde_json::Value = serde_json::from_str(common::FIXTURE).expect("fixture");
    // Route rows pair with a fixture route of their kind wherever it sits, which the generic check
    // can't do; planner_view.rs's routes test owns their shape.
    let mut shaped = view.clone();
    for item in shaped["routes"]["items"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        item["routes"] = serde_json::Value::Array(Vec::new());
    }
    common::assert_same_shape(&shaped, &fixture, "view");

    let vasto = view["sets"]["sets"]
        .as_array()
        .expect("sets")
        .iter()
        .find(|set| set["name"] == "Vasto Prime")
        .expect("Vasto Prime row");
    assert_eq!(vasto["state"], "some_parts");
    assert!(vasto["credits_short"].as_u64().expect("wallet known") > 0);
    let ranked: Vec<&str> = view["relics"]["relics"]
        .as_array()
        .expect("relics")
        .iter()
        .map(|relic| relic["path"].as_str().expect("path"))
        .collect();
    assert!(ranked.contains(&AXI_A5), "{ranked:?}");
    assert_eq!(view["refining"]["traces_held"], 100);
    // The inventory row dates the sync the plan was computed from.
    let inventory = view["freshness"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["source"] == "inventory")
        .expect("inventory row");
    let observed = SnapshotMeta::fake("synced")
        .expect("meta")
        .observed_at()
        .unix_seconds();
    assert_eq!(inventory["last_success"], observed.to_string());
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
