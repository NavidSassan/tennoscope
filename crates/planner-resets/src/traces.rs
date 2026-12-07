//! The Void Trace cap. Traces above it are discarded, so near the cap the advice flips from
//! "save for Radiant" to "spend now".
//!
//! Cap = 100 + 50 × MR, from the wiki's Void Traces page ("(Mastery Rank × 50) + 100") and
//! OpenWF's server (`inventoryService.ts:2685`, `100 + masteryRank * 50` with the raw
//! `PlayerLevel`). Legendary ranks are PlayerLevel 31+, so they keep raising the cap.

use serde::Serialize;

use crate::input::{Account, VOID_TRACES};

/// What refining an Intact relic to Radiant costs, the largest single spend.
pub const TRACES_TO_RADIANT: u64 = 100;

pub fn trace_cap(mastery_rank: u32) -> u64 {
    100 + 50 * u64::from(mastery_rank)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceLevel {
    Ok,
    /// One good relic run could overflow the cap.
    Near,
    /// Every trace earned from now on is lost.
    AtCap,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TraceStatus {
    pub held: u64,
    pub cap: u64,
    pub room: u64,
    pub level: TraceLevel,
}

/// A booster-free relic opening returns up to 30 traces, and a run cracks several, so "near"
/// means one Radiant refinement's worth of room or less.
const NEAR_ROOM: u64 = TRACES_TO_RADIANT;

/// `None` until the mastery rank is known: a guessed cap would be a wrong warning.
pub fn trace_status(account: &Account) -> Option<TraceStatus> {
    let cap = trace_cap(account.mastery_rank?);
    let held = account.held(VOID_TRACES);
    let room = cap.saturating_sub(held);
    let level = if room == 0 {
        TraceLevel::AtCap
    } else if room <= NEAR_ROOM {
        TraceLevel::Near
    } else {
        TraceLevel::Ok
    };
    Some(TraceStatus {
        held,
        cap,
        room,
        level,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(mr: Option<u32>, traces: u64) -> Account {
        let mut a = Account {
            mastery_rank: mr,
            ..Account::default()
        };
        a.items.insert(VOID_TRACES.to_owned(), traces);
        a
    }

    #[test]
    fn the_cap_follows_raw_mastery_rank_including_legendary() {
        assert_eq!(trace_cap(0), 100);
        assert_eq!(trace_cap(13), 750); // the wiki's own example
        assert_eq!(trace_cap(30), 1600);
        // Legendary 2 is PlayerLevel 32.
        assert_eq!(trace_cap(32), 1700);
    }

    #[test]
    fn levels_turn_on_the_room_left() {
        // The eyes DB holds 489 traces; at MR 13 that leaves 261.
        assert_eq!(
            trace_status(&account(Some(13), 489)).unwrap().level,
            TraceLevel::Ok
        );
        let near = trace_status(&account(Some(13), 650)).unwrap();
        assert_eq!((near.room, near.level), (100, TraceLevel::Near));
        assert_eq!(
            trace_status(&account(Some(13), 649)).unwrap().level,
            TraceLevel::Ok
        );
        assert_eq!(
            trace_status(&account(Some(13), 750)).unwrap().level,
            TraceLevel::AtCap
        );
        // An MR drop never happens, but a stale snapshot can hold more than the cap.
        assert_eq!(trace_status(&account(Some(0), 120)).unwrap().room, 0);
    }

    #[test]
    fn an_unknown_rank_gives_no_status() {
        assert_eq!(trace_status(&account(None, 489)), None);
    }
}
