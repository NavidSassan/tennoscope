//! F10 wired through `AppCore::plan_inputs`: a sync recorded in F3's planner file (rows plus
//! Foundry builds and credits), F4's sets over it, and F6's routes over F1's drops. The synthetic
//! catalog mirrors F4's engine tests.

use std::sync::Arc;

use app_core::AppCore;
use app_core::planner_foundry::foundry_view;
use app_core::planner_state::{AccountRecord, Currencies, FoundryBuild};
use foundry::FoundryView;
use item_graph::{Exports, ItemGraph};
use local_store::SnapshotMeta;
use overlay_contexts::cards::{CardKind, Director};
use overlay_contexts::eelog::{Event, EventKind, LogContext};
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const WF: &str = "/Lotus/Types/Recipes/WarframeRecipes/";
const FRAME: &str = "/Lotus/Powersuits/Test/TestPrime";
const CELL: &str = "/Lotus/Types/Items/MiscItems/OrokinCell";
const PLASTIDS: &str = "/Lotus/Types/Items/MiscItems/Plastids";
const FORMA: &str = "/Lotus/Types/Items/MiscItems/Forma";
const FORMA_BP: &str = "/Lotus/Types/Recipes/Components/FormaBlueprint";
const NOW: i64 = 1_765_000_000_000;
const HOUR: i64 = 3_600_000;

fn graph() -> Arc<ItemGraph> {
    let catalog = serde_json::json!([
        {"uniqueName": FRAME, "name": "Test Prime", "category": "Warframes", "type": "Warframe",
         "isPrime": true, "masterable": true, "buildPrice": 25000, "buildTime": 259200,
         "components": [
            {"uniqueName": format!("{WF}TestPrimeBlueprint"), "name": "Blueprint", "itemCount": 1},
            {"uniqueName": format!("{WF}TestPrimeChassisComponent"), "name": "Chassis", "itemCount": 1},
            {"uniqueName": format!("{WF}TestPrimeHelmetComponent"), "name": "Neuroptics", "itemCount": 1},
            {"uniqueName": format!("{WF}TestPrimeSystemsComponent"), "name": "Systems", "itemCount": 1},
            {"uniqueName": CELL, "name": "Orokin Cell", "itemCount": 5}
         ]},
        {"uniqueName": CELL, "name": "Orokin Cell", "category": "Misc", "type": "Resource"},
        {"uniqueName": FORMA, "name": "Forma", "category": "Misc", "type": "Misc", "buildPrice": 10000,
         "components": [{"uniqueName": FORMA_BP, "name": "Blueprint", "itemCount": 1}]},
        {"uniqueName": PLASTIDS, "name": "Plastids", "category": "Misc", "type": "Resource",
         "drops": [{"chance": 50, "location": "Saturn/Titan (Survival), Rotation C",
                    "rarity": "Common", "type": "50X Plastids"}]}
    ]);
    let component = |part: &str| {
        serde_json::json!({
            "uniqueName": format!("{WF}TestPrime{part}Blueprint"),
            "resultType": format!("{WF}TestPrime{part}Component"),
            "buildPrice": 15000, "buildTime": 43200, "num": 1,
            "ingredients": [{"ItemType": PLASTIDS, "ItemCount": 100}]
        })
    };
    let recipes = serde_json::json!({"ExportRecipes": [
        {"uniqueName": format!("{WF}TestPrimeBlueprint"), "resultType": FRAME,
         "buildPrice": 25000, "buildTime": 259200, "num": 1,
         "ingredients": [
            {"ItemType": format!("{WF}TestPrimeChassisComponent"), "ItemCount": 1},
            {"ItemType": format!("{WF}TestPrimeHelmetComponent"), "ItemCount": 1},
            {"ItemType": format!("{WF}TestPrimeSystemsComponent"), "ItemCount": 1},
            {"ItemType": CELL, "ItemCount": 5}
         ]},
        component("Chassis"), component("Helmet"), component("Systems")
    ]});
    ItemGraph::from_exports(Exports {
        catalog: &serde_json::to_vec(&catalog).unwrap(),
        relics: b"[]",
        recipes: Some(&serde_json::to_vec(&recipes).unwrap()),
        drop_tables: None,
    })
    .map(Arc::new)
    .unwrap()
}

fn entry(path: &str, category: Category, quantity: u32, pending: Option<u32>) -> InventoryEntry {
    let item = CatalogItem::new(ItemId::new(path).unwrap(), "test", category).unwrap();
    InventoryEntry::new(item, quantity).with_pending(pending)
}

fn snapshot(entries: Vec<InventoryEntry>) -> InventorySnapshot {
    InventorySnapshot::coherent(entries).unwrap()
}

