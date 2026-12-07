//! F11's mastery report from the shared inputs: the latest sync AppCore stored in the planner file,
//! priced against F1's item graph, whose items carry what F11's catalog needs. Taking the inputs is
//! cheap and happens under the app's lock; the report is computed from them after it.

use std::sync::Arc;

use item_graph::ItemGraph;
use planner_state::SyncView;
use progression::{Catalog, CatalogItem, Progression};

use crate::{AppCore, PlanUnavailable};

pub struct MasteryInputs {
    pub sync: SyncView,
    pub graph: Arc<ItemGraph>,
}

impl AppCore {
    /// The latest stored sync and the graph, or which of them is missing, as `plan_inputs`
    /// reports it. Nothing else of the plan pipeline is built.
    pub fn mastery_inputs(&self) -> Result<MasteryInputs, PlanUnavailable> {
        let planner = self
            .planner
            .as_ref()
            .ok_or(PlanUnavailable::NoPlannerFile)?;
        let graph = self.item_graph.clone().ok_or(PlanUnavailable::NoGraph)?;
        // A file that can't be read reports nothing, as an empty one does.
        let sync = planner
            .latest_sync()
            .ok()
            .flatten()
            .ok_or(PlanUnavailable::NoSync)?;
        Ok(MasteryInputs { sync, graph })
    }
}

pub fn mastery_report(inputs: &MasteryInputs) -> Progression {
    let catalog = Catalog::new(
        inputs
            .graph
            .items()
            .map(|item| CatalogItem {
                path: item.path.clone(),
                name: item.name.clone(),
                category: item.category.clone(),
                item_type: item.item_type.clone(),
                masterable: item.masterable,
                max_level_cap: item.max_level_cap,
                is_prime: item.is_prime,
                has_components: !item.components.is_empty(),
            })
            .collect(),
    );
    progression::from_sync(&catalog, &inputs.sync)
}
