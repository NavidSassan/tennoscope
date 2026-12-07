//! Weekly progress read from the inventory, for the F14 reset checklist. Fork-only.
//!
//! Every field is `None` when the inventory didn't carry it, and the checklist then shows that
//! task as unknown with a manual tick, never as "not done". Only what the checklist compares is
//! kept: two sortie ids, counts, flags and expiry times. No names or free text.
//!
//! The keys and their shapes come from OpenWF SpaceNinjaServer 49bb777
//! (`src/types/inventoryTypes/inventoryTypes.ts`), not from a live sync; see
//! `docs/companion/STATUS.md` (F14).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct WeeklyProgress {
    /// `LastSortieReward[0].SortieId`: the sortie whose reward was last claimed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sortie: Option<String>,
    /// `LastLiteSortieReward[0].SortieId`: the same for the Archon Hunt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_archon_hunt: Option<String>,
    /// `EntratiVaultCountLastPeriod` and `EntratiVaultCountResetDate`, plus the two Archimedea
    /// unlock flags the server clears at the same reset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub netracells: Option<NetracellProgress>,
    /// `EndlessXP`, one entry per Circuit tier the player has picked a path in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circuit: Option<Vec<CircuitProgress>>,
    /// `DescentRewards`, one entry per Descendia difficulty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descendia: Option<Vec<DescendiaProgress>>,
}

impl WeeklyProgress {
    /// Nothing was read: every task is unknown.
    pub fn is_unknown(&self) -> bool {
        *self == Self::default()
    }
}

/// Search pulses spent this week. The count, and both Archimedea flags, belong to the week that
/// ends at `resets_at_ms`; once that time has passed they describe an older week.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct NetracellProgress {
    pub used: u32,
    pub resets_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deep_archimedea_unlocked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporal_archimedea_unlocked: Option<bool>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Normal,
    SteelPath,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CircuitProgress {
    pub tier: Tier,
    /// `Earn`: Circuit XP earned this week.
    pub earned: u64,
    /// `Claim`: the XP up to which rewards have been claimed.
    pub claimed: u64,
    /// The highest `PendingRewards[].RequiredTotalXp`: claiming up to it finishes the week.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_xp: Option<u64>,
    /// `Expiry`: the end of the week this entry belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DescendiaProgress {
    pub tier: Tier,
    pub floor_claimed: u32,
    /// The highest `PendingRewards[].FloorCheckpoint`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_floor: Option<u32>,
    pub expires_at_ms: i64,
}
