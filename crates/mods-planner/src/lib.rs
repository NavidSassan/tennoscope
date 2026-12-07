#![forbid(unsafe_code)]
//! F12: mods and arcanes. Which cards the account lacks (augments for its own frames first),
//! which equipped mods are below max rank and what finishing them costs, and how far each arcane
//! is from max rank in copies.
//!
//! Copies worth selling are TennoScope's Collection filters (2+ copies, Unequipped, Unranked,
//! minimum price) and are not repeated here.

mod catalog;
mod fusion;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use serde::Serialize;
use warframe_domain::{Category, InventoryEntry};

pub use catalog::{Card, CardKind, CatalogFields, ModCatalog, ModFacts, catalog_path};
pub use fusion::{FusionCost, Rarity, arcane_copies, arcane_rank_from};

pub struct ModsInput<'a> {
    pub catalog: &'a ModCatalog,
    /// The latest inventory read: mods and arcanes, one entry per rank held, and the frames.
    pub holdings: &'a [InventoryEntry],
    /// Daily platinum price per catalogue path, for ordering missing cards.
    pub prices: &'a BTreeMap<String, u32>,
    /// Endo and credits held, `None` when the account read did not establish them.
    pub endo: Option<u64>,
    pub credits: Option<u64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct ModsView {
    /// False until there is a catalogue and an inventory to plan from. Then every list is empty
    /// because nothing was computed, not because nothing is missing.
    pub available: bool,
    /// Cards the account holds no copy of: augments for its frames first, then by price.
    pub missing: Vec<MissingCard>,
    /// Equipped mods below max rank, cheapest to finish first.
    pub upgrades: Vec<Upgrade>,
    /// What finishing every priced upgrade costs.
    pub upgrade_total: FusionCost,
    /// Upgrades in the list whose rarity, and so whose cost, is unknown: left out of the total.
    pub upgrades_unpriced: u32,
    /// Equipped mods whose max rank is unknown, so whether they are finished is unknown.
    pub upgrades_unknown: u32,
    /// Held mod rows below max rank, or of unknown max rank, whose installed count the read did
    /// not establish. They may be equipped, so the list may be missing them.
    pub equipped_unknown: u32,
    pub endo: Option<u64>,
    pub credits: Option<u64>,
    /// Unix seconds of the sync every figure here comes from, set by the caller that read it.
    /// Below Full mode no new sync is written, so this is how old the plan is.
    pub observed_at: Option<i64>,
    /// Every arcane held: short of max rank first, closest first; then spare copies; then maxed.
    pub arcanes: Vec<ArcaneProgress>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CardGroup {
    Warframe,
    Primary,
    Secondary,
    Melee,
    Companion,
    Arcane,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct MissingCard {
    pub path: String,
    pub name: String,
    pub kind: CardKind,
    pub group: CardGroup,
    /// Held frames this card augments, by name. Empty for anything that is not an augment for a
    /// frame the account holds.
    pub augment_for: Vec<String>,
    pub tradable: bool,
    pub platinum: Option<u32>,
    /// F6's one-line route summary ("~9 runs of … or 12p"), filled in by the caller that runs
    /// the source planner. `None` until it has.
    pub summary: Option<String>,
    /// The credited wiki page, only when acquisition text is shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wiki_url: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Upgrade {
    /// The inventory row: the path, with `#<rank>` when ranked.
    pub id: String,
    pub path: String,
    pub name: String,
    pub rank: u32,
    pub max_rank: u32,
    /// Copies of this row installed in a build. Each one needs fusing.
    pub copies: u32,
    /// Endo and credits to bring every one of those copies to max rank. `None` when the rarity
    /// is unknown.
    pub cost: Option<FusionCost>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArcaneState {
    Short,
    /// Enough copies for max rank, not yet fused into one: 21 unranked copies, say.
    Ready,
    Spare,
    Maxed,
    /// The max rank is unknown, so neither is how many copies it needs.
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ArcaneProgress {
    pub path: String,
    pub name: String,
    /// Copies held, counting a ranked arcane as the unranked copies it was fused from.
    pub copies: u32,
    /// Copies one max-rank arcane takes.
    pub needed: Option<u32>,
    pub max_rank: Option<u32>,
    /// The highest rank of any copy held.
    pub rank: u32,
    /// The rank every copy held fuses into, at most the max rank.
    pub reachable_rank: u32,
    pub state: ArcaneState,
}

pub fn plan(input: &ModsInput<'_>) -> ModsView {
    let (upgrades, upgrades_unknown, equipped_unknown) = upgrades(input);
    ModsView {
        available: true,
        missing: missing(input),
        upgrade_total: upgrades
            .iter()
            .filter_map(|upgrade| upgrade.cost)
            .fold(FusionCost::default(), FusionCost::plus),
        upgrades_unpriced: count(upgrades.iter().filter(|upgrade| upgrade.cost.is_none())),
        upgrades,
        upgrades_unknown,
        equipped_unknown,
        endo: input.endo,
        credits: input.credits,
        observed_at: None,
        arcanes: arcanes(input),
    }
}

fn held(entry: &InventoryEntry) -> bool {
    entry.quantity > 0
}

fn count<T>(items: impl Iterator<Item = T>) -> u32 {
    u32::try_from(items.count()).unwrap_or(u32::MAX)
}

fn missing(input: &ModsInput<'_>) -> Vec<MissingCard> {
    let owned: BTreeSet<&str> = input
        .holdings
        .iter()
        .filter(|entry| {
            held(entry) && matches!(entry.item.category, Category::Mod | Category::Arcane)
        })
        .filter_map(|entry| input.catalog.card_of(entry.item.id.as_str()))
        .map(|card| card.path.as_str())
        .collect();
    // A frame's augments live in its own folder: `/Lotus/Powersuits/Dragon/DragonBreathAugmentCard`
    // for Chroma at `/Lotus/Powersuits/Dragon/Dragon`. The folder also holds the Prime and the
    // Umbra, which take the same augments. WFCD's `isAugment` is set on every Warframe mod, so it
    // cannot say this.
    let mut frames: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for entry in input.holdings {
        if held(entry) && entry.item.category == Category::Frame {
            if let Some(folder) = powersuit_folder(entry.item.id.as_str()) {
                frames
                    .entry(folder)
                    .or_default()
                    .insert(entry.item.name.as_str());
            }
        }
    }

    let mut missing: Vec<MissingCard> = input
        .catalog
        .cards()
        .filter(|card| card.listable && !owned.contains(card.path.as_str()))
        .map(|card| MissingCard {
            path: card.path.clone(),
            name: card.name.clone(),
            kind: card.kind,
            group: group(card),
            augment_for: match card.kind {
                CardKind::Mod => powersuit_folder(&card.path)
                    .and_then(|folder| frames.get(folder))
                    .map(|names| names.iter().map(|name| (*name).to_owned()).collect())
                    .unwrap_or_default(),
                CardKind::Arcane => Vec::new(),
            },
            tradable: card.tradable,
            platinum: input.prices.get(&card.path).copied(),
            summary: None,
            wiki_url: None,
        })
        .collect();
    missing.sort_by(|a, b| {
        (
            a.augment_for.is_empty(),
            Reverse(a.platinum),
            &a.name,
            &a.path,
        )
            .cmp(&(
                b.augment_for.is_empty(),
                Reverse(b.platinum),
                &b.name,
                &b.path,
            ))
    });
    missing
}

fn powersuit_folder(path: &str) -> Option<&str> {
    path.strip_prefix("/Lotus/Powersuits/")?;
    Some(path.rsplit_once('/')?.0)
}

fn group(card: &Card) -> CardGroup {
    if card.kind == CardKind::Arcane {
        return CardGroup::Arcane;
    }
    match card.item_type.as_str() {
        "Warframe Mod" => CardGroup::Warframe,
        "Primary Mod" | "Shotgun Mod" => CardGroup::Primary,
        "Secondary Mod" => CardGroup::Secondary,
        "Melee Mod" | "Stance Mod" => CardGroup::Melee,
        "Companion Mod" => CardGroup::Companion,
        _ => CardGroup::Other,
    }
}

fn upgrades(input: &ModsInput<'_>) -> (Vec<Upgrade>, u32, u32) {
    let mut upgrades = Vec::new();
    let mut unknown = 0;
    let mut equipped_unknown = 0;
    for entry in input.holdings {
        if entry.item.category != Category::Mod || !held(entry) {
            continue;
        }
        let id = entry.item.id.as_str();
        let facts = input.catalog.facts(id);
        if facts.is_some_and(catalog::is_riven) || id.contains("/Randomized/") {
            continue;
        }
        let rank = entry.rank.unwrap_or(0);
        let max_rank = entry.max_rank.or(facts.and_then(|facts| facts.max_rank));
        if max_rank.is_some_and(|max_rank| rank >= max_rank) {
            continue;
        }
        // `None` is "not established", never zero: counted apart, so the view can say the list
        // may be incomplete rather than that nothing is left to rank.
        let Some(equipped) = entry.equipped else {
            equipped_unknown += 1;
            continue;
        };
        let copies = equipped.min(entry.quantity);
        if copies == 0 {
            continue;
        }
        let Some(max_rank) = max_rank else {
            unknown += 1;
            continue;
        };
        upgrades.push(Upgrade {
            id: id.to_owned(),
            path: catalog_path(id).to_owned(),
            name: entry.item.name.clone(),
            rank,
            max_rank,
            copies,
            cost: facts
                .and_then(|facts| facts.rarity)
                .map(|rarity| FusionCost::rank_up(rarity, rank, max_rank).times(copies)),
        });
    }
    upgrades.sort_by(|a, b| {
        (
            a.cost.is_none(),
            a.cost.map(|cost| cost.endo),
            &a.name,
            &a.id,
        )
            .cmp(&(
                b.cost.is_none(),
                b.cost.map(|cost| cost.endo),
                &b.name,
                &b.id,
            ))
    });
    (upgrades, unknown, equipped_unknown)
}

fn arcanes(input: &ModsInput<'_>) -> Vec<ArcaneProgress> {
    let mut held_by_card: BTreeMap<String, Vec<&InventoryEntry>> = BTreeMap::new();
    for entry in input.holdings {
        if held(entry) && entry.item.category == Category::Arcane {
            let id = entry.item.id.as_str();
            let key = input
                .catalog
                .card_of(id)
                .map_or_else(|| catalog_path(id).to_owned(), |card| card.path.clone());
            held_by_card.entry(key).or_default().push(entry);
        }
    }
    let mut arcanes: Vec<ArcaneProgress> = held_by_card
        .into_iter()
        .map(|(path, entries)| {
            let copies = entries
                .iter()
                .map(|entry| entry.quantity * arcane_copies(entry.rank.unwrap_or(0)))
                .sum();
            let rank = entries
                .iter()
                .map(|entry| entry.rank.unwrap_or(0))
                .max()
                .unwrap_or(0);
            let max_rank = entries
                .iter()
                .find_map(|entry| entry.max_rank)
                .or_else(|| {
                    entries.iter().find_map(|entry| {
                        input
                            .catalog
                            .facts(entry.item.id.as_str())
                            .and_then(|facts| facts.max_rank)
                    })
                })
                .or_else(|| input.catalog.facts(&path).and_then(|facts| facts.max_rank));
            let needed = max_rank.map(arcane_copies);
            let reachable = arcane_rank_from(copies);
            ArcaneProgress {
                name: input
                    .catalog
                    .card_of(&path)
                    .map_or_else(|| entries[0].item.name.clone(), |card| card.name.clone()),
                path,
                copies,
                needed,
                max_rank,
                rank,
                reachable_rank: max_rank.map_or(reachable, |max| reachable.min(max)),
                state: match (needed, max_rank) {
                    (Some(needed), Some(max_rank)) => {
                        if copies < needed {
                            ArcaneState::Short
                        } else if rank < max_rank {
                            // The copies are there but not yet one max-rank arcane.
                            ArcaneState::Ready
                        } else if copies > needed {
                            ArcaneState::Spare
                        } else {
                            ArcaneState::Maxed
                        }
                    }
                    _ => ArcaneState::Unknown,
                },
            }
        })
        .collect();
    arcanes.sort_by(|a, b| {
        let progress = |arcane: &ArcaneProgress| match (arcane.state, arcane.needed) {
            // Closest to max first: compare copies / needed without floats.
            (ArcaneState::Short, Some(needed)) => {
                Reverse(u64::from(arcane.copies) * 1_000_000 / u64::from(needed))
            }
            (ArcaneState::Spare | ArcaneState::Ready, Some(needed)) => {
                Reverse(u64::from(arcane.copies - needed))
            }
            _ => Reverse(0),
        };
        (a.state, progress(a), &a.name).cmp(&(b.state, progress(b), &b.name))
    });
    arcanes
}
