use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Account progress the inventory response carries outside its item sections.
///
/// Every field is `None` when the read did not establish it: a response without the section, a
/// section in a shape this does not understand, or one malformed row in it. That is a different
/// answer from zero or from an empty list, which say MR 0, no standing left today or nothing
/// building, and a planner acts on those. Only game content and the player's own progress are
/// kept: tags and paths the game defines, never names, instance ids or colours.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct AccountProgress {
    /// Mastery Rank (`PlayerLevel`), Legendary ranks included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mastery_rank: Option<u32>,
    /// Standing and rank per known syndicate (`Affiliations`). A syndicate the account never
    /// touched has no row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syndicates: Option<Vec<SyndicateStanding>>,
    /// Standing still earnable today per limit bin, keyed by the response's own key
    /// (`DailyAffiliation`, `DailyAffiliationCetus`, ...). A bin the response did not carry has no
    /// entry and reads as unknown through `standing_left_today`, never as uncapped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_standing_left: Option<BTreeMap<String, i64>>,
    /// Star chart nodes the account has a row for (`Missions`), junctions excluded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes: Option<Vec<NodeProgress>>,
    /// Junctions (`Missions` rows tagged `*Junction`). Their Steel Path win pays its own mastery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub junctions: Option<Vec<NodeProgress>>,
    /// Railjack and Drifter intrinsics (`PlayerSkills`), only the eleven keys the game defines:
    /// `LPS_*` are ranks, `LPP_*` unspent points. A key the response omits has no entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intrinsics: Option<BTreeMap<String, u32>>,
    /// The Helminth (`InfestedFoundry`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helminth: Option<Helminth>,
    /// Builds waiting in the Foundry with when each finishes (`PendingRecipes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foundry_builds: Option<Vec<FoundryBuild>>,
    /// Affinity per item path as `XPInfo` reports it, an input to the mastery total. A path with
    /// no entry was not reported; an entry of 0 was reported as 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affinity: Option<BTreeMap<String, u64>>,
    #[serde(default)]
    pub currencies: Currencies,
    /// The player's own rivens (`Upgrades` rows under `/Upgrades/Mods/Randomized/`). Fork-only:
    /// outside the allowlist proposed upstream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rivens: Option<Vec<Riven>>,
    /// Quest key path to whether it is completed (`QuestKeys`); a started quest is `false`, an
    /// unreadable `Completed` is `None`. Fork-only, as are the fields below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quests: Option<BTreeMap<String, Option<bool>>>,
    /// Kuva, Tenet and Coda weapons with their progenitor bonus, one per copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nemesis_weapons: Option<Vec<NemesisWeapon>>,
    /// Incarnon evolution rank per base weapon path (`EvolutionProgress`); `None` for an
    /// unreadable rank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incarnon_evolution: Option<BTreeMap<String, Option<u32>>>,
    /// Every held primary, secondary and melee path, with whether an Incarnon Genesis is installed
    /// (`Features` bit 512). `None` when a copy's `Features` cannot be read and no copy has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incarnon_installed: Option<BTreeMap<String, Option<bool>>>,
    /// Archon shards installed in Warframes (`Suits[].ArchonCrystalUpgrades`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_shards: Option<Vec<InstalledShard>>,
    /// What F14's reset checklist marks done from; each part is unknown on its own. Fork-only.
    #[serde(default, skip_serializing_if = "crate::WeeklyProgress::is_unknown")]
    pub weekly: crate::WeeklyProgress,
}

impl AccountProgress {
    /// Standing one limit bin allows per day: 16,000 plus 500 per Mastery Rank. Unknown until the
    /// rank is, so standing earned today is never measured against a guessed cap.
    pub fn daily_standing_cap(&self) -> Option<i64> {
        self.mastery_rank.map(|rank| 16_000 + 500 * i64::from(rank))
    }

    /// Standing a syndicate can still earn today. `None` for a syndicate without a daily cap, an
    /// unknown syndicate, or a bin the read did not establish.
    pub fn standing_left_today(&self, syndicate: &str) -> Option<i64> {
        let bin = daily_limit_bin(syndicate)?;
        self.daily_standing_left.as_ref()?.get(bin).copied()
    }

    /// Standing a syndicate's bin has earned today: the cap less what is left. `None` when either
    /// is unknown, or when they disagree (more left than the cap allows, or less than nothing).
    pub fn standing_earned_today(&self, syndicate: &str) -> Option<i64> {
        let cap = self.daily_standing_cap()?;
        let left = self.standing_left_today(syndicate)?;
        (0..=cap).contains(&left).then(|| cap - left)
    }
}

/// Whether a syndicate tag is one the game defines.
pub fn is_known_syndicate(tag: &str) -> bool {
    SYNDICATES.iter().any(|(known, _)| *known == tag)
}

/// The inventory key of the daily limit bin a syndicate earns into, or `None` for a syndicate
/// without a daily cap (events, Nightwave) and for an unknown tag. Several syndicates share a bin.
pub fn daily_limit_bin(tag: &str) -> Option<&'static str> {
    SYNDICATES
        .iter()
        .find(|(known, _)| *known == tag)
        .and_then(|(_, bin)| *bin)
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SyndicateStanding {
    /// The syndicate's tag, such as `CetusSyndicate`.
    pub tag: String,
    /// Negative for a syndicate the player has opposed.
    pub standing: i64,
    /// The rank reached; negative ranks are the opposed titles. The game omits it at rank 0, so an
    /// absent title is `Some(0)`; `None` only when the row carries one this cannot read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<i32>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct NodeProgress {
    /// The region's `ExportRegions` key, such as `SolNode27` or `EarthToMarsJunction`.
    pub tag: String,
    pub completes: u32,
    /// Done on the Steel Path: `Tier` 1. Absent or 0 is not done; `None` for any other `Tier`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steel_path: Option<bool>,
}

