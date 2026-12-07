//! Inputs, mirroring the shapes the other planner crates agreed on. Until those crates are merged
//! into `feat/planner`, the planner converts into these; afterwards the conversion stays the only
//! seam.

use std::collections::BTreeMap;

/// Display names and recipe results, answered by F1's item graph (`ItemGraph::name_of`,
/// `ItemGraph::recipe(..).result`).
pub trait Catalog {
    /// The display name of an item, component or blueprint path.
    fn name(&self, path: &str) -> Option<String>;
    /// What a recipe (blueprint) path builds.
    fn result(&self, recipe: &str) -> Option<String>;
}

/// One build in the Foundry: F2's `FoundryBuild`, as F3 stores it per sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBuild {
    pub recipe: String,
    /// Unix milliseconds; `None` when the inventory's date was unreadable.
    pub completes_at_ms: Option<i64>,
}

/// F4's item state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetState {
    NotStarted,
    SomeParts,
    AllParts,
    Building,
    Built,
    Mastered,
}

/// The subset of F4's `completion::SetProgress` the Foundry reads.
#[derive(Debug, Clone, PartialEq)]
pub struct SetProgress {
    pub path: String,
    pub name: String,
    pub state: SetState,
    pub parts_held: f64,
    pub parts_needed: f64,
    /// Leaf parts still missing.
    pub missing_parts: Vec<MissingPart>,
    /// Every resource the set still needs in total (main recipe plus every component held only as
    /// a blueprint), including ones you already hold enough of. `needed` is the total.
    pub build_resources: Vec<ResourceNeed>,
    /// Credits for the main recipe and every component held only as a blueprint.
    pub credits_needed: u64,
    /// Component blueprint paths held only as blueprints.
    pub to_build: Vec<String>,
    /// The main blueprint path.
    pub blueprint: Option<String>,
    /// Recipe paths of parts whose need is met only by copies still in the Foundry, after F4's
    /// allocation (built, then Foundry, then blueprints).
    pub awaiting: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingPart {
    pub path: String,
    pub name: String,
    pub held: u32,
    pub needed: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceNeed {
    pub path: String,
    pub name: String,
    pub held: u64,
    pub needed: u64,
}

/// F6's answer for one resource: its one-line route and the farm routes behind it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Farm {
    pub summary: Option<String>,
    pub options: Vec<FarmOption>,
}

/// One place that drops a resource (F6 `Route::Farm`).
#[derive(Debug, Clone, PartialEq)]
pub struct FarmOption {
    /// Identifies the place across resources, so two resources dropping on one node share a run.
    pub place: String,
    /// What the UI shows, such as "Ophelia (Uranus) · Survival rot C".
    pub label: String,
    /// Expected units per run: chance (0–1) × quantity.
    pub per_run: f64,
}

/// Everything [`crate::view`] needs.
pub struct FoundryInput<'a> {
    pub now_ms: i64,
    /// The latest sync's Foundry builds; `None` when unknown.
    pub builds: Option<&'a [ActiveBuild]>,
    pub sets: &'a [SetProgress],
    /// The wallet; `None` when unknown.
    pub credits: Option<u64>,
    /// F6's routes per resource path.
    pub farm: &'a BTreeMap<String, Farm>,
    pub catalog: &'a dyn Catalog,
}
