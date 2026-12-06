//! The player's own rivens, read from the `Upgrades` rows the item decoder already parsed.
//!
//! Fork-only: outside the account allowlist proposed upstream (review note 5). A riven's fingerprint
//! is JSON inside a JSON string; it is parsed here and only the values below are kept. The
//! fingerprint, the instance id and a veiled riven's challenge are never stored or logged.

use serde_json::Value;
use warframe_domain::Riven;

use crate::inventory::validate_item_type;

/// Every riven in the section, or `None` when the section is absent, not a list, or holds one
/// riven this cannot read: the list then cannot vouch for the others being all of them.
pub(crate) fn read_rivens(upgrades: &Value) -> Option<Vec<Riven>> {
    let mut rivens = Vec::new();
    for row in upgrades.as_array()? {
        let path = row.get("ItemType")?.as_str()?;
        if !path.contains("/Upgrades/Mods/Randomized/") {
            continue;
        }
        if !validate_item_type(path) {
            return None;
        }
        let fingerprint: Value =
            serde_json::from_str(row.get("UpgradeFingerprint")?.as_str()?).ok()?;
        rivens.push(riven(path, &fingerprint)?);
    }
    Some(rivens)
}

fn riven(path: &str, fingerprint: &Value) -> Option<Riven> {
    let fingerprint = fingerprint.as_object()?;
    let Some(compat) = fingerprint.get("compat") else {
        // Veiled: a challenge and nothing rolled yet.
        fingerprint.get("challenge")?;
        return Some(Riven {
            path: path.to_owned(),
            compat: None,
            level: None,
            rerolls: None,
            buffs: Vec::new(),
            curses: Vec::new(),
        });
    };
    let compat = compat
        .as_str()
        .filter(|compat| validate_item_type(compat))?;
    let count = |key: &str| u32::try_from(fingerprint.get(key)?.as_u64()?).ok();
    Some(Riven {
        path: path.to_owned(),
        compat: Some(compat.to_owned()),
        level: Some(count("lvl")?),
        // Written once the riven is first rerolled.
        rerolls: Some(match fingerprint.get("rerolls") {
            None => 0,
            Some(_) => count("rerolls")?,
        }),
        buffs: stats(fingerprint.get("buffs")?)?,
        // Written only when the riven has a curse.
        curses: match fingerprint.get("curses") {
            None => Vec::new(),
            Some(curses) => stats(curses)?,
        },
    })
}

/// `[{Tag, Value}]` as `(tag, value)` pairs, in order. A tag must be a riven stat the game
/// defines, so no other string, such as a name or an id, is kept; anything else fails the riven.
fn stats(value: &Value) -> Option<Vec<(String, i64)>> {
    value
        .as_array()?
        .iter()
        .map(|stat| {
            let tag = stat.get("Tag")?.as_str()?;
            RIVEN_STATS
                .contains(&tag)
                .then_some((tag.to_owned(), stat.get("Value")?.as_i64()?))
        })
        .collect()
}

/// Every stat tag a riven can roll: the `upgradeEntries` tags of the `/Upgrades/Mods/Randomized/`
/// entries in warframe-public-export-plus 0.6.13 (`scripts/gen-account-registries.py`).
const RIVEN_STATS: &[&str] = &[
    "ComboDurationMod",
    "SlideAttackCritChanceMod",
    "WeaponAmmoMaxMod",
    "WeaponArmorPiercingDamageMod",
    "WeaponClipMaxMod",
    "WeaponCritChanceMod",
    "WeaponCritDamageMod",
    "WeaponDamageAmountMod",
    "WeaponElectricityDamageMod",
    "WeaponFactionDamageCorpus",
    "WeaponFactionDamageGrineer",
    "WeaponFactionDamageInfested",
    "WeaponFireDamageMod",
    "WeaponFireIterationsMod",
    "WeaponFireRateMod",
    "WeaponFreezeDamageMod",
    "WeaponImpactDamageMod",
    "WeaponMeleeComboBonusOnHitMod",
    "WeaponMeleeComboEfficiencyMod",
    "WeaponMeleeComboInitialBonusMod",
    "WeaponMeleeComboPointsOnHitMod",
    "WeaponMeleeDamageMod",
    "WeaponMeleeFactionDamageCorpus",
    "WeaponMeleeFactionDamageGrineer",
    "WeaponMeleeFactionDamageInfested",
    "WeaponMeleeFinisherDamageMod",
    "WeaponMeleeRangeIncMod",
    "WeaponProcTimeMod",
    "WeaponProjectileSpeedMod",
    "WeaponPunctureDepthMod",
    "WeaponRecoilReductionMod",
    "WeaponReloadSpeedMod",
    "WeaponSlashDamageMod",
    "WeaponStunChanceMod",
    "WeaponToxinDamageMod",
    "WeaponZoomFovMod",
];
