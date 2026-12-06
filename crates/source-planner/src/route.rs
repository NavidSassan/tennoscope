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
    /// What building it costs on top of whichever route brings the blueprint.
    pub build: Option<Build>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Build {
    /// For every missing copy; `None` when the recipe doesn't say.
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

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Route {
    /// Crack a relic.
    Relic {
        relic_path: String,
        relic_name: String,
        /// The best refinement you hold, else Intact.
        refinement: Refinement,
        chance: f64,
        /// Expected cracks for the missing copies.
        runs: f64,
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
        rotation: Option<String>,
        chance: f64,
        quantity: u32,
        /// Expected runs (rotations where one is named) for the missing units.
        runs: f64,
    },
    /// Trade on warframe.market.
    Buy {
        platinum_live: Option<u32>,
        platinum_daily: Option<f64>,
    },
    /// A vendor with the item in stock right now.
    Vendor {
        vendor: String,
        currency: String,
        currency_name: String,
        cost: u32,
        held: Option<u64>,
        until: Option<i64>,
    },
    Standing {
        syndicate: String,
        vendor: Option<String>,
        rank: String,
        standing: Option<u32>,
        held_standing: Option<i64>,
        rank_held: Option<i32>,
    },
    /// A blueprint the in-game Market sells for credits.
    Market { credits: u32 },
    Research {
        lab: Option<String>,
        hours: Option<f64>,
    },
    /// A typed source with no cost of its own: a quest, an invasion, an adversary's weapon.
    Event { event: Event, name: Option<String> },
    /// The catalog's "Location:" line, which resources carry instead of drop tables.
    Location { places: String },
    /// The wiki's acquisition text, the fallback where nothing structured exists. Credited.
    Text {
        text: String,
        credit: Credit,
        url: String,
    },
}
