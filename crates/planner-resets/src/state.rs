//! F14's account and needs, built from what `AppCore::plan_inputs()` hands every planner feature:
//! the latest stored sync of the planner's own F3 file, its goals and its settings. F14 never
//! opens the file itself.

use std::collections::{BTreeMap, BTreeSet};

use planner_state::{Goal, GoalEntry, ItemPath, SyncView};

use crate::input::{Account, Needs, Standing, item_key};

/// The latest sync as F14's account. Inventory rows are keyed `<path>` or `<path>#<rank>`; every
/// copy of a path counts.
pub fn account(sync: &SyncView) -> Account {
    let record = &sync.account;
    let mut items = BTreeMap::new();
    for (id, row) in &sync.rows {
        let path = id.split_once('#').map_or(id.as_str(), |(path, _)| path);
        *items.entry(path.to_owned()).or_insert(0) += u64::from(row.quantity);
    }
    Account {
        synced_at: Some(sync.info.observed_at),
        mastery_rank: record.mastery_rank,
        syndicates: record.syndicates.as_ref().map(|all| {
            all.iter()
                .map(|s| Standing {
                    tag: s.tag.clone(),
                    standing: s.standing,
                    title: s.title,
                })
                .collect()
        }),
        daily_standing_left: record.daily_standing_left.clone(),
        items,
        credits: record.currencies.credits,
        regal_aya: record.currencies.regal_aya,
        weekly: Some(record.weekly.clone()),
    }
}

/// What a vendor offer is wanted for: the G2 targets on the goal list and every item and part the
/// shared pipeline says is still needed, minus what the player hid.
pub fn needs(
    goals: &[GoalEntry],
    hidden: &BTreeSet<ItemPath>,
    needed: impl IntoIterator<Item = String>,
) -> Needs {
    let hidden: BTreeSet<String> = hidden.iter().map(|p| item_key(p.as_str())).collect();
    let targets = goals.iter().filter_map(|g| match &g.goal {
        Goal::Target { item } => Some(item.as_str().to_owned()),
        _ => None,
    });
    Needs {
        items: targets
            .chain(needed)
            .map(|p| item_key(&p))
            .filter(|p| !hidden.contains(p))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use planner_state::{
        AccountRecord, Currencies, PlannerState, SnapshotId, SnapshotInfo, SnapshotRow,
        Standing as Row, SyncId,
    };
    use warframe_domain::Category;

    use super::*;

    fn row(quantity: u32) -> SnapshotRow {
        SnapshotRow {
            name: "Invented".into(),
            category: Category::Resource,
            quantity,
            mastered: false,
            rank: None,
            max_rank: None,
            equipped: None,
            pending: None,
        }
    }

    #[test]
    fn the_latest_sync_becomes_the_account() {
        let sync = SyncView {
            info: SnapshotInfo {
                id: SnapshotId::from_raw(4),
                sync_id: SyncId::new("s").unwrap(),
                audit_rowid: None,
                observed_at: 1_700_000_123,
                game_build: "b".into(),
                source: "test".into(),
                item_count: 3,
            },
            account: AccountRecord {
                mastery_rank: Some(33),
                syndicates: Some(vec![Row {
                    tag: "InventedSyndicate".into(),
                    standing: -1200,
                    title: None,
                }]),
                daily_standing_left: Some(BTreeMap::from([("DailyAffiliation".into(), 7)])),
                currencies: Currencies {
                    credits: Some(0),
                    regal_aya: None,
                    ..Currencies::default()
                },
                weekly: warframe_domain::WeeklyProgress {
                    last_sortie: Some("aaaaaaaaaaaaaaaaaaaa0001".into()),
                    ..warframe_domain::WeeklyProgress::default()
                },
                ..AccountRecord::default()
            },
            rows: BTreeMap::from([
                ("/Lotus/Invented/Ranked#0".into(), row(2)),
                ("/Lotus/Invented/Ranked#3".into(), row(1)),
                ("/Lotus/Types/Items/MiscItems/VoidTearDrop".into(), row(489)),
            ]),
        };
        let a = account(&sync);
        assert_eq!(a.synced_at, Some(1_700_000_123));
        assert_eq!(a.mastery_rank, Some(33));
        assert_eq!(a.held("/Lotus/Invented/Ranked"), 3);
        assert_eq!(a.held("/Lotus/Types/Items/MiscItems/VoidTearDrop"), 489);
        // Zero credits is known; an unread Regal Aya stays unknown.
        assert_eq!((a.credits, a.regal_aya), (Some(0), None));
        let s = &a.syndicates.as_ref().unwrap()[0];
        assert_eq!(
            (s.tag.as_str(), s.standing, s.title),
            ("InventedSyndicate", -1200, None)
        );
        assert_eq!(a.daily_standing_left.unwrap()["DailyAffiliation"], 7);
        assert_eq!(
            a.weekly.and_then(|weekly| weekly.last_sortie).as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaa0001")
        );
    }

    #[test]
    fn needs_are_targets_and_needed_parts_minus_hidden() {
        let target = |p: &str| Goal::Target {
            item: ItemPath::new(p).unwrap(),
        };
        let dir = tempfile::tempdir().unwrap();
        let mut state = PlannerState::open(&dir.path().join("p")).unwrap();
        state.add_goal(target("/Lotus/Invented/Wanted")).unwrap();
        state.add_goal(target("/Lotus/Invented/Hidden")).unwrap();
        let hidden = BTreeSet::from([ItemPath::new("/Lotus/Invented/Hidden").unwrap()]);
        let needed = [
            "/Lotus/StoreItems/Invented/Part".to_owned(),
            "/Lotus/Invented/Hidden".to_owned(),
        ];
        let n = needs(&state.goals().unwrap(), &hidden, needed);
        // G1 (Completion) names no item; store paths fold into plain ones; hidden stays out.
        assert_eq!(
            n.items,
            BTreeSet::from([
                "/Lotus/Invented/Part".to_owned(),
                "/Lotus/Invented/Wanted".to_owned()
            ])
        );
    }
}
