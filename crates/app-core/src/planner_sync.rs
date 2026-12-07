//! The decoded account as the planner stores it, for the sync F7 records after TennoScope's commit.
//!
//! Fork-only. The account fields go to the planner's own file and never to
//! `tennoscope.sqlite3`, whose schema stays upstream's.

use local_store::SnapshotMeta;
use planner_state::{AccountRecord, PlannerError, PlannerState, Recorded, SyncId, SyncRecord};
use warframe_acquisition::AcquisitionResult;
use warframe_domain::{AccountProgress, InventorySnapshot, NodeProgress};

/// Everything one planner write needs, owned, so a failed write can be retried under its id.
pub(crate) struct PendingSync {
    sync_id: SyncId,
    audit_rowid: i64,
    meta: SnapshotMeta,
    inventory: InventorySnapshot,
    account: AccountRecord,
}

impl PendingSync {
    pub(crate) fn new(result: &AcquisitionResult, meta: &SnapshotMeta, audit_rowid: i64) -> Self {
        Self {
            sync_id: SyncId::fresh(),
            audit_rowid,
            meta: meta.clone(),
            inventory: result.snapshot().clone(),
            account: account_record(result.account()),
        }
    }

    pub(crate) fn record(&self, planner: &mut PlannerState) -> Result<Recorded, PlannerError> {
        planner.record_sync(&SyncRecord {
            sync_id: self.sync_id.clone(),
            audit_rowid: Some(self.audit_rowid),
            meta: &self.meta,
            inventory: &self.inventory,
            account: &self.account,
        })
    }
}

/// The decoded account as the planner stores it, field for field. `None` stays unknown and
/// `Some` of nothing stays known-empty.
pub fn account_record(account: &AccountProgress) -> AccountRecord {
    let nodes = |nodes: &Option<Vec<NodeProgress>>| {
        nodes.as_ref().map(|nodes| {
            nodes
                .iter()
                .map(|node| planner_state::NodeProgress {
                    tag: node.tag.clone(),
                    completes: node.completes,
                    steel_path: node.steel_path,
                })
                .collect()
        })
    };
    let currencies = account.currencies;
    AccountRecord {
        mastery_rank: account.mastery_rank,
        syndicates: account.syndicates.as_ref().map(|rows| {
            rows.iter()
                .map(|row| planner_state::Standing {
                    tag: row.tag.clone(),
                    standing: row.standing,
                    title: row.title,
                })
                .collect()
        }),
        daily_standing_left: account.daily_standing_left.clone(),
        nodes: nodes(&account.nodes),
        junctions: nodes(&account.junctions),
        intrinsics: account.intrinsics.clone(),
        helminth: account
            .helminth
            .as_ref()
            .map(|helminth| planner_state::Helminth {
                subsumed: helminth.subsumed.clone(),
                resources: helminth.resources.clone(),
                xp: helminth.xp,
            }),
        foundry_builds: account.foundry_builds.as_ref().map(|builds| {
            builds
                .iter()
                .map(|build| planner_state::FoundryBuild {
                    recipe: build.recipe.clone(),
                    completes_at_ms: build.completes_at_ms,
                })
                .collect()
        }),
        currencies: planner_state::Currencies {
            credits: currencies.credits,
            platinum: currencies.platinum,
            platinum_free: currencies.platinum_free,
            endo: currencies.endo,
            regal_aya: currencies.regal_aya,
        },
        affinity: account.affinity.clone(),
        rivens: account.rivens.as_ref().map(|rivens| {
            rivens
                .iter()
                .map(|riven| planner_state::Riven {
                    path: riven.path.clone(),
                    compat: riven.compat.clone(),
                    level: riven.level,
                    rerolls: riven.rerolls,
                    buffs: riven.buffs.clone(),
                    curses: riven.curses.clone(),
                })
                .collect()
        }),
        quests: account.quests.clone(),
        nemesis_weapons: account.nemesis_weapons.as_ref().map(|weapons| {
            weapons
                .iter()
                .map(|weapon| planner_state::NemesisWeapon {
                    path: weapon.path.clone(),
                    element: weapon.element.clone(),
                    value: weapon.value,
                })
                .collect()
        }),
        incarnon_evolution: account.incarnon_evolution.clone(),
        incarnon_installed: account.incarnon_installed.clone(),
        installed_shards: account.installed_shards.as_ref().map(|shards| {
            shards
                .iter()
                .map(|shard| planner_state::InstalledShard {
                    suit: shard.suit.clone(),
                    color: shard.color.clone(),
                    upgrade: shard.upgrade.clone(),
                })
                .collect()
        }),
        weekly: account.weekly.clone(),
    }
}
