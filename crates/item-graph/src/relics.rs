//! Relic reward tables: every relic, its rewards by part path, and each reward's chance at all
//! four refinements. A port of the Python planner's `relic_tables`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::path::{Refinement, parse_relic_path};
use crate::raw::WfcdItem;

/// What decided a relic's vaulted flag.
///
/// The official drop tables when they have been fetched: a relic is unvaulted exactly when some
/// mission, key mission, rotating mission (Void Storm, Kuva Siphon) or bounty drops it there, at
/// any refinement. Varzia's stock and syndicate offers do not count. Without the tables, WFCD's
/// flag from whichever of relic-generation.json and the item catalog was fetched later; the two
/// disagree on 15 relics (Axi S20 among them), and the older one is the stale one.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultAuthority {
    DropTables,
    RelicGeneration,
    Catalog,
}

/// Which file a relic came from. relic-generation.json (WFCD's `Relics.json`) is the primary
/// table; the item catalog fills relics it does not have yet, such as Neo Y2.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelicSource {
    RelicGeneration,
    Catalog,
}

impl RelicSource {
    /// The planner's spelling, as `decode_relic_path` reports it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::RelicGeneration => "relic-generation",
            Self::Catalog => "catalog",
        }
    }

    const fn authority(self) -> VaultAuthority {
        match self {
            Self::RelicGeneration => VaultAuthority::RelicGeneration,
            Self::Catalog => VaultAuthority::Catalog,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Relic {
    /// "Axi A1": the name without its refinement. A relic that cannot be refined keeps its whole
    /// name ("Requiem Eterna Relic"), as `decode_relic` reports it.
    pub base: String,
    /// The relic's path without the refinement suffix, one key for all four refinements. For a
    /// relic that cannot be refined, its only path.
    pub stem: String,
    /// False for a relic whose path carries no refinement (Requiem Eterna): it is opened as it
    /// drops, and its rewards have one chance, not four.
    pub refinable: bool,
    /// Whether no current mission or bounty drops it: see [`VaultAuthority`] for who decides.
    pub vaulted: bool,
    pub vaulted_by: VaultAuthority,
    pub source: RelicSource,
    /// In the order the Intact table lists them.
    pub rewards: Vec<RelicReward>,
    /// WFCD's raw drop locations for the relic, best chance first (from the Intact entry). They
    /// can be stale: they are not current farm routes, and a vaulted relic may still list some.
    /// For current routes use [`crate::ItemGraph::sources`] on [`Self::drop_path`]: with the
    /// official drop tables it returns only their mission and bounty records, and these
    /// locations stand in only when the tables are absent.
    pub locations: Vec<Location>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RelicReward {
    /// As the relic tables and the reward screen spell it: "Lavos Prime Chassis Blueprint".
    pub name: String,
    /// The part's own path. None only if no catalog entry names it.
    pub path: Option<String>,
    /// The rarity the planner shows: from the chance as the relic drops (Intact), Common at 20%
    /// or more, Uncommon at 10% or more, else Rare. WFCD's own labels are unreliable (it calls
    /// a 25.33% reward Uncommon), which is why plan.py derives it.
    pub rarity: &'static str,
    /// WFCD's label from the Intact table (what the planner's `relic_tables` carries).
    pub table_rarity: Option<String>,
    pub chances: Chances,
}

/// A reward's chance in percent: at each refinement, or once for a relic that cannot be refined.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Chances {
    /// Indexed by [`Refinement::index`]; 0 where that refinement's table has no entry.
    Refinements([f64; 4]),
    Unrefinable(f64),
}

impl Relic {
    /// The inventory path of this relic at a refinement: `…T4VoidProjectionInarosPrimeBBronze`.
    /// None for a relic that cannot be refined.
    pub fn path(&self, refinement: Refinement) -> Option<String> {
        self.refinable
            .then(|| format!("{}{}", self.stem, refinement.path_suffix()))
    }

    /// How the official drop tables name it: "Axi S20 Relic", and "Requiem Eterna Relic" as is.
    pub fn table_name(&self) -> String {
        if self.refinable {
            format!("{} Relic", self.base)
        } else {
            self.base.clone()
        }
    }

    /// The path the relic drops as: Intact, or the only path of one that cannot be refined.
    pub fn drop_path(&self) -> String {
        self.path(Refinement::Intact)
            .unwrap_or_else(|| self.stem.clone())
    }
}

impl RelicReward {
    /// The chance at a refinement; None for a relic that cannot be refined.
    pub fn chance(&self, refinement: Refinement) -> Option<f64> {
        match self.chances {
            Chances::Refinements(chances) => Some(chances[refinement.index()]),
            Chances::Unrefinable(_) => None,
        }
    }

    /// The chance as the relic drops: Intact, or the only chance of one that cannot be refined.
    pub fn base_chance(&self) -> f64 {
        match self.chances {
            Chances::Refinements(chances) => chances[Refinement::Intact.index()],
            Chances::Unrefinable(chance) => chance,
        }
    }
}

/// plan.py's displayed rarity, from the chance as the relic drops.
pub(crate) fn displayed_rarity(chance: f64) -> &'static str {
    if chance >= 20.0 {
        "Common"
    } else if chance >= 10.0 {
        "Uncommon"
    } else {
        "Rare"
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Location {
    pub chance: f64,
    pub location: String,
}

/// One refinement's catalog entry, kept for decoding a relic path back to its name.
#[derive(Clone, Debug)]
pub(crate) struct RelicEntry {
    pub name: String,
    pub vaulted: Option<bool>,
    pub source: RelicSource,
}

#[derive(Clone, Debug, Default)]
pub struct RelicTable {
    relics: Vec<Relic>,
    by_base: BTreeMap<String, usize>,
    by_reward_path: BTreeMap<String, Vec<usize>>,
    entries: BTreeMap<String, RelicEntry>,
}

impl RelicTable {
    /// `generation` is relic-generation.json; `catalog_relics` are the item catalog's relic
    /// entries (every `/Projections/` path in it).
    pub(crate) fn build(generation: &[WfcdItem], catalog_relics: &[&WfcdItem]) -> Self {
        // relic-generation.json gives every reward the relic's own path as its uniqueName. The
        // catalog's entry for the same relic carries the part's real path (DE's ExportRelicArcane
        // agrees with it on every relic), so rewards are resolved through it by name.
        let catalog_by_path: BTreeMap<&str, &WfcdItem> = catalog_relics
            .iter()
            .map(|item| (item.unique_name.as_str(), *item))
            .collect();
        let generation_paths: BTreeSet<&str> = generation
            .iter()
            .map(|item| item.unique_name.as_str())
            .collect();
        let mut table = Self::default();
        for (source, entries) in [
            (
                RelicSource::RelicGeneration,
                generation.iter().collect::<Vec<_>>(),
            ),
            (RelicSource::Catalog, catalog_relics.to_vec()),
        ] {
            for entry in entries
                .into_iter()
                .filter(|entry| !entry.unique_name.is_empty())
            {
                table
                    .entries
                    .entry(entry.unique_name.clone())
                    .or_insert_with(|| RelicEntry {
                        name: entry.name.clone(),
                        vaulted: entry.vaulted,
                        source,
                    });
            }
        }
        // Catalog-only relics (Neo Y2, Axi C13: newer than relic-generation.json) fill bases the
        // primary table lacks, and never override one it has.
        let extra: Vec<&WfcdItem> = catalog_relics
            .iter()
            .copied()
            .filter(|item| {
                !item.name.is_empty() && !generation_paths.contains(item.unique_name.as_str())
            })
            .collect();
        let sources = [
            (
                RelicSource::RelicGeneration,
                generation.iter().collect::<Vec<_>>(),
            ),
            (RelicSource::Catalog, extra),
        ];
        let mut primary = BTreeSet::new();
        // Intact and Radiant first, in file order: that is the order, the vaulted flag and the
        // primary set the planner's relic_tables builds from. Exceptional and Flawless then fill
        // their chances into the relics those passes made, from the same file only.
        for (first_pass, refinements) in [
            (true, [Refinement::Intact, Refinement::Radiant]),
            (false, [Refinement::Exceptional, Refinement::Flawless]),
        ] {
            for (source, entries) in &sources {
                for entry in entries {
                    let Some((base, refinement)) = entry
                        .name
                        .rsplit_once(' ')
                        .and_then(|(base, word)| Some((base, Refinement::from_name(word)?)))
                    else {
                        continue;
                    };
                    if !refinements.contains(&refinement) {
                        continue;
                    }
                    if first_pass {
                        if *source == RelicSource::RelicGeneration {
                            primary.insert(base.to_owned());
                        } else if primary.contains(base) {
                            continue;
                        }
                    } else if table
                        .by_base(base)
                        .is_none_or(|relic| relic.source != *source)
                    {
                        continue;
                    }
                    let catalog_twin = catalog_by_path.get(entry.unique_name.as_str());
                    table.add(entry, base, refinement, *source, catalog_twin.copied());
                }
            }
        }
        // Relics with no refinement in their path (Requiem Eterna). Placeholder entries with no
        // rewards (the bare "Lith Relic" at T1VoidProjection) are not relics anyone can hold.
        for (source, entries) in &sources_all(generation, catalog_relics) {
            for entry in entries {
                let unrefinable = parse_relic_path(&entry.unique_name)
                    .is_some_and(|parsed| parsed.refinement.is_none());
                if unrefinable && !entry.rewards.is_empty() && table.by_base(&entry.name).is_none()
                {
                    let catalog_twin = catalog_by_path.get(entry.unique_name.as_str()).copied();
                    table.add_unrefinable(entry, *source, catalog_twin);
                }
            }
        }
        for relic in &mut table.relics {
            for reward in &mut relic.rewards {
                reward.rarity = displayed_rarity(reward.base_chance());
            }
        }
        for (index, relic) in table.relics.iter().enumerate() {
            for path in relic
                .rewards
                .iter()
                .filter_map(|reward| reward.path.as_ref())
            {
                let indices = table.by_reward_path.entry(path.clone()).or_default();
                if !indices.contains(&index) {
                    indices.push(index);
                }
            }
        }
        table
    }

    fn add_unrefinable(
        &mut self,
        entry: &WfcdItem,
        source: RelicSource,
        catalog_twin: Option<&WfcdItem>,
    ) {
        self.by_base.insert(entry.name.clone(), self.relics.len());
        let mut rewards: Vec<RelicReward> = Vec::new();
        for reward in &entry.rewards {
            let name = reward.item.name.as_str();
            if rewards.iter().any(|known| known.name == name) {
                continue;
            }
            rewards.push(RelicReward {
                name: name.to_owned(),
                path: reward_path(reward.item.unique_name.as_deref(), name, catalog_twin),
                rarity: "Rare",
                table_rarity: reward.rarity.clone(),
                chances: Chances::Unrefinable(reward.chance.unwrap_or(0.0)),
            });
        }
        self.relics.push(Relic {
            base: entry.name.clone(),
            stem: entry.unique_name.clone(),
            refinable: false,
            vaulted: entry.vaulted.unwrap_or(false),
            vaulted_by: source.authority(),
            source,
            rewards,
            locations: sorted_locations(entry),
        });
    }

    fn add(
        &mut self,
        entry: &WfcdItem,
        base: &str,
        refinement: Refinement,
        source: RelicSource,
        catalog_twin: Option<&WfcdItem>,
    ) {
        let index = *self.by_base.entry(base.to_owned()).or_insert_with(|| {
            self.relics.push(Relic {
                base: base.to_owned(),
                stem: relic_stem(&entry.unique_name),
                refinable: true,
                vaulted: entry.vaulted.unwrap_or(false),
                vaulted_by: source.authority(),
                source,
                rewards: Vec::new(),
                locations: Vec::new(),
            });
            self.relics.len() - 1
        });
        let relic = &mut self.relics[index];
        for reward in &entry.rewards {
            let name = reward.item.name.as_str();
            let path = reward_path(reward.item.unique_name.as_deref(), name, catalog_twin);
            let slot = match relic.rewards.iter().position(|known| known.name == name) {
                Some(slot) => slot,
                None => {
                    relic.rewards.push(RelicReward {
                        name: name.to_owned(),
                        path: None,
                        rarity: "Rare",
                        table_rarity: reward.rarity.clone(),
                        chances: Chances::Refinements([0.0; 4]),
                    });
                    relic.rewards.len() - 1
                }
            };
            let known = &mut relic.rewards[slot];
            if let Chances::Refinements(chances) = &mut known.chances {
                chances[refinement.index()] = reward.chance.unwrap_or(0.0);
            }
            // WFCD's labels disagree between refinements; relic_tables keeps Intact's.
            if refinement == Refinement::Intact {
                known.table_rarity.clone_from(&reward.rarity);
            }
            if known.path.is_none() {
                known.path = path;
            }
        }
        if refinement == Refinement::Intact
            && relic.locations.is_empty()
            && !entry.locations.is_empty()
        {
            relic.locations = sorted_locations(entry);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Relic> {
        self.relics.iter()
    }

    pub fn by_base(&self, base: &str) -> Option<&Relic> {
        self.by_base.get(base).map(|index| &self.relics[*index])
    }

    /// Every relic that drops the part at this path, in table order.
    pub fn dropping(&self, path: &str) -> impl Iterator<Item = &Relic> {
        self.by_reward_path
            .get(path)
            .into_iter()
            .flatten()
            .map(|index| &self.relics[*index])
    }

    pub(crate) fn entry(&self, path: &str) -> Option<&RelicEntry> {
        self.entries.get(path)
    }
}

fn reward_path(given: Option<&str>, name: &str, catalog_twin: Option<&WfcdItem>) -> Option<String> {
    if let Some(path) = given.filter(|path| !path.contains("/Projections/") && !path.is_empty()) {
        return Some(path.to_owned());
    }
    catalog_twin?
        .rewards
        .iter()
        .find(|reward| reward.item.name == name)
        .and_then(|reward| reward.item.unique_name.clone())
        .filter(|path| !path.contains("/Projections/"))
}

fn sources_all<'a>(
    generation: &'a [WfcdItem],
    catalog_relics: &[&'a WfcdItem],
) -> [(RelicSource, Vec<&'a WfcdItem>); 2] {
    [
        (RelicSource::RelicGeneration, generation.iter().collect()),
        (RelicSource::Catalog, catalog_relics.to_vec()),
    ]
}

/// Where a relic drops, best first; ties by location, descending, as the planner sorts its
/// tuples.
fn sorted_locations(entry: &WfcdItem) -> Vec<Location> {
    let mut locations: Vec<Location> = entry
        .locations
        .iter()
        .map(|drop| Location {
            chance: drop.chance.unwrap_or(0.0),
            location: drop.location.clone(),
        })
        .collect();
    locations.sort_by(|a, b| {
        b.chance
            .total_cmp(&a.chance)
            .then_with(|| b.location.cmp(&a.location))
    });
    locations
}

fn relic_stem(path: &str) -> String {
    Refinement::ALL
        .into_iter()
        .find_map(|refinement| path.strip_suffix(refinement.path_suffix()))
        .unwrap_or(path)
        .to_owned()
}

/// Whether a part can still be farmed from relics.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultStatus {
    /// At least one unvaulted relic drops it.
    InRelics,
    /// Every relic that drops it is vaulted: the (V) mark, a buy candidate.
    Vaulted,
    /// No relic drops it.
    NotInRelics,
}

impl RelicTable {
    /// Replaces every relic's vaulted flag with what `decide` says.
    pub(crate) fn decide_vaulting(&mut self, decide: impl Fn(&Relic) -> (bool, VaultAuthority)) {
        for relic in &mut self.relics {
            (relic.vaulted, relic.vaulted_by) = decide(relic);
        }
    }
}
