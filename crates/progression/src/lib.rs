//! F11 mastery and progression: every mastery source in the game, done or not done, and how
//! much each still pays.
//!
//! Inputs are what the planner's own file holds after a sync: held rows (path, quantity,
//! mastered) and the account sections F2 decodes. Every account section is optional, and a
//! missing one turns the parts that need it into "unknown" rather than zero.

#![forbid(unsafe_code)]

mod collection;
mod gear;
mod sources;

use std::collections::BTreeMap;

use planner_state::{AccountRecord, SyncView};
use serde::{Deserialize, Deserializer, Serialize};

pub use collection::{
    ArchonShardLine, Element, Evolution, Family, FrameRef, HelminthReport, HelminthResource,
    IncarnonLine, NemesisLine, ProgenitorFrame, ProgenitorLine, QuestLine, nemesis_bonus_pct,
};
pub use gear::{item_mastery_xp, rank_from_affinity};
// The planner file's record types, so a stored sync feeds the report without a copy.
pub use planner_state::{InstalledShard, NemesisWeapon, NodeProgress};
pub use sources::{BundledNode, bundled_nodes, bundled_source};

/// Mastery XP a junction's first win pays, once on the normal chart and once on the Steel Path.
pub const JUNCTION_XP: u32 = 1000;
/// Mastery XP per intrinsic rank, Railjack and Drifter alike.
pub const INTRINSIC_RANK_XP: u32 = 1500;
/// Every intrinsic school stops at rank 10.
pub const INTRINSIC_MAX_RANK: u32 = 10;

/// Total mastery XP the given Mastery Rank needs: 2,500 × rank² up to 30, then 147,500 per
/// Legendary rank.
pub fn mastery_rank_threshold(rank: u32) -> u64 {
    let rank = u64::from(rank);
    if rank <= 30 {
        2_500 * rank * rank
    } else {
        2_250_000 + 147_500 * (rank - 30)
    }
}

/// One entry of the WFCD item catalog, keeping only what mastery needs.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    #[serde(rename = "uniqueName", default)]
    pub path: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(rename = "type", default)]
    pub item_type: String,
    #[serde(default, deserialize_with = "lenient_bool")]
    pub masterable: bool,
    #[serde(default)]
    pub max_level_cap: Option<u32>,
    #[serde(default, deserialize_with = "lenient_bool")]
    pub is_prime: bool,
    /// Whether the entry has a recipe: the tie-break between duplicate catalog entries.
    #[serde(rename = "components", default, deserialize_with = "non_empty")]
    pub has_components: bool,
}

fn lenient_bool<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(matches!(
        serde_json::Value::deserialize(deserializer)?,
        serde_json::Value::Bool(true)
    ))
}

fn non_empty<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(matches!(
        serde_json::Value::deserialize(deserializer)?,
        serde_json::Value::Array(list) if !list.is_empty()
    ))
}

/// The item catalog, in catalog order.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    items: Vec<CatalogItem>,
    by_path: BTreeMap<String, usize>,
}

impl Catalog {
    pub fn new(items: Vec<CatalogItem>) -> Self {
        let mut by_path = BTreeMap::new();
        for (index, item) in items.iter().enumerate() {
            by_path.entry(item.path.clone()).or_insert(index);
        }
        Self { items, by_path }
    }

    /// TennoScope's cached catalog (`{"catalog": [...]}`) or a bare WFCD item list.
    pub fn from_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Doc {
            Wrapped { catalog: Vec<CatalogItem> },
            Bare(Vec<CatalogItem>),
        }
        let items = match serde_json::from_slice(bytes)? {
            Doc::Wrapped { catalog } | Doc::Bare(catalog) => catalog,
        };
        Ok(Self::new(items))
    }

    pub fn items(&self) -> &[CatalogItem] {
        &self.items
    }

    pub fn get(&self, path: &str) -> Option<&CatalogItem> {
        self.by_path.get(path).map(|&index| &self.items[index])
    }
}

/// One held row of a sync: TennoScope's item id, the count held and the game's mastered flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldRow {
    pub path: String,
    pub quantity: u32,
    pub mastered: bool,
}

