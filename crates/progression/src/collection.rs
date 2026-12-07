//! Collection items around mastery: the Helminth, Incarnon, Lich and Sister weapons with their
//! progenitor elements, Archon shards and quests.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::sources::bundled;
use crate::{Account, Catalog, GearLine, GearState, Holdings};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FrameRef {
    pub path: String,
    pub name: String,
}

/// What the Helminth has eaten, what to feed it next and which frames not to sell yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HelminthReport {
    pub subsumed: Vec<FrameRef>,
    /// Held, mastered and not subsumed: ready to feed.
    pub feed_next: Vec<FrameRef>,
    /// Held and not subsumed: selling one throws its ability away.
    pub keep: Vec<FrameRef>,
    /// Warframes the Helminth accepts at all (no Primes, Umbra or Necramechs).
    pub subsumable: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HelminthResource {
    pub path: String,
    pub name: String,
    pub amount: u64,
}

pub(crate) fn helminth_resources(
    catalog: &Catalog,
    account: &Account,
) -> Option<Vec<HelminthResource>> {
    let mut resources: Vec<_> = account
        .helminth_resources
        .as_ref()?
        .iter()
        .map(|(path, &amount)| {
            let name = catalog.get(path).map_or_else(
                || {
                    let key = path.rsplit('/').next().unwrap_or(path);
                    key.strip_prefix("Helminth")
                        .filter(|name| !name.is_empty())
                        .unwrap_or(key)
                        .to_owned()
                },
                |item| item.name.clone(),
            );
            HelminthResource {
                path: path.clone(),
                name,
                amount,
            }
        })
        .collect();
    resources.sort_by(|a, b| a.name.cmp(&b.name));
    Some(resources)
}

fn frame_ref(catalog: &Catalog, path: &str) -> FrameRef {
    let name = catalog.get(path).map_or_else(
        || path.rsplit('/').next().unwrap_or(path).to_owned(),
        |item| item.name.clone(),
    );
    FrameRef {
        path: path.to_owned(),
        name,
    }
}

pub(crate) fn helminth(
    catalog: &Catalog,
    holdings: &Holdings,
    account: &Account,
) -> Option<HelminthReport> {
    let subsumed_paths: BTreeSet<&str> = account
        .helminth_subsumed
        .as_ref()?
        .iter()
        .map(String::as_str)
        .collect();
    let subsumable: Vec<_> = catalog
        .items()
        .iter()
        .filter(|item| {
            item.category == "Warframes"
                && item.item_type == "Warframe"
                && !item.is_prime
                && !item.name.ends_with(" Prime")
                && !item.name.contains("Umbra")
        })
        .collect();
    let by_name = |mut list: Vec<FrameRef>| {
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    };
    let keep: Vec<FrameRef> = subsumable
        .iter()
        .filter(|item| {
            holdings.quantity(&item.path) > 0 && !subsumed_paths.contains(item.path.as_str())
        })
        .map(|item| frame_ref(catalog, &item.path))
        .collect();
    let feed_next = keep
        .iter()
        .filter(|frame| holdings.mastered(&frame.path))
        .cloned()
        .collect();
    Some(HelminthReport {
        subsumed: by_name(
            subsumed_paths
                .iter()
                .map(|path| frame_ref(catalog, path))
                .collect(),
        ),
        feed_next: by_name(feed_next),
        keep: by_name(keep),
        subsumable: u32::try_from(subsumable.len()).unwrap_or(u32::MAX),
    })
}

/// An Incarnon Genesis, or an Incarnon weapon that needs none, with its evolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IncarnonLine {
    /// The Genesis adapter's path, or the weapon's for built-in Incarnon weapons.
    pub path: String,
    pub name: String,
    /// The base weapon's path: the evolution's identity in the inventory.
    pub base: String,
    pub weapon: String,
    pub genesis_held: u32,
    /// Installed on the base weapon or a variant; `None` when unknown or not applicable.
    pub installed: Option<bool>,
    pub evolution: Evolution,
}

/// An Incarnon weapon's evolution as the inventory's `EvolutionProgress` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Evolution {
    /// The section is unknown.
    Unknown,
    /// The section is known and has no row for this weapon.
    None,
    /// A row exists; `rank` is `None` when the row carries none.
    Evolved { rank: Option<u32> },
}

fn evolution_of(account: &Account, base: &str) -> Evolution {
    match &account.incarnon_evolution {
        None => Evolution::Unknown,
        Some(ranks) => match ranks.get(base) {
            None => Evolution::None,
            Some(&rank) => Evolution::Evolved { rank },
        },
    }
}

fn name_of(catalog: &Catalog, path: &str) -> String {
    catalog.get(path).map_or_else(
        || path.rsplit('/').next().unwrap_or(path).to_owned(),
        |item| item.name.clone(),
    )
}

