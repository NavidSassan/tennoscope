//! Quests, progenitor bonuses, Incarnon state and installed Archon shards, for F11's mastery and
//! progression views.
//!
//! Fork-only: outside the account allowlist proposed upstream (review note 5). Read from the same
//! parse. Never kept: `ItemName` and other player-entered text, instance ids, and the raw
//! `UpgradeFingerprint` (only its element tag and value survive).
//!
//! Rules:
//! - `QuestKeys` and `EvolutionProgress` are their own sections, so absent, null or another shape
//!   is unknown. The gear facts come from holdings sections: absent is none owned, as the endpoint
//!   omits an empty section and the item rows read it that way; null or another shape is unknown,
//!   and so is a section with a row that is not an object.
//! - An unreadable value stays on its row as `None`; dropping the row would read as absent, not
//!   completed or not installed.
//! - A row that cannot be keyed (no valid path, not an object) or a repeated key makes the section
//!   unknown, since it can no longer vouch for itself.
//! - An element or shard colour the game does not define is unknown, never kept as text.

use std::collections::BTreeMap;

use serde_json::Value;
use warframe_domain::{AccountProgress, InstalledShard, NemesisWeapon};

use crate::inventory::validate_item_type;

const INNATE_DAMAGE: &str = "/Lotus/Weapons/Grineer/KuvaLich/Upgrades/InnateDamageRandomMod";
/// `Features` bit for an installed Incarnon Genesis (OpenWF `equipmentTypes.ts` L30).
const INCARNON_GENESIS: u64 = 512;

pub(crate) struct Progression<'a> {
    pub quest_keys: Option<Value>,
    pub evolution_progress: Option<Value>,
    /// Each holdings section as `gear` reads it: `None` when it cannot be read.
    pub suits: Option<&'a [Value]>,
    /// Primaries, secondaries and melee: the weapons that take an Incarnon.
    pub weapons: [Option<&'a [Value]>; 3],
    /// Archguns, which can carry a progenitor bonus too.
    pub archguns: Option<&'a [Value]>,
}

/// A holdings section kept as sent: absent is none owned, a list of objects is its rows, anything
/// else is unknown.
pub(crate) fn gear(section: Option<&Value>) -> Option<&[Value]> {
    match section {
        None => Some(&[]),
        Some(Value::Array(rows)) if rows.iter().all(Value::is_object) => Some(rows),
        Some(_) => None,
    }
}

pub(crate) fn read_progression(
    sections: Progression<'_>,
    account: AccountProgress,
) -> AccountProgress {
    let [primaries, secondaries, melee] = sections.weapons;
    let weapons = primaries
        .zip(secondaries)
        .zip(melee)
        .map(|((primaries, secondaries), melee)| primaries.iter().chain(secondaries).chain(melee));
    AccountProgress {
        quests: sections.quest_keys.as_ref().and_then(quests),
        incarnon_evolution: sections.evolution_progress.as_ref().and_then(evolution),
        nemesis_weapons: weapons
            .clone()
            .zip(sections.archguns)
            .and_then(|(weapons, archguns)| {
                weapons
                    .chain(archguns)
                    .map(nemesis)
                    .collect::<Option<Vec<_>>>()
            })
            .map(|found| found.into_iter().flatten().collect()),
        incarnon_installed: weapons.and_then(incarnon),
        installed_shards: sections
            .suits
            .and_then(|suits| suits.iter().map(shards).collect::<Option<Vec<_>>>())
            .map(|found| found.into_iter().flatten().collect()),
        ..account
    }
}

fn path_of(value: &Value) -> Option<&str> {
    value.as_str().filter(|path| validate_item_type(path))
}

/// A tag from `allowed`, so text the game does not define never leaves the response.
fn defined(value: &Value, allowed: &[&str]) -> Option<String> {
    value
        .as_str()
        .filter(|tag| allowed.contains(tag))
        .map(str::to_owned)
}

/// The `upgradeEntries` tags of `InnateDamageRandomMod` in warframe-public-export-plus 0.6.13
/// (`scripts/gen-account-registries.py`).
const PROGENITOR_ELEMENTS: &[&str] = &[
    "InnateElectricityDamage",
    "InnateFreezeDamage",
    "InnateHeatDamage",
    "InnateImpactDamage",
    "InnateMagDamage",
    "InnateRadDamage",
    "InnateToxinDamage",
];

