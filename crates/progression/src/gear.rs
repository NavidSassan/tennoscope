//! Masterable gear: which catalog items count, what each pays, and what state it is in.

use std::collections::{BTreeMap, BTreeSet};

use crate::sources::{ModularKind, bundled};
use crate::{Catalog, CatalogItem, GearLine, GearState, Holdings, Source, SourceProgress};

/// Catalog categories that hold masterable gear (plan.py `MASTER_CATS`).
const MASTER_CATS: [&str; 10] = [
    "Warframes",
    "Primary",
    "Secondary",
    "Melee",
    "Pets",
    "Sentinels",
    "Archwing",
    "Arch-Gun",
    "Arch-Melee",
    "Misc",
];
/// WFCD types of modular parts. Their mastery is counted from the bundled part table instead,
/// which also covers Amp prisms (WFCD calls them unmasterable) and MOA and Hound heads.
const MODULAR_TYPES: [&str; 3] = ["Zaw Component", "Kitgun Component", "K-Drive Component"];
/// Founders gear: nobody can get it any more, so it counts only once it is mastered.
const FOUNDERS: [&str; 3] = ["Excalibur Prime", "Lato Prime", "Skana Prime"];
const FRAME_LIKE_CATS: [&str; 4] = ["Warframes", "Pets", "Sentinels", "Archwing"];
const FRAME_LIKE_TYPES: [&str; 5] = ["Warframe", "Pets", "Sentinel", "Archwing", "Plexus"];

/// Items that pay 200 XP per rank (frames, companions, archwings, K-Drive decks, MOA and Hound
/// heads, Plexus); everything else pays 100. Ported from plan.py `is_frame_like`.
fn is_frame_like(item: &CatalogItem) -> bool {
    if FRAME_LIKE_CATS.contains(&item.category.as_str())
        || FRAME_LIKE_TYPES.contains(&item.item_type.as_str())
    {
        return true;
    }
    let path = item.path.as_str();
    if item.item_type == "K-Drive Component" && path.ends_with("Deck") {
        return true;
    }
    if ["/MoaPetParts/", "/ZanukaPetParts/"].iter().any(|parts| {
        path.contains(parts)
            && path
                .rsplit('/')
                .next()
                .is_some_and(|leaf| leaf.contains("Head"))
    }) {
        return true;
    }
    path.contains("Plexus")
}

fn max_rank(item: &CatalogItem) -> u32 {
    // WFCD carries no cap for Necramechs, which rank to 40 like Kuva weapons.
    item.max_level_cap
        .unwrap_or(if item.item_type == "Necramech" {
            40
        } else {
            30
        })
}

fn per_rank(item: &CatalogItem) -> u32 {
    if is_frame_like(item) { 200 } else { 100 }
}

/// Mastery XP an item pays at its max rank (plan.py `mastery_xp`).
pub fn item_mastery_xp(item: &CatalogItem) -> u32 {
    per_rank(item) * max_rank(item)
}

/// The rank an affinity reading reaches: affinity per rank² is five times the mastery XP per
/// rank (1,000 for frame-like gear, 500 for weapons), capped at the max rank.
pub fn rank_from_affinity(affinity: u64, xp_per_rank: u32, max_rank: u32) -> u32 {
    let per_rank_squared = u64::from(xp_per_rank) * 5;
    let rank = (affinity / per_rank_squared).isqrt();
    u32::try_from(rank).unwrap_or(u32::MAX).min(max_rank)
}

/// Modular parts earn at weapon rate under `/Lotus/Weapons/` and at frame rate otherwise
/// (OpenWF `getXpPerRankSquared`).
fn modular_per_rank(path: &str) -> u32 {
    if path.starts_with("/Lotus/Weapons/") {
        100
    } else {
        200
    }
}

