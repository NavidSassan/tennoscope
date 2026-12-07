//! Owned rivens with what warframe.market's auctions ask for them.
//!
//! The owned side is F2's parse of the player's own `Upgrades[]` rows: the placeholder path, the
//! weapon (`compat`) and the rolled buff and curse tags. The market side is two public v2 tables
//! (riven weapons and attributes, both carrying `gameRef`, so a weapon path and a fingerprint tag
//! join them exactly) and v1's auction search, the only riven price source warframe.market has.
//! v1 is deprecated, so every failure there degrades to "no auction price" and nothing else.
//!
//! A veiled riven has no weapon yet; it keeps the daily dump's price for its veiled listing.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use warframe_market::MarketError;

/// One riven the player owns, in F2's shape.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedRiven {
    pub path: String,
    /// The weapon it is for; `None` while veiled.
    pub compat: Option<String>,
    pub level: Option<u32>,
    pub rerolls: Option<u32>,
    /// Fingerprint tags with their raw values, e.g. `("WeaponCritChanceMod", 123)`.
    pub buffs: Vec<(String, i64)>,
    pub curses: Vec<(String, i64)>,
}

/// F2's riven as the planner file stores it; the two shapes are field for field the same.
impl From<&planner_state::Riven> for OwnedRiven {
    fn from(riven: &planner_state::Riven) -> Self {
        Self {
            path: riven.path.clone(),
            compat: riven.compat.clone(),
            level: riven.level,
            rerolls: riven.rerolls,
            buffs: riven.buffs.clone(),
            curses: riven.curses.clone(),
        }
    }
}