/// Archon shard colours, tauforged ones with `_MYTHIC` (OpenWF SpaceNinjaServer `49bb777`,
/// `src/helpers/shardHelper.ts` L1-13). The public export does not list them.
const SHARD_COLOURS: &[&str] = &[
    "ACC_BLUE",
    "ACC_BLUE_MYTHIC",
    "ACC_GREEN",
    "ACC_GREEN_MYTHIC",
    "ACC_ORANGE",
    "ACC_ORANGE_MYTHIC",
    "ACC_PURPLE",
    "ACC_PURPLE_MYTHIC",
    "ACC_RED",
    "ACC_RED_MYTHIC",
    "ACC_YELLOW",
    "ACC_YELLOW_MYTHIC",
];

/// Path → value for a list section; unknown on a row without a path or on a repeated path.
fn keyed<T>(
    value: &Value,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<BTreeMap<String, Option<T>>> {
    let mut kept = BTreeMap::new();
    for row in value.as_array()? {
        let path = path_of(row.get("ItemType")?)?;
        if kept.insert(path.to_owned(), read(row)).is_some() {
            return None;
        }
    }
    Some(kept)
}

fn quests(value: &Value) -> Option<BTreeMap<String, Option<bool>>> {
    // Written once the quest is done; a started quest leaves it out.
    keyed(value, |row| match row.get("Completed") {
        None => Some(false),
        Some(completed) => completed.as_bool(),
    })
}

fn evolution(value: &Value) -> Option<BTreeMap<String, Option<u32>>> {
    keyed(value, |row| u32::try_from(row.get("Rank")?.as_u64()?).ok())
}

/// `Some(None)` for a weapon without the innate upgrade; `None` when its path cannot be read.
fn nemesis(row: &Value) -> Option<Option<NemesisWeapon>> {
    row.as_object()?;
    if row.get("UpgradeType").and_then(Value::as_str) != Some(INNATE_DAMAGE) {
        return Some(None);
    }
    let path = path_of(row.get("ItemType")?)?;
    let buff = row
        .get("UpgradeFingerprint")
        .and_then(Value::as_str)
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|fingerprint| fingerprint.get("buffs")?.as_array()?.first().cloned());
    Some(Some(NemesisWeapon {
        path: path.to_owned(),
        element: buff
            .as_ref()
            .and_then(|buff| defined(buff.get("Tag")?, PROGENITOR_ELEMENTS)),
        value: buff
            .as_ref()
            .and_then(|buff| u32::try_from(buff.get("Value")?.as_u64()?).ok()),
    }))
}

/// Every held weapon path. Copies combine: installed if any copy is, unknown if any copy cannot
/// say and none is installed, otherwise not installed.
fn incarnon<'a>(
    weapons: impl Iterator<Item = &'a Value>,
) -> Option<BTreeMap<String, Option<bool>>> {
    let mut installed = BTreeMap::<String, Option<bool>>::new();
    for row in weapons {
        row.as_object()?;
        let path = path_of(row.get("ItemType")?)?;
        let this = match row.get("Features") {
            None => Some(false),
            Some(features) => features
                .as_u64()
                .map(|features| features & INCARNON_GENESIS != 0),
        };
        let entry = installed.entry(path.to_owned()).or_insert(this);
        *entry = match (*entry, this) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (None, _) | (_, None) => None,
            _ => Some(false),
        };
    }
    Some(installed)
}

/// A Warframe's shards. The game pads unused slots below a filled one with `{}`.
fn shards(suit: &Value) -> Option<Vec<InstalledShard>> {
    suit.as_object()?;
    let Some(slots) = suit.get("ArchonCrystalUpgrades") else {
        return Some(Vec::new());
    };
    let mut shards = Vec::new();
    for slot in slots.as_array()? {
        let slot = slot.as_object()?;
        if slot.is_empty() {
            continue;
        }
        shards.push(InstalledShard {
            suit: path_of(suit.get("ItemType")?)?.to_owned(),
            color: slot
                .get("Color")
                .and_then(|colour| defined(colour, SHARD_COLOURS)),
            upgrade: slot.get("UpgradeType").and_then(path_of).map(str::to_owned),
        });
    }
    Some(shards)
}
