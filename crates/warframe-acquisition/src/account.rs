use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use warframe_domain::{
    AccountProgress, Currencies, FoundryBuild, Helminth, NodeProgress, SyndicateStanding,
    is_known_syndicate,
};

use crate::inventory::validate_item_type;

/// The account sections the planner reads, taken out of the inventory response the item decoder
/// already parsed.
///
/// An allowlist, not a dump: every key is named in docs/companion/STATUS.md (F2) with its evidence.
/// The decoder names each one as a field, so every other key is skipped by the parser and never
/// kept. Nothing here asks the game for anything: it is the response Full mode already fetched.
///
/// Each value is kept as sent, `Some(Null)` for an explicit null. The rules, the same for every
/// section:
/// - absent, null or a shape this does not read is unknown (`None`);
/// - a well-formed empty section is known to be empty;
/// - one malformed row, or a tag twice, makes the whole section unknown, because a section with a
///   row missing cannot vouch for being complete;
/// - a tag the game does not define is dropped, so no string other than game content leaves the
///   response.
pub(crate) struct AccountSections {
    pub player_level: Option<Value>,
    pub affiliations: Option<Value>,
    pub missions: Option<Value>,
    pub player_skills: Option<Value>,
    pub infested_foundry: Option<Value>,
    pub regular_credits: Option<Value>,
    pub premium_credits: Option<Value>,
    pub premium_credits_free: Option<Value>,
    pub fusion_points: Option<Value>,
    pub prime_tokens: Option<Value>,
    /// `(key, value)` for every limit bin key, carried or not.
    pub daily_bins: Vec<(&'static str, Option<Value>)>,
}

/// `pending_recipes` and `xp_info` are borrowed because the item decoder reads them too.
pub(crate) fn read_account(
    sections: AccountSections,
    pending_recipes: Option<&Value>,
    xp_info: Option<&Value>,
) -> AccountProgress {
    let u64_of = |value: Option<Value>| value.as_ref().and_then(Value::as_u64);
    let (nodes, junctions) = match sections.missions.as_ref().and_then(missions) {
        Some((nodes, junctions)) => (Some(nodes), Some(junctions)),
        None => (None, None),
    };
    AccountProgress {
        mastery_rank: sections.player_level.as_ref().and_then(u32_of),
        syndicates: sections.affiliations.as_ref().and_then(syndicates),
        daily_standing_left: daily_bins(sections.daily_bins),
        nodes,
        junctions,
        intrinsics: sections.player_skills.as_ref().and_then(intrinsics),
        helminth: sections.infested_foundry.as_ref().and_then(helminth),
        foundry_builds: pending_recipes.and_then(foundry_builds),
        affinity: xp_info.and_then(affinity),
        currencies: Currencies {
            credits: u64_of(sections.regular_credits),
            platinum: u64_of(sections.premium_credits),
            platinum_free: u64_of(sections.premium_credits_free),
            endo: u64_of(sections.fusion_points),
            regal_aya: u64_of(sections.prime_tokens),
        },
        // Rivens and the progression sections are read by the fork-only modules.
        ..AccountProgress::default()
    }
}

/// Every bin the response carried must read, or no bin is believed: a bin dropped from a known map
/// would look like one never carried. A bin not carried has no entry, which reads as unknown.
fn daily_bins(bins: Vec<(&'static str, Option<Value>)>) -> Option<BTreeMap<String, i64>> {
    bins.into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .map(|(key, value)| value.as_i64().map(|left| (key.to_owned(), left)))
        .collect::<Option<BTreeMap<_, _>>>()
        .filter(|bins| !bins.is_empty())
}

fn u32_of(value: &Value) -> Option<u32> {
    u32::try_from(value.as_u64()?).ok()
}

/// A Lotus path the item decoder would accept, so a planner can key on it.
fn path_of(value: &Value) -> Option<String> {
    let path = value.as_str()?;
    validate_item_type(path).then(|| path.to_owned())
}

/// Rows of a list section, each converted or the whole section unknown. A converter returns
/// `Some(None)` for a well-formed row to leave out, such as a tag the game does not define.
fn all_rows<T>(value: &Value, row: impl Fn(&Value) -> Option<Option<T>>) -> Option<Vec<T>> {
    let rows = value.as_array()?;
    let mut kept = Vec::with_capacity(rows.len());
    for each in rows {
        if let Some(converted) = row(each)? {
            kept.push(converted);
        }
    }
    Some(kept)
}

/// Whether every tag is distinct.
fn distinct<'a>(tags: impl IntoIterator<Item = &'a str>) -> bool {
    let mut seen = BTreeSet::new();
    tags.into_iter().all(|tag| seen.insert(tag))
}

fn syndicates(value: &Value) -> Option<Vec<SyndicateStanding>> {
    let rows = all_rows(value, |row| {
        let tag = row.get("Tag")?.as_str()?;
        let standing = row.get("Standing")?.as_i64()?;
        // The game leaves `Title` out at rank 0.
        let title = match row.get("Title") {
            None => Some(0),
            Some(title) => title.as_i64().and_then(|title| i32::try_from(title).ok()),
        };
        Some(is_known_syndicate(tag).then(|| SyndicateStanding {
            tag: tag.to_owned(),
            standing,
            title,
        }))
    })?;
    distinct(rows.iter().map(|row| row.tag.as_str())).then_some(rows)
}

/// Nodes and junctions, both out of `Missions`.
fn missions(value: &Value) -> Option<(Vec<NodeProgress>, Vec<NodeProgress>)> {
    let rows = all_rows(value, |row| {
        let tag = row.get("Tag")?.as_str()?;
        let completes = u32_of(row.get("Completes")?)?;
        // `Tier` is written as 1 once the node is done on the Steel Path, and left out before.
        let steel_path = match row.get("Tier") {
            None => Some(false),
            Some(tier) => match tier.as_u64() {
                Some(0) => Some(false),
                Some(1) => Some(true),
                _ => None,
            },
        };
        Some(region_kind(tag).map(|kind| {
            (
                kind,
                NodeProgress {
                    tag: tag.to_owned(),
                    completes,
                    steel_path,
                },
            )
        }))
    })?;
    if !distinct(rows.iter().map(|(_, row)| row.tag.as_str())) {
        return None;
    }
    let (junctions, nodes): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .partition(|(kind, _)| *kind == Region::Junction);
    Some((
        nodes.into_iter().map(|(_, row)| row).collect(),
        junctions.into_iter().map(|(_, row)| row).collect(),
    ))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Region {
    Node,
    Junction,
}

/// Whether a `Missions` tag is an `ExportRegions` key, and which kind. Numbered nodes are matched
/// by family so a node added in a later patch still reads; junctions and the named regions are
/// listed, from warframe-public-export-plus 0.6.13 (`scripts/gen-account-registries.py`).
fn region_kind(tag: &str) -> Option<Region> {
    if JUNCTIONS.contains(&tag) {
        return Some(Region::Junction);
    }
    let numbered = NODE_FAMILIES.iter().any(|family| {
        tag.strip_prefix(family)
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
    });
    (numbered || NAMED_REGIONS.contains(&tag)).then_some(Region::Node)
}

const NODE_FAMILIES: &[&str] = &[
    "SolNode",
    "ClanNode",
    "SettlementNode",
    "CrewBattleNode",
    "EventNode",
    "PvpNode",
];

const JUNCTIONS: &[&str] = &[
    "CeresToJupiterJunction",
    "EarthToMarsJunction",
    "EarthToVenusJunction",
    "ErisToSednaJunction",
    "JupiterToEuropaJunction",
    "JupiterToSaturnJunction",
    "MarsToCeresJunction",
    "MarsToPhobosJunction",
    "NeptuneToPlutoJunction",
    "PlutoToErisJunction",
    "SaturnToUranusJunction",
    "UranusToNeptuneJunction",
    "VenusToMercuryJunction",
];

const NAMED_REGIONS: &[&str] = &[
    "1999Hub",
    "CetusHub4",
    "DeimosHub",
    "EarthHUB",
    "EntratiLabHub",
    "IronwakeHUB3",
    "JadeShadows2HUB",
    "MercuryHUB",
    "NokkoColony",
    "PlutoHUB",
    "SaturnHUB",
    "SolarisUnitedHub1",
    "TradeHUB1",
    "ZarimanHub",
];

/// The eleven skills the game defines; any other key is ignored.
const SKILLS: &[&str] = &[
    "LPP_SPACE",
    "LPS_PILOTING",
    "LPS_GUNNERY",
    "LPS_TACTICAL",
    "LPS_ENGINEERING",
    "LPS_COMMAND",
    "LPP_DRIFTER",
    "LPS_DRIFT_COMBAT",
    "LPS_DRIFT_RIDING",
    "LPS_DRIFT_OPPORTUNITY",
    "LPS_DRIFT_ENDURANCE",
];

fn intrinsics(value: &Value) -> Option<BTreeMap<String, u32>> {
    let skills = value.as_object()?;
    SKILLS
        .iter()
        .filter_map(|key| Some((*key, skills.get(*key)?)))
        .map(|(key, value)| Some((key.to_owned(), u32_of(value)?)))
        .collect()
}

fn helminth(value: &Value) -> Option<Helminth> {
    let foundry = value.as_object()?;
    let subsumed = foundry
        .get("ConsumedSuits")
        .and_then(|suits| all_rows(suits, |suit| Some(Some(path_of(suit.get("s")?)?))))
        // A Warframe subsumed twice is two answers for one entry; only this member is unknown.
        .filter(|suits| distinct(suits.iter().map(String::as_str)));
    let resources = foundry.get("Resources").and_then(|rows| {
        let rows = all_rows(rows, |row| {
            Some(Some((
                path_of(row.get("ItemType")?)?,
                row.get("Count")?.as_u64()?,
            )))
        })?;
        let count = rows.len();
        let resources = rows.into_iter().collect::<BTreeMap<_, _>>();
        (resources.len() == count).then_some(resources)
    });
    Some(Helminth {
        subsumed,
        resources,
        xp: foundry.get("XP").and_then(Value::as_u64),
    })
}

fn foundry_builds(value: &Value) -> Option<Vec<FoundryBuild>> {
    all_rows(value, |row| {
        Some(Some(FoundryBuild {
            recipe: path_of(row.get("ItemType")?)?,
            completes_at_ms: row.get("CompletionDate").and_then(unix_ms),
        }))
    })
}

/// A repeated path keeps the larger reading, as `MasteryFacts` does: the larger is the one the
/// game last wrote.
fn affinity(value: &Value) -> Option<BTreeMap<String, u64>> {
    let rows = all_rows(value, |row| {
        Some(Some((
            path_of(row.get("ItemType")?)?,
            row.get("XP")?.as_u64()?,
        )))
    })?;
    let mut affinity = BTreeMap::new();
    for (path, xp) in rows {
        affinity
            .entry(path)
            .and_modify(|kept: &mut u64| *kept = (*kept).max(xp))
            .or_insert(xp);
    }
    Some(affinity)
}

/// A date as the response writes it, exactly, or unknown: `{"$date":{"$numberLong":"<ms>"}}`, or
/// the legacy `{"sec":..,"usec":..}` with whole microseconds below one second.
pub(crate) fn unix_ms(value: &Value) -> Option<i64> {
    if let Some(long) = value.get("$date").and_then(|date| date.get("$numberLong")) {
        return match long {
            Value::String(text) => text.parse().ok(),
            other => other.as_i64(),
        };
    }
    let seconds = value.get("sec")?.as_i64()?;
    let micros = value
        .get("usec")?
        .as_i64()
        .filter(|micros| (0..1_000_000).contains(micros))?;
    seconds.checked_mul(1_000)?.checked_add(micros / 1_000)
}