/// Mastery sources the catalog files wrongly, keyed by path: WFCD marks Venari and Venari Prime
/// unmasterable and lacks the Plexus, yet each pays 6,000, and the Sirocco is counted with the
/// Amps (wiki "Mastery Rank", Total Mastery: Kavats include Venari, Companions include Plexus,
/// Amps 9 = 8 prisms + Sirocco). (path, name, source, XP per rank); all rank to 30.
const EXCEPTIONS: [(&str, &str, Source, u32); 4] = [
    (
        "/Lotus/Powersuits/Khora/Kavat/KhoraKavatPowerSuit",
        "Venari",
        Source::Companions,
        200,
    ),
    (
        "/Lotus/Powersuits/Khora/Kavat/KhoraPrimeKavatPowerSuit",
        "Venari Prime",
        Source::Companions,
        200,
    ),
    // OpenWF maxPlexusController tops the Plexus up to 900,000 affinity: frame rate, rank 30.
    (
        "/Lotus/Types/Game/CrewShip/RailJack/DefaultHarness",
        "Plexus",
        Source::Companions,
        200,
    ),
    (
        "/Lotus/Weapons/Operator/Pistols/DrifterPistol/DrifterPistolPlayerWeapon",
        "Sirocco",
        Source::Amp,
        100,
    ),
];

/// The cap TennoScope's decoder checks a row's affinity against before it sets the mastered
/// flag (warframe-acquisition `catalog_max_rank`, by name). A flag proves this rank and no more:
/// "Dual Coda Torxica" gets 30 there although it ranks to 40.
fn decoder_flag_cap(name: &str) -> u32 {
    if name == "Paracesis"
        || matches!(name, "Voidrig" | "Bonewidow")
        || name.starts_with("Kuva ")
        || name.starts_with("Tenet ")
        || name.starts_with("Coda ")
    {
        40
    } else {
        30
    }
}

/// XP per rank and max rank of a path the planner can price: an exception, a modular part,
/// or a masterable catalog item.
fn rate(catalog: &Catalog, path: &str) -> Option<(u32, u32)> {
    if let Some(&(_, _, _, per_rank)) = EXCEPTIONS.iter().find(|entry| entry.0 == path) {
        return Some((per_rank, 30));
    }
    if bundled().modular.iter().any(|part| part.path == path) {
        return Some((modular_per_rank(path), 30));
    }
    let item = catalog.get(path).filter(|item| item.masterable)?;
    Some((per_rank(item), max_rank(item)))
}

/// Mastery XP an affinity reading pays, or `None` when nothing says what the path is.
pub(crate) fn affinity_points(catalog: &Catalog, path: &str, affinity: u64) -> Option<u32> {
    let (per_rank, cap) = rate(catalog, path)?;
    Some(rank_from_affinity(affinity, per_rank, cap) * per_rank)
}

fn core_source(category: &str) -> Option<Source> {
    Some(match category {
        "Warframes" => Source::Warframes,
        "Primary" => Source::Primary,
        "Secondary" => Source::Secondary,
        "Melee" => Source::Melee,
        "Pets" | "Sentinels" | "Misc" => Source::Companions,
        "Archwing" | "Arch-Gun" | "Arch-Melee" => Source::Archwing,
        _ => return None,
    })
}

fn modular_source(kind: ModularKind) -> Source {
    match kind {
        ModularKind::Zaw => Source::Zaw,
        ModularKind::Kitgun => Source::Kitgun,
        ModularKind::Amp => Source::Amp,
        ModularKind::KDrive => Source::KDrive,
        ModularKind::Moa => Source::Moa,
        ModularKind::Hound => Source::Hound,
    }
}

/// "Sirius & Orion" and "Orion & Sirius" are one item (plan.py `name_key`).
pub(crate) fn name_key(name: &str) -> String {
    let mut words: Vec<&str> = name.split(" & ").collect();
    words.sort_unstable();
    words.join(" & ")
}

struct Pending<'a> {
    pick: &'a CatalogItem,
    ids: Vec<&'a str>,
}

