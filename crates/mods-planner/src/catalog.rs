use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::fusion::Rarity;

/// Whether a card is a mod, ranked with Endo, or an arcane, ranked with copies of itself.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    Mod,
    Arcane,
}

/// What the catalogue says about one mod or arcane path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModFacts {
    pub path: String,
    pub name: String,
    pub kind: CardKind,
    /// WFCD's `type`: "Warframe Mod", "Primary Arcane", "Focus Way", "Rifle Riven Mod".
    pub item_type: String,
    pub rarity: Option<Rarity>,
    /// The rank this card fuses to. `None` when the catalogue gives no believable one.
    pub max_rank: Option<u32>,
    pub excluded_from_codex: bool,
    pub tradable: bool,
}

/// One catalogue entry as WFCD or F1's item graph spells it.
pub struct CatalogFields<'a> {
    pub path: String,
    pub name: String,
    /// WFCD's category; only "Mods" and "Arcanes" are cards.
    pub category: &'a str,
    pub item_type: String,
    pub rarity: Option<&'a str>,
    /// A mod's `fusionLimit`, an arcane's stat rows less one.
    pub max_rank: Option<u32>,
    pub excluded_from_codex: bool,
    pub tradable: bool,
}

impl ModFacts {
    /// The card facts for a catalogue entry, or `None` for anything that is not a mod or arcane.
    /// Rivens' published ranks are placeholders (515, 0), and no card ranks past 10.
    pub fn from_catalog(fields: CatalogFields<'_>) -> Option<Self> {
        let kind = match fields.category {
            "Mods" => CardKind::Mod,
            "Arcanes" => CardKind::Arcane,
            _ => return None,
        };
        let name = fields.name.trim();
        if !fields.path.starts_with("/Lotus/") || name.is_empty() {
            return None;
        }
        let mut facts = Self {
            name: name.to_owned(),
            path: fields.path,
            kind,
            item_type: fields.item_type,
            rarity: fields.rarity.and_then(Rarity::from_wfcd),
            max_rank: fields.max_rank.filter(|rank| *rank <= HIGHEST_REAL_RANK),
            excluded_from_codex: fields.excluded_from_codex,
            tradable: fields.tradable,
        };
        if is_riven(&facts) {
            facts.max_rank = None;
        }
        Some(facts)
    }
}

/// One card a player collects, after the catalogue's duplicates are folded into it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Card {
    /// The path the card is listed and joined under.
    pub path: String,
    pub name: String,
    pub kind: CardKind,
    pub item_type: String,
    pub tradable: bool,
    /// Whether the missing-mods list should offer it at all.
    pub listable: bool,
}

/// The mod and arcane catalogue. A card is its exact path; a display name never joins two paths.
///
/// WFCD publishes several paths under one display name, and only two path relationships are
/// treated as anything but separate cards:
///
/// - **Flawed copies.** `/Rifle/Beginner/WeaponDamageAmountModBeginner` is Flawed Serration, a
///   weaker starter card, but WFCD names it "Serration". It joins no card, so holding it never
///   holds Serration. Maglev and Quick Thinking are published only at their Beginner path while
///   the inventory holds the real card at the plain one (`/Warframe/AvatarSlideBoostMod`); when no
///   other path carries the name, the card is listed at that plain path. Only its name, type and
///   tradability carry over: the Flawed card's rank ceiling (3) and rarity are not the real
///   card's (5, Rare), so those stay unknown unless the inventory row says.
/// - **Intermediate and Expert copies** of a published card, same folder plus `/Intermediate/` or
///   `/Expert/` and the matching suffix, with the same name, kind and type: holding one holds the
///   card. Their own facts (rank ceiling, rarity) stay on their own path.
///
/// Any other same-named paths (two Adaptations, two Health Conversions) stay separate cards.
#[derive(Clone, Debug, Default)]
pub struct ModCatalog {
    /// Per exact path. Rank costs read these: variants of one card differ in max rank.
    facts: BTreeMap<String, ModFacts>,
    cards: BTreeMap<String, Card>,
    /// Every path that holds a card, to the card's path.
    card_of: BTreeMap<String, String>,
}

/// WFCD `type`s that are not cards a player collects in the mod screen.
const UNLISTED_TYPES: &[&str] = &[
    "Focus Way",
    "Tektolyst Artifact Mod",
    "Transmutation Mod",
    "Peculiar Mod",
];

fn same_card(a: &ModFacts, b: &ModFacts) -> bool {
    a.name == b.name && a.kind == b.kind && a.item_type == b.item_type
}