/// Each member is unknown on its own: a response carrying only the Helminth's XP says nothing
/// about what it has subsumed.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Helminth {
    /// Warframe paths fed to the Helminth (`ConsumedSuits[].s`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subsumed: Option<Vec<String>>,
    /// Stored resources by path, such as `/Lotus/Types/Items/InfestedFoundry/HelminthBile`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resources: Option<BTreeMap<String, u64>>,
    /// Helminth affinity, which sets its rank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xp: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FoundryBuild {
    /// The recipe path, which is how `InventoryEntry::pending` keys the same build.
    pub recipe: String,
    /// When the build finishes, in Unix milliseconds. `None` when the date is unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completes_at_ms: Option<i64>,
}

/// One riven, parsed from its fingerprint. Only these values are kept: no instance id, no
/// challenge and never the fingerprint itself.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Riven {
    /// The riven's own path, such as `/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare`.
    pub path: String,
    /// The weapon it is for. `None` while veiled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compat: Option<String>,
    /// `None` while veiled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// `None` while veiled; 0 for one never rerolled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rerolls: Option<u32>,
    /// `(tag, value)` in the order the game lists them, repeats kept. The value is the game's
    /// integer roll, not a percentage.
    pub buffs: Vec<(String, i64)>,
    pub curses: Vec<(String, i64)>,
}

/// A Kuva, Tenet or Coda weapon's progenitor bonus, as the game stores it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct NemesisWeapon {
    pub path: String,
    /// The bonus element's tag, such as `InnateHeatDamage`. `None` when unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    /// The raw roll; the bonus is 25% + value / 0x3FFFFFFF × 35%. `None` when unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u32>,
}

/// One Archon shard in a Warframe.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InstalledShard {
    /// The Warframe's path.
    pub suit: String,
    /// The shard colour tag, such as `ACC_RED`. `None` when absent or unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The upgrade it grants. `None` when the slot does not name a readable one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade: Option<String>,
}

/// Balances the response keeps as top-level numbers rather than as item rows. Ducats, Aya and
/// Void Traces are `MiscItems` rows and already reach the collection as resources.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Currencies {
    /// `RegularCredits`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits: Option<u64>,
    /// `PremiumCredits`, every platinum the account holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platinum: Option<u64>,
    /// `PremiumCreditsFree`, the part of `platinum` that was given rather than bought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platinum_free: Option<u64>,
    /// `FusionPoints`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endo: Option<u64>,
    /// `PrimeTokens`, spent at Varzia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regal_aya: Option<u64>,
}

/// Every syndicate tag the game defines, with the inventory key of its daily limit bin. Generated
/// by `scripts/gen-account-registries.py` from warframe-public-export-plus 0.6.13
/// (`ExportSyndicates.json`, `dailyLimitBin`; MIT, see THIRD_PARTY_NOTICES.md).
const SYNDICATES: &[(&str, Option<&str>)] = &[
    ("ArbitersSyndicate", Some("DailyAffiliation")),
    ("CephalonSudaSyndicate", Some("DailyAffiliation")),
    ("CetusSyndicate", Some("DailyAffiliationCetus")),
    ("ConclaveSyndicate", Some("DailyAffiliationPvp")),
    ("EntratiLabSyndicate", Some("DailyAffiliationCavia")),
    ("EntratiSyndicate", Some("DailyAffiliationEntrati")),
    ("EventSyndicate", None),
    ("HexSyndicate", Some("DailyAffiliationHex")),
    ("KahlSyndicate", Some("DailyAffiliationKahl")),
    ("LibrarySyndicate", Some("DailyAffiliationLibrary")),
    ("NecraloidSyndicate", Some("DailyAffiliationNecraloid")),
    ("NewLokaSyndicate", Some("DailyAffiliation")),
    ("NightcapJournalSyndicate", Some("DailyAffiliationKahl")),
    ("PerrinSyndicate", Some("DailyAffiliation")),
    ("QuillsSyndicate", Some("DailyAffiliationQuills")),
    ("RadioLegion2Syndicate", None),
    ("RadioLegion3Syndicate", None),
    ("RadioLegionIntermission10Syndicate", None),
    ("RadioLegionIntermission11Syndicate", None),
    ("RadioLegionIntermission12Syndicate", None),
    ("RadioLegionIntermission13Syndicate", None),
    ("RadioLegionIntermission14Syndicate", None),
    ("RadioLegionIntermission15Syndicate", None),
    ("RadioLegionIntermission16Syndicate", None),
    ("RadioLegionIntermission2Syndicate", None),
    ("RadioLegionIntermission3Syndicate", None),
    ("RadioLegionIntermission4Syndicate", None),
    ("RadioLegionIntermission5Syndicate", None),
    ("RadioLegionIntermission6Syndicate", None),
    ("RadioLegionIntermission7Syndicate", None),
    ("RadioLegionIntermission8Syndicate", None),
    ("RadioLegionIntermission9Syndicate", None),
    ("RadioLegionIntermissionSyndicate", None),
    ("RadioLegionSyndicate", None),
    ("RedVeilSyndicate", Some("DailyAffiliation")),
    ("SolarisSyndicate", Some("DailyAffiliationSolaris")),
    ("SteelMeridianSyndicate", Some("DailyAffiliation")),
    ("VentKidsSyndicate", Some("DailyAffiliationVentkids")),
    ("VoxSyndicate", Some("DailyAffiliationVox")),
    ("ZarimanSyndicate", Some("DailyAffiliationZariman")),
];
