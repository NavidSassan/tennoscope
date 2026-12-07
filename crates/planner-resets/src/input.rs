//! What F14 reads. `Account` is filled from the planner's own F3 file (the latest sync) and
//! `World` from F8's parsed worldstate; both are plain data so the logic stays testable without
//! either crate. Times are unix seconds.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use warframe_domain::WeeklyProgress;

pub const VOID_TRACES: &str = "/Lotus/Types/Items/MiscItems/VoidTearDrop";
pub const DUCATS: &str = "/Lotus/Types/Items/MiscItems/PrimeBucks";
pub const AYA: &str = "/Lotus/Types/Items/MiscItems/SchismKey";
pub const STEEL_ESSENCE: &str = "/Lotus/Types/Items/MiscItems/SteelEssence";
/// Corrupted Holokeys, Ergo Glast's currency.
pub const HOLOKEYS: &str = "/Lotus/Types/Items/MiscItems/GranumBucks";
/// Vitus Essence, the Arbitration Honors currency.
pub const VITUS: &str = "/Lotus/Types/Items/MiscItems/Elitium";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Account {
    /// When the snapshot was taken (unix seconds). Progress that expired before "now" only means
    /// "not started this period" if the snapshot was taken after that period began.
    pub synced_at: Option<i64>,
    pub mastery_rank: Option<u32>,
    pub syndicates: Option<Vec<Standing>>,
    /// Standing left per `DailyAffiliation*` key on the day of `synced_at`.
    pub daily_standing_left: Option<BTreeMap<String, i64>>,
    /// Quantities by internal path, resources included. A path missing here is held zero times.
    pub items: BTreeMap<String, u64>,
    pub credits: Option<u64>,
    pub regal_aya: Option<u64>,
    pub weekly: Option<WeeklyProgress>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Standing {
    pub tag: String,
    pub standing: i64,
    /// The rank; `None` when the inventory had a title we couldn't read.
    pub title: Option<i32>,
}

impl Account {
    pub fn held(&self, path: &str) -> u64 {
        self.items.get(path).copied().unwrap_or(0)
    }
}

/// What the planner wants, as internal item paths (`/Lotus/...`, without `/StoreItems/`).
#[derive(Clone, Debug, Default)]
pub struct Needs {
    pub items: BTreeSet<String>,
}

impl Needs {
    pub fn wants(&self, path: &str) -> bool {
        self.items.contains(&item_key(path))
    }
}

/// Store paths (`/Lotus/StoreItems/...`) name the same item as the plain path.
pub fn item_key(path: &str) -> String {
    match path.strip_prefix("/Lotus/StoreItems/") {
        Some(rest) => format!("/Lotus/{rest}"),
        None => path.to_owned(),
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct World {
    /// The worldstate's own timestamp. Live-only facts with no window of their own (the Circuit
    /// choices) count as live only in the week they were observed.
    pub observed_at: Option<i64>,
    pub sortie: Option<Mission>,
    pub archon_hunt: Option<Mission>,
    pub steel_path: Option<SteelPath>,
    pub circuit: Option<CircuitChoices>,
    pub nightwave: Option<Nightwave>,
    #[serde(default)]
    pub archimedeas: Vec<Archimedea>,
    pub descendia: Option<Window>,
    pub baro: Option<Trader>,
    pub varzia: Option<Trader>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Window {
    pub activation: i64,
    pub expiry: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Mission {
    /// DE's id for this sortie or hunt, compared with the inventory's last reward.
    pub id: Option<String>,
    pub activation: i64,
    pub expiry: i64,
    pub boss: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Offer {
    pub name: String,
    pub cost: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SteelPath {
    pub activation: i64,
    pub expiry: i64,
    pub current: Option<Offer>,
    /// Teshin's whole rotating cycle, in the feed's order.
    pub rotation: Vec<Offer>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CircuitChoices {
    pub normal: Vec<String>,
    pub steel_path: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Nightwave {
    pub expiry: i64,
    pub challenges: Vec<Challenge>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Challenge {
    pub title: String,
    pub daily: bool,
    pub elite: bool,
    pub standing: u32,
    pub activation: Option<i64>,
    pub expiry: i64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchimedeaKind {
    Deep,
    Temporal,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Archimedea {
    pub kind: ArchimedeaKind,
    pub activation: i64,
    pub expiry: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Trader {
    pub activation: i64,
    pub expiry: i64,
    pub location: Option<String>,
    pub items: Vec<TraderItem>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TraderItem {
    pub path: String,
    pub name: String,
    /// The vendor currency: ducats at Baro; Aya for Varzia's relics, Regal Aya for the rest.
    pub price: Option<u64>,
    /// Credits on top, at Baro.
    pub credits: Option<u64>,
}
