//! DE's official drop tables, as parsed by WFCD at `drops.warframestat.us/data/all.json`: the two
//! facts WFCD's item catalog leaves out, a bounty reward's **stage** and a syndicate offering's
//! **standing** price.
//!
//! The tables name items by display name only. Each record joins to a path through the graph's
//! name index, and only when the name means exactly one item: an ambiguous or unknown name is
//! skipped and counted, never guessed.
//!
//! They are also the authority on relics: a relic some mission or bounty drops is unvaulted, and
//! those records, with their odds, are its only current farm routes.

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

use crate::{GraphError, Source};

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
    /// Every relic a current mission, key mission, rotating mission or bounty drops, keyed as
    /// the tables name it at Intact ("Axi S20 Relic"), with those routes. None when the file has
    /// no mission rewards: it then says nothing about relics. Syndicate offers are not drops, and
    /// Varzia is not in the file at all.
    pub relic_routes: Option<BTreeMap<String, RelicRoutes>>,
}

/// Where a relic drops now, best chance first: as Intact, and as Radiant ("Axi A21 Relic
/// (Radiant)" from Void Storms and some bounties).
#[derive(Clone, Debug, Default)]
pub(crate) struct RelicRoutes {
    pub intact: Vec<Source>,
    pub radiant: Vec<Source>,
}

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
    if let Some(missions) = doc.get("missionRewards").and_then(Value::as_object) {
        tables.relic_routes = Some(relic_routes(missions, &doc, &tables.bounties));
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

/// Every relic record in the mission, key mission, rotating mission and bounty tables.
fn relic_routes(
    missions: &serde_json::Map<String, Value>,
    doc: &BTreeMap<String, Value>,
    bounties: &[BountyRecord],
) -> BTreeMap<String, RelicRoutes> {
    let mut routes: BTreeMap<String, RelicRoutes> = BTreeMap::new();
    let mut add = |name: &str, source: Source| {
        let (name, radiant) = match name.strip_suffix(" (Radiant)") {
            Some(name) => (name, true),
            None => (name, false),
        };
        if !name.ends_with(" Relic") {
            return;
        }
        let entry = routes.entry(name.to_owned()).or_default();
        let list = if radiant {
            &mut entry.radiant
        } else {
            &mut entry.intact
        };
        if !list.contains(&source) {
            list.push(source);
        }
    };
    for (planet, nodes) in missions {
        for (node, mission) in nodes.as_object().into_iter().flatten() {
            let mode = mission
                .get("gameMode")
                .and_then(Value::as_str)
                .unwrap_or("");
            // The tables file a node's caches as their own node, "Sabmir Cloud (Caches)" with
            // the mode "Caches"; the node is Sabmir Cloud.
            let node = node
                .strip_suffix(')')
                .and_then(|node| node.strip_suffix(mode))
                .and_then(|node| node.strip_suffix(" ("))
                .unwrap_or(node);
            for (rotation, name, chance) in rewards_of(mission.get("rewards")) {
                add(
                    name,
                    Source::Mission {
                        node: format!("{planet}/{node}"),
                        mission_type: mode.to_owned(),
                        rotation,
                        chance,
                        quantity: 1,
                    },
                );
            }
        }
    }
    for (key, field) in [
        ("keyRewards", "keyName"),
        ("transientRewards", "objectiveName"),
    ] {
        for table in doc.get(key).and_then(Value::as_array).into_iter().flatten() {
            let activity = table.get(field).and_then(Value::as_str).unwrap_or("");
            for (rotation, name, chance) in rewards_of(table.get("rewards")) {
                add(
                    name,
                    Source::Activity {
                        name: activity.to_owned(),
                        rotation,
                        chance,
                        quantity: 1,
                    },
                );
            }
        }
    }
    for record in bounties {
        add(
            &record.item,
            Source::Bounty {
                place: record.place.to_owned(),
                bounty: record.bounty.clone(),
                rotation: record.rotation,
                stage: record.stage.clone(),
                chance: record.chance,
                quantity: 1,
            },
        );
    }
    let chance = |source: &Source| match source {
        Source::Mission { chance, .. }
        | Source::Activity { chance, .. }
        | Source::Bounty { chance, .. } => *chance,
        _ => 0.0,
    };
    for entry in routes.values_mut() {
        for list in [&mut entry.intact, &mut entry.radiant] {
            list.sort_by(|a, b| chance(b).total_cmp(&chance(a)));
        }
    }
    routes
}

/// A reward table's records as (rotation, item name, chance): rewards keyed by rotation, or a
/// flat list whose records may each name their rotation.
fn rewards_of(value: Option<&Value>) -> Vec<(Option<char>, &str, f64)> {
    fn record(rotation: Option<char>, reward: &Value) -> Option<(Option<char>, &str, f64)> {
        let name = reward.get("itemName").and_then(Value::as_str)?;
        let chance = reward.get("chance").and_then(Value::as_f64).unwrap_or(0.0);
        Some((rotation, name, chance))
    }
    match value {
        Some(Value::Object(map)) => map
            .iter()
            .flat_map(|(rotation, rewards)| {
                let rotation = single_letter(rotation);
                rewards
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(move |reward| record(rotation, reward))
            })
            .collect(),
        Some(Value::Array(rewards)) => rewards
            .iter()
            .filter_map(|reward| {
                let rotation = reward
                    .get("rotation")
                    .and_then(Value::as_str)
                    .and_then(single_letter);
                record(rotation, reward)
            })
            .collect(),
        _ => Vec::new(),
    }
}
