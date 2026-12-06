use std::collections::{BTreeMap, BTreeSet};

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

/// The mod and arcane catalogue, with WFCD's duplicates resolved.
///
/// WFCD publishes several paths under one display name, and the two kinds need opposite
/// handling:
///
/// - **Flawed copies.** `/Rifle/Beginner/WeaponDamageAmountModBeginner` is Flawed Serration, a
///   weaker starter card, but WFCD names it "Serration". Holding it must not count as holding
///   Serration, so it joins no card. Five mods (Maglev, Quick Thinking, Reflex Coil, Rifle
///   Aptitude, Sure Shot) appear only at their Beginner path, while the inventory holds the real
///   card at the plain one (`/Warframe/AvatarSlideBoostMod` for Maglev); those facts move to the
///   plain path, or the player is told to farm a Maglev they own.
/// - **Same-named variants.** `/Intermediate/…Intermediate`, same-named `/Expert/…Expert` paths and
///   a few plain duplicates (Adaptation, Pressure Point) are one card in the game's Codex. They
///   fold into one card, listed under its shortest path, and holding any of them holds it. A
///   Primed card has its own name ("Primed Pistol Gambit") and stays its own card.
#[derive(Clone, Debug, Default)]
pub struct ModCatalog {
    /// Per-path facts, which rank costs need: variants of one card differ in max rank.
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

impl ModCatalog {
    pub fn new(facts: impl IntoIterator<Item = ModFacts>) -> Self {
        let facts: Vec<ModFacts> = facts.into_iter().collect();
        let published: BTreeSet<&str> = facts.iter().map(|fact| fact.path.as_str()).collect();
        let mut by_path = BTreeMap::new();
        let mut members: BTreeMap<(String, CardKind, String), Vec<ModFacts>> = BTreeMap::new();
        for fact in &facts {
            by_path.insert(fact.path.clone(), fact.clone());
            let card_fact = match plain_path(&fact.path) {
                // Flawed: the real card is published at its own path.
                Some(plain) if published.contains(plain.as_str()) => continue,
                Some(plain) => {
                    let moved = ModFacts {
                        path: plain,
                        ..fact.clone()
                    };
                    by_path.entry(moved.path.clone()).or_insert(moved.clone());
                    moved
                }
                None => fact.clone(),
            };
            members
                .entry((
                    card_fact.name.clone(),
                    card_fact.kind,
                    card_fact.item_type.clone(),
                ))
                .or_default()
                .push(card_fact);
        }

        let mut cards = BTreeMap::new();
        let mut card_of = BTreeMap::new();
        for ((name, kind, item_type), group) in members {
            let Some(path) = group
                .iter()
                .map(|fact| fact.path.as_str())
                .min_by_key(|path| (path.len(), *path))
                .map(str::to_owned)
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
                    path,
                    name,
                    kind,
                    item_type,
                    tradable: group.iter().any(|fact| fact.tradable),
                    listable,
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
        let kind = match self.category.as_str() {
            "Mods" => CardKind::Mod,
            "Arcanes" => CardKind::Arcane,
            _ => return None,
        };
        if !self.unique_name.starts_with("/Lotus/") || self.name.trim().is_empty() {
            return None;
        }
        // Arcanes publish no fusion limit; their stat table has one row per rank instead.
        let max_rank = match kind {
            CardKind::Mod => self.fusion_limit,
            CardKind::Arcane => self
                .level_stats
                .as_ref()
                .and_then(|rows| u32::try_from(rows.len()).ok()?.checked_sub(1)),
        }
        .filter(|rank| *rank <= HIGHEST_REAL_RANK);
        let mut facts = ModFacts {
            path: self.unique_name,
            name: self.name.trim().to_owned(),
            kind,
            item_type: self.item_type,
            rarity: self.rarity.as_deref().and_then(Rarity::from_wfcd),
            max_rank,
            excluded_from_codex: self.exclude_from_codex,
            tradable: self.tradable,
        };
        if is_riven(&facts) {
            facts.max_rank = None;
        }
        Some(facts)
    }
}
