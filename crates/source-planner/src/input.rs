//! What the planner reads. Every item is keyed by its internal path (`/Lotus/...`).
//!
//! Sources are F1's own `item_graph::Source`. `Need` mirrors F4's `completion::Need` field for
//! field, because the completion engine hasn't merged yet; it becomes a re-export when it does.

use std::collections::BTreeMap;

use crate::Source;

/// One thing the account is short of, as F4's completion engine reports it: a part group (the
/// component path) or a resource, with the copies or units still missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Need {
    pub path: String,
    pub count: u32,
    /// The items this completes, by path. Empty for a need that serves no tracked item.
    pub for_items: Vec<String>,
    /// The last missing part of at least one of `for_items`.
    pub last: bool,
}

/// Facts about one needed path, looked up in the item graph by the caller.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemFacts {
    pub name: String,
    pub sources: Vec<Source>,
    /// Every recipe that builds this path, in the item graph's order. Several can build one
    /// result (Detron); the plan prefers the one you can build now, then the one whose
    /// blueprint you hold.
    pub recipes: Vec<Recipe>,
    /// The catalog description's "Location:" line, which resources carry instead of drops.
    pub location: Option<String>,
    /// The wiki's acquisition section, from the local cache.
    pub wiki: Option<WikiText>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recipe {
    /// The blueprint the build consumes, by path.
    pub blueprint: Option<String>,
    /// `None` where neither DE's export nor WFCD says.
    pub credits: Option<u32>,
    pub build_secs: Option<u32>,
    /// Ingredients per build.
    pub ingredients: Vec<Ingredient>,
    /// How many one build yields; `None` reads as one.
    pub quantity: Option<u32>,
    /// Whether a build uses the blueprint up (DE's `consumeOnUse`). `None` where the data
    /// doesn't say, which plans as used up: one blueprint per build is never too few.
    pub consumed: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ingredient {
    pub path: String,
    pub name: String,
    /// Per build.
    pub count: u64,
}

/// Cleaned acquisition text and the page it came from. The text is CC BY-NC-SA 3.0: it is only
/// ever fetched on the player's machine, cached there and shown with its credit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WikiText {
    pub text: String,
    pub url: String,
}

/// What the account holds. `None` means unknown (never synced, or a field the inventory hasn't
/// delivered), which is kept apart from zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holdings {
    /// Item counts by path. Relics are keyed by their refined path (`...Bronze` for Intact).
    pub counts: Option<BTreeMap<String, u64>>,
    pub credits: Option<u64>,
    pub regal_aya: Option<u64>,
    /// Standing per syndicate, by the inventory's affiliation tag (`NewLokaSyndicate`).
    pub syndicates: Option<Vec<Standing>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub tag: String,
    pub standing: i64,
    /// The rank number, from -2 to 5.
    pub title: Option<i32>,
}

impl Holdings {
    /// Held copies of a path; `None` while the inventory is unknown.
    pub fn count(&self, path: &str) -> Option<u64> {
        self.counts
            .as_ref()
            .map(|counts| counts.get(path).copied().unwrap_or(0))
    }
}

/// Prices by item path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prices {
    /// What warframe.market's live sell orders cost for the need's whole count, lots kept
    /// whole (F13's `economy::executable_cost`).
    pub live_total: BTreeMap<String, u32>,
    /// relics.run's daily price for one copy.
    pub daily: BTreeMap<String, f64>,
}

/// A vendor offer the worldstate says is in stock right now (F8's `now_feed::Offer`).
#[derive(Clone, Debug, PartialEq)]
pub struct StockOffer {
    /// The item's path; for a relic, its path without the refinement suffix.
    pub item: String,
    pub vendor: String,
    /// The currency item's path: ducats, Aya or Regal Aya.
    pub currency: String,
    pub cost: u64,
    /// Credits on top, which Baro charges.
    pub credits: Option<u64>,
    /// Unix seconds when the vendor leaves.
    pub until: Option<i64>,
}

/// F3's sources toggle (`planner_state::Sources`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Sources {
    RelicsOnly,
    #[default]
    Everything,
}
