//! F11's report from the app's own pipeline: an inventory refresh, the copy AppCore stores in the
//! planner file, and the report priced against F1's item graph. The inputs are taken under the
//! app's lock and the report is computed from them after it, so the two halves are tested apart.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use app_core::{AppCore, PlanUnavailable, mastery_report};
use item_graph::{Exports, ItemGraph};
use local_store::SnapshotMeta;
use progression::GearState;
use warframe_acquisition::{AcquisitionHealth, AcquisitionResult};
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const GARUDA: &str = "/Lotus/Powersuits/Garuda/Garuda";
const GARA: &str = "/Lotus/Powersuits/Glass/Glass";
const BRONCO_PRIME: &str = "/Lotus/Weapons/Tenno/Pistol/BroncoPrime";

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

fn gear(path: &str, name: &str, category: Category) -> InventoryEntry {
    InventoryEntry::new(
        CatalogItem::new(ItemId::new(path).expect("id"), name, category).expect("item"),
        1,
    )
}

#[test]
fn an_inventory_refresh_reads_back_as_the_mastery_report() {
    let mut core = AppCore::in_memory().expect("core");
    assert_eq!(
        core.mastery_inputs().err(),
        Some(PlanUnavailable::NoPlannerFile)
    );
    let dir = tempfile::tempdir().expect("dir");
    core.open_planner(dir.path()).expect("planner");
    core.set_item_graph(fixture_graph());
    assert_eq!(core.mastery_inputs().err(), Some(PlanUnavailable::NoSync));

    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    let inventory = InventorySnapshot::coherent(vec![
        gear(GARUDA, "Garuda", Category::Frame).with_mastered(true),
        gear(GARA, "Gara", Category::Frame),
    ])
    .expect("coherent");
    let refresh =
        AcquisitionResult::new(inventory, AcquisitionHealth::successful()).expect("result");
    let meta = SnapshotMeta::fake("synced").expect("meta");
    core.finish_inventory_refresh(Ok((refresh, meta)), None)
        .expect("refreshed");
    assert_eq!(core.mastery_inputs().err(), Some(PlanUnavailable::NoGraph));

    core.set_item_graph(fixture_graph());
    let inputs = core.mastery_inputs().expect("inputs");
    assert_eq!(inputs.sync.info.observed_at, 946_684_800); // SnapshotMeta::fake's 2000-01-01
    let report = mastery_report(&inputs);
    // The refresh stores no account fields yet (F2 maps them later): the rank is unknown, not 0.
    assert_eq!(report.rank.rank, None);
    let state = |path: &str| {
        report
            .gear
            .iter()
            .find(|line| line.path == path)
            .map(|line| line.state)
    };
    assert_eq!(state(GARUDA), Some(GearState::Mastered));
    assert_eq!(state(GARA), Some(GearState::Leveling));
    // In the graph's catalog and never held: listed as missing, not left out.
    assert_eq!(state(BRONCO_PRIME), Some(GearState::Missing));
    // A Secondary pays 3,000 (cap 30 × 100); a frame 6,000. Both come from the graph's items.
    let xp = |path: &str| {
        report
            .gear
            .iter()
            .find(|line| line.path == path)
            .unwrap()
            .xp
    };
    assert_eq!((xp(GARA), xp(BRONCO_PRIME)), (6_000, 3_000));
}

#[test]
fn the_mastery_report_keeps_stored_helminth_resources_when_subsumption_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = AppCore::in_memory().unwrap();
    core.open_planner(dir.path()).unwrap();
    core.set_item_graph(fixture_graph());
    let path = "/Lotus/Types/Items/InfestedFoundry/HelminthBile";
    let inventory = InventorySnapshot::coherent(vec![gear(GARA, "Gara", Category::Frame)]).unwrap();
    let refresh = AcquisitionResult::new(inventory, AcquisitionHealth::successful())
        .unwrap()
        .with_account(warframe_domain::AccountProgress {
            helminth: Some(warframe_domain::Helminth {
                resources: Some([(path.to_owned(), 0)].into()),
                ..Default::default()
            }),
            ..Default::default()
        });
    core.finish_inventory_refresh(Ok((refresh, SnapshotMeta::fake("synced").unwrap())), None)
        .unwrap();

    let report = mastery_report(&core.mastery_inputs().unwrap());
    assert!(report.helminth.is_none());
    let resources = report.helminth_resources.unwrap();
    assert_eq!(resources.len(), 1);
    let bile = &resources[0];
    assert_eq!(
        (bile.path.as_str(), bile.name.as_str(), bile.amount),
        (path, "Bile", 0)
    );
}
