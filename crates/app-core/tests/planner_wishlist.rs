//! F17 through the app's own path: the tab's commands with the tab's JSON shapes, on a real
//! planner file that is reopened between steps.

use app_core::AppCore;
use serde_json::{Value, json};
use wishlist::ItemState;

fn open(dir: &std::path::Path) -> AppCore {
    let mut core = AppCore::in_memory().expect("in-memory core");
    core.open_planner(dir).expect("planner file opens");
    core
}

fn view(core: &AppCore) -> Value {
    serde_json::to_value(core.planner_view().expect("planner view")).expect("serialises")
}

fn kinds(view: &Value) -> Vec<String> {
    view["goals"]
        .as_array()
        .expect("goals")
        .iter()
        .map(|entry| entry["goal"]["kind"].as_str().expect("kind").to_owned())
        .collect()
}

#[test]
fn a_fresh_planner_file_keeps_the_g1_default() {
    let dir = tempfile::tempdir().expect("temp dir");
    let view = view(&open(dir.path()));
    assert_eq!(kinds(&view), ["completion"]);
    assert_eq!(
        view["settings"],
        json!({ "sources": "everything", "scoring": "chance", "economy": "both" })
    );
    // Without the plan's inputs the section says so instead of showing an empty ranking.
    assert_eq!(view["wishlist"]["available"], false);
    assert_eq!(view["wishlist"]["active"], false);
}

#[test]
fn g4_and_its_currency_are_chosen_in_the_tab_and_survive_reopening() {
    let dir = tempfile::tempdir().expect("temp dir");
    {
        let mut core = open(dir.path());
        let goal =
            serde_json::from_value(json!({ "kind": "max_value" })).expect("tab's goal shape");
        core.add_planner_goal(goal).expect("G4 added");
        let economy = serde_json::from_value(json!("ducats")).expect("tab's economy shape");
        let after = serde_json::to_value(core.set_planner_economy(economy).expect("saved"))
            .expect("serialises");
        assert_eq!(after["settings"]["economy"], "ducats");
        // A second G4 is the same goal: F3 refuses it, so the list never ranks twice for it.
        let again = serde_json::from_value(json!({ "kind": "max_value" })).expect("goal");
        assert!(core.add_planner_goal(again).is_err());
    }
    let view = view(&open(dir.path()));
    assert_eq!(kinds(&view), ["completion", "max_value"]);
    assert_eq!(view["settings"]["economy"], "ducats");
    assert_eq!(view["settings"]["scoring"], "chance");
}

#[test]
fn a_finished_target_is_pruned_from_the_file_and_stays_gone() {
    let dir = tempfile::tempdir().expect("temp dir");
    {
        let mut core = open(dir.path());
        for goal in [
            json!({ "kind": "target", "item": "/Lotus/Done" }),
            json!({ "kind": "target", "item": "/Lotus/Building" }),
            json!({ "kind": "next_of_type", "gear": "primary" }),
        ] {
            core.add_planner_goal(serde_json::from_value(goal).expect("goal"))
                .expect("added");
        }
        let state = |path: &str| match path {
            "/Lotus/Done" => Some(ItemState::Mastered),
            "/Lotus/Building" => Some(ItemState::Building),
            _ => None,
        };
        assert_eq!(core.prune_finished_goals(state).expect("pruned").len(), 1);
        assert!(core.prune_finished_goals(state).expect("pruned").is_empty());
    }
    let view = view(&open(dir.path()));
    assert_eq!(kinds(&view), ["completion", "target", "next_of_type"]);
    assert_eq!(view["goals"][1]["goal"]["item"], "/Lotus/Building");
}

#[test]
fn pruning_without_the_planner_file_does_nothing() {
    let mut core = AppCore::in_memory().expect("in-memory core");
    assert!(
        core.prune_finished_goals(|_| Some(ItemState::Built))
            .expect("no-op")
            .is_empty()
    );
}

// ---- On F1's fixture graph, through a recorded sync ----------------------------------------------

mod synced {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use app_core::AppCore;
    use app_core::planner_state::{Goal, ItemPath};
    use item_graph::{Exports, ItemGraph};
    use local_store::SnapshotMeta;
    use serde_json::Value;
    use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