/// The account sections of one sync. `None` is unknown; `Some` of an empty value is known empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    pub mastery_rank: Option<u32>,
    /// XPInfo affinity per item path, modular items on the part that earns their mastery.
    pub affinity: Option<BTreeMap<String, u64>>,
    pub nodes: Option<Vec<NodeProgress>>,
    pub junctions: Option<Vec<NodeProgress>>,
    /// `LPS_*` ranks and `LPP_*` unspent points, keyed as the inventory names them.
    pub intrinsics: Option<BTreeMap<String, u32>>,
    pub helminth_subsumed: Option<Vec<String>>,
    pub helminth_resources: Option<BTreeMap<String, u64>>,
    /// Quest key path → completed, `None` when the row doesn't say.
    pub quests: Option<BTreeMap<String, Option<bool>>>,
    pub nemesis_weapons: Option<Vec<NemesisWeapon>>,
    /// Evolution identity (the base weapon's path) → Incarnon evolution rank, `None` when the
    /// row doesn't say.
    pub incarnon_evolution: Option<BTreeMap<String, Option<u32>>>,
    /// Held weapon path → whether its Genesis is installed (`Features & 512`), `None` when the
    /// row's features are unknown. A weapon absent from a known map is not held.
    pub incarnon_installed: Option<BTreeMap<String, Option<bool>>>,
    pub installed_shards: Option<Vec<InstalledShard>>,
}

/// Where mastery comes from, in the order the mastery tab lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Warframes,
    Primary,
    Secondary,
    Melee,
    Companions,
    Archwing,
    Zaw,
    Kitgun,
    Amp,
    KDrive,
    Moa,
    Hound,
    StarChart,
    SteelPath,
    RailjackIntrinsics,
    DrifterIntrinsics,
}

/// One mastery source's progress. `unknown` counts entries whose mastery is unknown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceProgress {
    pub source: Source,
    pub done: u32,
    pub unknown: u32,
    pub total: u32,
    pub xp_total: u64,
    /// XP still to earn, only when it is exact: every remaining entry's earned XP is known.
    pub xp_left: Option<u64>,
    /// XP still to earn, counting every entry whose earned XP is unknown in full.
    pub xp_left_at_most: u64,
}

impl SourceProgress {
    fn new(source: Source) -> Self {
        Self {
            source,
            done: 0,
            unknown: 0,
            total: 0,
            xp_total: 0,
            xp_left: None,
            xp_left_at_most: 0,
        }
    }
}

