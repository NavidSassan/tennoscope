//! The Mastery tab's F11 report: the latest sync AppCore stored in the planner file, priced
//! against F1's item graph. It reads what the app already holds, never the game or the network,
//! and never polls: the tab asks again after a sync or a mode change.
//!
//! F11's lowest mode is Full: every input comes from the inventory endpoint, which only Full mode
//! reads (requirements.md, ground rules and data sources). Below Full the report stays hidden,
//! even when an older Full-mode sync is stored.

use std::sync::Arc;

use app_core::{MasteryInputs, PlanUnavailable, mastery_report};
use progression::Progression;
use serde::Serialize;
use tauri::State;

use crate::SharedRuntime;

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MasteryReport {
    /// The access mode doesn't read the inventory, so F11 stays hidden.
    NeedsFull,
    /// The planner file didn't open; the Planner freshness row says why.
    NoPlannerFile,
    /// The planner file is open but couldn't be read; a restart or the next sync may fix it.
    PlannerUnreadable,
    /// Nothing stored yet: there is nothing to report, which is not zero.
    NoSync,
    /// F1's item graph is still loading, or failed to.
    NoGraph,
    /// Always a stored read, never a fresh sync: F11 doesn't sync. The tab states its age.
    Ready {
        /// When the reported sync was read from the game, in Unix seconds.
        observed_at: i64,
        report: Box<Progression>,
    },
}

/// `reads_inventory` is asked before and again after the report is built: the mode can drop below
/// Full meanwhile, and only what it allows at the end may be returned.
pub fn report(
    reads_inventory: impl Fn() -> bool,
    inputs: impl FnOnce() -> Result<MasteryInputs, PlanUnavailable>,
) -> MasteryReport {
    if !reads_inventory() {
        return MasteryReport::NeedsFull;
    }
    let report = match inputs() {
        Err(PlanUnavailable::NoPlannerFile) => MasteryReport::NoPlannerFile,
        Err(PlanUnavailable::NoSync) => MasteryReport::NoSync,
        Err(PlanUnavailable::PlannerUnreadable) => MasteryReport::PlannerUnreadable,
        Err(PlanUnavailable::NoGraph) => MasteryReport::NoGraph,
        Ok(inputs) => MasteryReport::Ready {
            observed_at: inputs.sync.info.observed_at,
            report: Box::new(mastery_report(&inputs)),
        },
    };
    if !reads_inventory() {
        return MasteryReport::NeedsFull;
    }
    report
}

#[tauri::command]
pub async fn get_mastery_report(state: State<'_, SharedRuntime>) -> Result<MasteryReport, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        // The lock is held to check the mode and to take the inputs, never while the report is
        // built from them.
        let reads_inventory = || {
            shared.lock().is_ok_and(|runtime| {
                crate::report_access_policy(&runtime.setup, &runtime.transition).acquire_inventory
            })
        };
        let inputs = || {
            shared
                .lock()
                .map_err(|_| PlanUnavailable::NoPlannerFile)?
                .core
                .mastery_inputs()
        };
        report(reads_inventory, inputs)
    })
    .await
    .map_err(|_| "mastery report task failed".to_owned())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;

    use super::*;
    use app_core::AppCore;
    use app_core::planner_state::AccountRecord;
    use item_graph::{Exports, ItemGraph};
    use local_store::SnapshotMeta;
    use progression::GearState;
    use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

    const GARUDA: &str = "/Lotus/Powersuits/Garuda/Garuda";

    /// An app that stored one Full-mode sync and has F1's fixture graph.
    fn synced_core(dir: &Path) -> AppCore {
        let fixture = |name: &str| {
            std::fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../crates/item-graph/tests/fixtures")
                    .join(name),
            )
            .unwrap()
        };
        let mut core = AppCore::in_memory().unwrap();
        core.open_planner(dir).unwrap();
        let garuda =
            CatalogItem::new(ItemId::new(GARUDA).unwrap(), "Garuda", Category::Frame).unwrap();
        let inventory =
            InventorySnapshot::coherent(vec![InventoryEntry::new(garuda, 1).with_mastered(true)])
                .unwrap();
        core.planner_mut()
            .unwrap()
            .record_sync(&app_core::planner_state::SyncRecord {
                sync_id: app_core::planner_state::SyncId::fresh(),
                audit_rowid: None,
                meta: &SnapshotMeta::fake("build").unwrap(),
                inventory: &inventory,
                account: &AccountRecord::default(),
            })
            .unwrap();
        core.set_item_graph(Arc::new(
            ItemGraph::from_exports(Exports {
                catalog: &fixture("fixture-catalog.json"),
                relics: &fixture("fixture-relics.json"),
                recipes: None,
                drop_tables: None,
            })
            .unwrap(),
        ));
        core
    }

    #[test]
    fn under_full_a_stored_sync_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let core = synced_core(dir.path());
        let MasteryReport::Ready {
            observed_at,
            report,
        } = report(|| true, || core.mastery_inputs())
        else {
            panic!("a stored sync is reported under Full");
        };
        assert_eq!(observed_at, 946_684_800);
        let garuda = report.gear.iter().find(|line| line.path == GARUDA).unwrap();
        assert_eq!(garuda.state, GearState::Mastered);
    }

    #[test]
    fn below_full_the_stored_sync_is_not_even_read() {
        let dir = tempfile::tempdir().unwrap();
        let core = synced_core(dir.path());
        let read = Cell::new(false);
        let hidden = report(
            || false,
            || {
                read.set(true);
                core.mastery_inputs()
            },
        );
        assert!(matches!(hidden, MasteryReport::NeedsFull));
        assert!(!read.get());
    }

    #[test]
    fn a_downgrade_while_the_report_is_built_hides_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = synced_core(dir.path());
        let checks = Cell::new(0);
        let full_until_the_report_is_built = || {
            checks.set(checks.get() + 1);
            checks.get() == 1
        };
        assert!(matches!(
            report(full_until_the_report_is_built, || core.mastery_inputs()),
            MasteryReport::NeedsFull
        ));
        assert_eq!(checks.get(), 2);
    }

    #[test]
    fn each_missing_input_is_named() {
        let core = AppCore::in_memory().unwrap();
        assert!(matches!(
            report(|| true, || core.mastery_inputs()),
            MasteryReport::NoPlannerFile
        ));
    }
}