/// Matched by path only, from the bundled Genesis table: a Genesis fits its base weapon and the
/// weapons whose `parentName` is that base, and evolution is keyed by the base.
pub(crate) fn incarnon(
    catalog: &Catalog,
    holdings: &Holdings,
    account: &Account,
) -> Vec<IncarnonLine> {
    let evolution = account.incarnon_evolution.as_ref();
    let mut lines = Vec::new();
    for entry in &bundled().incarnon {
        let fits = std::iter::once(&entry.base).chain(&entry.variants);
        lines.push(IncarnonLine {
            path: entry.genesis.clone(),
            name: name_of(catalog, &entry.genesis),
            base: entry.base.clone(),
            weapon: name_of(catalog, &entry.base),
            genesis_held: holdings.quantity(&entry.genesis),
            installed: account.incarnon_installed.as_ref().and_then(|installed| {
                let states: Vec<Option<bool>> = fits
                    .filter_map(|path| installed.get(path).copied())
                    .collect();
                if states.contains(&Some(true)) {
                    Some(true)
                } else if states.contains(&None) {
                    None
                } else {
                    Some(false)
                }
            }),
            evolution: evolution_of(account, &entry.base),
        });
    }
    let covered: BTreeSet<&str> = bundled().incarnon.iter().map(|e| e.base.as_str()).collect();
    for path in evolution.into_iter().flatten().map(|(path, _)| path) {
        if covered.contains(path.as_str()) {
            continue;
        }
        lines.push(IncarnonLine {
            path: path.clone(),
            name: name_of(catalog, path),
            base: path.clone(),
            weapon: name_of(catalog, path),
            genesis_held: 0,
            installed: None,
            evolution: evolution_of(account, path),
        });
    }
    lines.sort_by(|a, b| (&a.weapon, &a.path).cmp(&(&b.weapon, &b.path)));
    lines
}

/// A Lich or Sister weapon's innate element, named as the arsenal shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Element {
    Heat,
    Cold,
    Electricity,
    Toxin,
    Magnetic,
    Radiation,
    Impact,
}

impl Element {
    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "InnateHeatDamage" => Self::Heat,
            "InnateFreezeDamage" => Self::Cold,
            "InnateElectricityDamage" => Self::Electricity,
            "InnateToxinDamage" => Self::Toxin,
            "InnateMagDamage" => Self::Magnetic,
            "InnateRadDamage" => Self::Radiation,
            "InnateImpactDamage" => Self::Impact,
            _ => return None,
        })
    }
}

