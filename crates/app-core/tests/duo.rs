//! F16 in the app: export my needs, import a partner's, and rank my relics by both, on F1's
//! fixture catalog through the same `plan_inputs` pipeline as the Planner tab.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use app_core::planner_state::{AccountRecord, Goal, ItemPath};
use app_core::{AppCore, DuoError, PlanUnavailable};
use duo_planner::{NeedList, NeedsError};
use item_graph::{Exports, ItemGraph};
use local_store::SnapshotMeta;
use serde_json::Value;
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const AXI_A5: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionMagNovaVaultBBronze";
const LITH_Q3: &str = "/Lotus/Types/Game/Projections/T1VoidProjectionStyanaxPrimeABronze";
const VASTO_BARREL: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/VastoPrimeBarrel";
const BRONCO_PRIME: &str = "/Lotus/Weapons/Tenno/Pistol/BroncoPrime";
const LOGIN: i64 = 1_796_582_749;

fn fixture_graph() -> Arc<ItemGraph> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../item-graph/tests/fixtures");
    let read = |name: &str| std::fs::read(dir.join(name)).expect(name);
    let (catalog, relics) = (read("fixture-catalog.json"), read("fixture-relics.json"));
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

/// One Axi A5 and one Lith Q3, both Intact, and a Vasto Prime Barrel.
fn inventory() -> InventorySnapshot {
    InventorySnapshot::coherent(vec![
        entry(AXI_A5, "Axi A5 Intact", Category::Relic, 1),
        entry(LITH_Q3, "Lith Q3 Intact", Category::Relic, 1),
        entry(VASTO_BARREL, "Vasto Prime Barrel", Category::PrimePart, 1),
    ])
    .expect("coherent")
}

/// A synced core with the graph loaded, its planner file in `dir`.
fn core(dir: &Path) -> AppCore {
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir).expect("planner");
    if core
        .planner()
        .expect("planner")
        .latest_sync()
        .expect("sync")
        .is_none()
    {
        let meta = SnapshotMeta::fake("synced").expect("meta");
        record(&mut core, &meta, &inventory(), &AccountRecord::default()).expect("recorded");
    }
    core.set_item_graph(fixture_graph());
    core
}

/// A player whose only goal is the Bronco Prime: of the two relics, only Lith Q3 drops a part.
fn bronco_player(dir: &Path) -> AppCore {
    let mut core = core(dir);
    let goal = Goal::Target {
        item: ItemPath::new(BRONCO_PRIME).expect("path"),
    };
    let view = serde_json::to_value(core.add_planner_goal(goal).expect("added")).expect("json");
    let id = serde_json::from_value(view["goals"][1]["id"].clone()).expect("id");
    core.move_planner_goal(id, 0).expect("moved");
    core
}

fn relic<'a>(view: &'a Value, path: &str) -> Option<&'a Value> {
    view["relics"]
        .as_array()
        .expect("relics")
        .iter()
        .find(|relic| relic["path"] == path)
}

struct Dirs(tempfile::TempDir, tempfile::TempDir);

impl Dirs {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap())
    }
    fn me(&self) -> PathBuf {
        self.0.path().to_owned()
    }
    fn partner(&self) -> PathBuf {
        self.1.path().to_owned()
    }
}

#[test]
fn the_export_is_my_goals_part_paths_and_nothing_else() {
    let dirs = Dirs::new();
    let partner = bronco_player(&dirs.partner());
    let text = partner.duo_export().expect("export");

    let file: Value = serde_json::from_str(&text).expect("json");
    let mut keys: Vec<_> = file.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["format", "parts", "version"]);
    let graph = fixture_graph();
    let needs = NeedList::import(&text, |path| graph.name_of(path).is_some()).expect("valid");
    let wants = partner.plan_inputs().expect("inputs").wants;
    let mut expected: Vec<&str> = wants.iter().map(|(path, _)| path).collect();
    expected.sort_unstable();
    assert_eq!(needs.parts().collect::<Vec<_>>(), expected);
    assert!(
        needs.parts().all(|path| path.contains("Bronco")),
        "{:?}",
        needs.parts().collect::<Vec<_>>()
    );
}