/// One entry per item: duplicate catalog rows grouped by name, as plan.py `dedup_items`
/// does, picking the held copy, else one with a recipe, else the first.
fn core_items<'a>(catalog: &'a Catalog, holdings: &Holdings) -> Vec<Pending<'a>> {
    let modular: BTreeSet<&str> = bundled().modular.iter().map(|p| p.path.as_str()).collect();
    let mut groups: Vec<Vec<&CatalogItem>> = Vec::new();
    let mut by_key = BTreeMap::<String, usize>::new();
    let mut seen = BTreeSet::<&str>::new();
    for item in catalog.items() {
        let elsewhere = MODULAR_TYPES.contains(&item.item_type.as_str())
            || modular.contains(item.path.as_str())
            || EXCEPTIONS.iter().any(|entry| entry.0 == item.path)
            || item.name.ends_with(" Moa")
            || item.name.ends_with(" Hound");
        if !item.masterable
            || !MASTER_CATS.contains(&item.category.as_str())
            || elsewhere
            || item.path.is_empty()
            || !seen.insert(item.path.as_str())
        {
            continue;
        }
        let slot = *by_key.entry(name_key(&item.name)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[slot].push(item);
    }
    groups
        .into_iter()
        .map(|members| {
            let held = |item: &&CatalogItem| {
                holdings.quantity(&item.path) > 0 || holdings.mastered(&item.path)
            };
            let pick = members
                .iter()
                .copied()
                .find(held)
                .or_else(|| members.iter().copied().find(|item| item.has_components))
                .unwrap_or(members[0]);
            Pending {
                pick,
                ids: members.iter().map(|item| item.path.as_str()).collect(),
            }
        })
        .collect()
}

/// What one source of gear mastery is, before its state is read.
struct Entry<'a> {
    path: &'a str,
    name: &'a str,
    source: Source,
    per_rank: u32,
    cap: u32,
    ids: Vec<&'a str>,
    /// Whether a held row proves ownership. A built modular item's row is the generic weapon,
    /// so it never proves which part it carries.
    rows_show_ownership: bool,
    /// Whether the decoder can set the row's mastered flag at all. It needs catalog metadata
    /// calling the item masterable, which the exceptions lack, so their missing flag proves
    /// nothing.
    flag_is_evidence: bool,
    /// Founders gear: listed only with evidence the player has it (mastered, held or levelled).
    only_if_mastered: bool,
}

fn line(
    entry: Entry<'_>,
    holdings: &Holdings,
    affinity: Option<&BTreeMap<String, u64>>,
) -> Option<GearLine> {
    let Entry {
        path,
        name,
        source,
        per_rank,
        cap,
        ids,
        rows_show_ownership,
        flag_is_evidence,
        only_if_mastered,
    } = entry;
    // Aliases of one item share one reading: the largest, never the sum.
    let row = affinity.and_then(|map| ids.iter().filter_map(|id| map.get(*id)).copied().max());
    let flagged = ids.iter().any(|id| holdings.mastered(id));
    // A positive reading wins over the row's mastered flag: the decoder sets that flag against
    // its own cap, which can be lower than the catalog's (Dual Coda Torxica: 30, not 40).
    // `mastered` is None when nothing proves it either way: a flag set against a lower cap than
    // the item's. `proven` is the rank the evidence proves at least.
    let (mastered, rank, proven) = match row {
        // A reading, zero included, decides: the flag can only repeat or understate it.
        Some(xp) => {
            let rank = rank_from_affinity(xp, per_rank, cap);
            (Some(rank == cap), Some(rank), rank)
        }
        None if flagged => {
            let flag_cap = decoder_flag_cap(name).min(cap);
            if flag_cap == cap {
                (Some(true), Some(cap), cap)
            } else {
                (None, None, flag_cap)
            }
        }
        // Affinity known and no row: never levelled.
        None if affinity.is_some() => (Some(false), Some(0), 0),
        None if flag_is_evidence => (Some(false), None, 0),
        None => (None, None, 0),
    };
    let held = ids.iter().any(|id| holdings.quantity(id) > 0);
    // Founders gear nobody can get any more: listed once there's evidence the player has it.
    if only_if_mastered && mastered != Some(true) && !held && !row.is_some_and(|xp| xp > 0) {
        return None;
    }
    let state = if mastered == Some(true) {
        GearState::Mastered
    } else if mastered.is_none() {
        GearState::Unknown
    } else if rows_show_ownership {
        if held {
            GearState::Leveling
        } else {
            GearState::Missing
        }
    } else if rank.is_some() {
        GearState::Unmastered
    } else {
        GearState::Unknown
    };
    let xp_earned = rank.map(|rank| rank * per_rank);
    let xp_proven = proven * per_rank;
    Some(GearLine {
        path: path.to_owned(),
        name: name.to_owned(),
        aliases: ids
            .iter()
            .filter(|id| **id != path)
            .map(|id| (*id).to_owned())
            .collect(),
        source,
        xp: per_rank * cap,
        max_rank: cap,
        state,
        rank,
        xp_earned,
        xp_proven,
    })
}