/// What the game knows about one masterable item, ordered as the tab sorts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GearState {
    /// Held and not mastered: level it.
    Leveling,
    /// Neither held nor mastered.
    Missing,
    /// Not mastered, and nothing proves it is held: a modular part with an affinity reading.
    /// `rank` and `xp_earned` show any partial mastery.
    Unmastered,
    /// Nothing says whether it is mastered: a modular part without affinity data, or an item
    /// the game flags mastered against a lower cap than its own, with no reading.
    Unknown,
    Mastered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GearLine {
    pub path: String,
    pub name: String,
    /// Other catalog paths of the same item (duplicate catalog entries).
    pub aliases: Vec<String>,
    pub source: Source,
    /// Mastery XP the item pays at its max rank.
    pub xp: u32,
    pub max_rank: u32,
    pub state: GearState,
    /// Rank reached, from affinity, or the max rank when the game flags a cap-30 item mastered
    /// and no reading says otherwise; `None` when unknown.
    pub rank: Option<u32>,
    pub xp_earned: Option<u32>,
    /// XP the evidence proves paid, known even when `xp_earned` isn't: a mastered flag proves
    /// the rank the decoder checked against.
    pub xp_proven: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NodeLine {
    pub tag: String,
    pub name: String,
    pub system: String,
    pub xp: u32,
    pub junction: bool,
    pub done: Option<bool>,
    pub steel_path: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum School {
    Railjack,
    Drifter,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IntrinsicLine {
    pub key: &'static str,
    pub school: School,
    pub name: &'static str,
    pub rank: Option<u32>,
    pub max_rank: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct IntrinsicPoints {
    pub railjack: u32,
    pub drifter: u32,
}

/// Mastery Rank progress. `earned` is the exact total, and only present when every input is
/// known; `earned_at_least` counts what the known inputs prove.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RankProgress {
    pub rank: Option<u32>,
    pub earned: Option<u64>,
    pub earned_at_least: u64,
    pub next_rank_at: Option<u64>,
    pub to_next: Option<u64>,
    /// The inputs whose absence keeps `earned` or `to_next` unknown.
    pub missing: Vec<&'static str>,
    /// Positive affinity rows nothing can price. They keep `earned` and `to_next` unknown.
    pub unpriced: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Progression {
    pub rank: RankProgress,
    pub sources: Vec<SourceProgress>,
    /// Every masterable item, the ones to level first and mastered ones last.
    pub gear: Vec<GearLine>,
    /// Every node that pays mastery, unfinished ones first.
    pub star_chart: Vec<NodeLine>,
    pub intrinsics: Vec<IntrinsicLine>,
    pub intrinsic_points: Option<IntrinsicPoints>,
    pub helminth: Option<HelminthReport>,
    pub helminth_resources: Option<Vec<HelminthResource>>,
    pub incarnon: Vec<IncarnonLine>,
    pub nemesis_weapons: Vec<NemesisLine>,
    pub progenitors: Vec<ProgenitorLine>,
    pub archon_shards: Vec<ArchonShardLine>,
    /// Installed shards whose colour is unknown, so the per-colour counts are lower bounds.
    /// `None` when installed shards are unknown altogether.
    pub archon_shards_unknown_colour: Option<u32>,
    pub quests: Vec<QuestLine>,
}

impl Progression {
    /// Owned but not mastered: the items to level.
    pub fn level_these(&self) -> impl Iterator<Item = &GearLine> {
        self.gear
            .iter()
            .filter(|line| line.state == GearState::Leveling)
    }
}

const INTRINSICS: [(&str, School, &str); 9] = [
    ("LPS_TACTICAL", School::Railjack, "Tactical"),
    ("LPS_PILOTING", School::Railjack, "Piloting"),
    ("LPS_GUNNERY", School::Railjack, "Gunnery"),
    ("LPS_ENGINEERING", School::Railjack, "Engineering"),
    ("LPS_COMMAND", School::Railjack, "Command"),
    ("LPS_DRIFT_COMBAT", School::Drifter, "Combat"),
    ("LPS_DRIFT_RIDING", School::Drifter, "Riding"),
    ("LPS_DRIFT_OPPORTUNITY", School::Drifter, "Opportunity"),
    ("LPS_DRIFT_ENDURANCE", School::Drifter, "Endurance"),
];

/// Quantity and mastered flag per catalog path, rank variants (`path#rank`) folded together.
pub(crate) struct Holdings {
    rows: BTreeMap<String, (u32, bool)>,
}

impl Holdings {
    fn new(rows: &[HeldRow]) -> Self {
        let mut map = BTreeMap::<String, (u32, bool)>::new();
        for row in rows {
            let path = row.path.split('#').next().unwrap_or(&row.path);
            let entry = map.entry(path.to_owned()).or_default();
            entry.0 = entry.0.saturating_add(row.quantity);
            entry.1 |= row.mastered;
        }
        Self { rows: map }
    }

    pub(crate) fn quantity(&self, path: &str) -> u32 {
        self.rows.get(path).map_or(0, |row| row.0)
    }

    pub(crate) fn mastered(&self, path: &str) -> bool {
        self.rows.get(path).is_some_and(|row| row.1)
    }
}

/// Builds the whole mastery picture for one sync.
impl From<&AccountRecord> for Account {
    fn from(record: &AccountRecord) -> Self {
        Self {
            mastery_rank: record.mastery_rank,
            affinity: record.affinity.clone(),
            nodes: record.nodes.clone(),
            junctions: record.junctions.clone(),
            intrinsics: record.intrinsics.clone(),
            // A Helminth record that doesn't list what it subsumed leaves that unknown.
            helminth_subsumed: record
                .helminth
                .as_ref()
                .and_then(|helminth| helminth.subsumed.clone()),
            helminth_resources: record
                .helminth
                .as_ref()
                .and_then(|helminth| helminth.resources.clone()),
            quests: record.quests.clone(),
            nemesis_weapons: record.nemesis_weapons.clone(),
            incarnon_evolution: record.incarnon_evolution.clone(),
            incarnon_installed: record.incarnon_installed.clone(),
            installed_shards: record.installed_shards.clone(),
        }
    }
}

/// The report for one sync the planner file stored.
pub fn from_sync(catalog: &Catalog, view: &SyncView) -> Progression {
    let rows: Vec<HeldRow> = view
        .rows
        .iter()
        .map(|(id, row)| HeldRow {
            path: id.clone(),
            quantity: row.quantity,
            mastered: row.mastered,
        })
        .collect();
    progression(catalog, &rows, &Account::from(&view.account))
}

pub fn progression(catalog: &Catalog, rows: &[HeldRow], account: &Account) -> Progression {
    let holdings = Holdings::new(rows);
    let gear = gear::gear_lines(catalog, &holdings, account.affinity.as_ref());
    let star_chart = star_chart(account);
    let intrinsics: Vec<IntrinsicLine> = INTRINSICS
        .iter()
        .map(|&(key, school, name)| IntrinsicLine {
            key,
            school,
            name,
            rank: account
                .intrinsics
                .as_ref()
                .map(|ranks| ranks.get(key).copied().unwrap_or(0).min(INTRINSIC_MAX_RANK)),
            max_rank: INTRINSIC_MAX_RANK,
        })
        .collect();

    let mut sources = gear::source_progress(&gear);
    sources.extend(chart_progress(&star_chart));
    sources.extend(intrinsic_progress(&intrinsics));

    let rank = rank_progress(catalog, account, &gear, &star_chart, &intrinsics);
    let intrinsic_points = account.intrinsics.as_ref().map(|ranks| IntrinsicPoints {
        railjack: ranks.get("LPP_SPACE").copied().unwrap_or(0),
        drifter: ranks.get("LPP_DRIFTER").copied().unwrap_or(0),
    });

    Progression {
        rank,
        sources,
        helminth: collection::helminth(catalog, &holdings, account),
        helminth_resources: collection::helminth_resources(catalog, account),
        incarnon: collection::incarnon(catalog, &holdings, account),
        nemesis_weapons: collection::nemesis_weapons(&gear, account),
        progenitors: collection::progenitors(catalog, &holdings),
        archon_shards: collection::archon_shards(catalog, &holdings, account),
        archon_shards_unknown_colour: account.installed_shards.as_ref().map(|shards| {
            let unknown = shards
                .iter()
                .filter(|shard| {
                    shard
                        .color
                        .as_deref()
                        .and_then(collection::shard_path)
                        .is_none()
                })
                .count();
            u32::try_from(unknown).unwrap_or(u32::MAX)
        }),
        quests: collection::quests(catalog, account),
        gear,
        star_chart,
        intrinsics,
        intrinsic_points,
    }
}

fn star_chart(account: &Account) -> Vec<NodeLine> {
    fn index(list: &Option<Vec<NodeProgress>>) -> Option<BTreeMap<&str, &NodeProgress>> {
        list.as_ref()
            .map(|rows| rows.iter().map(|row| (row.tag.as_str(), row)).collect())
    }
    let nodes = index(&account.nodes);
    let junctions = index(&account.junctions);
    let mut lines: Vec<NodeLine> = bundled_nodes()
        .iter()
        .map(|node| {
            let known = if node.junction { &junctions } else { &nodes };
            let row = known.as_ref().map(|rows| rows.get(node.tag.as_str()));
            NodeLine {
                tag: node.tag.clone(),
                name: node.name.clone(),
                system: node.system.clone(),
                xp: node.xp,
                junction: node.junction,
                done: row.map(|row| row.is_some_and(|row| row.completes > 0)),
                steel_path: row.and_then(|row| match row {
                    Some(row) => row.steel_path,
                    None => Some(false),
                }),
            }
        })
        .collect();
    lines.sort_by(|a, b| {
        let finished = |line: &NodeLine| line.done == Some(true) && line.steel_path == Some(true);
        (finished(a), &a.system, &a.name).cmp(&(finished(b), &b.system, &b.name))
    });
    lines
}

/// Entries are (units done if known, total units, XP per unit).
fn tally<I: IntoIterator<Item = (Option<u32>, u32, u32)>>(
    source: Source,
    entries: I,
) -> SourceProgress {
    let mut progress = SourceProgress::new(source);
    for (done, total, xp) in entries {
        progress.total += total;
        progress.xp_total += u64::from(total) * u64::from(xp);
        let left = match done {
            Some(done) => {
                progress.done += done;
                total - done
            }
            None => {
                progress.unknown += total;
                total
            }
        };
        progress.xp_left_at_most += u64::from(left) * u64::from(xp);
    }
    progress.xp_left = (progress.unknown == 0).then_some(progress.xp_left_at_most);
    progress
}

fn chart_progress(lines: &[NodeLine]) -> [SourceProgress; 2] {
    let flag = |state: Option<bool>| state.map(u32::from);
    [
        tally(
            Source::StarChart,
            lines.iter().map(|line| (flag(line.done), 1, line.xp)),
        ),
        tally(
            Source::SteelPath,
            lines.iter().map(|line| (flag(line.steel_path), 1, line.xp)),
        ),
    ]
}

fn intrinsic_progress(lines: &[IntrinsicLine]) -> [SourceProgress; 2] {
    let school = |school: School, source: Source| {
        tally(
            source,
            lines
                .iter()
                .filter(|line| line.school == school)
                .map(|line| (line.rank, line.max_rank, INTRINSIC_RANK_XP)),
        )
    };
    [
        school(School::Railjack, Source::RailjackIntrinsics),
        school(School::Drifter, Source::DrifterIntrinsics),
    ]
}

fn rank_progress(
    catalog: &Catalog,
    account: &Account,
    gear: &[GearLine],
    star_chart: &[NodeLine],
    intrinsics: &[IntrinsicLine],
) -> RankProgress {
    let mut missing = Vec::new();
    for (name, known) in [
        ("mastery_rank", account.mastery_rank.is_some()),
        ("affinity", account.affinity.is_some()),
        ("nodes", account.nodes.is_some()),
        ("junctions", account.junctions.is_some()),
        ("intrinsics", account.intrinsics.is_some()),
    ] {
        if !known {
            missing.push(name);
        }
    }
    // A known node list with a row that can't say whether its Steel Path is done.
    let chart_known = account.nodes.is_some() && account.junctions.is_some();
    if chart_known && star_chart.iter().any(|line| line.steel_path.is_none()) {
        missing.push("steel_path");
    }

    let mut unpriced = Vec::new();
    let gear_xp: u64 = match &account.affinity {
        // The listed gear already folds aliases into one reading. Rows outside the list (gear
        // the tab leaves out, such as founders items not yet mastered) count once per item.
        Some(affinity) => {
            let listed = gear::listed_paths(gear);
            let mut outside = BTreeMap::<String, u32>::new();
            for (path, &xp) in affinity {
                if xp == 0 || listed.contains(path.as_str()) {
                    continue;
                }
                match gear::affinity_points(catalog, path, xp) {
                    Some(points) => {
                        let item = catalog
                            .get(path)
                            .map_or_else(|| path.clone(), |item| gear::name_key(&item.name));
                        let kept = outside.entry(item).or_default();
                        *kept = (*kept).max(points);
                    }
                    None => unpriced.push(path.clone()),
                }
            }
            gear.iter()
                .map(|line| u64::from(line.xp_proven))
                .chain(outside.into_values().map(u64::from))
                .sum()
        }
        None => gear.iter().map(|line| u64::from(line.xp_proven)).sum(),
    };
    // Flagged against a lower cap without a reading: that rank is proven, the rest isn't.
    if account.affinity.is_some() && gear.iter().any(|line| line.xp_earned.is_none()) {
        missing.push("item_rank");
    }
    let chart_xp: u64 = star_chart
        .iter()
        .map(|line| {
            let paid =
                u64::from(line.done == Some(true)) + u64::from(line.steel_path == Some(true));
            paid * u64::from(line.xp)
        })
        .sum();
    let intrinsic_xp: u64 = intrinsics
        .iter()
        .map(|line| u64::from(line.rank.unwrap_or(0)) * u64::from(INTRINSIC_RANK_XP))
        .sum();
    let earned_at_least = gear_xp + chart_xp + intrinsic_xp;
    // A positive reading nothing can price may pay XP, so the total can't be exact.
    let exact = missing.iter().all(|&name| name == "mastery_rank") && unpriced.is_empty();
    let earned = exact.then_some(earned_at_least);
    let next_rank_at = account
        .mastery_rank
        .map(|rank| mastery_rank_threshold(rank + 1));
    RankProgress {
        rank: account.mastery_rank,
        earned,
        earned_at_least,
        next_rank_at,
        to_next: earned
            .zip(next_rank_at)
            .map(|(earned, next)| next.saturating_sub(earned)),
        missing,
        unpriced,
    }
}
