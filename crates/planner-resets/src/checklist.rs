//! The daily and weekly reset checklist. A task is marked done from the inventory where the
//! data allows; everything else falls back to a manual tick stored in the planner's F3 file under
//! the period it belongs to. Missing or outdated data is `Unknown`, never "not done".
//!
//! Each task's period is its own: the sortie runs 17:00 to 17:00 UTC, the weeklies Monday to
//! Monday. A live window from the worldstate wins; when the feed lacks the task or its entry has
//! expired, the period is computed from the reset times and the status can only be ticked.

use std::collections::BTreeSet;

use serde::Serialize;
use warframe_domain::{Tier, WeeklyProgress};

use crate::input::{Account, ArchimedeaKind, Mission, World};
use crate::time::{DAY, WEEK, weekly_reset_start};

/// Search pulses a week grants. Netracell runs and Archimedea unlocks share them: OpenWF 49bb777
/// counts one per Netracell reward and two per Archimedea unlock
/// (`missionInventoryUpdateService.ts:2149-2152`, `entratiLabConquestModeController.ts:15-21`),
/// so the inventory's count is pulses spent, not Netracells run.
pub const SEARCH_PULSES_PER_WEEK: u32 = 5;
/// Sorties roll over at 17:00 UTC.
const SORTIE_OFFSET: i64 = 17 * 3600;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Daily,
    Weekly,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    /// The inventory says it's done.
    Done,
    /// The player ticked it for this period.
    Ticked,
    /// Partly done, from the inventory.
    Progress { done: u64, of: u64 },
    /// The inventory, synced inside this period, says it isn't done.
    NotDone,
    /// No usable data: the player can tick it.
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Task {
    /// Stable id; with `period_start`, the key of a manual tick.
    pub id: &'static str,
    pub title: String,
    pub detail: Option<String>,
    pub cadence: Cadence,
    /// The period this task belongs to, in unix seconds: `[period_start, resets_at)`.
    pub period_start: i64,
    pub resets_at: i64,
    pub status: Status,
}

impl Task {
    pub fn open(&self) -> bool {
        matches!(
            self.status,
            Status::NotDone | Status::Progress { .. } | Status::Unknown
        )
    }
}

/// A period: its start and its end.
type Period = (i64, i64);

fn current(w: Option<(i64, i64)>, now: i64) -> Option<Period> {
    w.filter(|&(a, e)| a <= now && now < e)
}

fn mission_window(m: &Option<Mission>, now: i64) -> Option<(Period, &Mission)> {
    let m = m.as_ref()?;
    current(Some((m.activation, m.expiry)), now).map(|p| (p, m))
}