/// The innate damage bonus a roll gives: 25% plus the roll's share of 35%, to one decimal
/// (OpenWF nemesisController: `0.25 + (Value / 0x3fffffff) * (0.6 - 0.25)`).
pub fn nemesis_bonus_pct(value: u32) -> f64 {
    let share = f64::from(value) / f64::from(0x3FFF_FFFF_u32);
    ((25.0 + share * 35.0) * 10.0).round() / 10.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    Kuva,
    Tenet,
    Coda,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NemesisLine {
    pub path: String,
    pub name: String,
    pub family: Family,
    pub state: GearState,
    /// The best held copy's element and bonus; `None` when unknown or not held.
    pub element: Option<Element>,
    pub bonus_pct: Option<f64>,
}

fn family(name: &str) -> Option<Family> {
    let name = name.strip_prefix("Dual ").unwrap_or(name);
    if name.starts_with("Kuva ") {
        Some(Family::Kuva)
    } else if name.starts_with("Tenet ") {
        Some(Family::Tenet)
    } else if name.starts_with("Coda ") {
        Some(Family::Coda)
    } else {
        None
    }
}

pub(crate) fn nemesis_weapons(gear: &[GearLine], account: &Account) -> Vec<NemesisLine> {
    // One copy per weapon, both fields from that same copy: the highest known roll, then the
    // more complete record. Fields are never mixed across copies.
    let mut best = BTreeMap::<&str, (Option<u32>, Option<Element>)>::new();
    for weapon in account.nemesis_weapons.iter().flatten() {
        let copy = (
            weapon.value,
            weapon.element.as_deref().and_then(Element::from_tag),
        );
        let score = |copy: &(Option<u32>, Option<Element>)| (copy.0, copy.1.is_some());
        let entry = best.entry(weapon.path.as_str()).or_insert(copy);
        if score(&copy) > score(entry) {
            *entry = copy;
        }
    }
    let mut lines: Vec<NemesisLine> = gear
        .iter()
        .filter_map(|line| {
            let family = family(&line.name)?;
            let roll = best.get(line.path.as_str());
            Some(NemesisLine {
                path: line.path.clone(),
                name: line.name.clone(),
                family,
                state: line.state,
                element: roll.and_then(|roll| roll.1),
                bonus_pct: roll.and_then(|roll| roll.0).map(nemesis_bonus_pct),
            })
        })
        .collect();
    lines.sort_by(|a, b| a.name.cmp(&b.name));
    lines
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProgenitorFrame {
    pub path: String,
    pub name: String,
    pub held: bool,
}

/// The Warframes that give a new Lich or Sister this element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProgenitorLine {
    pub element: Element,
    pub frames: Vec<ProgenitorFrame>,
}

pub(crate) fn progenitors(catalog: &Catalog, holdings: &Holdings) -> Vec<ProgenitorLine> {
    let mut groups = BTreeMap::<Element, Vec<ProgenitorFrame>>::new();
    for (path, tag) in &bundled().progenitors {
        let (Some(element), Some(item)) = (Element::from_tag(tag), catalog.get(path)) else {
            continue;
        };
        groups.entry(element).or_default().push(ProgenitorFrame {
            path: path.clone(),
            name: item.name.clone(),
            held: holdings.quantity(path) > 0,
        });
    }
    groups
        .into_iter()
        .map(|(element, mut frames)| {
            frames.sort_by(|a, b| a.name.cmp(&b.name));
            ProgenitorLine { element, frames }
        })
        .collect()
}

const SHARD_PREFIX: &str = "/Lotus/Types/Gameplay/NarmerSorties/ArchonCrystal";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ArchonShardLine {
    pub path: String,
    pub name: String,
    pub tauforged: bool,
    pub held: u32,
    /// Installed across every Warframe, counting shards of known colour; `None` when unknown.
    pub installed: Option<u32>,
}

/// `ACC_RED_MYTHIC` → the Tauforged Crimson shard's path (OpenWF shardHelper.ts).
pub(crate) fn shard_path(color: &str) -> Option<String> {
    let (base, mythic) = match color.strip_suffix("_MYTHIC") {
        Some(base) => (base, "Mythic"),
        None => (color, ""),
    };
    let stem = match base {
        "ACC_RED" => "Amar",
        "ACC_YELLOW" => "Nira",
        "ACC_BLUE" => "Boreal",
        "ACC_GREEN" => "Green",
        "ACC_ORANGE" => "Orange",
        "ACC_PURPLE" => "Violet",
        _ => return None,
    };
    Some(format!("{SHARD_PREFIX}{stem}{mythic}"))
}

pub(crate) fn archon_shards(
    catalog: &Catalog,
    holdings: &Holdings,
    account: &Account,
) -> Vec<ArchonShardLine> {
    let installed = account.installed_shards.as_ref().map(|shards| {
        let mut counts = BTreeMap::<String, u32>::new();
        for path in shards
            .iter()
            .filter_map(|shard| shard.color.as_deref().and_then(shard_path))
        {
            *counts.entry(path).or_default() += 1;
        }
        counts
    });
    let mut lines: Vec<(&str, ArchonShardLine)> = catalog
        .items()
        .iter()
        .filter_map(|item| {
            let suffix = item.path.strip_prefix(SHARD_PREFIX)?;
            let (colour, tauforged) = match suffix.strip_suffix("Mythic") {
                Some(colour) => (colour, true),
                None => (suffix, false),
            };
            // The bare entries are the generic shard, not a colour anyone holds.
            if colour.is_empty() {
                return None;
            }
            Some((
                colour,
                ArchonShardLine {
                    path: item.path.clone(),
                    name: item.name.clone(),
                    tauforged,
                    held: holdings.quantity(&item.path),
                    installed: installed
                        .as_ref()
                        .map(|counts| counts.get(&item.path).copied().unwrap_or(0)),
                },
            ))
        })
        .collect();
    lines.sort_by(|a, b| (a.0, a.1.tauforged).cmp(&(b.0, b.1.tauforged)));
    lines.into_iter().map(|(_, line)| line).collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct QuestLine {
    pub path: String,
    pub name: String,
    pub done: Option<bool>,
}

pub(crate) fn quests(catalog: &Catalog, account: &Account) -> Vec<QuestLine> {
    // Quests are key chains; the category also holds the Clan Key and single assassination keys.
    let mut lines: Vec<QuestLine> = catalog
        .items()
        .iter()
        .filter(|item| item.category == "Quests" && item.path.contains("KeyChain"))
        .map(|item| QuestLine {
            path: item.path.clone(),
            name: item.name.clone(),
            done: account
                .quests
                .as_ref()
                .and_then(|done| done.get(&item.path).copied().unwrap_or(Some(false))),
        })
        .collect();
    lines.sort_by(|a, b| a.name.cmp(&b.name));
    lines
}