    const AXI_A5: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionMagNovaVaultBBronze";
    const LITH_Q3: &str = "/Lotus/Types/Game/Projections/T1VoidProjectionStyanaxPrimeABronze";
    const BRONCO_PRIME: &str = "/Lotus/Weapons/Tenno/Pistol/BroncoPrime";

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../item-graph/tests/fixtures")
            .join(name)
    }

    fn graph() -> Arc<ItemGraph> {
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

    fn entry(path: &str, name: &str, category: Category) -> InventoryEntry {
        InventoryEntry::new(
            CatalogItem::new(ItemId::new(path).expect("id"), name, category).expect("item"),
            1,
        )
    }

    /// Two relics and a built Bronco Prime.
    fn inventory() -> InventorySnapshot {
        InventorySnapshot::coherent(vec![
            entry(AXI_A5, "Axi A5 Intact", Category::Relic),
            entry(LITH_Q3, "Lith Q3 Intact", Category::Relic),
            entry(BRONCO_PRIME, "Bronco Prime", Category::Weapon),
        ])
        .expect("coherent")
    }

    fn view(core: &AppCore) -> Value {
        serde_json::to_value(core.planner_view().expect("view")).expect("serialises")
    }

    fn sync(core: &mut AppCore) {
        let meta = SnapshotMeta::fake("synced").expect("meta");
        // Through F2's production entry point, which is where finished targets are pruned.
        let result = warframe_acquisition::AcquisitionResult::new(
            inventory(),
            warframe_acquisition::AcquisitionHealth::successful(),
        )
        .expect("result");
        core.record_planner_sync(&result, &meta, 1)
            .expect("recorded");
    }

    #[test]
    fn a_sync_prunes_a_built_target_and_the_wishlist_ranks_for_what_is_left() {
        let dir = tempfile::tempdir().expect("dir");
        {
            let mut core = AppCore::in_memory().expect("core");
            core.open_planner(dir.path()).expect("planner");
            core.set_item_graph(graph());
            let bronco = Goal::Target {
                item: ItemPath::new(BRONCO_PRIME).expect("path"),
            };
            core.add_planner_goal(bronco).expect("pinned");
            core.add_planner_goal(Goal::MaxValue).expect("G4");
            // No sync yet: nothing to plan from, so the section says so.
            assert_eq!(view(&core)["wishlist"]["available"], false);

            // The sync holds a built Bronco Prime: its target is finished and leaves the file.
            sync(&mut core);
            let view = view(&core);
            let kinds: Vec<&str> = view["goals"]
                .as_array()
                .expect("goals")
                .iter()
                .map(|entry| entry["goal"]["kind"].as_str().expect("kind"))
                .collect();
            assert_eq!(kinds, ["completion", "max_value"]);

            let wishlist = &view["wishlist"];
            assert_eq!(wishlist["available"], true);
            assert_eq!(wishlist["active"], true);
            assert_eq!(
                wishlist["goals"],
                serde_json::json!([{ "kind": "max_value" }, { "kind": "completion" }])
            );
            let relics = wishlist["relics"].as_array().expect("relics");
            assert!(!relics.is_empty(), "held relics serve G4 or G1");
            for relic in relics {
                assert_eq!(relic["scores"].as_array().expect("scores").len(), 2);
                assert!(relic["serves"].as_u64().expect("serves") < 2);
            }
        }
        // Reopened: the pruned target stays gone.
        let mut core = AppCore::in_memory().expect("core");
        core.open_planner(dir.path()).expect("planner");
        let kinds: Vec<String> = view(&core)["goals"]
            .as_array()
            .expect("goals")
            .iter()
            .map(|entry| entry["goal"]["kind"].as_str().expect("kind").to_owned())
            .collect();
        assert_eq!(kinds, ["completion", "max_value"]);
    }

    #[test]
    fn g1_alone_keeps_f5s_ranking_on_screen() {
        let dir = tempfile::tempdir().expect("dir");
        let mut core = AppCore::in_memory().expect("core");
        core.open_planner(dir.path()).expect("planner");
        core.set_item_graph(graph());
        sync(&mut core);
        let wishlist = &view(&core)["wishlist"];
        assert_eq!(wishlist["available"], true);
        assert_eq!(wishlist["active"], false);
        assert_eq!(
            wishlist["goals"],
            serde_json::json!([{ "kind": "completion" }])
        );
    }
}
