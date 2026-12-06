//! DE's official drop tables, as parsed by WFCD at `drops.warframestat.us/data/all.json`: the two
//! facts WFCD's item catalog leaves out, a bounty reward's **stage** and a syndicate offering's
//! **standing** price.
//!
//! The tables name items by display name only. Each record joins to a path through the graph's
//! name index, and only when the name means exactly one item: an ambiguous or unknown name is
//! skipped and counted, never guessed.
//!
//! They are also the vaulting authority: a relic some mission or bounty drops is unvaulted.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

use crate::GraphError;

pub const DROP_TABLES_HOST: &str = "drops.warframestat.us";
pub(crate) const DROP_TABLES_URL: &str = "https://drops.warframestat.us/data/all.json";
/// A few bytes that change whenever the tables do, so a refresh skips the 6.7 MB file.
pub(crate) const DROP_TABLES_INFO_URL: &str = "https://drops.warframestat.us/data/info.json";

/// The bounty tables, and where each one's bounties are given. WFCD's catalog spells the place
/// the same way in its own drop locations; these are used only for a record the catalog lacks.
const BOUNTY_TABLES: [(&str, &str); 6] = [
    ("cetusBountyRewards", "Earth/Cetus"),
    ("solarisBountyRewards", "Venus/Orb Vallis"),
    ("deimosRewards", "Deimos/Cambion Drift"),
    ("zarimanRewards", "Zariman Ten Zero"),
    ("entratiLabRewards", "Deimos/Albrecht's Laboratories"),
    ("hexRewards", "Höllvania"),
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BountyRecord {
    pub place: &'static str,
    pub bounty: String,
    pub rotation: Option<char>,
    pub stage: Option<String>,
    pub item: String,
    pub chance: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OfferRecord {
    pub syndicate: String,
    pub vendor: Option<String>,
    pub rank: Option<String>,
    pub item: String,
    pub standing: Option<u32>,
}

#[derive(Default)]
pub(crate) struct DropTables {
    pub bounties: Vec<BountyRecord>,
    pub offers: Vec<OfferRecord>,
    /// Every relic a current mission, key mission, rotating mission or bounty drops, as the
    /// tables name it at Intact ("Axi S20 Relic"; a Radiant listing counts for its relic). None
    /// when the file has no mission rewards: it then says nothing about vaulting.
    pub relic_drops: Option<BTreeSet<String>>,
}

/// The tables whose records are missions or bounties. Syndicate offers are not drops, and
/// Varzia is not in the file at all.
const MISSION_TABLES: [&str; 3] = ["missionRewards", "keyRewards", "transientRewards"];

#[derive(Deserialize)]
struct RawBountyTable {
    #[serde(rename = "bountyLevel")]
    bounty_level: String,
    #[serde(default)]
    rewards: BTreeMap<String, Vec<RawBountyReward>>,
}

#[derive(Deserialize)]
struct RawBountyReward {
    #[serde(rename = "itemName")]
    item_name: String,
    #[serde(default)]
    chance: Option<f64>,
    #[serde(default)]
    stage: Option<String>,
}

#[derive(Deserialize)]
struct RawOffer {
    item: String,
    #[serde(default)]
    place: String,
    #[serde(default)]
    standing: Option<u32>,
}

pub(crate) fn parse(bytes: &[u8]) -> Result<DropTables, GraphError> {
    let doc: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(bytes).map_err(|_| GraphError::InvalidJson)?;
    let mut tables = DropTables::default();
    for (key, place) in BOUNTY_TABLES {
        let Some(value) = doc.get(key) else { continue };
        let bounties: Vec<RawBountyTable> =
            serde_json::from_value(value.clone()).map_err(|_| GraphError::InvalidJson)?;
        for bounty in bounties {
            for (rotation, rewards) in bounty.rewards {
                let rotation = single_letter(&rotation);
                for reward in rewards {
                    tables.bounties.push(BountyRecord {
                        place,
                        bounty: bounty.bounty_level.clone(),
                        rotation,
                        stage: reward.stage,
                        item: reward.item_name,
                        chance: reward.chance.unwrap_or(0.0),
                    });
                }
            }
        }
    }
    if doc.contains_key("missionRewards") {
        let mut relics = BTreeSet::new();
        let keys = MISSION_TABLES
            .iter()
            .chain(BOUNTY_TABLES.iter().map(|(key, _)| key));
        for value in keys.filter_map(|key| doc.get(*key)) {
            collect_relics(value, &mut relics);
        }
        tables.relic_drops = Some(relics);
    }
    if let Some(value) = doc.get("syndicates") {
        let syndicates: BTreeMap<String, Vec<RawOffer>> =
            serde_json::from_value(value.clone()).map_err(|_| GraphError::InvalidJson)?;
        for (syndicate, offers) in syndicates {
            for offer in offers {
                let (vendor, rank) = parse_place(&syndicate, &offer.place);
                tables.offers.push(OfferRecord {
                    syndicate: syndicate.clone(),
                    vendor,
                    rank,
                    item: offer.item,
                    standing: offer.standing,
                });
            }
        }
    }
    Ok(tables)
}

fn single_letter(text: &str) -> Option<char> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), None) if letter.is_ascii_uppercase() => Some(letter),
        _ => None,
    }
}

/// "Ostron (Hok), Neutral" is vendor Hok at rank Neutral; "Steel Meridian, Brave" has no
/// vendor; "Cephalon Simaris" has neither.
fn parse_place(syndicate: &str, place: &str) -> (Option<String>, Option<String>) {
    let (head, rank) = match place.rsplit_once(", ") {
        Some((head, rank)) => (head, Some(rank.to_owned())),
        None => (place, None),
    };
    let vendor = head
        .strip_prefix(syndicate)
        .and_then(|rest| rest.strip_prefix(" ("))
        .and_then(|rest| rest.strip_suffix(')'))
        .map(str::to_owned);
    (vendor, rank)
}

/// Bounty names are spelled with stray double spaces in both sources ("Level  50 - 55
/// Zariman Bounty"); compare them with whitespace collapsed.
pub(crate) fn same_bounty(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// Every `itemName` under `value` that names a relic, at Intact.
fn collect_relics(value: &serde_json::Value, out: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::String(name)) = map.get("itemName") {
                let name = name.strip_suffix(" (Radiant)").unwrap_or(name);
                if name.ends_with(" Relic") {
                    out.insert(name.to_owned());
                }
            }
            map.values().for_each(|value| collect_relics(value, out));
        }
        serde_json::Value::Array(values) => {
            values.iter().for_each(|value| collect_relics(value, out))
        }
        _ => {}
    }
}