impl OwnedRiven {
    /// Veiled rivens are the `Raw…` placeholders; unveiling swaps the path.
    pub fn veiled(&self) -> bool {
        self.path
            .rsplit('/')
            .next()
            .is_some_and(|leaf| leaf.starts_with("Raw"))
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RivenWeapon {
    pub path: String,
    pub slug: String,
    pub name: String,
    pub disposition: Option<f64>,
}

/// warframe.market's riven vocabulary, joined to the game's by `gameRef`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct RivenCatalog {
    weapons: HashMap<String, RivenWeapon>,
    /// Fingerprint tag → auction attribute slug.
    attributes: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Listing<T> {
    data: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WeaponRecord {
    slug: String,
    #[serde(default)]
    game_ref: Option<String>,
    #[serde(default)]
    disposition: Option<f64>,
    #[serde(default)]
    i18n: HashMap<String, Names>,
}

#[derive(Deserialize)]
struct Names {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttributeRecord {
    slug: String,
    #[serde(default)]
    game_ref: Option<String>,
}

impl RivenCatalog {
    /// Build from `/v2/riven/weapons` and `/v2/riven/attributes`.
    pub fn from_responses(weapons: &[u8], attributes: &[u8]) -> Result<Self, MarketError> {
        let weapons: Listing<WeaponRecord> =
            serde_json::from_slice(weapons).map_err(|_| MarketError::Malformed)?;
        let attributes: Listing<AttributeRecord> =
            serde_json::from_slice(attributes).map_err(|_| MarketError::Malformed)?;
        Ok(Self {
            weapons: weapons
                .data
                .into_iter()
                .filter_map(|record| {
                    let path = record.game_ref.filter(|path| path.starts_with("/Lotus/"))?;
                    let name = record
                        .i18n
                        .get("en")
                        .map(|names| names.name.clone())
                        .unwrap_or_else(|| record.slug.clone());
                    Some((
                        path.clone(),
                        RivenWeapon {
                            path,
                            slug: record.slug,
                            name,
                            disposition: record.disposition,
                        },
                    ))
                })
                .collect(),
            attributes: attributes
                .data
                .into_iter()
                .filter_map(|record| Some((record.game_ref?, record.slug)))
                .collect(),
        })
    }

    pub fn weapon(&self, path: &str) -> Option<&RivenWeapon> {
        self.weapons.get(path)
    }

    pub fn attribute(&self, tag: &str) -> Option<&str> {
        self.attributes.get(tag).map(String::as_str)
    }
}

/// One direct-sale riven auction, with nothing about who listed it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RivenAuction {
    pub weapon_slug: String,
    pub buyout: u32,
    pub positives: BTreeSet<String>,
    pub rerolls: u32,
}

#[derive(Deserialize)]
struct SearchResponse {
    payload: SearchPayload,
}

#[derive(Deserialize)]
struct SearchPayload {
    auctions: Vec<AuctionRecord>,
}

/// No `owner`, `winner` or `id` field: serde skips them, so the seller's name and id are never
/// held, logged or stored.
#[derive(Deserialize)]
struct AuctionRecord {
    #[serde(default)]
    buyout_price: Option<u32>,
    #[serde(default)]
    visible: bool,
    #[serde(default)]
    closed: bool,
    #[serde(default)]
    is_direct_sell: bool,
    item: AuctionItem,
}

#[derive(Deserialize)]
struct AuctionItem {
    #[serde(default)]
    weapon_url_name: String,
    #[serde(default)]
    re_rolls: u32,
    #[serde(default)]
    attributes: Vec<AuctionAttribute>,
}

#[derive(Deserialize)]
struct AuctionAttribute {
    url_name: String,
    #[serde(default)]
    positive: bool,
}

impl RivenAuction {
    /// The open direct sales in a v1 `/auctions/search?type=riven` body.
    ///
    /// Bidding auctions are left out: their buyout is a ceiling nobody has to meet, so it says
    /// nothing about what the riven sells for.
    pub fn parse_search(body: &[u8]) -> Result<Vec<Self>, MarketError> {
        let response: SearchResponse =
            serde_json::from_slice(body).map_err(|_| MarketError::Malformed)?;
        Ok(response
            .payload
            .auctions
            .into_iter()
            .filter(|record| record.visible && !record.closed && record.is_direct_sell)
            .filter_map(|record| {
                Some(Self {
                    buyout: record.buyout_price.filter(|price| *price > 0)?,
                    weapon_slug: record.item.weapon_url_name,
                    rerolls: record.item.re_rolls,
                    positives: record
                        .item
                        .attributes
                        .into_iter()
                        .filter(|attribute| attribute.positive)
                        .map(|attribute| attribute.url_name)
                        .collect(),
                })
            })
            .collect())
    }
}

/// What a set of auctions asks.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct RivenQuote {
    pub sample: u32,
    pub lowest: u32,
    /// The lower median, so an even sample never quotes a price nobody asked.
    pub median: u32,
}

impl RivenQuote {
    fn of(mut prices: Vec<u32>) -> Option<Self> {
        prices.sort_unstable();
        Some(Self {
            sample: u32::try_from(prices.len()).unwrap_or(u32::MAX),
            lowest: *prices.first()?,
            median: prices[(prices.len() - 1) / 2],
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RivenPrice {
    pub path: String,
    pub veiled: bool,
    pub weapon_path: Option<String>,
    pub weapon_name: Option<String>,
    /// Every open direct sale for the weapon.
    pub weapon: Option<RivenQuote>,
    /// Only the sales whose positive rolls are exactly this riven's.
    pub similar: Option<RivenQuote>,
    /// The daily dump's price, which is what a veiled riven trades at.
    pub daily: Option<u32>,
}

/// Price one owned riven against the auctions fetched for its weapon.
///
/// `auctions` is `None` when the search was not made or failed; the riven is still listed, with
/// no auction price, so a deprecated endpoint going away costs one column and not the view.
pub fn price_riven(
    riven: &OwnedRiven,
    catalog: &RivenCatalog,
    auctions: Option<&[RivenAuction]>,
    daily: Option<u32>,
) -> RivenPrice {
    let weapon = riven
        .compat
        .as_deref()
        .and_then(|path| catalog.weapon(path));
    let for_weapon: Vec<&RivenAuction> = match (weapon, auctions) {
        (Some(weapon), Some(auctions)) => auctions
            .iter()
            .filter(|auction| auction.weapon_slug == weapon.slug)
            .collect(),
        _ => Vec::new(),
    };
    // Every buff must map: a riven with one roll the market cannot name has no exact peers.
    let rolls: Option<BTreeSet<String>> = riven
        .buffs
        .iter()
        .map(|(tag, _)| catalog.attribute(tag).map(str::to_owned))
        .collect();
    let similar = rolls.filter(|rolls| !rolls.is_empty()).and_then(|rolls| {
        RivenQuote::of(
            for_weapon
                .iter()
                .filter(|auction| auction.positives == rolls)
                .map(|auction| auction.buyout)
                .collect(),
        )
    });
    RivenPrice {
        path: riven.path.clone(),
        veiled: riven.veiled(),
        weapon_path: riven.compat.clone(),
        weapon_name: weapon.map(|weapon| weapon.name.clone()),
        weapon: RivenQuote::of(for_weapon.iter().map(|auction| auction.buyout).collect()),
        similar,
        daily,
    }
}