/// `ticks` holds the stored manual ticks as `(period_start, task id)`.
pub fn checklist(
    account: &Account,
    world: &World,
    ticks: &BTreeSet<(i64, String)>,
    now: i64,
) -> Vec<Task> {
    let week_start = weekly_reset_start(now);
    let week: Period = (week_start, week_start + WEEK);
    let sortie_start = now - (now - SORTIE_OFFSET).rem_euclid(DAY);
    let sortie_day: Period = (sortie_start, sortie_start + DAY);
    let weekly = account.weekly.as_ref();
    let fresh = |start: i64| account.synced_at.is_some_and(|t| t >= start);
    let mut out = Vec::new();
    let mut push = |id: &'static str,
                    title: &str,
                    detail: Option<String>,
                    cadence,
                    (start, end): Period,
                    status| {
        let status = match status {
            Status::Done | Status::Ticked => status,
            _ if ticks.contains(&(start, id.to_owned())) => Status::Ticked,
            s => s,
        };
        out.push(Task {
            id,
            title: title.to_owned(),
            detail,
            cadence,
            period_start: start,
            resets_at: end,
            status,
        });
    };

    match mission_window(&world.sortie, now) {
        Some((p, m)) => {
            let s = same_mission(
                weekly.and_then(|w| w.last_sortie.as_deref()),
                m.id.as_deref(),
                fresh(p.0),
            );
            push("sortie", "Sortie", m.boss.clone(), Cadence::Daily, p, s)
        }
        None => push(
            "sortie",
            "Sortie",
            None,
            Cadence::Daily,
            sortie_day,
            Status::Unknown,
        ),
    }
    match mission_window(&world.archon_hunt, now) {
        Some((p, m)) => {
            let s = same_mission(
                weekly.and_then(|w| w.last_archon_hunt.as_deref()),
                m.id.as_deref(),
                fresh(p.0),
            );
            push(
                "archon_hunt",
                "Archon Hunt",
                m.boss.clone(),
                Cadence::Weekly,
                p,
                s,
            )
        }
        None => push(
            "archon_hunt",
            "Archon Hunt",
            None,
            Cadence::Weekly,
            week,
            Status::Unknown,
        ),
    }
    let teshin = world
        .steel_path
        .as_ref()
        .filter(|sp| current(Some((sp.activation, sp.expiry)), now).is_some())
        .and_then(|sp| sp.current.as_ref())
        .map(|o| format!("{} for {} Steel Essence", o.name, o.cost));
    push(
        "teshin_weekly",
        "Teshin's weekly offer",
        teshin,
        Cadence::Weekly,
        week,
        Status::Unknown,
    );
    let nightwave = world
        .nightwave
        .as_ref()
        .filter(|nw| nw.expiry > now)
        .map(|nw| {
            let weeklies: Vec<_> = nw
                .challenges
                .iter()
                .filter(|c| !c.daily && c.expiry > now && c.activation.is_none_or(|a| a <= now))
                .collect();
            let standing: u32 = weeklies.iter().map(|c| c.standing).sum();
            format!("{} challenges, {standing} standing", weeklies.len())
        });
    push(
        "nightwave_weekly",
        "Nightwave weeklies",
        nightwave,
        Cadence::Weekly,
        week,
        Status::Unknown,
    );
    for (id, title, tier) in [
        ("circuit_normal", "The Circuit", Tier::Normal),
        (
            "circuit_steel_path",
            "The Circuit (Steel Path)",
            Tier::SteelPath,
        ),
    ] {
        push(
            id,
            title,
            None,
            Cadence::Weekly,
            week,
            circuit_status(weekly, tier, now, fresh(week.0)),
        );
    }
    let pulses = pulse_status(weekly, now, fresh(week.0));
    push(
        "search_pulses",
        "Search pulses spent (Netracells, Archimedea)",
        None,
        Cadence::Weekly,
        week,
        pulses,
    );
    for (kind, id, title) in [
        (ArchimedeaKind::Deep, "deep_archimedea", "Deep Archimedea"),
        (
            ArchimedeaKind::Temporal,
            "temporal_archimedea",
            "Temporal Archimedea",
        ),
    ] {
        let p = world
            .archimedeas
            .iter()
            .filter(|a| a.kind == kind)
            .find_map(|a| current(Some((a.activation, a.expiry)), now))
            .unwrap_or(week);
        // Unlocking spends the search pulses; finishing the run isn't in the inventory.
        let unlocked = unlock_flag(weekly, kind, now) == Some(true);
        push(
            id,
            title,
            unlocked.then(|| "unlocked this week".to_owned()),
            Cadence::Weekly,
            p,
            Status::Unknown,
        );
    }
    let descendia = world
        .descendia
        .as_ref()
        .and_then(|d| current(Some((d.activation, d.expiry)), now))
        .unwrap_or(week);
    push(
        "descendia",
        "Descendia",
        None,
        Cadence::Weekly,
        descendia,
        descendia_status(weekly, now, fresh(descendia.0)),
    );
    push(
        "kahl",
        "Kahl's Garrison",
        None,
        Cadence::Weekly,
        week,
        Status::Unknown,
    );
    out.sort_by_key(|t| (!t.open(), t.cadence == Cadence::Weekly, t.resets_at));
    out
}

