//! Relic reward tables: every relic, its rewards by part path, and each reward's chance at all
//! four refinements. A port of the Python planner's `relic_tables`.

use std::collections::{BTreeMap, BTreeSet};

use crate::path::Refinement;
use crate::raw::WfcdItem;

/// Which file a relic came from. relic-generation.json (WFCD's `Relics.json`) is the primary
/// table; the item catalog fills relics it does not have yet, such as Neo Y2.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct Relic {
    /// "Axi A1": the name without its refinement.
    pub base: String,
    /// The relic's path without the refinement suffix, one key for all four refinements.
    pub stem: String,
    pub vaulted: bool,
    pub source: RelicSource,
    /// In the order the Intact table lists them.
    pub rewards: Vec<RelicReward>,
    /// Where the relic itself drops, best chance first (from the Intact entry).
    pub locations: Vec<Location>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelicReward {
    /// As the relic tables and the reward screen spell it: "Lavos Prime Chassis Blueprint".
    pub name: String,
    /// The part's own path. None only if no catalog entry names it.
    pub path: Option<String>,
    /// The Intact table's label, or the first refinement's that lists it when Intact does not.
    pub rarity: Option<String>,
    /// Percent, indexed by [`Refinement::index`]; 0 where the table has no entry.
    pub chances: [f64; 4],
}

impl Relic {
    /// The inventory path of this relic at a refinement: `…T4VoidProjectionInarosPrimeBBronze`.
    pub fn path(&self, refinement: Refinement) -> String {
        format!("{}{}", self.stem, refinement.path_suffix())
    }
}

impl RelicReward {
    pub fn chance(&self, refinement: Refinement) -> f64 {
        self.chances[refinement.index()]
    }
}

#[derive(Clone, Debug, PartialEq)]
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
                vaulted: entry.vaulted.unwrap_or(false),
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
                        rarity: reward.rarity.clone(),
                        chances: [0.0; 4],
                    });
                    relic.rewards.len() - 1
                }
            };
            let known = &mut relic.rewards[slot];
            known.chances[refinement.index()] = reward.chance.unwrap_or(0.0);
            // WFCD's labels disagree between refinements; the planner shows Intact's.
            if refinement == Refinement::Intact {
                known.rarity.clone_from(&reward.rarity);
            }
            if known.path.is_none() {
                known.path = path;
            }
        }
        if refinement == Refinement::Intact
            && relic.locations.is_empty()
            && !entry.locations.is_empty()
        {
            let mut locations: Vec<Location> = entry
                .locations
                .iter()
                .map(|drop| Location {
                    chance: drop.chance.unwrap_or(0.0),
                    location: drop.location.clone(),
                })
                .collect();
            // Best first; ties by location, descending, as the planner sorts its tuples.
            locations.sort_by(|a, b| {
                b.chance
                    .total_cmp(&a.chance)
                    .then_with(|| b.location.cmp(&a.location))
            });
            relic.locations = locations;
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

fn relic_stem(path: &str) -> String {
    Refinement::ALL
        .into_iter()
        .find_map(|refinement| path.strip_suffix(refinement.path_suffix()))
        .unwrap_or(path)
        .to_owned()
}

/// Whether a part can still be farmed from relics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VaultStatus {
    /// At least one unvaulted relic drops it.
    InRelics,
    /// Every relic that drops it is vaulted: the (V) mark, a buy candidate.
    Vaulted,
    /// No relic drops it.
    NotInRelics,
}
