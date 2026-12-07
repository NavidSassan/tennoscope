//! Internal game paths: store paths, built components against their blueprints, and relic
//! projection paths.

/// The inventory path for a store path: the world state and DE's relic export name an item
/// `/Lotus/StoreItems/Types/X`, while the inventory and the catalogs call it `/Lotus/Types/X`.
///
/// Only that prefix is a store path: DE also files real items under `/Lotus/Types/StoreItems/`
/// (the Simaris consumable blueprints), and those paths are left as they are.
pub fn store_to_path(path: &str) -> String {
    match path.strip_prefix("/Lotus/StoreItems/") {
        Some(rest) => format!("/Lotus/{rest}"),
        None => path.to_owned(),
    }
}

/// The catalog path of an inventory id. A ranked copy's id carries its rank after a `#`.
pub fn base_id(id: &str) -> &str {
    id.split_once('#').map_or(id, |(base, _)| base)
}

pub fn is_blueprint_path(path: &str) -> bool {
    path.ends_with("Blueprint")
}

/// Inventory paths that count as holding this component, built copy first.
///
/// A Warframe part is listed as the built `…Component` (GarudaHelmetComponent), but a relic drops
/// and the inventory holds the `…Blueprint` that builds it. `recipes` are the blueprints DE's
/// export says build this component; they are added after the suffix rule, once each.
pub fn part_ids<'a>(component: &str, recipes: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut ids = vec![component.to_owned()];
    if let Some(stem) = component.strip_suffix("Component") {
        ids.push(format!("{stem}Blueprint"));
    }
    for recipe in recipes {
        if !ids.iter().any(|id| id == recipe) {
            ids.push(recipe.to_owned());
        }
    }
    ids
}

/// A relic's refinement, spelled in its path as a metal.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, serde::Serialize)]
pub enum Refinement {
    Intact,
    Exceptional,
    Flawless,
    Radiant,
}

impl Refinement {
    pub const ALL: [Self; 4] = [
        Self::Intact,
        Self::Exceptional,
        Self::Flawless,
        Self::Radiant,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Intact => "Intact",
            Self::Exceptional => "Exceptional",
            Self::Flawless => "Flawless",
            Self::Radiant => "Radiant",
        }
    }

    pub const fn path_suffix(self) -> &'static str {
        match self {
            Self::Intact => "Bronze",
            Self::Exceptional => "Silver",
            Self::Flawless => "Gold",
            Self::Radiant => "Platinum",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|refinement| refinement.name() == name)
    }

    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A relic path taken apart, before any catalog is consulted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RelicPath {
    /// The inventory path, always `/Lotus/Types/Game/Projections/…`.
    pub path: String,
    /// The path without its refinement suffix: one key for all four refinements.
    pub stem: String,
    pub tier: u8,
    pub vanguard: bool,
    /// The part between the kind and the refinement: `LimboPrimeA`.
    pub internal: String,
    /// None for relics whose path carries no refinement (Requiem Eterna, `…ImmortalOmniA`).
    pub refinement: Option<Refinement>,
}

const PROJECTIONS: &str = "/Projections/T";
const KINDS: [&str; 2] = ["VoidProjection", "VanguardVault"];

/// Finds a relic path in text: an inventory or store path, or one embedded in an EE.log line
/// (`(/Lotus/Types/Game/Projections/T4VoidProjectionLimboPrimeAPlatinum) Found 19`). The first
/// well-formed occurrence wins.
pub fn parse_relic_path(text: &str) -> Option<RelicPath> {
    let mut rest = text;
    while let Some(at) = rest.find(PROJECTIONS) {
        let after = &rest[at + PROJECTIONS.len()..];
        if let Some(found) = parse_after_projections(after) {
            return Some(found);
        }
        rest = after;
    }
    None
}

fn parse_after_projections(after: &str) -> Option<RelicPath> {
    let tier = after.chars().next()?.to_digit(10)? as u8;
    let after = &after[1..];
    let kind = KINDS.into_iter().find(|kind| after.starts_with(kind))?;
    let word_len = after[kind.len()..]
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(after.len() - kind.len());
    let word = &after[kind.len()..kind.len() + word_len];
    // The internal name is the shortest prefix that leaves a refinement suffix, or the whole word.
    let (internal, refinement) = Refinement::ALL
        .into_iter()
        .find_map(|refinement| {
            word.strip_suffix(refinement.path_suffix())
                .map(|internal| (internal, Some(refinement)))
        })
        .unwrap_or((word, None));
    let stem = format!("/Lotus/Types/Game/Projections/T{tier}{kind}{internal}");
    let path = match refinement {
        Some(refinement) => format!("{stem}{}", refinement.path_suffix()),
        None => stem.clone(),
    };
    Some(RelicPath {
        path,
        stem,
        tier,
        vanguard: kind == "VanguardVault",
        internal: internal.to_owned(),
        refinement,
    })
}

/// The era a relic's tier digit names, before its display name is known.
pub(crate) fn era_of_tier(tier: u8) -> Option<&'static str> {
    match tier {
        1 => Some("Lith"),
        2 => Some("Meso"),
        3 => Some("Neo"),
        4 => Some("Axi"),
        5 => Some("Requiem"),
        _ => None,
    }
}

pub(crate) const ERAS: [&str; 6] = ["Lith", "Meso", "Neo", "Axi", "Requiem", "Vanguard"];

/// The display name of a component in its parent: "Akvasto Prime" + "Blueprint" is
/// "Akvasto Prime Blueprint". Words the two share are merged ("Broken War" + "War Blade" is
/// "Broken War Blade"), and a component named by the parent's last words is that item itself
/// ("Dual Cestra" + "Cestra" is "Cestra").
pub fn part_name(parent: &str, component: &str) -> String {
    if parent.is_empty() || component.starts_with(parent) {
        return component.to_owned();
    }
    let parent_words: Vec<&str> = parent.split_whitespace().collect();
    let component_words: Vec<&str> = component.split_whitespace().collect();
    for k in (1..=parent_words.len().min(component_words.len())).rev() {
        if parent_words[parent_words.len() - k..] == component_words[..k] {
            if k == component_words.len() {
                return component.to_owned();
            }
            let mut words = parent_words.clone();
            words.extend_from_slice(&component_words[k..]);
            return words.join(" ");
        }
    }
    format!("{parent} {component}")
}
