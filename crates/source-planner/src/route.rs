//! The planner's answer, shaped for F7's Routes view. Chances are 0–1, times are Unix seconds,
//! and `None` means unknown, never zero.

use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RoutesView {
    /// False until the item graph and the needs are loaded.
    pub available: bool,
    pub items: Vec<ItemRoutes>,
    /// Missing items with no known source at all.
    pub no_source: Vec<Named>,
    /// Items left out because the sources toggle is "relics only" and no relic drops them.
    pub hidden_by_sources: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Named {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ItemRoutes {
    pub path: String,
    pub name: String,
    /// Copies or units still missing.
    pub count: u32,
    pub for_items: Vec<Named>,
    /// Only vaulted relics drop it and you hold none of them: a buy candidate, shown as (V).
    pub vaulted: bool,
    /// One line, cheapest first: "~3 runs of Nightmare Granum Void rot C or 2p".
    pub summary: String,
    /// Cheapest first.
    pub routes: Vec<Route>,
    /// What building it costs on top of whichever route brings the blueprint, for the recipe
    /// the plan prefers (the first Craft route's).
    pub build: Option<Build>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Build {
    /// Builds the missing count takes: ⌈missing ÷ what one build yields⌉.
    pub builds: u64,
    /// The blueprint the builds take, where the recipe names one: one per build, or a single
    /// one where a build keeps it.
    pub blueprint: Option<ResourceUse>,
    /// For every build; `None` when the recipe doesn't say.
    pub credits: Option<u64>,
    /// One build; `None` when the recipe doesn't say.
    pub build_secs: Option<u64>,
    pub resources: Vec<ResourceUse>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResourceUse {
    pub path: String,
    pub name: String,
    pub held: Option<u64>,
    pub needed: u64,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Refinement {
    Intact,
    Exceptional,
    Flawless,
    Radiant,
}

impl Refinement {
    /// In the order of F1's `chances` arrays.
    pub const ALL: [Self; 4] = [
        Self::Intact,
        Self::Exceptional,
        Self::Flawless,
        Self::Radiant,
    ];

    /// The suffix a refined relic's path carries in the inventory.
    pub const fn path_suffix(self) -> &'static str {
        match self {
            Self::Intact => "Bronze",
            Self::Exceptional => "Silver",
            Self::Flawless => "Gold",
            Self::Radiant => "Platinum",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Intact => "Intact",
            Self::Exceptional => "Exceptional",
            Self::Flawless => "Flawless",
            Self::Radiant => "Radiant",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FarmSource {
    Mission,
    Bounty,
    Activity,
    Enemy,
    /// A drop location the item graph could not type.
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Quest,
    Invasion,
    Circuit,
    Nightwave,
    KuvaLich,
    SisterOfParvos,
    TechnocyteCoda,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Credit {
    /// wiki.warframe.com, CC BY-NC-SA 3.0.
    Wiki,
}

/// A relic a vendor sells, joined to the reward you need from it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RelicOffer {
    pub relic_path: String,
    pub relic_name: String,
    /// The reward's chance at Intact, the refinement a bought relic comes in.
    pub chance: f64,
}

/// Every cost is per unit (one copy, one relic, one offering). `units` says how many units the
/// missing count takes, so a total is cost × units in every route that carries both.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Route {
    /// Crack a relic you hold, or (unknown inventory) may hold.
    Relic {
        relic_path: String,
        relic_name: String,
        /// The refinement you hold with the best chance for this reward; Intact when you hold
        /// none or the inventory is unknown.
        refinement: Refinement,
        chance: f64,
        /// Expected cracks for the missing copies.
        runs: f64,
        /// Copies held at `refinement`; `None` while the inventory is unknown.
        held: Option<u64>,
        vaulted: bool,
    },
    /// Missions, bounties, activities and enemies.
    Farm {
        source: FarmSource,
        /// "Sedna/Kappa", a bounty's place, an activity's or an enemy's name.
        place: String,
        /// The mission type or the bounty tier.
        activity: Option<String>,
        /// The bounty stage whose reward roll the chance belongs to.
        stage: Option<String>,
        rotation: Option<String>,
        chance: f64,
        /// The stack one drop gives.
        quantity: u32,
        /// Expected runs (rotations where one is named): ⌈missing ÷ quantity⌉ ÷ chance. For an
        /// enemy the chance is per kill, so this is expected kills.
        runs: f64,
    },
    /// Trade on warframe.market.
    Buy {
        /// What the live sell orders cost for the whole missing count, lots kept whole.
        total_live: Option<u32>,
        /// relics.run's daily price for one copy: an estimate, not an order.
        unit_daily: Option<f64>,
        total_daily: Option<f64>,
    },
    /// A vendor: in stock now (Baro, Varzia), or a permanent offer.
    Vendor {
        vendor: String,
        currency: String,
        currency_name: String,
        /// Per unit: one copy, or one relic where `relic` is set.
        cost: u64,
        /// Credits per unit on top, which Baro charges.
        credits: Option<u64>,
        /// Units the missing count takes: copies, or expected relics to crack.
        units: f64,
        /// The currency you hold; `None` when unknown.
        held: Option<u64>,
        /// Unix seconds when the offer leaves; `None` for a permanent one.
        until: Option<i64>,
        /// Set when the vendor sells a relic that drops the item, not the item itself.
        relic: Option<RelicOffer>,
    },
    Standing {
        syndicate: String,
        vendor: Option<String>,
        /// `None` where the offering names no rank (Cephalon Simaris).
        rank: Option<String>,
        /// Per copy, where a source says.
        standing: Option<u32>,
        held_standing: Option<i64>,
        rank_held: Option<i32>,
    },
    /// The in-game Market, per copy: a blueprint for credits, or the item for platinum.
    Market {
        credits: Option<u32>,
        platinum: Option<u32>,
        /// Units to buy: the blueprints still missing (held ones are never bought again), or
        /// the copies for a finished item.
        units: f64,
    },
    Research {
        lab: Option<String>,
        hours: Option<f64>,
    },
    /// A typed source with no farmable odds: a quest, an invasion, an adversary's weapon.
    Event {
        event: Event,
        name: Option<String>,
        /// Nightwave cred per copy, where known.
        cost: Option<u32>,
    },
    /// The catalog's "Location:" line, which resources carry instead of drop tables.
    Location { places: String },
    /// Craft it from one of its recipes; an item with several has one route per recipe.
    Craft {
        /// Every blueprint the builds take is held.
        blueprint_held: bool,
        /// The blueprint, the ingredients and the credits for every missing copy are all known
        /// to be held: build now. A shortfall or an unknown balance is not ready.
        ready: bool,
        /// What this recipe takes.
        build: Build,
    },
    /// The wiki's acquisition text: the fallback where nothing structured exists, and the
    /// credited source of any route read out of it.
    Text {
        text: String,
        credit: Credit,
        url: String,
    },
}