pub(crate) fn gear_lines(
    catalog: &Catalog,
    holdings: &Holdings,
    affinity: Option<&BTreeMap<String, u64>>,
) -> Vec<GearLine> {
    let mut entries = Vec::new();
    for Pending { pick, ids } in core_items(catalog, holdings) {
        let Some(source) = core_source(&pick.category) else {
            continue;
        };
        entries.push(Entry {
            path: &pick.path,
            name: &pick.name,
            source,
            per_rank: per_rank(pick),
            cap: max_rank(pick),
            ids,
            rows_show_ownership: true,
            flag_is_evidence: true,
            only_if_mastered: FOUNDERS.contains(&pick.name.as_str()),
        });
    }
    for &(path, name, source, per_rank) in &EXCEPTIONS {
        entries.push(Entry {
            path,
            name: catalog.get(path).map_or(name, |item| item.name.as_str()),
            source,
            per_rank,
            cap: 30,
            ids: vec![path],
            rows_show_ownership: true,
            flag_is_evidence: false,
            only_if_mastered: false,
        });
    }
    for part in &bundled().modular {
        entries.push(Entry {
            path: &part.path,
            name: catalog
                .get(&part.path)
                .map_or(part.name.as_str(), |item| item.name.as_str()),
            source: modular_source(part.kind),
            per_rank: modular_per_rank(&part.path),
            cap: 30,
            ids: vec![part.path.as_str()],
            rows_show_ownership: false,
            flag_is_evidence: false,
            only_if_mastered: false,
        });
    }
    let mut lines: Vec<GearLine> = entries
        .into_iter()
        .filter_map(|entry| line(entry, holdings, affinity))
        .collect();
    lines.sort_by(|a, b| (a.state, a.source, &a.name).cmp(&(b.state, b.source, &b.name)));
    lines
}

/// Every path of the listed gear, aliases included.
pub(crate) fn listed_paths(lines: &[GearLine]) -> BTreeSet<&str> {
    lines
        .iter()
        .flat_map(|line| std::iter::once(&line.path).chain(&line.aliases))
        .map(String::as_str)
        .collect()
}

pub(crate) fn source_progress(lines: &[GearLine]) -> Vec<SourceProgress> {
    // Per source: (progress, whether every remaining entry's earned XP is known).
    let mut by_source = BTreeMap::<Source, (SourceProgress, bool)>::new();
    for line in lines {
        let (progress, exact) = by_source
            .entry(line.source)
            .or_insert_with(|| (SourceProgress::new(line.source), true));
        progress.total += 1;
        progress.xp_total += u64::from(line.xp);
        match line.state {
            GearState::Mastered => progress.done += 1,
            GearState::Unknown => progress.unknown += 1,
            GearState::Leveling | GearState::Missing | GearState::Unmastered => {}
        }
        if line.xp_earned != Some(line.xp) {
            let earned = line.xp_proven.min(line.xp);
            progress.xp_left_at_most += u64::from(line.xp - earned);
            // Without a reading, a copy sold part-way could already have paid some of it.
            *exact &= line.xp_earned.is_some();
        }
    }
    by_source
        .into_values()
        .map(|(mut progress, exact)| {
            progress.xp_left = exact.then_some(progress.xp_left_at_most);
            progress
        })
        .collect()
}