/// The inventory names the last sortie whose reward was claimed. A different id only means
/// "not done" when the snapshot was taken after this one started.
fn same_mission(last: Option<&str>, current: Option<&str>, fresh: bool) -> Status {
    match (last, current) {
        (Some(last), Some(current)) if last == current => Status::Done,
        (Some(_), Some(_)) if fresh => Status::NotDone,
        _ => Status::Unknown,
    }
}

fn not_started(fresh: bool) -> Status {
    if fresh {
        Status::NotDone
    } else {
        Status::Unknown
    }
}

fn circuit_status(weekly: Option<&WeeklyProgress>, tier: Tier, now: i64, fresh: bool) -> Status {
    let Some(entries) = weekly.and_then(|w| w.circuit.as_ref()) else {
        return Status::Unknown;
    };
    let Some(e) = entries.iter().find(|e| e.tier == tier) else {
        // A known list without this tier: never picked, if we know the snapshot is this week's.
        return not_started(fresh);
    };
    match e.expires_at_ms {
        None => Status::Unknown,
        Some(expiry) if expiry <= now * 1000 => not_started(fresh),
        Some(_) => match e.top_xp {
            Some(top) if e.claimed >= top => Status::Done,
            Some(top) => Status::Progress {
                done: e.claimed,
                of: top,
            },
            None => Status::Unknown,
        },
    }
}

fn pulse_status(weekly: Option<&WeeklyProgress>, now: i64, fresh: bool) -> Status {
    let Some(n) = weekly.and_then(|w| w.netracells.as_ref()) else {
        return Status::Unknown;
    };
    if n.resets_at_ms <= now * 1000 {
        return not_started(fresh);
    }
    let of = u64::from(SEARCH_PULSES_PER_WEEK);
    match u64::from(n.used) {
        0 => not_started(fresh),
        u if u >= of => Status::Done,
        u => Status::Progress { done: u, of },
    }
}

fn unlock_flag(weekly: Option<&WeeklyProgress>, kind: ArchimedeaKind, now: i64) -> Option<bool> {
    let n = weekly?.netracells.as_ref()?;
    if n.resets_at_ms <= now * 1000 {
        return None; // last week's flag says nothing about this week
    }
    match kind {
        ArchimedeaKind::Deep => n.deep_archimedea_unlocked,
        ArchimedeaKind::Temporal => n.temporal_archimedea_unlocked,
    }
}

