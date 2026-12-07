//! F10 Foundry manager (docs/companion/requirements.md).
//!
//! Answers "what is in the Foundry, what do I start next, and what do I farm for it" from data
//! other planner crates already computed: the Foundry builds F2 reads and F3 stores, F4's per-set
//! progress, the wallet, and F6's farm routes. It never reads the game or the inventory itself, and
//! the only clock it uses is the one its caller passes in, so a build turning ready needs no
//! inventory refresh (AGENTS.md: never refresh on a timer).
//!
//! Desktop notifications are dropped (review-notes.md amendment 2): a ready build shows as a row
//! in the planner tab's Foundry view and on the overlay's Foundry and Orbiter cards.
//!
//! The input types mirror F2/F3/F4/F6's shapes field for field, so wiring them is a conversion
//! and no logic here depends on how those crates are built.

use serde::Serialize;

mod input;
mod plan;

pub use input::{
    ActiveBuild, Catalog, Farm, FarmOption, FoundryInput, MissingPart, ResourceNeed, SetProgress,
    SetState,
};
pub use plan::{MISSIONS, card, orbiter_line, view};

/// A path with its display name. Paths identify; names are only for the UI.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Named {
    pub path: String,
    pub name: String,
}

/// Everything the Foundry view, the Foundry card and the Orbiter line show.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FoundryView {
    /// False until the planner has computed the view (no sync or no catalog yet). The tab says
    /// "not computed yet" instead of showing an empty Foundry as if it were idle.
    pub available: bool,
    /// False when the last sync didn't carry the Foundry list (an older inventory or a decoder
    /// that skipped it). Unknown is kept apart from empty.
    pub builds_known: bool,
    /// What is in the Foundry: ready to claim first, then by completion time. The tab's one-line
    /// answer ("Gauss Prime is ready to claim; start Garuda next") is composed in the UI from this
    /// and its own clock, because builds finish between syncs.
    pub builds: Vec<BuildTimer>,
    /// Sets with every part held and the resources and credits to finish them.
    pub ready: Vec<NextBuild>,
    /// False when the ready sets together need more resources or credits than you hold: each
    /// fits alone, so they are alternatives, not a sequence.
    pub ready_together: bool,
    /// Sets with every part held but short on resources or credits.
    pub blocked: Vec<NextBuild>,
    /// Sets with every part held once a part still in the Foundry is claimed.
    pub waiting: Vec<NextBuild>,
    /// Total resource shortfall across ready, blocked and one-part-away sets, each with where to
    /// farm it.
    pub shortfall: Vec<Shortfall>,
    /// The same total for credits. `None` when no set in scope needs credits.
    pub credits: Option<CreditShortfall>,
    /// What the next few missions would cover. `None` when nothing short has a farm route.
    pub missions: Option<MissionPlan>,
}

/// One build in the Foundry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildTimer {
    /// The recipe (blueprint) path the inventory names the build by.
    pub recipe: String,
    /// What the build produces. `None` when the catalog doesn't know the recipe.
    pub result: Option<String>,
    pub name: String,
    /// Unix milliseconds. `None` when the inventory's date was unreadable.
    pub completes_at_ms: Option<i64>,
    /// Finished and waiting to be claimed, as of the `now_ms` the view was computed for. The UI
    /// recomputes this from `completes_at_ms` on its own clock between syncs.
    pub ready: bool,
}

/// A set you could finish, with what to put in the Foundry first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NextBuild {
    pub path: String,
    pub name: String,
    /// What to start now, named by what it builds: the components still held only as
    /// blueprints, or the set itself once every component is built. Empty while the set waits on
    /// the Foundry.
    pub start: Vec<Named>,
    /// Parts the set needs that are still in the Foundry: claim or wait for these before
    /// starting anything. Empty when built copies or blueprints already cover the need.
    pub awaiting: Vec<Awaited>,
    /// Credits for the main recipe and every component still to build.
    pub credits_needed: u64,
    /// Credits short for this set alone. `None` when the wallet is unknown.
    pub credits_short: Option<u64>,
    /// Resources short for this set alone. Empty for a ready set.
    pub short: Vec<ResourceShort>,
}

/// A part a set waits on in the Foundry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Awaited {
    /// The recipe path, as the Foundry build names it.
    pub recipe: String,
    pub name: String,
    /// When the earliest matching build finishes; `None` when no build with a readable time
    /// matches. The UI tells "claim" from "wait" on its own clock.
    pub completes_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResourceShort {
    pub path: String,
    pub name: String,
    pub needed: u64,
    pub held: u64,
    pub short: u64,
}

/// One resource's total shortfall: the need of every set in scope added up, minus your stock once
/// (plan.py `resource_shortfall`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shortfall {
    pub path: String,
    pub name: String,
    pub needed: u64,
    pub held: u64,
    pub short: u64,
    pub for_items: Vec<Named>,
    /// F6's one-line route, such as "~3 runs of Ophelia (Uranus) rot C". `None` when F6 has none.
    pub farm: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreditShortfall {
    pub needed: u64,
    /// `None` when the wallet is unknown.
    pub held: Option<u64>,
    /// `None` when the wallet is unknown.
    pub short: Option<u64>,
    pub for_items: Vec<Named>,
}

/// "The next three missions cover X".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MissionPlan {
    /// The missions to run, in order. Consecutive runs of one place are merged.
    pub runs: Vec<MissionRun>,
    /// Short resources the runs are expected to cover in full.
    pub covers: Vec<Named>,
    /// Blocked sets that become ready once the runs land. Stock, the runs' expected yield and the
    /// wallet are shared out first, so every set listed can be built together. Ready sets are
    /// left out of that share: they are separate choices.
    pub unblocks: Vec<Named>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MissionRun {
    pub place: String,
    pub label: String,
    pub count: u32,
    /// Short resources this place drops.
    pub resources: Vec<Named>,
}

/// Plain-text overlay card for F9 (no markup; F9 renders it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundryCard {
    pub title: String,
    /// At most four rows of (label, text), each text at most 60 characters.
    pub rows: Vec<(String, String)>,
}
