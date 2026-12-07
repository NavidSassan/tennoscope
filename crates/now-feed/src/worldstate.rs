//! A typed, lenient parse of warframestat's worldstate (`/pc`).
//!
//! Only the sections a planner reads are typed. Every one is optional, and each list drops the
//! elements it cannot read instead of failing as a whole: one malformed fissure must not hide
//! Baro. Times are unix seconds; paths are kept as the feed sends them (`/Lotus/StoreItems/...`)
//! and turned into catalog paths with [`catalog_path`] where they are matched.
//!
//! Other players never appear in these sections, so nothing here needs discarding.

use serde::de::{DeserializeOwned, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Orokin Ducats, Baro's currency, as the inventory names it.
pub const DUCATS_PATH: &str = "/Lotus/Types/Items/MiscItems/PrimeBucks";
/// Aya, the currency Varzia sells relics for.
pub const AYA_PATH: &str = "/Lotus/Types/Items/MiscItems/SchismKey";

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct WorldState {
    /// When warframestat last read DE's feed: the data's own age, not our fetch time.
    #[serde(with = "iso")]
    pub timestamp: Option<i64>,
    #[serde(deserialize_with = "lenient_vec")]
    pub fissures: Vec<Fissure>,
    #[serde(deserialize_with = "lenient_vec")]
    pub invasions: Vec<Invasion>,
    #[serde(deserialize_with = "lenient")]
    pub void_trader: Option<Trader>,
    #[serde(deserialize_with = "lenient")]
    pub vault_trader: Option<Trader>,
    #[serde(deserialize_with = "lenient_vec")]
    pub daily_deals: Vec<DailyDeal>,
    #[serde(deserialize_with = "lenient")]
    pub duviri_cycle: Option<DuviriCycle>,
    #[serde(deserialize_with = "lenient")]
    pub steel_path: Option<SteelPath>,
    #[serde(deserialize_with = "lenient")]
    pub archon_hunt: Option<Hunt>,
    #[serde(deserialize_with = "lenient")]
    pub sortie: Option<Hunt>,
    #[serde(deserialize_with = "lenient")]
    pub arbitration: Option<Arbitration>,
    #[serde(deserialize_with = "lenient")]
    pub nightwave: Option<Nightwave>,
    #[serde(deserialize_with = "lenient_vec")]
    pub syndicate_missions: Vec<SyndicateMission>,
    #[serde(deserialize_with = "lenient_vec")]
    pub archimedeas: Vec<Archimedea>,
    #[serde(deserialize_with = "lenient")]
    pub descendia: Option<Descendia>,
}

#[derive(Debug)]
pub struct ParseError;

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not a worldstate: expected a JSON object with a timestamp")
    }
}

impl std::error::Error for ParseError {}