fn descendia_status(weekly: Option<&WeeklyProgress>, now: i64, fresh: bool) -> Status {
    let Some(entries) = weekly.and_then(|w| w.descendia.as_ref()) else {
        return Status::Unknown;
    };
    // The checklist asks about the normal run; the Steel Path one is an extra.
    let Some(e) = entries.iter().find(|e| e.tier == Tier::Normal) else {
        return not_started(fresh);
    };
    if e.expires_at_ms <= now * 1000 {
        return not_started(fresh);
    }
    match e.top_floor {
        Some(top) if e.floor_claimed >= top => Status::Done,
        Some(top) => Status::Progress {
            done: u64::from(e.floor_claimed),
            of: u64::from(top),
        },
        None => Status::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use warframe_domain::{CircuitProgress, DescendiaProgress, NetracellProgress};

    use super::*;
    use crate::input::{Archimedea, Challenge, Nightwave, Window};

    // Sunday 2026-12-06 22:29:09 UTC.
    const NOW: i64 = 1_796_596_149;
    const NEXT_MONDAY: i64 = 1_796_601_600;
    const THIS_MONDAY: i64 = NEXT_MONDAY - WEEK;
    const SORTIE_START: i64 = 1_796_576_400; // 2026-12-06 17:00 UTC

    fn world() -> World {
        World {
            observed_at: Some(NOW - 60),
            sortie: Some(Mission {
                id: Some("aaaaaaaaaaaaaaaaaaaa0001".into()),
                activation: SORTIE_START,
                expiry: SORTIE_START + DAY,
                boss: Some("Raptor".into()),
            }),
            archon_hunt: Some(Mission {
                id: Some("aaaaaaaaaaaaaaaaaaaa0002".into()),
                activation: THIS_MONDAY,
                expiry: NEXT_MONDAY,
                boss: Some("Archon Amar".into()),
            }),
            archimedeas: vec![Archimedea {
                kind: ArchimedeaKind::Deep,
                activation: THIS_MONDAY,
                expiry: NEXT_MONDAY,
            }],
            descendia: Some(Window {
                activation: THIS_MONDAY,
                expiry: NEXT_MONDAY,
            }),
            ..World::default()
        }
    }

    fn find<'a>(tasks: &'a [Task], id: &str) -> &'a Task {
        tasks
            .iter()
            .find(|t| t.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    }

    fn progress(synced_at: i64) -> Account {
        let weekly = WeeklyProgress {
            last_sortie: Some("aaaaaaaaaaaaaaaaaaaa0001".into()),
            last_archon_hunt: Some("aaaaaaaaaaaaaaaaaaaa0009".into()),
            netracells: Some(NetracellProgress {
                used: 3,
                resets_at_ms: NEXT_MONDAY * 1000,
                deep_archimedea_unlocked: Some(true),
                temporal_archimedea_unlocked: None,
            }),
            circuit: Some(vec![CircuitProgress {
                tier: Tier::Normal,
                earned: 3_000,
                claimed: 2_990,
                top_xp: Some(2_990),
                expires_at_ms: Some(NEXT_MONDAY * 1000),
            }]),
            descendia: Some(vec![DescendiaProgress {
                tier: Tier::Normal,
                floor_claimed: 12,
                top_floor: Some(21),
                expires_at_ms: NEXT_MONDAY * 1000,
            }]),
        };
        Account {
            synced_at: Some(synced_at),
            weekly: Some(weekly),
            ..Account::default()
        }
    }

    #[test]
    fn without_weekly_data_every_task_is_unknown_never_not_done() {
        let t = checklist(&Account::default(), &world(), &BTreeSet::new(), NOW);
        assert!(t.iter().all(|t| t.status == Status::Unknown), "{t:#?}");
        assert_eq!(find(&t, "search_pulses").resets_at, NEXT_MONDAY);
    }

    #[test]
    fn a_snapshot_from_this_period_marks_tasks() {
        let t = checklist(&progress(NOW - 600), &world(), &BTreeSet::new(), NOW);
        assert_eq!(find(&t, "sortie").status, Status::Done);
        assert_eq!(
            find(&t, "archon_hunt").status,
            Status::NotDone,
            "an older hunt's id, synced this week"
        );
        assert_eq!(
            find(&t, "search_pulses").status,
            Status::Progress { done: 3, of: 5 }
        );
        assert_eq!(find(&t, "circuit_normal").status, Status::Done);
        assert_eq!(
            find(&t, "circuit_steel_path").status,
            Status::NotDone,
            "no entry: never picked"
        );
        assert_eq!(
            find(&t, "descendia").status,
            Status::Progress { done: 12, of: 21 }
        );
        assert_eq!(
            find(&t, "deep_archimedea").detail.as_deref(),
            Some("unlocked this week")
        );
        let first_closed = t.iter().position(|t| !t.open()).unwrap();
        assert!(
            t[first_closed..].iter().all(|t| !t.open()),
            "open tasks first"
        );
    }

    #[test]
    fn a_snapshot_from_before_the_period_never_says_not_done() {
        // Synced on Saturday, before today's 17:00 sortie: a different sortie id proves nothing,
        // and a missing Steel Path Circuit entry may have been picked since.
        let mut a = progress(SORTIE_START - 3600);
        a.weekly.as_mut().unwrap().last_sortie = Some("aaaaaaaaaaaaaaaaaaaa0000".into());
        let t = checklist(&a, &world(), &BTreeSet::new(), NOW);
        assert_eq!(find(&t, "sortie").status, Status::Unknown);
        assert_eq!(
            find(&t, "archon_hunt").status,
            Status::NotDone,
            "synced after Monday: still this week"
        );
        // Synced last week: everything weekly that isn't proven done is unknown.
        let a = progress(THIS_MONDAY - 3600);
        let t = checklist(&a, &world(), &BTreeSet::new(), NOW);
        assert_eq!(find(&t, "archon_hunt").status, Status::Unknown);
        assert_eq!(find(&t, "circuit_steel_path").status, Status::Unknown);
    }

    #[test]
    fn progress_from_an_older_week_is_not_started_only_for_a_fresh_snapshot() {
        let mut a = progress(NOW - 600);
        let w = a.weekly.as_mut().unwrap();
        w.netracells.as_mut().unwrap().resets_at_ms = THIS_MONDAY * 1000;
        w.circuit.as_mut().unwrap()[0].expires_at_ms = Some(THIS_MONDAY * 1000);
        let t = checklist(&a, &world(), &BTreeSet::new(), NOW);
        assert_eq!(find(&t, "search_pulses").status, Status::NotDone);
        assert_eq!(find(&t, "circuit_normal").status, Status::NotDone);
        assert_eq!(
            find(&t, "deep_archimedea").detail,
            None,
            "last week's unlock"
        );
        a.synced_at = Some(THIS_MONDAY - 1);
        let t = checklist(&a, &world(), &BTreeSet::new(), NOW);
        assert_eq!(find(&t, "search_pulses").status, Status::Unknown);
        assert_eq!(find(&t, "circuit_normal").status, Status::Unknown);
    }

    #[test]
    fn ticks_belong_to_the_tasks_own_period() {
        let t = checklist(&Account::default(), &world(), &BTreeSet::new(), NOW);
        assert_eq!(
            find(&t, "sortie").period_start,
            SORTIE_START,
            "the sortie's window, not midnight"
        );
        assert_eq!(find(&t, "kahl").period_start, THIS_MONDAY);
        let ticks = BTreeSet::from([
            (SORTIE_START, "sortie".to_owned()),
            (THIS_MONDAY, "kahl".to_owned()),
        ]);
        let t = checklist(&Account::default(), &world(), &ticks, NOW);
        assert_eq!(find(&t, "sortie").status, Status::Ticked);
        assert_eq!(find(&t, "kahl").status, Status::Ticked);
        // After midnight the same sortie is still running, so the tick holds...
        let after_midnight = NEXT_MONDAY + 3600;
        let mut w = world();
        w.archon_hunt = None;
        let t = checklist(&Account::default(), &w, &ticks, after_midnight);
        assert_eq!(find(&t, "sortie").status, Status::Ticked);
        // ...and the next sortie at 17:00 starts clean, even with no feed.
        let next_sortie = SORTIE_START + DAY + 60;
        let t = checklist(&Account::default(), &World::default(), &ticks, next_sortie);
        assert_eq!(find(&t, "sortie").period_start, SORTIE_START + DAY);
        assert_eq!(find(&t, "sortie").status, Status::Unknown);
    }

    #[test]
    fn expired_world_entries_fall_back_to_computed_periods() {
        // Monday 01:00: the cached world still holds last week's hunt, Teshin and Nightwave acts.
        let monday = NEXT_MONDAY + 3600;
        let mut w = world();
        w.nightwave = Some(Nightwave {
            expiry: NEXT_MONDAY + 30 * DAY,
            challenges: vec![Challenge {
                title: "Old weekly".into(),
                daily: false,
                elite: false,
                standing: 4_500,
                activation: Some(THIS_MONDAY),
                expiry: NEXT_MONDAY,
            }],
        });
        let mut a = progress(monday - 60);
        a.weekly.as_mut().unwrap().last_archon_hunt = Some("aaaaaaaaaaaaaaaaaaaa0002".into());
        let t = checklist(&a, &w, &BTreeSet::new(), monday);
        let hunt = find(&t, "archon_hunt");
        assert_eq!(
            (hunt.status.clone(), hunt.period_start, hunt.detail.clone()),
            (Status::Unknown, NEXT_MONDAY, None)
        );
        assert_eq!(
            find(&t, "nightwave_weekly").detail.as_deref(),
            Some("0 challenges, 0 standing")
        );
        assert_eq!(find(&t, "descendia").period_start, NEXT_MONDAY);
    }
}
