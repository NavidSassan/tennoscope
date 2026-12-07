//! The Planner tab's view model (F7).
//!
//! The tab lays out what four engines compute: goals and settings from the planner state (F3),
//! sets from the completion engine (F4), relics and refining from the relic planner (F5) and
//! routes from the source planner (F6). Its JSON shape is pinned by
//! `app/src/planner.fixture.json`, which the tab's own tests render. Until an engine is wired in,
//! its section says `available: false` and holds no rows, so the tab can say so rather than show
//! an empty plan as if it were a finished one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use foundry::FoundryView;
use local_store::SnapshotMeta;
use planner_state::{
    CorrectionField, CorrectionValue, Economy, Goal, GoalId, ItemPath, PlannerState, Recorded,
    Scoring, Sources,
};
use serde::{Deserialize, Serialize};
use warframe_acquisition::AcquisitionResult;
use wishlist::{ItemState, PlanData, WishlistView};

use crate::PlanInputs;

use mods_planner::ModsView;

use crate::mods_view::{catalog_from_graph, mods_view};
use crate::plan_sections::{self, FarmRow, RankedRow, RefineRow, SetRow};
use crate::planner_sync::PendingSync;
use crate::{AppCore, AppError, BackendHealth, PlanUnavailable};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CountField {
    Owned,
    Building,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlannerItemEdit {
    Visibility {
        path: ItemPath,
        hidden: bool,
    },
    Count {
        path: ItemPath,
        field: CountField,
        count: Option<u32>,
    },
}

#[derive(Serialize)]
struct ItemCount {
    path: ItemPath,
    field: CountField,
    count: u32,
}

#[derive(Serialize)]
pub struct PlannerItemSettings {
    items: Vec<ItemChoice>,
    hidden: BTreeSet<ItemPath>,
    corrections: Vec<ItemCount>,
}

#[derive(Serialize)]
struct ItemChoice {
    path: String,
    name: String,
}

/// A stored goal's id, or the stand-in for the completion goal shown while F3's file isn't open.
/// Nothing can send the stand-in back: every control that would is disabled without the file.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(untagged)]
enum EntryId {
    Stored(GoalId),
    Placeholder(i64),
}

#[derive(Clone, Debug, Serialize)]
pub struct GoalEntry {
    id: EntryId,
    goal: Goal,
    /// The target item's display name; only a target goal has one, and only once the catalog
    /// knows the path.
    target_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlannerSettings {
    sources: Sources,
    scoring: Scoring,
    economy: Economy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceId {
    Inventory,
    /// F3's own file of goals, settings and per-sync snapshots.
    Planner,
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
    sets: Vec<SetRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelicsView {
    available: bool,
    relics: Vec<RankedRow>,
    farm: Vec<FarmRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RefiningView {
    available: bool,
    traces_held: Option<u32>,
    traces_planned: u32,
    relics: Vec<RefineRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlannerView {
    /// Why the sections are empty, so the tab can name the remedy (sync, wait for the graph).
    plan_unavailable: Option<PlanUnavailable>,
    /// Whether the planner's own file (F3) is open, so goals and settings can be changed. Until it
    /// is, the tab shows the defaults and disables every control that would write them.
    goals_available: bool,
    goals: Vec<GoalEntry>,
    settings: PlannerSettings,
    freshness: Vec<SourceFreshness>,
    sets: SetsView,
    relics: RelicsView,
    refining: RefiningView,
    routes: source_planner::RoutesView,
    /// F10, from the same plan inputs as every other view; `available: false` until they exist.
    foundry: FoundryView,
    /// F12: missing mods, equipped mods below max rank and arcane copies, from the same inputs.
    mods: ModsView,
    /// F17: the ranking for the whole goal list (G5) and for value per run (G4).
    wishlist: WishlistView,
}

impl PlannerView {
    /// States a source whose cache the shell owns, not the core: the worldstate behind the Now
    /// feed, DE's Public Export and the official drop tables. The row keeps its place.
    pub fn set_source(&mut self, source: SourceId, health: BackendHealth) {
        if let Some(row) = self.freshness.iter_mut().find(|row| row.source == source) {
            row.health = health;
        }
    }
}

impl AppCore {
    pub fn planner_view(&self) -> Result<PlannerView, AppError> {
        let (goals, settings) = match &self.planner {
            Some(planner) => (planner.goals()?, planner.settings()?),
            // Without the file the tab shows what a fresh one holds: game completion (F3).
            None => (Vec::new(), planner_state::Settings::default()),
        };
        let goals = if goals.is_empty() {
            vec![GoalEntry {
                id: EntryId::Placeholder(1),
                goal: Goal::Completion,
                target_name: None,
                hidden: None,
            }]
        } else {
            goals
                .into_iter()
                .map(|entry| GoalEntry {
                    target_name: self.target_name(&entry.goal),
                    hidden: matches!(&entry.goal, Goal::Target { item } if settings.hidden.contains(item)).then_some(true),
                    id: EntryId::Stored(entry.id),
                    goal: entry.goal,
                })
                .collect()
        };
        // One pipeline for every section; a missing input leaves them all unavailable together.
        let inputs = self.plan_inputs();
        Ok(PlannerView {
            plan_unavailable: inputs.as_ref().err().copied(),
            goals_available: self.planner.is_some(),
            goals,
            settings: PlannerSettings {
                sources: settings.sources,
                scoring: settings.scoring,
                economy: settings.economy,
            },
            freshness: self.planner_freshness(inputs.as_ref())?,
            sets: SetsView {
                available: inputs.is_ok(),
                sets: inputs.as_ref().map(plan_sections::sets).unwrap_or_default(),
            },
            relics: RelicsView {
                available: inputs.is_ok(),
                relics: inputs
                    .as_ref()
                    .map(plan_sections::relics)
                    .unwrap_or_default(),
                farm: inputs.as_ref().map(plan_sections::farm).unwrap_or_default(),
            },
            refining: match &inputs {
                Ok(inputs) => RefiningView {
                    available: true,
                    traces_held: inputs.relic_plan.refining.traces_held,
                    traces_planned: inputs.relic_plan.refining.traces_planned,
                    relics: plan_sections::refining(inputs),
                },
                Err(_) => RefiningView {
                    available: false,
                    traces_held: None,
                    traces_planned: 0,
                    relics: Vec::new(),
                },
            },
            routes: self.planner_routes(),
            foundry: self.foundry_view(),
            mods: self.mods_section(),
            wishlist: self.wishlist_section(),
        })
    }

    /// Opens (or creates) F3's planner file in TennoScope's data directory. Until this succeeds,
    /// the tab shows the defaults and offers no control that writes them.
    /// A file that fails to open leaves the planner off (`None`) and says why in the Planner
    /// freshness row; TennoScope itself keeps working. Nothing else opens this file.
    pub fn open_planner(&mut self, app_data: &Path) -> Result<(), AppError> {
        match PlannerState::open(&planner_state::path_in(app_data)) {
            Ok(planner) => {
                self.planner = Some(planner);
                self.planner_open_error = None;
                Ok(())
            }
            Err(error) => {
                self.planner = None;
                self.planner_open_error = Some(error.to_string());
                Err(error.into())
            }
        }
    }

    /// F12 from `plan_inputs()`: the stored sync and F1's graph. Until both exist the section
    /// says it is not computed. Prices for missing cards are TennoScope's daily table.
    fn mods_section(&self) -> ModsView {
        let Ok(inputs) = self.plan_inputs() else {
            return ModsView::default();
        };
        let mut view = mods_view(
            Some(&catalog_from_graph(&inputs.graph)),
            Some(&inputs.sync),
            self.prices.as_deref(),
        );
        // The Where column: F6's one-line route for each missing card.
        let mut routes: std::collections::BTreeMap<_, _> = crate::routes::card_routes(
            &inputs,
            &self.wiki,
            self.prices.as_deref(),
            self.vendor_stock(),
            view.missing.iter().map(|card| card.path.as_str()),
        )
        .items
        .into_iter()
        .map(|item| (item.path.clone(), item))
        .collect();
        for card in &mut view.missing {
            let Some(item) = routes.remove(&card.path) else {
                continue;
            };
            card.summary = Some(item.summary);
            if let Some(url) = item.routes.into_iter().find_map(|route| match route {
                source_planner::Route::Text { url, .. } => Some(url),
                _ => None,
            }) && let Some(entry) = self.wiki.get(&item.name)
            {
                let hint = source_planner::wiki::hint(entry);
                if !hint.is_empty() {
                    card.summary = Some(hint);
                    card.wiki_url = Some(url);
                }
            }
        }
        view
    }

    pub fn planner(&self) -> Option<&PlannerState> {
        self.planner.as_ref()
    }

    pub fn planner_mut(&mut self) -> Option<&mut PlannerState> {
        self.planner.as_mut()
    }

    /// Stores one successful inventory sync in the planner file, after TennoScope's own commit:
    /// the same decoded result, its account fields (F2) and the audit row that commit wrote.
    /// Without the file this is a no-op that says so. A failed write waits in memory for
    /// `retry_planner_sync` under the same sync id; a sync still waiting goes first.
    pub fn record_planner_sync(
        &mut self,
        result: &AcquisitionResult,
        meta: &SnapshotMeta,
        audit_rowid: i64,
    ) -> Result<Option<Recorded>, AppError> {
        if self.planner.is_none() {
            return Ok(None);
        }
        if let Err(error) = self.retry_planner_sync() {
            log::warn!("planner: an earlier sync is dropped, its write failed again: {error}");
            self.pending_planner_sync = None;
        }
        let pending = PendingSync::new(result, meta, audit_rowid);
        let Some(planner) = self.planner.as_mut() else {
            return Ok(None);
        };
        match pending.record(planner) {
            Ok(recorded) => {
                // A sync is what finishes a target (F17), so the finished ones leave the list here. Its
                // failure only leaves them listed until the next sync; the plan skips them meanwhile.
                if let Err(error) = self.prune_after_sync() {
                    log::warn!("finished goals not pruned: {error}");
                }
                Ok(Some(recorded))
            }
            Err(error) => {
                self.pending_planner_sync = Some(pending);
                Err(error.into())
            }
        }
    }

    /// Whether a committed sync still waits for its planner write.
    pub fn planner_sync_pending(&self) -> bool {
        self.pending_planner_sync.is_some()
    }

    /// Writes the waiting planner snapshot under its original sync id, a no-op once stored.
    /// `Ok(None)` when nothing waits; on failure it keeps waiting.
    pub fn retry_planner_sync(&mut self) -> Result<Option<Recorded>, AppError> {
        let (Some(planner), Some(pending)) = (self.planner.as_mut(), &self.pending_planner_sync)
        else {
            return Ok(None);
        };
        let recorded = pending.record(planner)?;
        self.pending_planner_sync = None;
        // A sync is what finishes a target (F17), so the finished ones leave the list here. Its
        // failure only leaves them listed until the next sync; the plan skips them meanwhile.
        if let Err(error) = self.prune_after_sync() {
            log::warn!("finished goals not pruned: {error}");
        }
        Ok(Some(recorded))
    }

    /// Removes targets that are built or mastered from the stored goal list (F17: a finished
    /// target leaves the list). Run after a sync, which is the only thing that finishes one;
    /// the view itself only reads, so it plans without them until then. Without the file this
    /// is a no-op.
    pub fn prune_finished_goals(
        &mut self,
        item_state: impl Fn(&str) -> Option<ItemState>,
    ) -> Result<Vec<GoalId>, AppError> {
        let Some(planner) = self.planner.as_mut() else {
            return Ok(Vec::new());
        };
        Ok(wishlist::sync_goals(planner, item_state)?.finished)
    }

    /// Prunes with F4's state per item from the plan's inputs; without them (no graph yet) nothing
    /// is known to be finished, so nothing is removed.
    fn prune_after_sync(&mut self) -> Result<Vec<GoalId>, AppError> {
        let Ok(inputs) = self.plan_inputs() else {
            return Ok(Vec::new());
        };
        let states = item_states(&inputs);
        drop(inputs);
        self.prune_finished_goals(|path| states.get(path).copied())
    }

    /// F17's section: the held relics ranked for the whole goal list, G4 valued in the economy
    /// setting. Unavailable until the plan has its inputs.
    fn wishlist_section(&self) -> WishlistView {
        let Ok(inputs) = self.plan_inputs() else {
            return WishlistView::default();
        };
        let states = item_states(&inputs);
        let data = PlanData {
            needs: &inputs.needs,
            relics: &inputs.relics,
            held: &inputs.held,
            prices: &inputs.prices,
            ducats: &inputs.ducats,
        };
        wishlist::view(&inputs.goals, &inputs.settings, &data, |path| {
            states.get(path).copied()
        })
    }

    pub fn add_planner_goal(&mut self, goal: Goal) -> Result<PlannerView, AppError> {
        self.planner_writable()?.add_goal(goal)?;
        self.planner_view()
    }

    pub fn remove_planner_goal(&mut self, id: GoalId) -> Result<PlannerView, AppError> {
        self.planner_writable()?.remove_goal(id)?;
        self.planner_view()
    }

    pub fn move_planner_goal(&mut self, id: GoalId, index: usize) -> Result<PlannerView, AppError> {
        self.planner_writable()?.move_goal(id, index)?;
        self.planner_view()
    }

    pub fn set_planner_sources(&mut self, sources: Sources) -> Result<PlannerView, AppError> {
        self.planner_writable()?.set_sources(sources)?;
        self.planner_view()
    }

    pub fn set_planner_scoring(&mut self, scoring: Scoring) -> Result<PlannerView, AppError> {
        self.planner_writable()?.set_scoring(scoring)?;
        self.planner_view()
    }

    pub fn set_planner_economy(&mut self, economy: Economy) -> Result<PlannerView, AppError> {
        self.planner_writable()?.set_economy(economy)?;
        self.planner_view()
    }

    pub fn planner_item_settings(&self) -> Result<PlannerItemSettings, AppError> {
        let state = self.planner().ok_or(AppError::PlannerUnavailable)?;
        let mut items = BTreeMap::new();
        if let Some(graph) = &self.item_graph {
            for item in graph.items() {
                if item.path.starts_with("/Lotus/") {
                    items.insert(item.path.clone(), item.name.clone());
                }
                for part in &item.components {
                    if part.path.starts_with("/Lotus/") {
                        items
                            .entry(part.path.clone())
                            .or_insert_with(|| item_graph::part_name(&item.name, &part.name));
                    }
                }
            }
        }
        Ok(PlannerItemSettings {
            items: items
                .into_iter()
                .map(|(path, name)| ItemChoice { path, name })
                .collect(),
            hidden: state.settings()?.hidden,
            corrections: state
                .corrections()?
                .into_iter()
                .filter_map(|row| {
                    let (field, count) = match row.value {
                        CorrectionValue::Owned(count) => (CountField::Owned, count),
                        CorrectionValue::Building(count) => (CountField::Building, count),
                        CorrectionValue::Mastered(_) => return None,
                    };
                    Some(ItemCount {
                        path: row.item,
                        field,
                        count,
                    })
                })
                .collect(),
        })
    }

    pub fn edit_planner_item(
        &mut self,
        mut edit: PlannerItemEdit,
        now: i64,
    ) -> Result<PlannerItemSettings, AppError> {
        let state = self.planner_writable()?;
        let path = match &mut edit {
            PlannerItemEdit::Visibility { path, .. } | PlannerItemEdit::Count { path, .. } => path,
        };
        *path = ItemPath::new(item_graph::store_to_path(path.as_str()))?;
        match edit {
            PlannerItemEdit::Visibility { path, hidden: true } => state.hide_item(&path)?,
            PlannerItemEdit::Visibility {
                path,
                hidden: false,
            } => {
                state.unhide_item(&path)?;
            }
            PlannerItemEdit::Count { path, field, count } => match (field, count) {
                (CountField::Owned, Some(count)) => {
                    state.set_correction(&path, CorrectionValue::Owned(count), None, now)?
                }
                (CountField::Building, Some(count)) => {
                    state.set_correction(&path, CorrectionValue::Building(count), None, now)?
                }
                (CountField::Owned, None) => {
                    state.clear_correction(&path, CorrectionField::Owned)?;
                }
                (CountField::Building, None) => {
                    state.clear_correction(&path, CorrectionField::Building)?;
                }
            },
        }
        self.planner_item_settings()
    }

    fn planner_writable(&mut self) -> Result<&mut PlannerState, AppError> {
        self.planner.as_mut().ok_or(AppError::PlannerUnavailable)
    }

    fn target_name(&self, goal: &Goal) -> Option<String> {
        let Goal::Target { item } = goal else {
            return None;
        };
        // The mastery catalog only exists after a refresh; the item graph is read at start.
        self.mastery_catalog
            .as_ref()
            .and_then(|catalog| Some(catalog.resolve(item.as_str())?.name().to_owned()))
            .or_else(|| self.item_graph.as_ref()?.name_of(item.as_str()))
    }

    fn planner_health(&self) -> Result<BackendHealth, AppError> {
        match (&self.planner, &self.planner_open_error) {
            (Some(_), _) => BackendHealth::ready("Goals and settings are saved", None),
            (None, Some(error)) => BackendHealth::failed(format!("Planner file: {error}")),
            (None, None) => BackendHealth::idle("The planner file is not open", None),
        }
    }

    /// One row per source the plan reads, in a fixed order. Rows that already exist on the
    /// Diagnostics page are reused as they are, so the two pages can't disagree about a source.
    fn planner_freshness(
        &self,
        inputs: Result<&crate::PlanInputs, &PlanUnavailable>,
    ) -> Result<Vec<SourceFreshness>, AppError> {
        // The plan reads the planner file's copy of the sync, which can lag TennoScope's own if
        // recording it failed; the row reports the copy the plan was actually computed from.
        let inventory = match (inputs, self.latest_snapshot_meta()?) {
            (Ok(inputs), _) => BackendHealth::ready(
                "Plan uses the last stored sync",
                Some(inputs.sync.info.observed_at.to_string()),
            )?,
            (Err(_), Some(meta)) => BackendHealth::inventory_sync(&meta)?,
            (Err(_), None) => BackendHealth::idle("No inventory synced yet", None)?,
        };
        let row = |source, health| SourceFreshness { source, health };
        Ok(vec![
            row(SourceId::Inventory, inventory),
            row(SourceId::Planner, self.planner_health()?),
            row(SourceId::Catalog, self.health.catalog.clone()),
            // The shell states this row, the drop tables' and the worldstate's from its own
            // caches (`PlannerView::set_source`); these are what a view without a shell shows.
            row(
                SourceId::PublicExport,
                BackendHealth::idle("DE's Public Export is not read yet", None)?,
            ),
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
            row(SourceId::Wiki, self.wiki_health()?),
        ])
    }

    /// F6's wiki cache: idle until a page is cached, then when the newest one was fetched.
    fn wiki_health(&self) -> Result<BackendHealth, AppError> {
        let health = self.wiki.freshness();
        match health.last_success {
            Some(last) => BackendHealth::ready(health.message, Some(last)),
            None => BackendHealth::idle("No wiki pages are cached yet", None),
        }
    }
}

/// F4's state per item path, which decides when a target is finished.
fn item_states(inputs: &PlanInputs) -> HashMap<String, ItemState> {
    inputs
        .sets
        .sets
        .iter()
        .map(|set| (set.path.clone(), set.state))
        .collect()
}