impl WorldState {
    /// A worldstate is a JSON object with a readable `timestamp`. Anything else (an error body,
    /// a rate-limit page) is refused, so it never replaces a good cache.
    pub fn parse(body: &[u8]) -> Result<Self, ParseError> {
        let world: Self = serde_json::from_slice(body).map_err(|_| ParseError)?;
        if world.timestamp.is_none() {
            return Err(ParseError);
        }
        Ok(world)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Fissure {
    pub id: Option<String>,
    pub node: String,
    pub mission_type: String,
    pub enemy: Option<String>,
    /// Lith, Meso, Neo, Axi, Requiem or Omnia.
    pub tier: String,
    /// A Void Storm: Railjack, one relic per mission.
    pub is_storm: bool,
    /// Steel Path.
    pub is_hard: bool,
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Invasion {
    pub id: Option<String>,
    pub node: String,
    pub completed: bool,
    pub completion: Option<f64>,
    pub reward_types: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub attacker: Option<InvasionSide>,
    #[serde(deserialize_with = "lenient")]
    pub defender: Option<InvasionSide>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct InvasionSide {
    pub faction: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub reward: Option<InvasionReward>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct InvasionReward {
    #[serde(deserialize_with = "lenient_vec")]
    pub counted_items: Vec<CountedItem>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CountedItem {
    pub unique_name: Option<String>,
    #[serde(rename = "type")]
    pub name: Option<String>,
    pub count: Option<u32>,
}

/// Baro Ki'Teer (`voidTrader`) or Varzia (`vaultTrader`).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Trader {
    pub id: Option<String>,
    pub character: Option<String>,
    pub location: Option<String>,
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    #[serde(deserialize_with = "lenient_vec")]
    pub inventory: Vec<TraderItem>,
}

impl Trader {
    /// Present now: activated (or no activation given) and not yet gone.
    pub fn present(&self, now: i64) -> bool {
        self.activation.is_none_or(|at| at <= now) && self.expiry.is_some_and(|until| now < until)
    }
}

/// One offer. warframestat reuses its two price fields: at Baro `ducats` and `credits` are what
/// they say; at Varzia a relic's Aya price is in `credits` and everything else's Regal Aya price
/// is in `ducats`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TraderItem {
    pub unique_name: Option<String>,
    pub item: Option<String>,
    pub ducats: Option<u64>,
    pub credits: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct DailyDeal {
    pub unique_name: Option<String>,
    pub item: Option<String>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    pub original_price: Option<u64>,
    pub sale_price: Option<u64>,
    pub discount: Option<u64>,
    pub total: Option<u64>,
    pub sold: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct DuviriCycle {
    /// The mood cycle's end, not the Circuit's: the Circuit changes at the weekly reset.
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    #[serde(deserialize_with = "lenient_vec")]
    pub choices: Vec<CircuitChoices>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CircuitChoices {
    /// `normal` (Warframes) or `hard` (Steel Path: Incarnon Genesis adapters).
    pub category: String,
    pub category_key: Option<String>,
    /// Display names, unspaced for some weapons (`DualToxocyst`).
    pub choices: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SteelPath {
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    #[serde(deserialize_with = "lenient")]
    pub current_reward: Option<NamedCost>,
    /// Teshin's rotating offer, in the feed's order.
    #[serde(deserialize_with = "lenient_vec")]
    pub rotation: Vec<NamedCost>,
    #[serde(deserialize_with = "lenient_vec")]
    pub evergreens: Vec<NamedCost>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct NamedCost {
    pub name: String,
    pub cost: Option<u64>,
}

/// The sortie or the Archon Hunt: the same shape in the feed.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Hunt {
    /// DE's oid, which the inventory's last-sortie reward ids refer to (F14).
    pub id: Option<String>,
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    pub boss: Option<String>,
    pub faction: Option<String>,
    pub reward_pool: Option<String>,
    #[serde(deserialize_with = "lenient_vec")]
    pub missions: Vec<HuntMission>,
    #[serde(deserialize_with = "lenient_vec")]
    pub variants: Vec<HuntMission>,
}

/// An Archon Hunt mission (`type`) or a sortie variant (`missionType`, `modifier`).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct HuntMission {
    pub node: Option<String>,
    #[serde(alias = "missionType", rename = "type")]
    pub mission_type: Option<String>,
    pub modifier: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Arbitration {
    pub node: Option<String>,
    #[serde(rename = "type")]
    pub mission_type: Option<String>,
    pub enemy: Option<String>,
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    /// warframestat's own "this is a placeholder" flag.
    pub expired: bool,
}

impl Arbitration {
    /// A real arbitration running now. warframestat often serves `SolNode000`, type `Unknown`,
    /// `expired: true` instead.
    pub fn running(&self, now: i64) -> bool {
        !self.expired
            && self
                .node
                .as_deref()
                .is_some_and(|node| node != "SolNode000")
            && self.activation.is_none_or(|at| at <= now)
            && self.expiry.is_some_and(|until| now < until)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Nightwave {
    pub season: Option<u32>,
    pub tag: Option<String>,
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    #[serde(deserialize_with = "lenient_vec")]
    pub active_challenges: Vec<NightwaveChallenge>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct NightwaveChallenge {
    pub id: Option<String>,
    pub title: Option<String>,
    pub desc: Option<String>,
    pub is_daily: bool,
    pub is_elite: bool,
    pub reputation: Option<u32>,
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyndicateMission {
    pub id: Option<String>,
    /// Display name, such as `Ostrons` or `Entrati`.
    pub syndicate: String,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    #[serde(deserialize_with = "lenient_vec")]
    pub jobs: Vec<Bounty>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Bounty {
    pub id: Option<String>,
    #[serde(rename = "type")]
    pub title: Option<String>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
    pub enemy_levels: Vec<u32>,
    #[serde(rename = "minMR")]
    pub min_mr: Option<u32>,
    /// Every stage's rotation, flattened: an item recurs once per stage it can drop at.
    #[serde(deserialize_with = "lenient_vec")]
    pub reward_pool_drops: Vec<BountyDrop>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct BountyDrop {
    pub item: String,
    pub rarity: Option<String>,
    /// Percent.
    pub chance: Option<f64>,
    pub count: Option<u32>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Archimedea {
    pub id: Option<String>,
    /// `CT_LAB` (Deep) or `CT_HEX` (Temporal). warframestat's `type` is a spaced-out copy.
    pub type_key: Option<String>,
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Descendia {
    pub id: Option<String>,
    #[serde(with = "iso")]
    pub activation: Option<i64>,
    #[serde(with = "iso")]
    pub expiry: Option<i64>,
}

/// A worldstate path as the catalog and the inventory name it: the store prefix goes, so
/// `/Lotus/StoreItems/Weapons/...` and `/Lotus/StoreItems/Types/Game/Projections/...` become
/// `/Lotus/Weapons/...` and `/Lotus/Types/Game/Projections/...`.
pub fn catalog_path(path: &str) -> String {
    path.replacen("/StoreItems/", "/", 1)
}

/// A relic path without its refinement suffix (`...Bronze` → `...`), so every refinement of one
/// relic shares a key. `None` for anything that is not a relic.
pub fn relic_base_path(path: &str) -> Option<String> {
    let path = catalog_path(path);
    if !path.contains("/Projections/") {
        return None;
    }
    let base = ["Bronze", "Silver", "Gold", "Platinum"]
        .iter()
        .find_map(|suffix| path.strip_suffix(suffix))
        .unwrap_or(&path);
    Some(base.to_owned())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Vendor {
    Baro,
    Varzia,
}

impl Vendor {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Baro => "Baro Ki'Teer",
            Self::Varzia => "Varzia",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Currency {
    Ducats,
    Aya,
    /// Varzia's second currency, separate from Aya and from platinum. Not an inventory item:
    /// the inventory carries it as the top-level `PrimeTokens` count.
    RegalAya,
}

impl Currency {
    /// The inventory path that counts this currency, where one exists.
    pub const fn path(self) -> Option<&'static str> {
        match self {
            Self::Ducats => Some(DUCATS_PATH),
            Self::Aya => Some(AYA_PATH),
            Self::RegalAya => None,
        }
    }
}

/// Something a vendor present now sells (F6's "only while in stock" route).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    /// Catalog path. For a Varzia relic, the relic's path without the refinement suffix.
    pub item: String,
    pub vendor: Vendor,
    pub currency: Currency,
    pub cost: u64,
    /// Baro's credit price, on top of the ducats.
    pub credits: Option<u64>,
    pub until: Option<i64>,
}

/// What Baro and Varzia sell right now. A vendor not present now offers nothing; bundles
/// (`/Packages/`) are left out, since they are not catalog items.
pub fn offers(world: &WorldState, now: i64) -> Vec<Offer> {
    let mut out = Vec::new();
    for (vendor, trader) in [
        (Vendor::Baro, &world.void_trader),
        (Vendor::Varzia, &world.vault_trader),
    ] {
        let Some(trader) = trader.as_ref().filter(|trader| trader.present(now)) else {
            continue;
        };
        for entry in &trader.inventory {
            let Some(raw) = entry.unique_name.as_deref() else {
                continue;
            };
            if raw.contains("/Packages/") {
                continue;
            }
            let offer = match vendor {
                Vendor::Baro => entry.ducats.map(|cost| Offer {
                    item: catalog_path(raw),
                    vendor,
                    currency: Currency::Ducats,
                    cost,
                    credits: entry.credits,
                    until: trader.expiry,
                }),
                Vendor::Varzia => match relic_base_path(raw) {
                    Some(base) => entry.credits.map(|cost| (base, Currency::Aya, cost)),
                    None => entry
                        .ducats
                        .map(|cost| (catalog_path(raw), Currency::RegalAya, cost)),
                }
                .map(|(item, currency, cost)| Offer {
                    item,
                    vendor,
                    currency,
                    cost,
                    credits: None,
                    until: trader.expiry,
                }),
            };
            out.extend(offer);
        }
    }
    out
}

/// Timestamps in warframestat's ISO form both ways, so the cache file reads back through the
/// same strict parser as a fetch.
mod iso {
    use serde::{Deserialize, Deserializer, Serializer};
    use serde_json::Value;

    use crate::time::{format_timestamp, parse_timestamp};

    pub fn serialize<S: Serializer>(value: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(unix) => serializer.serialize_str(&format_timestamp(*unix)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<i64>, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::String(text) => parse_timestamp(&text),
            _ => None,
        })
    }
}

fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).ok())
}

fn lenient_vec<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::Array(items) => items
            .into_iter()
            .filter_map(|item| serde_json::from_value(item).ok())
            .collect(),
        _ => Vec::new(),
    })
}