/// Plans through the shared pipeline: the sync is recorded in a fresh planner file.
fn plan(inventory: InventorySnapshot, account: AccountRecord) -> FoundryView {
    foundry_view(&plan_inputs(inventory, account), NOW)
}

fn plan_inputs(inventory: InventorySnapshot, account: AccountRecord) -> app_core::PlanInputs {
    let dir = tempfile::tempdir().unwrap();
    let mut core = AppCore::in_memory().unwrap();
    core.open_planner(dir.path()).unwrap();
    record(
        &mut core,
        &SnapshotMeta::fake("build").unwrap(),
        &inventory,
        &account,
    )
    .unwrap();
    core.set_item_graph(graph());
    core.plan_inputs().expect("plan inputs")
}

/// Main blueprint, Chassis and Neuroptics built, five Orokin Cells; Systems as given.
fn frame_with(systems: InventoryEntry, plastids: u32) -> InventorySnapshot {
    snapshot(vec![
        entry(
            &format!("{WF}TestPrimeBlueprint"),
            Category::Blueprint,
            1,
            Some(0),
        ),
        entry(
            &format!("{WF}TestPrimeChassisComponent"),
            Category::PrimePart,
            1,
            None,
        ),
        entry(
            &format!("{WF}TestPrimeHelmetComponent"),
            Category::PrimePart,
            1,
            None,
        ),
        systems,
        entry(CELL, Category::Resource, 5, None),
        entry(PLASTIDS, Category::Resource, plastids, None),
        entry(FORMA_BP, Category::Blueprint, 1, Some(0)),
    ])
}

fn account(builds: Vec<FoundryBuild>, credits: u64) -> AccountRecord {
    AccountRecord {
        foundry_builds: Some(builds),
        currencies: Currencies {
            credits: Some(credits),
            ..Currencies::default()
        },
        ..AccountRecord::default()
    }
}

#[test]
fn overlay_shows_finished_builds_at_the_deadline_without_another_sync() {
    let built = entry(
        &format!("{WF}TestPrimeSystemsComponent"),
        Category::PrimePart,
        1,
        None,
    );
    let inputs = plan_inputs(
        frame_with(built, 0),
        account(
            vec![
                FoundryBuild {
                    recipe: FORMA_BP.into(),
                    completes_at_ms: Some(NOW + 1_000),
                },
                FoundryBuild {
                    recipe: format!("{WF}TestPrimeHelmetBlueprint"),
                    completes_at_ms: None,
                },
            ],
            100_000,
        ),
    );
    let now = NOW as f64 / 1_000.0;
    let plan = inputs.overlay_plan(NOW);
    let mut d = Director::new(plan.clone(), None);
    let mut log = LogContext::new();
    for line in
        include_str!("../../overlay-contexts/tests/fixtures/eelog_client_fissure.log").lines()
    {
        for event in log.feed(line) {
            if event.kind == EventKind::FoundryOpen {
                d.on_event(&event, log.state(), now);
                let before = d.card(log.state(), now).unwrap();
                assert_eq!(before.kind, CardKind::Foundry);
                assert!(before.row("READY").is_none());
                assert_eq!(before.row("BUILD NOW").unwrap().text(), "Test Prime");
                let after = d.card(log.state(), now + 1.0).unwrap();
                assert_eq!(after.row("READY").unwrap().text(), "Forma");

                let mut orbiter = Director::new(plan, None);
                // Keep the existing Orbiter sync trigger; time passes without updating the plan.
                orbiter.on_event(
                    &Event {
                        kind: EventKind::InventorySync,
                        ..event
                    },
                    log.state(),
                    now - 91.0,
                );
                let before = orbiter.card(log.state(), now).unwrap();
                assert_eq!(before.kind, CardKind::Orbiter);
                assert!(before.text().contains("Build Test Prime"));
                assert!(!before.text().contains("Forma"));
                let after = orbiter.card(log.state(), now + 1.0).unwrap();
                assert!(after.text().contains("Ready: Forma · build Test Prime"));
                return;
            }
        }
    }
    panic!("fixture did not open the Foundry");
}

#[test]
fn a_set_waits_on_its_part_with_the_time_f3_recorded() {
    let systems_bp = format!("{WF}TestPrimeSystemsBlueprint");
    let c = frame_with(entry(&systems_bp, Category::PrimePart, 0, Some(1)), 0);
    let acc = account(
        vec![FoundryBuild {
            recipe: systems_bp.clone(),
            completes_at_ms: Some(NOW + HOUR),
        }],
        1_000_000,
    );
    let v = plan(c, acc);
    assert!(v.available && v.builds_known);
    assert!(v.ready.is_empty() && v.blocked.is_empty());
    let w = &v.waiting[0];
    assert_eq!(w.path, FRAME);
    assert!(w.start.is_empty(), "the frame can't start before Systems");
    assert_eq!(w.awaiting[0].recipe, systems_bp);
    assert_eq!(w.awaiting[0].completes_at_ms, Some(NOW + HOUR));
    assert_eq!(foundry::orbiter_line(&v, NOW), None);
    assert!(
        foundry::orbiter_line(&v, NOW + HOUR)
            .is_some_and(|line| line.starts_with("Ready:") && line.contains("Systems"))
    );
}

