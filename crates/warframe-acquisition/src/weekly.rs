//! Weekly progress for F14's reset checklist: the last claimed sortie and Archon Hunt, search
//! pulses spent, the two Archimedea unlocks, the Circuit and Descendia.
//!
//! Fork-only: outside the account allowlist proposed upstream. Read from the same parse. The
//! keys and shapes follow OpenWF SpaceNinjaServer's `IInventoryClient`
//! (`src/types/inventoryTypes/inventoryTypes.ts`). Never kept: reward manifests, the Circuit's
//! choices, Descendia's seed and upgrades.
//!
//! Rules, as `progression`: every section is its own, so an absent one, a null or another shape
//! is unknown, and so is a list with one row that cannot be read or a repeated tier. The
//! checklist shows unknown as unknown, never as not done.

use serde_json::Value;
use warframe_domain::{
    CircuitProgress, DescendiaProgress, NetracellProgress, Tier, WeeklyProgress,
};

use crate::account::unix_ms;

pub(crate) struct Weekly {
    pub last_sortie_reward: Option<Value>,
    pub last_lite_sortie_reward: Option<Value>,
    pub entrati_vault_count_last_period: Option<Value>,
    pub entrati_vault_count_reset_date: Option<Value>,
    pub entrati_lab_conquest_unlocked: Option<Value>,
    pub echoes_hex_conquest_unlocked: Option<Value>,
    pub endless_xp: Option<Value>,
    pub descent_rewards: Option<Value>,
}

pub(crate) fn read_weekly(sections: Weekly) -> WeeklyProgress {
    let netracells = sections
        .entrati_vault_count_last_period
        .as_ref()
        .and_then(count)
        .zip(
            sections
                .entrati_vault_count_reset_date
                .as_ref()
                .and_then(unix_ms),
        )
        .map(|(used, resets_at_ms)| NetracellProgress {
            used,
            resets_at_ms,
            deep_archimedea_unlocked: flag(sections.entrati_lab_conquest_unlocked.as_ref()),
            temporal_archimedea_unlocked: flag(sections.echoes_hex_conquest_unlocked.as_ref()),
        });
    WeeklyProgress {
        last_sortie: sections.last_sortie_reward.as_ref().and_then(sortie_id),
        last_archon_hunt: sections
            .last_lite_sortie_reward
            .as_ref()
            .and_then(sortie_id),
        netracells,
        circuit: sections
            .endless_xp
            .as_ref()
            .and_then(|rows| tiers(rows, circuit, |row| row.tier)),
        descendia: sections
            .descent_rewards
            .as_ref()
            .and_then(|rows| tiers(rows, descendia, |row| row.tier)),
    }
}

fn count(value: &Value) -> Option<u32> {
    u32::try_from(value.as_u64()?).ok()
}

/// The game writes these unlocks as 0 or 1.
fn flag(value: Option<&Value>) -> Option<bool> {
    value?.as_u64().map(|unlocked| unlocked != 0)
}

/// `[0].SortieId.$oid`, kept only when it is an object id: the checklist compares it with the
/// worldstate's, and nothing else may ride along as text.
fn sortie_id(value: &Value) -> Option<String> {
    let id = value
        .as_array()?
        .first()?
        .get("SortieId")?
        .get("$oid")?
        .as_str()?;
    (id.len() == 24 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| id.to_owned())
}

/// One row per tier; unknown on an unreadable row or a tier listed twice.
fn tiers<T>(
    value: &Value,
    read: impl Fn(&Value) -> Option<T>,
    tier: impl Fn(&T) -> Tier,
) -> Option<Vec<T>> {
    let mut rows: Vec<T> = Vec::new();
    for row in value.as_array()? {
        let row = read(row)?;
        if rows.iter().any(|kept| tier(kept) == tier(&row)) {
            return None;
        }
        rows.push(row);
    }
    Some(rows)
}

/// The largest checkpoint among the pending rewards; `Some(None)` when none is pending.
fn top(row: &Value, key: &str) -> Option<Option<u64>> {
    row.get("PendingRewards")?
        .as_array()?
        .iter()
        .map(|reward| reward.get(key)?.as_u64())
        .collect::<Option<Vec<_>>>()
        .map(|checkpoints| checkpoints.into_iter().max())
}

fn circuit(row: &Value) -> Option<CircuitProgress> {
    Some(CircuitProgress {
        tier: match row.get("Category")?.as_str()? {
            "EXC_NORMAL" => Tier::Normal,
            "EXC_HARD" => Tier::SteelPath,
            _ => return None,
        },
        earned: row.get("Earn")?.as_u64()?,
        claimed: row.get("Claim")?.as_u64()?,
        top_xp: top(row, "RequiredTotalXp")?,
        // Absent until the player picks a path this week.
        expires_at_ms: match row.get("Expiry") {
            None => None,
            Some(expiry) => Some(unix_ms(expiry)?),
        },
    })
}

fn descendia(row: &Value) -> Option<DescendiaProgress> {
    Some(DescendiaProgress {
        tier: match row.get("Category")?.as_str()? {
            "DM_COH_NORMAL" => Tier::Normal,
            "DM_COH_HARD" => Tier::SteelPath,
            _ => return None,
        },
        floor_claimed: count(row.get("FloorClaimed")?)?,
        top_floor: top(row, "FloorCheckpoint")?.and_then(|floor| u32::try_from(floor).ok()),
        expires_at_ms: unix_ms(row.get("Expiry")?)?,
    })
}
