//! The Planner tab's view model (F7).
//!
//! The tab lays out what four engines compute: goals and settings from the planner state (F3),
//! sets from the completion engine (F4), relics and refining from the relic planner (F5) and
//! routes from the source planner (F6). Its JSON shape is pinned by
//! `app/src/planner.fixture.json`, which the tab's own tests render. Until an engine is wired in,
//! its section says `available: false` and holds no rows, so the tab can say so rather than show
//! an empty plan as if it were a finished one.

use serde::Serialize;

use crate::{AppCore, AppError, BackendHealth};

/// A row type with no values, standing in for an engine's row until that engine is wired in.
/// An empty list of it is the only thing a section can hold, which is the point.
#[derive(Clone, Copy, Debug, Serialize)]
pub enum Pending {}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Goal {
    Completion,
}

#[derive(Clone, Debug, Serialize)]
pub struct GoalEntry {
    id: i64,
    goal: Goal,
    /// The target item's display name; only a target goal has one.
    target_name: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sources {
    Everything,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scoring {
    Chance,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlannerSettings {
    sources: Sources,
    scoring: Scoring,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceId {
    Inventory,
    Catalog,
    PublicExport,
    DropTables,
    Prices,
    Market,
    Worldstate,
    Wiki,
}

/// When one data source was last read, in the shape of a health row.
#[derive(Clone, Debug, Serialize)]
pub struct SourceFreshness {
    source: SourceId,
    #[serde(flatten)]
    health: BackendHealth,
}

#[derive(Clone, Debug, Serialize)]
pub struct SetsView {
    available: bool,
    sets: Vec<Pending>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelicsView {
    available: bool,
    relics: Vec<Pending>,
    farm: Vec<Pending>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RefiningView {
    available: bool,
    traces_held: Option<u32>,
    traces_planned: u32,
    relics: Vec<Pending>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RoutesView {
    available: bool,
    items: Vec<Pending>,
    no_source: Vec<Pending>,
    hidden_by_sources: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlannerView {
    /// Whether the planner's own file (F3) is open, so goals and settings can be changed. Until it
    /// is, the tab shows the defaults and disables every control that would write them.
    goals_available: bool,
    goals: Vec<GoalEntry>,
    settings: PlannerSettings,
    freshness: Vec<SourceFreshness>,
    sets: SetsView,
    relics: RelicsView,
    refining: RefiningView,
    routes: RoutesView,
}

impl AppCore {
    pub fn planner_view(&self) -> Result<PlannerView, AppError> {
        Ok(PlannerView {
            goals_available: false,
            // A planner file that has never been written plans for game completion (F3).
            goals: vec![GoalEntry {
                id: 1,
                goal: Goal::Completion,
                target_name: None,
            }],
            settings: PlannerSettings {
                sources: Sources::Everything,
                scoring: Scoring::Chance,
            },
            freshness: self.planner_freshness()?,
            sets: SetsView {
                available: false,
                sets: Vec::new(),
            },
            relics: RelicsView {
                available: false,
                relics: Vec::new(),
                farm: Vec::new(),
            },
            refining: RefiningView {
                available: false,
                traces_held: None,
                traces_planned: 0,
                relics: Vec::new(),
            },
            routes: RoutesView {
                available: false,
                items: Vec::new(),
                no_source: Vec::new(),
                hidden_by_sources: 0,
            },
        })
    }

    /// One row per source the plan reads, in a fixed order. Rows that already exist on the
    /// Diagnostics page are reused as they are, so the two pages can't disagree about a source.
    fn planner_freshness(&self) -> Result<Vec<SourceFreshness>, AppError> {
        let inventory = match self.latest_snapshot_meta()? {
            Some(meta) => BackendHealth::inventory_sync(&meta)?,
            None => BackendHealth::idle("No inventory synced yet", None)?,
        };
        let row = |source, health| SourceFreshness { source, health };
        Ok(vec![
            row(SourceId::Inventory, inventory),
            row(SourceId::Catalog, self.health.catalog.clone()),
            row(
                SourceId::PublicExport,
                BackendHealth::idle("DE's Public Export is not read yet", None)?,
            ),
            // F1 reads vaulted status and drops from the official drop tables; its
            // `item_graph_freshness` fills this row and the Public Export one once it merges.
            row(
                SourceId::DropTables,
                BackendHealth::idle("The official drop tables are not read yet", None)?,
            ),
            row(SourceId::Prices, self.health.collection_prices.clone()),
            // Not the `market` health row: that one describes the reward overlay's last price
            // request, not the order prices a route quotes. F6's price cache will own this row.
            row(
                SourceId::Market,
                BackendHealth::idle("Live order prices for routes are not read yet", None)?,
            ),
            row(
                SourceId::Worldstate,
                BackendHealth::idle("The live worldstate is not read yet", None)?,
            ),
            row(
                SourceId::Wiki,
                BackendHealth::idle("No wiki pages are cached yet", None)?,
            ),
        ])
    }
}