/// Relics drop a Warframe part as its `…Blueprint`, which WFCD's catalog lists only as the
/// `…Component`. On the real account 142 of 1,032 wanted paths had that shape and the export
/// failed on the first one.
#[test]
fn a_warframe_goal_exports_its_part_blueprints_and_they_import() {
    const GARUDA_PRIME: &str = "/Lotus/Powersuits/Garuda/GarudaPrime";
    const CHASSIS_BLUEPRINT: &str =
        "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint";
    let dirs = Dirs::new();
    let mut partner = core(&dirs.partner());
    let goal = Goal::Target {
        item: ItemPath::new(GARUDA_PRIME).expect("path"),
    };
    partner.add_planner_goal(goal).expect("added");
    let text = partner.duo_export().expect("export");
    let file: Value = serde_json::from_str(&text).expect("json");
    let parts: Vec<&str> = file["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(parts.contains(&CHASSIS_BLUEPRINT), "{parts:?}");

    let mut me = core(&dirs.me());
    me.duo_import(&text, LOGIN).expect("import");
}

#[test]
fn an_imported_partner_ranks_with_me_and_survives_a_restart() {
    let dirs = Dirs::new();
    let text = bronco_player(&dirs.partner()).duo_export().expect("export");

    let mut me = core(&dirs.me());
    let alone = serde_json::to_value(me.duo_view().expect("view")).expect("json");
    assert_eq!(alone["partner"], Value::Null);
    assert_eq!(alone["relics"], serde_json::json!([]));

    me.duo_import(&text, LOGIN).expect("imported");
    drop(me);
    let me = core(&dirs.me());
    let view = serde_json::to_value(me.duo_view().expect("view")).expect("json");
    assert_eq!(view["partner"]["imported_at"], LOGIN);
    assert!(view["partner"]["parts"].as_u64().unwrap() > 0);

    // Lith Q3 drops the partner's Bronco Prime part; Axi A5 drops only parts I need.
    let lith = relic(&view, LITH_Q3).expect("Lith Q3 ranked");
    assert!(lith["partner"].as_f64().unwrap() > 0.0);
    let bronco = lith["rewards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|reward| reward["path"].as_str().unwrap().contains("Bronco"))
        .expect("Bronco Prime reward listed");
    assert_eq!(bronco["partner"], true);
    let axi = relic(&view, AXI_A5).expect("Axi A5 ranked");
    assert_eq!(axi["partner"], 0.0);
    assert!(
        axi["rewards"]
            .as_array()
            .unwrap()
            .iter()
            .all(|reward| reward["partner"] == false && reward["mine"] == true)
    );
    // One card is proposed per player and relic, and only to a player who needs it.
    for relic in [lith, axi] {
        let rewards = relic["rewards"].as_array().unwrap();
        for (pick, need) in [("pick_mine", "mine"), ("pick_partner", "partner")] {
            let picked: Vec<_> = rewards.iter().filter(|r| r[pick] == true).collect();
            let needed = rewards.iter().any(|r| r[need] == true);
            assert_eq!(picked.len(), usize::from(needed), "{pick} on {relic}");
            assert!(picked.iter().all(|r| r[need] == true), "{pick} on {relic}");
        }
    }
    assert_eq!(bronco["pick_partner"], true);
    // Only rewards someone needs are listed: they are the cards to propose.
    assert!(
        lith["rewards"]
            .as_array()
            .unwrap()
            .iter()
            .all(|reward| { reward["mine"] == true || reward["partner"] == true })
    );
}

#[test]
fn a_bad_file_is_refused_and_the_earlier_partner_kept() {
    let dirs = Dirs::new();
    let text = bronco_player(&dirs.partner()).duo_export().expect("export");
    let mut me = core(&dirs.me());
    me.duo_import(&text, LOGIN).expect("imported");

    let handle = r#"{"format":"tennoscope-duo-needs","version":1,"parts":["/Lotus/TestTenno"]}"#;
    let err = me.duo_import(handle, LOGIN + 60).unwrap_err();
    assert_eq!(err, DuoError::Needs(NeedsError::UnknownPath { index: 0 }));
    assert!(!err.to_string().contains("TestTenno"));
    assert_eq!(
        me.duo_import("not json", LOGIN + 60)
            .unwrap_err()
            .to_string(),
        "the needs file is not valid JSON (line 1, column 2)"
    );

    let view = serde_json::to_value(me.duo_view().expect("view")).expect("json");
    assert_eq!(view["partner"]["imported_at"], LOGIN);
}

#[test]
fn clearing_forgets_the_partner() {
    let dirs = Dirs::new();
    let text = bronco_player(&dirs.partner()).duo_export().expect("export");
    let mut me = core(&dirs.me());
    me.duo_import(&text, LOGIN).expect("imported");
    let view = serde_json::to_value(me.duo_clear().expect("cleared")).expect("json");
    assert_eq!(view["partner"], Value::Null);
    assert_eq!(view["relics"], serde_json::json!([]));
}

#[test]
fn without_the_item_graph_nothing_is_exported_or_imported() {
    let dirs = Dirs::new();
    let mut me = AppCore::in_memory().expect("core");
    me.open_planner(&dirs.me()).expect("planner");
    let meta = SnapshotMeta::fake("synced").expect("meta");
    record(&mut me, &meta, &inventory(), &AccountRecord::default()).expect("recorded");
    assert_eq!(
        me.duo_export().unwrap_err(),
        DuoError::Unavailable(PlanUnavailable::NoGraph)
    );
    let file = r#"{"format":"tennoscope-duo-needs","version":1,"parts":[]}"#;
    assert_eq!(
        me.duo_import(file, LOGIN).unwrap_err(),
        DuoError::Unavailable(PlanUnavailable::NoGraph)
    );
    assert_eq!(me.planner().unwrap().partner_needs().unwrap(), None);
}

#[test]
fn an_import_before_the_first_sync_is_refused_without_saving_the_partner() {
    let dirs = Dirs::new();
    let mut me = AppCore::in_memory().expect("core");
    me.open_planner(&dirs.me()).expect("planner");
    me.set_item_graph(fixture_graph());
    let file = r#"{"format":"tennoscope-duo-needs","version":1,"parts":[]}"#;
    // No sync, so nothing can be ranked: the refusal must not follow a write.
    assert_eq!(
        me.duo_import(file, LOGIN).unwrap_err(),
        DuoError::Unavailable(PlanUnavailable::NoSync)
    );
    assert_eq!(me.planner().unwrap().partner_needs().unwrap(), None);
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