#[test]
fn every_part_built_is_ready_and_credits_from_f3_can_block_it() {
    let built = entry(
        &format!("{WF}TestPrimeSystemsComponent"),
        Category::PrimePart,
        1,
        None,
    );
    let rich = plan(frame_with(built.clone(), 0), account(Vec::new(), 100_000));
    // A held Forma blueprint is buildable too, but only masterable goals are planned.
    assert_eq!(rich.ready.len(), 1, "{:?}", rich.ready);
    assert_eq!(rich.ready[0].credits_needed, 25_000);
    let start: Vec<_> = rich.ready[0]
        .start
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(start, vec!["Test Prime"]);
    assert_eq!(
        foundry::orbiter_line(&rich, NOW).as_deref(),
        Some("Build Test Prime")
    );

    let poor = plan(frame_with(built, 0), account(Vec::new(), 10_000));
    assert!(poor.ready.is_empty());
    assert_eq!(poor.blocked[0].credits_short, Some(15_000));
}

#[test]
fn a_sub_build_short_on_resources_gets_f6_routes_and_a_mission_plan() {
    // Systems is held only as a blueprint: its recipe needs 100 Plastids, 40 are held.
    let bp = entry(
        &format!("{WF}TestPrimeSystemsBlueprint"),
        Category::PrimePart,
        1,
        Some(0),
    );
    let v = plan(frame_with(bp, 40), account(Vec::new(), 1_000_000));
    let blocked = &v.blocked[0];
    assert_eq!(blocked.credits_needed, 25_000 + 15_000);
    let short: Vec<_> = blocked
        .short
        .iter()
        .map(|s| (s.path.as_str(), s.needed, s.held))
        .collect();
    assert_eq!(short, vec![(PLASTIDS, 100, 40)]);
    let s = &v.shortfall[0];
    assert_eq!((s.path.as_str(), s.short), (PLASTIDS, 60));
    assert!(
        s.farm.as_deref().is_some_and(|f| f.contains("Titan")),
        "{:?}",
        s.farm
    );
    // 50% × 50 Plastids per run: 25 expected, so three runs cover 60 in full.
    let m = v.missions.as_ref().expect("mission plan");
    assert_eq!(m.runs.len(), 1);
    assert!(
        m.runs[0].label.contains("Saturn/Titan"),
        "{}",
        m.runs[0].label
    );
    assert_eq!(m.runs[0].count, 3);
    assert_eq!(m.covers[0].path, PLASTIDS);
    assert_eq!(m.unblocks[0].path, FRAME);
}

#[test]
fn without_a_recorded_sync_builds_and_wallet_stay_unknown() {
    let bp = entry(
        &format!("{WF}TestPrimeSystemsBlueprint"),
        Category::PrimePart,
        1,
        Some(0),
    );
    // A sync whose account fields were not read: builds and wallet unknown.
    let v = plan(frame_with(bp, 1000), AccountRecord::default());
    assert!(v.available);
    assert!(!v.builds_known);
    assert_eq!(
        v.ready[0].credits_short, None,
        "an unknown wallet doesn't block"
    );
    assert_eq!(v.credits.as_ref().and_then(|c| c.held), None);
}

#[test]
fn the_planner_view_carries_the_foundry_once_the_plan_inputs_exist() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = AppCore::in_memory().unwrap();
    let json = |core: &AppCore| serde_json::to_value(core.planner_view().unwrap()).unwrap();
    assert_eq!(
        json(&core)["foundry"]["available"],
        false,
        "no planner file"
    );
    core.open_planner(dir.path()).unwrap();
    core.set_item_graph(graph());
    assert_eq!(json(&core)["foundry"]["available"], false, "no sync");
    let built = entry(
        &format!("{WF}TestPrimeSystemsComponent"),
        Category::PrimePart,
        1,
        None,
    );
    record(
        &mut core,
        &SnapshotMeta::fake("build").unwrap(),
        &frame_with(built, 0),
        &account(Vec::new(), 100_000),
    )
    .unwrap();
    let view = json(&core);
    assert_eq!(view["foundry"]["available"], true);
    assert_eq!(view["foundry"]["ready"][0]["path"], FRAME);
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
