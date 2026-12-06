//! Where an item comes from: drops with their odds, and non-drop offers with their cost.

/// One way to get an item. Chances are percent per run (per rotation where one is named).
///
/// The graph fills the variants its exports carry: relic rewards, mission and bounty rotations,
/// other activities, enemies and syndicate offerings from WFCD's drop lists, and Market prices.
/// The remaining variants are the typed records later features fill from their own sources: the
/// worldstate (Baro, Varzia, invasions, the Circuit, Nightwave) and the wiki (Dojo research,
/// vendors, quests, Lich and Sister weapons). Nothing here invents an offer the data lacks.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Relic {
        /// The relic's path without its refinement suffix.
        relic: String,
        /// "Axi A1".
        name: String,
        rarity: Option<String>,
        /// Percent at Intact, Exceptional, Flawless and Radiant.
        chances: [f64; 4],
        vaulted: bool,
    },
    Mission {
        /// "Lua/Apollo": planet and node.
        node: String,
        mission_type: String,
        rotation: Option<char>,
        chance: f64,
        /// The stack one drop gives: 500 for "500X Nano Spores".
        quantity: u32,
    },
    Bounty {
        /// "Earth/Cetus".
        place: String,
        /// "Level 30 - 50 Cetus Bounty".
        bounty: String,
        rotation: Option<char>,
        /// WFCD's drop lists leave the stage out; the official tables have it, by item name only.
        stage: Option<String>,
        chance: f64,
        quantity: u32,
    },
    /// A named activity with its own reward table: key missions, Void Storms, Sorties, events.
    Activity {
        name: String,
        rotation: Option<char>,
        chance: f64,
        quantity: u32,
    },
    Enemy {
        enemy: String,
        chance: f64,
        quantity: u32,
    },
    /// An offering bought with standing at a rank.
    Syndicate {
        syndicate: String,
        /// The vendor inside an open-world syndicate: "Smokefinger" in Solaris United.
        vendor: Option<String>,
        rank: String,
        /// The standing it costs, where a source says.
        standing: Option<u32>,
    },
    Market {
        platinum: Option<u32>,
        /// WFCD's `bpCost`: the credit price of the blueprint where the Market sells it.
        blueprint_credits: Option<u32>,
    },
    DojoResearch {
        lab: Option<String>,
    },
    /// A vendor paid in a currency item, named by path: Steel Essence at Teshin, Vitus Essence
    /// at the Arbitration Honors, Grandmother's tokens.
    Vendor {
        vendor: String,
        currency: String,
        cost: u32,
    },
    Baro {
        ducats: u32,
        credits: u32,
    },
    Varzia {
        /// Aya or Regal Aya, by path.
        currency: String,
        cost: u32,
    },
    Quest {
        quest: String,
    },
    Invasion,
    Circuit,
    Nightwave {
        cred: Option<u32>,
    },
    /// A Kuva Lich, Sister of Parvos or Technocyte Coda weapon.
    Adversary {
        kind: Adversary,
    },
    /// A drop location the parser could not type. Kept rather than dropped, so no source is lost.
    Other {
        location: String,
        chance: f64,
        quantity: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Adversary {
    KuvaLich,
    SisterOfParvos,
    TechnocyteCoda,
}

/// The syndicates whose offerings WFCD lists as "Syndicate, Rank" with no vendor: the official
/// drop tables' syndicate list less the open-world ones, which always name a vendor. A suffix
/// test is not enough: "Another Betrayer, Rotation A" is a quest.
const SYNDICATES: [&str; 13] = [
    "Steel Meridian",
    "Arbiters of Hexis",
    "Cephalon Suda",
    "The Perrin Sequence",
    "Red Veil",
    "New Loka",
    "Conclave",
    "Cephalon Simaris",
    "The Quills",
    "Vox Solaris",
    "Ventkids",
    "Operational Supply",
    "Kahl's Garrison",
];

/// The stack a drop's `type` names: 500 for "500X Nano Spores", 1 without a count.
pub fn drop_quantity(drop_type: &str) -> u32 {
    drop_type
        .split_once(' ')
        .and_then(|(count, _)| count.strip_suffix('X'))
        .and_then(|count| count.replace(',', "").parse().ok())
        .filter(|count| *count > 0)
        .unwrap_or(1)
}

/// Types one of WFCD's drop location strings. `is_enemy` says whether a bare name is an enemy
/// (the catalog's Enemy records); a bare name that is not one is an [`Source::Activity`].
/// `quantity` is the stack one drop gives ([`drop_quantity`]).
///
/// Relic locations ("Axi A5 Relic (Radiant)") are not parsed here: relic rewards come from the
/// relic table, with all four refinements.
pub fn parse_drop_location(
    location: &str,
    chance: f64,
    quantity: u32,
    is_enemy: &dyn Fn(&str) -> bool,
) -> Source {
    let (head, rotation) = split_rotation(location);
    if let Some((place, inner)) = parenthesised(head)
        && place.contains('/')
    {
        if inner.starts_with("Level ") {
            return Source::Bounty {
                place: place.to_owned(),
                bounty: inner.to_owned(),
                rotation,
                stage: None,
                chance,
                quantity,
            };
        }
        return Source::Mission {
            node: place.to_owned(),
            mission_type: inner.to_owned(),
            rotation,
            chance,
            quantity,
        };
    }
    // "Ostron (Fisher Hai-Luk), Neutral" and "Entrati (Daughter), Acquaintance": a syndicate's
    // vendor and the rank it sells at.
    if rotation.is_none()
        && let Some((vendor_part, rank)) = location.rsplit_once(", ")
        && let Some((syndicate, vendor)) = parenthesised(vendor_part)
        && !syndicate.contains('/')
    {
        return Source::Syndicate {
            syndicate: syndicate.to_owned(),
            vendor: Some(vendor.to_owned()),
            rank: rank.to_owned(),
            standing: None,
        };
    }
    if rotation.is_none()
        && let Some((syndicate, rank)) = location.rsplit_once(", ")
        && SYNDICATES.contains(&syndicate)
    {
        return Source::Syndicate {
            syndicate: syndicate.to_owned(),
            vendor: None,
            rank: rank.to_owned(),
            standing: None,
        };
    }
    if rotation.is_none() && is_enemy(location) {
        return Source::Enemy {
            enemy: location.to_owned(),
            chance,
            quantity,
        };
    }
    if !head.contains('/') {
        return Source::Activity {
            name: head.to_owned(),
            rotation,
            chance,
            quantity,
        };
    }
    Source::Other {
        location: location.to_owned(),
        chance,
        quantity,
    }
}

fn split_rotation(location: &str) -> (&str, Option<char>) {
    if let Some((head, rotation)) = location.rsplit_once(", Rotation ") {
        let mut chars = rotation.chars();
        if let (Some(letter), None) = (chars.next(), chars.next())
            && letter.is_ascii_uppercase()
        {
            return (head, Some(letter));
        }
    }
    (location, None)
}

/// "Lua/Apollo (Disruption)" as ("Lua/Apollo", "Disruption").
fn parenthesised(text: &str) -> Option<(&str, &str)> {
    text.strip_suffix(')')?.split_once(" (")
}