impl ModCatalog {
    pub fn new(facts: impl IntoIterator<Item = ModFacts>) -> Self {
        let published: BTreeMap<String, ModFacts> = facts
            .into_iter()
            .map(|fact| (fact.path.clone(), fact))
            .collect();
        let mut by_path = published.clone();
        // Card path -> the facts of every path that holds it.
        let mut members: BTreeMap<String, Vec<ModFacts>> = BTreeMap::new();
        for fact in published.values() {
            if let Some(plain) = plain_path(&fact.path) {
                let published_elsewhere = published.values().any(|other| {
                    other.path != fact.path
                        && plain_path(&other.path).is_none()
                        && same_card(other, fact)
                });
                // Flawed: the real card is published, at its own path or another one.
                if published.contains_key(&plain) || published_elsewhere {
                    continue;
                }
                let moved = ModFacts {
                    path: plain.clone(),
                    rarity: None,
                    max_rank: None,
                    ..fact.clone()
                };
                by_path.insert(plain.clone(), moved.clone());
                members.entry(plain).or_default().push(moved);
                continue;
            }
            let card = variant_base(&fact.path)
                .filter(|base| {
                    published
                        .get(base)
                        .is_some_and(|base| same_card(base, fact))
                })
                .unwrap_or_else(|| fact.path.clone());
            members.entry(card).or_default().push(fact.clone());
        }

        let mut cards = BTreeMap::new();
        let mut card_of = BTreeMap::new();
        for (path, group) in members {
            // The card's own facts name it; a variant alone (its base not listable) cannot occur,
            // because a variant joins only a published base.
            let Some(own) = group
                .iter()
                .find(|fact| fact.path == path)
                .or(group.first())
            else {
                continue;
            };
            for fact in &group {
                card_of.insert(fact.path.clone(), path.clone());
            }
            let listable = group.iter().any(|fact| {
                !fact.excluded_from_codex
                    && !UNLISTED_TYPES.contains(&fact.item_type.as_str())
                    && !is_riven(fact)
                    && !fact.name.starts_with("Flawed ")
            });
            cards.insert(
                path.clone(),
                Card {
                    name: own.name.clone(),
                    kind: own.kind,
                    item_type: own.item_type.clone(),
                    tradable: group.iter().any(|fact| fact.tradable),
                    listable,
                    path,
                },
            );
        }
        Self {
            facts: by_path,
            cards,
            card_of,
        }
    }

    /// Reads the mod and arcane entries out of WFCD's `All.json`.
    pub fn from_wfcd_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let items: Vec<WfcdItem> = serde_json::from_slice(bytes)?;
        Ok(Self::new(
            items.into_iter().filter_map(WfcdItem::into_facts),
        ))
    }

    /// The facts published for this exact path, rank suffix ignored.
    pub fn facts(&self, path: &str) -> Option<&ModFacts> {
        self.facts.get(catalog_path(path))
    }

    /// The card a held path counts toward, rank suffix ignored. `None` for a Flawed copy and for
    /// anything the catalogue does not list.
    pub fn card_of(&self, path: &str) -> Option<&Card> {
        self.cards.get(self.card_of.get(catalog_path(path))?)
    }

    pub fn cards(&self) -> impl Iterator<Item = &Card> {
        self.cards.values()
    }
}

/// The path without TennoScope's `#<rank>` suffix.
pub fn catalog_path(id: &str) -> &str {
    id.split('#').next().unwrap_or(id)
}

/// The plain path a Beginner path stands for, or `None` for any other path. Primed Pistol Gambit
/// lives at `/Pistol/Expert/WeaponCritChanceModBeginnerExpert`, which is not a Beginner path.
fn plain_path(path: &str) -> Option<String> {
    let folder = path.replace("/Beginner/", "/");
    let plain = folder.strip_suffix("Beginner").unwrap_or(&folder);
    (plain != path).then(|| plain.to_owned())
}

/// The base path of an Intermediate or Expert copy: `/Rifle/Intermediate/XIntermediate` and
/// `/Rifle/Expert/XExpert` for `/Rifle/X`. `None` for any other path.
fn variant_base(path: &str) -> Option<String> {
    ["Intermediate", "Expert"].iter().find_map(|tier| {
        let (folder, file) = path.rsplit_once('/')?;
        let parent = folder.strip_suffix(&format!("/{tier}"))?;
        let stem = file.strip_suffix(tier).filter(|stem| !stem.is_empty())?;
        Some(format!("{parent}/{stem}"))
    })
}

pub(crate) fn is_riven(fact: &ModFacts) -> bool {
    fact.item_type.ends_with("Riven Mod") || fact.path.contains("/Randomized/")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfcdItem {
    unique_name: String,
    name: String,
    #[serde(default)]
    category: String,
    #[serde(rename = "type", default)]
    item_type: String,
    #[serde(default)]
    rarity: Option<String>,
    #[serde(default)]
    fusion_limit: Option<u32>,
    #[serde(default)]
    level_stats: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    exclude_from_codex: bool,
    #[serde(default)]
    tradable: bool,
}

/// The game's own ceiling. Riven placeholders publish 515.
const HIGHEST_REAL_RANK: u32 = 10;

impl WfcdItem {
    fn into_facts(self) -> Option<ModFacts> {
        // Arcanes publish no fusion limit; their stat table has one row per rank instead.
        let max_rank = match self.category.as_str() {
            "Arcanes" => self
                .level_stats
                .as_ref()
                .and_then(|rows| u32::try_from(rows.len()).ok()?.checked_sub(1)),
            _ => self.fusion_limit,
        };
        ModFacts::from_catalog(CatalogFields {
            path: self.unique_name,
            name: self.name,
            category: &self.category,
            item_type: self.item_type,
            rarity: self.rarity.as_deref(),
            max_rank,
            excluded_from_codex: self.exclude_from_codex,
            tradable: self.tradable,
        })
    }
}
