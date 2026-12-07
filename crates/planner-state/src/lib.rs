#![forbid(unsafe_code)]
//! The companion planner's own state (F3): goals, settings, manual corrections and a copy of
//! every sync, in `tennoscope-planner.sqlite3` next to TennoScope's database.
//!
//! It is a separate file so upstream's schema never has to know about the planner, and so
//! deleting it resets the planner and nothing else. The planner never opens `tennoscope.sqlite3`:
//! app-core hands each sync to `record_sync` right after TennoScope's own commit, from the same
//! decoded response, so there is no reader to stall TennoScope's DELETE + INSERT rewrite and no
//! way to pair rows from two different syncs. The same snapshot carries F2's account fields
//! (mastery rank, standing, star chart, intrinsics, Helminth, currencies, Foundry timers), which
//! upstream's database does not store.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use local_store::SnapshotMeta;
use rusqlite::types::Value;
use rusqlite::{
    Connection, ErrorCode, OptionalExtension, ToSql, TransactionBehavior, params, params_from_iter,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use warframe_domain::{Category, InventorySnapshot};

/// File name inside TennoScope's data directory.
pub const FILE_NAME: &str = "tennoscope-planner.sqlite3";

/// Marks the file as ours ("TSPL"), so `open` can refuse TennoScope's own database or any other
/// SQLite file instead of creating planner tables inside it.
const APPLICATION_ID: i32 = 0x5453_504C;

/// One entry per schema version: `MIGRATIONS[n]` takes the file from version `n` to `n + 1`.
/// A later version is one new SQL file appended here plus a migration test; version 2 (F2's
/// account fields) is the worked example.
const MIGRATIONS: &[&str] = &[
    include_str!("schema_v1.sql"),
    include_str!("schema_v2.sql"),
    include_str!("schema_v3.sql"),
    include_str!("schema_v4.sql"),
    include_str!("schema_v5.sql"),
    include_str!("schema_v6.sql"),
];

/// Snapshots kept, as history.py's `KEEP`: 300 syncs of ~2,300 rows is a few MB, and at one sync
/// per return to the orbiter that is weeks of play.
const DEFAULT_RETENTION: usize = 300;

/// history.py's session rules: a snapshot this soon after login is the login sync, a sync this
/// far before login is still "at" login (clock skew between EE.log and the host), and without a
/// login time a gap this long starts a new session.
const LOGIN_SYNC_WINDOW: i64 = 180;
const LOGIN_TOLERANCE: i64 = 5;
const SESSION_GAP: i64 = 2 * 3600;

/// The one order of snapshots, used for listings, "latest", the retention cutoff and eviction.
/// It depends only on what a record carries (time, then sync id compared as bytes), never on
/// which record happened to be written first.
const OLDEST_FIRST: &str = "ORDER BY observed_at, sync_id";
const NEWEST_FIRST: &str = "ORDER BY observed_at DESC, sync_id DESC";

pub fn path_in(app_data: &Path) -> PathBuf {
    app_data.join(FILE_NAME)
}

#[derive(Debug, Error)]
pub enum PlannerError {
    #[error("planner file error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("this file is not a planner file")]
    NotAPlannerFile,
    #[error("the planner file was written by a newer version (schema {0})")]
    UnsupportedVersion(i64),
    #[error("the planner file is damaged: {0}")]
    Corrupt(String),
    #[error("items are named by their game path, such as /Lotus/...: {0:?}")]
    InvalidItemPath(String),
    #[error("that goal is already on the list")]
    DuplicateGoal,
    #[error("that goal is not on the list")]
    UnknownGoal,
    #[error("the goal list needs at least one goal")]
    LastGoal,
    #[error("that snapshot is not stored")]
    UnknownSnapshot,
    #[error("this sync cannot be stored: {0}")]
    InvalidRecord(String),
}

/// An internal game path (`/Lotus/...`). The planner matches items by path, never by display
/// name, and a rank suffix (`#5`) names a holding, not an item.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct ItemPath(String);

impl TryFrom<String> for ItemPath {
    type Error = PlannerError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<ItemPath> for String {
    fn from(path: ItemPath) -> Self {
        path.0
    }
}

impl ItemPath {
    pub fn new(value: impl Into<String>) -> Result<Self, PlannerError> {
        let value = value.into();
        let valid = value.starts_with('/')
            && value.len() > 1
            && !value.contains('#')
            && !value.chars().any(char::is_whitespace);
        if valid {
            Ok(Self(value))
        } else {
            Err(PlannerError::InvalidItemPath(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ItemPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The spec's type filters (F4), which G3 picks from.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GearType {
    Warframe,
    Primary,
    Secondary,
    Melee,
    Archgun,
    Archmelee,
    Archwing,
    Pet,
    Sentinel,
    Misc,
}

impl GearType {
    const ALL: [Self; 10] = [
        Self::Warframe,
        Self::Primary,
        Self::Secondary,
        Self::Melee,
        Self::Archgun,
        Self::Archmelee,
        Self::Archwing,
        Self::Pet,
        Self::Sentinel,
        Self::Misc,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::Warframe => "warframe",
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Melee => "melee",
            Self::Archgun => "archgun",
            Self::Archmelee => "archmelee",
            Self::Archwing => "archwing",
            Self::Pet => "pet",
            Self::Sentinel => "sentinel",
            Self::Misc => "misc",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|gear| gear.as_str() == value)
    }
}

/// One entry of the goal list. G1 is `Completion`, G2 `Target`, G3 `NextOfType`, G4 `MaxValue`; F17's wishlist
/// is the same list with more entries.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Goal {
    Completion,
    Target {
        item: ItemPath,
    },
    NextOfType {
        gear: GearType,
    },
    /// G4: the most value per run, in the currency `Settings::economy` names.
    MaxValue,
}

impl Goal {
    fn encode(&self) -> (&'static str, &str) {
        match self {
            Self::Completion => ("completion", ""),
            Self::Target { item } => ("target", item.as_str()),
            Self::NextOfType { gear } => ("next_of_type", gear.as_str()),
            Self::MaxValue => ("max_value", ""),
        }
    }

    fn decode(kind: &str, argument: String) -> Result<Self, PlannerError> {
        match kind {
            "completion" => Ok(Self::Completion),
            "max_value" => Ok(Self::MaxValue),
            "target" => Ok(Self::Target {
                item: ItemPath::new(argument)?,
            }),
            "next_of_type" => GearType::parse(&argument)
                .map(|gear| Self::NextOfType { gear })
                .ok_or_else(|| PlannerError::Corrupt(format!("unknown gear type {argument:?}"))),
            other => Err(PlannerError::Corrupt(format!(
                "unknown goal kind {other:?}"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct GoalId(i64);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct GoalEntry {
    pub id: GoalId,
    pub goal: Goal,
}

/// F6's sources toggle.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sources {
    RelicsOnly,
    #[default]
    Everything,
}

/// F5's scoring: chance alone, or weighted by plat with the started-set and last-part bonuses.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scoring {
    #[default]
    Chance,
    Weighted,
}

/// G4 and F13: what value is counted in (plat for buying, ducats for Baro, or both).
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Economy {
    #[default]
    Both,
    Platinum,
    Ducats,
}

impl Economy {
    fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Platinum => "platinum",
            Self::Ducats => "ducats",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Settings {
    pub sources: Sources,
    pub scoring: Scoring,
    pub economy: Economy,
    pub hidden: BTreeSet<ItemPath>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum CorrectionField {
    Owned,
    Building,
    Mastered,
}

impl CorrectionField {
    fn as_str(self) -> &'static str {
        match self {
            Self::Owned => "owned",
            Self::Building => "building",
            Self::Mastered => "mastered",
        }
    }
}

/// A value the player knows better than the last sync, such as building.txt's "2x Bronco Prime
/// Barrel" for a game without the Foundry `pending` count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CorrectionValue {
    Owned(u32),
    Building(u32),
    Mastered(bool),
}

impl CorrectionValue {
    pub fn field(self) -> CorrectionField {
        match self {
            Self::Owned(_) => CorrectionField::Owned,
            Self::Building(_) => CorrectionField::Building,
            Self::Mastered(_) => CorrectionField::Mastered,
        }
    }

    fn raw(self) -> i64 {
        match self {
            Self::Owned(value) | Self::Building(value) => i64::from(value),
            Self::Mastered(value) => i64::from(value),
        }
    }

    fn decode(field: &str, value: i64) -> Result<Self, PlannerError> {
        let count = || {
            u32::try_from(value)
                .map_err(|_| PlannerError::Corrupt(format!("correction value {value}")))
        };
        match (field, value) {
            ("owned", _) => count().map(Self::Owned),
            ("building", _) => count().map(Self::Building),
            ("mastered", 0 | 1) => Ok(Self::Mastered(value == 1)),
            _ => Err(PlannerError::Corrupt(format!(
                "correction {field:?} = {value}"
            ))),
        }
    }
}

/// A duo partner's needed parts (F16): item paths only, and when they were imported.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PartnerNeeds {
    pub parts: BTreeSet<ItemPath>,
    pub imported_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Correction {
    pub item: ItemPath,
    pub value: CorrectionValue,
    pub note: Option<String>,
    pub set_at: i64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SnapshotId(i64);

impl SnapshotId {
    pub fn from_raw(raw: i64) -> Self {
        Self(raw)
    }

    pub fn raw(self) -> i64 {
        self.0
    }
}

/// The planner's own key for one sync: opaque, fresh per sync, and kept by the caller so a
/// failed write can be retried with the same one.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SyncId(String);

impl SyncId {
    /// A new id: wall-clock nanoseconds, the process id and a per-process counter, so two syncs
    /// in one nanosecond, or two processes sharing the file, still differ.
    pub fn fresh() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        Self(format!("{nanos:x}-{:x}-{count:x}", std::process::id()))
    }

    pub fn new(value: impl Into<String>) -> Result<Self, PlannerError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(PlannerError::InvalidRecord("blank sync id".to_owned()));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Standing with one syndicate. `title` is the rank, which can be negative.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Standing {
    pub tag: String,
    pub standing: i64,
    pub title: Option<i32>,
}

/// A star chart node. `steel_path` is `None` when the sync did not say.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NodeProgress {
    pub tag: String,
    pub completes: u32,
    pub steel_path: Option<bool>,
}

/// Each member is unknown on its own: a response carrying only the Helminth's XP says nothing
/// about what it has subsumed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Helminth {
    pub subsumed: Option<Vec<String>>,
    pub resources: Option<BTreeMap<String, u64>>,
    pub xp: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FoundryBuild {
    pub recipe: String,
    pub completes_at_ms: Option<i64>,
}

/// One item line of a stored trade (F13): a catalog path and how many.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TradeLineRecord {
    pub item: ItemPath,
    pub quantity: u32,
}

/// One completed in-game trade (F13), as the ledger stores it. There is deliberately no field for
/// the other player: the ledger cannot hold a name or an id.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TradeRecord {
    /// Unique per trade and stable across re-reads of the same EE.log.
    pub key: String,
    pub observed_unix: i64,
    pub offered: Vec<TradeLineRecord>,
    pub received: Vec<TradeLineRecord>,
    pub platinum_delta: i64,
}

/// One riven, parsed from the player's own upgrade row. Stats are `(tag, value)` as the game
/// stores them; no instance id or raw fingerprint is kept.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Riven {
    pub path: String,
    pub compat: Option<String>,
    /// `None` for a veiled riven, which has neither yet.
    pub level: Option<u32>,
    pub rerolls: Option<u32>,
    pub buffs: Vec<(String, i64)>,
    pub curses: Vec<(String, i64)>,
}

/// A Kuva, Tenet or Coda weapon's innate bonus, one per weapon copy (a path can repeat).
/// `None` is an unreadable element or value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NemesisWeapon {
    pub path: String,
    pub element: Option<String>,
    pub value: Option<u32>,
}

/// An Archon shard in a Warframe. `color` and `upgrade` are `None` when unreadable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledShard {
    pub suit: String,
    pub color: Option<String>,
    pub upgrade: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Currencies {
    pub credits: Option<u64>,
    pub platinum: Option<u64>,
    pub platinum_free: Option<u64>,
    pub endo: Option<u64>,
    pub regal_aya: Option<u64>,
}

/// F2's account fields for one sync. `None` is unknown (the response did not carry the section);
/// `Some` of an empty list or map is known to be empty; zero is zero. The default is all unknown,
/// which is also how a snapshot from before these fields existed reads back.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AccountRecord {
    pub mastery_rank: Option<u32>,
    pub syndicates: Option<Vec<Standing>>,
    pub daily_standing_left: Option<BTreeMap<String, i64>>,
    pub nodes: Option<Vec<NodeProgress>>,
    pub intrinsics: Option<BTreeMap<String, u32>>,
    pub helminth: Option<Helminth>,
    pub foundry_builds: Option<Vec<FoundryBuild>>,
    pub currencies: Currencies,
    /// Junctions, split out of the star chart: a junction's Steel Path win pays its own mastery.
    pub junctions: Option<Vec<NodeProgress>>,
    /// Affinity per item path from XPInfo, an input to F11's mastery total.
    pub affinity: Option<BTreeMap<String, u64>>,
    pub rivens: Option<Vec<Riven>>,
    /// Quest key path -> completed; `None` when that quest's entry is unreadable.
    pub quests: Option<BTreeMap<String, Option<bool>>>,
    pub nemesis_weapons: Option<Vec<NemesisWeapon>>,
    /// Incarnon evolution rank per item path; `None` when unreadable.
    pub incarnon_evolution: Option<BTreeMap<String, Option<u32>>>,
    /// Every held weapon path -> Incarnon adapter installed; `None` when unreadable.
    pub incarnon_installed: Option<BTreeMap<String, Option<bool>>>,
    pub installed_shards: Option<Vec<InstalledShard>>,
    /// F14's week; each part is unknown on its own, and the default is all unknown.
    pub weekly: warframe_domain::WeeklyProgress,
}

/// Everything one sync stores, all from the same decoded response. `audit_rowid` is TennoScope's
/// `snapshot_audit` id for the same sync: provenance only, never a key.
pub struct SyncRecord<'a> {
    pub sync_id: SyncId,
    pub audit_rowid: Option<i64>,
    pub meta: &'a SnapshotMeta,
    pub inventory: &'a InventorySnapshot,
    pub account: &'a AccountRecord,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Recorded {
    Stored(SnapshotId),
    /// The sync id was stored before; nothing changed.
    AlreadyStored(SnapshotId),
    /// Older than every snapshot a full retention window keeps, so storing it would only evict it
    /// again at once. Nothing was written.
    NotRetained,
}

/// One stored sync. Times are Unix seconds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotInfo {
    pub id: SnapshotId,
    pub sync_id: SyncId,
    pub audit_rowid: Option<i64>,
    pub observed_at: i64,
    pub game_build: String,
    pub source: String,
    pub item_count: u32,
}

/// One complete stored sync, read in one transaction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyncView {
    pub info: SnapshotInfo,
    pub account: AccountRecord,
    pub rows: BTreeMap<String, SnapshotRow>,
}

/// One inventory row of a stored sync, keyed by TennoScope's item id (`<path>` or `<path>#<rank>`).
/// `pending` is `None` when the sync did not say, which is not the same as zero.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotRow {
    pub name: String,
    pub category: Category,
    pub quantity: u32,
    pub mastered: bool,
    pub rank: Option<u32>,
    /// `None` is unknown, as `equipped` is: neither is zero.
    pub max_rank: Option<u32>,
    pub equipped: Option<u32>,
    pub pending: Option<u32>,
}

/// Copies of one item path summed over its ranked holdings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Counts {
    pub quantity: u32,
    pub pending: Option<u32>,
    pub mastered: bool,
}

/// An item path whose counts differ between two snapshots; `None` means absent from that one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemChange {
    pub item: String,
    pub before: Option<Counts>,
    pub after: Option<Counts>,
}

pub struct PlannerState {
    connection: Connection,
    retention: NonZeroUsize,
}

impl PlannerState {
    /// Opens the planner file, creating and migrating it as needed. A file that is not a planner
    /// file, or one from a newer planner, is refused and left as it is.
    pub fn open(path: &Path) -> Result<Self, PlannerError> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(1))?;
        let application_id: i32 =
            connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let objects: i64 =
            connection.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;
        let fresh = application_id == 0 && version == 0 && objects == 0;
        if !fresh && application_id != APPLICATION_ID {
            return Err(PlannerError::NotAPlannerFile);
        }
        let latest = MIGRATIONS.len() as i64;
        if version > latest {
            return Err(PlannerError::UnsupportedVersion(version));
        }
        connection.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut connection, version, MIGRATIONS)?;
        Ok(Self {
            connection,
            retention: NonZeroUsize::new(DEFAULT_RETENTION).expect("nonzero retention"),
        })
    }

    pub fn set_retention(&mut self, keep: NonZeroUsize) {
        self.retention = keep;
    }

    // ---- goals -----------------------------------------------------------------------------

    /// The goal list, highest priority first.
    pub fn goals(&self) -> Result<Vec<GoalEntry>, PlannerError> {
        read_goals(&self.connection)
    }

    /// Appends a goal at the lowest priority.
    pub fn add_goal(&mut self, goal: Goal) -> Result<GoalId, PlannerError> {
        let (kind, argument) = goal.encode();
        let inserted = self.connection.execute(
            "INSERT INTO goal (position, kind, argument) \
             VALUES ((SELECT coalesce(max(position) + 1, 0) FROM goal), ?1, ?2)",
            params![kind, argument],
        );
        match inserted {
            Ok(_) => Ok(GoalId(self.connection.last_insert_rowid())),
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == ErrorCode::ConstraintViolation =>
            {
                Err(PlannerError::DuplicateGoal)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Moves a goal to `index` (0 = highest priority); an index past the end means last.
    pub fn move_goal(&mut self, id: GoalId, index: usize) -> Result<(), PlannerError> {
        // Read and rewrite under one write lock, so a second handle cannot interleave.
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut order: Vec<GoalId> = read_goals(&transaction)?
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        let from = order
            .iter()
            .position(|goal| *goal == id)
            .ok_or(PlannerError::UnknownGoal)?;
        order.remove(from);
        order.insert(index.min(order.len()), id);
        // Out of the way first: `position` is UNIQUE, and the rewrite below swaps values.
        transaction.execute("UPDATE goal SET position = -1 - position", [])?;
        for (position, goal) in order.iter().enumerate() {
            transaction.execute(
                "UPDATE goal SET position = ?1 WHERE id = ?2",
                params![position as i64, goal.0],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Removes a goal. The last one stays: an empty list would leave the views planning for
    /// nothing, so the caller gets `LastGoal` instead.
    pub fn remove_goal(&mut self, id: GoalId) -> Result<bool, PlannerError> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let goals = read_goals(&transaction)?;
        if !goals.iter().any(|entry| entry.id == id) {
            return Ok(false);
        }
        if goals.len() == 1 {
            return Err(PlannerError::LastGoal);
        }
        transaction.execute("DELETE FROM goal WHERE id = ?1", [id.0])?;
        transaction.commit()?;
        Ok(true)
    }

    // ---- settings --------------------------------------------------------------------------

    pub fn settings(&self) -> Result<Settings, PlannerError> {
        let (sources, scoring, economy): (String, String, String) = self.connection.query_row(
            "SELECT sources, scoring, economy FROM settings WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let economy = [Economy::Both, Economy::Platinum, Economy::Ducats]
            .into_iter()
            .find(|value| value.as_str() == economy)
            .ok_or_else(|| PlannerError::Corrupt(format!("economy {economy:?}")))?;
        let sources = match sources.as_str() {
            "relics_only" => Sources::RelicsOnly,
            "everything" => Sources::Everything,
            other => return Err(PlannerError::Corrupt(format!("sources {other:?}"))),
        };
        let scoring = match scoring.as_str() {
            "chance" => Scoring::Chance,
            "weighted" => Scoring::Weighted,
            other => return Err(PlannerError::Corrupt(format!("scoring {other:?}"))),
        };
        let mut statement = self
            .connection
            .prepare("SELECT item_path FROM hidden_item ORDER BY item_path")?;
        let hidden = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(ItemPath::new)
            .collect::<Result<_, _>>()?;
        Ok(Settings {
            sources,
            scoring,
            economy,
            hidden,
        })
    }

    pub fn set_sources(&mut self, sources: Sources) -> Result<(), PlannerError> {
        let value = match sources {
            Sources::RelicsOnly => "relics_only",
            Sources::Everything => "everything",
        };
        self.connection
            .execute("UPDATE settings SET sources = ?1 WHERE id = 1", [value])?;
        Ok(())
    }

    pub fn set_scoring(&mut self, scoring: Scoring) -> Result<(), PlannerError> {
        let value = match scoring {
            Scoring::Chance => "chance",
            Scoring::Weighted => "weighted",
        };
        self.connection
            .execute("UPDATE settings SET scoring = ?1 WHERE id = 1", [value])?;
        Ok(())
    }

    pub fn set_economy(&mut self, economy: Economy) -> Result<(), PlannerError> {
        self.connection.execute(
            "UPDATE settings SET economy = ?1 WHERE id = 1",
            [economy.as_str()],
        )?;
        Ok(())
    }

    pub fn hide_item(&mut self, item: &ItemPath) -> Result<(), PlannerError> {
        self.connection.execute(
            "INSERT OR IGNORE INTO hidden_item (item_path) VALUES (?1)",
            [item.as_str()],
        )?;
        Ok(())
    }

    pub fn unhide_item(&mut self, item: &ItemPath) -> Result<bool, PlannerError> {
        Ok(self.connection.execute(
            "DELETE FROM hidden_item WHERE item_path = ?1",
            [item.as_str()],
        )? > 0)
    }

    pub fn reset_marks(&self) -> Result<BTreeSet<(i64, String)>, PlannerError> {
        let mut query = self
            .connection
            .prepare("SELECT period_start, task FROM reset_mark")?;
        Ok(query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?)
    }

    pub fn set_reset_mark(
        &mut self,
        period_start: i64,
        task: &str,
        marked: bool,
    ) -> Result<(), PlannerError> {
        let sql = if marked {
            "INSERT OR IGNORE INTO reset_mark (period_start, task) VALUES (?1, ?2)"
        } else {
            "DELETE FROM reset_mark WHERE period_start = ?1 AND task = ?2"
        };
        self.connection.execute(sql, params![period_start, task])?;
        Ok(())
    }

    // ---- duo partner (F16) -------------------------------------------------------------------

    /// The partner's last imported list, `None` when no partner was imported.
    ///
    /// One statement, so one snapshot: separate reads of `duo_partner` and `duo_partner_part`
    /// could pair one import's time with another import's parts while a second handle writes.
    /// The LEFT JOIN keeps a partner with no parts (one row, NULL path) apart from no partner.
    pub fn partner_needs(&self) -> Result<Option<PartnerNeeds>, PlannerError> {
        let mut statement = self.connection.prepare(
            "SELECT partner.imported_at, part.item_path FROM duo_partner AS partner \
             LEFT JOIN duo_partner_part AS part ORDER BY part.item_path",
        )?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let Some(&(imported_at, _)) = rows.first() else {
            return Ok(None);
        };
        let parts = rows
            .into_iter()
            .filter_map(|(_, path)| path)
            .map(ItemPath::new)
            .collect::<Result<_, _>>()?;
        Ok(Some(PartnerNeeds { parts, imported_at }))
    }

    /// Replaces the partner's list as a whole, in one transaction.
    pub fn set_partner_needs(
        &mut self,
        parts: &BTreeSet<ItemPath>,
        imported_at: i64,
    ) -> Result<(), PlannerError> {
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM duo_partner_part", [])?;
        {
            let mut insert =
                transaction.prepare("INSERT INTO duo_partner_part (item_path) VALUES (?1)")?;
            for part in parts {
                insert.execute([part.as_str()])?;
            }
        }
        transaction.execute(
            "INSERT OR REPLACE INTO duo_partner (id, imported_at) VALUES (1, ?1)",
            [imported_at],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Forgets the partner. `Ok(false)` when there was none.
    pub fn clear_partner_needs(&mut self) -> Result<bool, PlannerError> {
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM duo_partner_part", [])?;
        let removed = transaction.execute("DELETE FROM duo_partner", [])? > 0;
        transaction.commit()?;
        Ok(removed)
    }

    // ---- corrections -----------------------------------------------------------------------

    /// Sets the player's value for one field of an item, replacing an earlier one.
    pub fn set_correction(
        &mut self,
        item: &ItemPath,
        value: CorrectionValue,
        note: Option<&str>,
        set_at: i64,
    ) -> Result<(), PlannerError> {
        self.connection.execute(
            "INSERT OR REPLACE INTO correction (item_path, field, value, note, set_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                item.as_str(),
                value.field().as_str(),
                value.raw(),
                note,
                set_at
            ],
        )?;
        Ok(())
    }

    pub fn clear_correction(
        &mut self,
        item: &ItemPath,
        field: CorrectionField,
    ) -> Result<bool, PlannerError> {
        Ok(self.connection.execute(
            "DELETE FROM correction WHERE item_path = ?1 AND field = ?2",
            params![item.as_str(), field.as_str()],
        )? > 0)
    }

    /// Every correction, ordered by item path, then field.
    pub fn corrections(&self) -> Result<Vec<Correction>, PlannerError> {
        let mut statement = self.connection.prepare(
            "SELECT item_path, field, value, note, set_at FROM correction \
             ORDER BY item_path, field",
        )?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(item, field, value, note, set_at)| {
                Ok(Correction {
                    item: ItemPath::new(item)?,
                    value: CorrectionValue::decode(&field, value)?,
                    note,
                    set_at,
                })
            })
            .collect()
    }

    // ---- snapshots -------------------------------------------------------------------------

    /// Stores one sync: its inventory and account fields, from the same decoded response, in one
    /// transaction. Called right after TennoScope's own commit. A sync id already stored is a
    /// no-op, so a failed write can be retried with the same record.
    pub fn record_sync(&mut self, record: &SyncRecord<'_>) -> Result<Recorded, PlannerError> {
        self.record_sync_with_hook(record, || Ok(()))
    }

    fn record_sync_with_hook<F>(
        &mut self,
        record: &SyncRecord<'_>,
        before_commit: F,
    ) -> Result<Recorded, PlannerError>
    where
        F: FnOnce() -> Result<(), PlannerError>,
    {
        let keep = self.retention.get() as i64;
        // IMMEDIATE: the duplicate check and the insert see the same file, even if a second
        // process (a dev build, a CLI) shares it.
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = transaction
            .query_row(
                "SELECT id FROM snapshot WHERE sync_id = ?1",
                [record.sync_id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return Ok(Recorded::AlreadyStored(SnapshotId(id)));
        }
        // The oldest snapshot a full window keeps, in the stable (observed_at, sync_id) order. A
        // record before it would be inserted and evicted by the same transaction, handing the
        // caller an id that never loads. Because the order ignores insertion, an evicted sync
        // replayed later is refused again instead of coming back as the latest.
        let oldest_kept: Option<(i64, String)> = transaction
            .query_row(
                &format!(
                    "SELECT observed_at, sync_id FROM snapshot {NEWEST_FIRST} LIMIT 1 OFFSET ?1"
                ),
                [keep - 1],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let position = (
            record.meta.observed_at().unix_seconds(),
            record.sync_id.as_str(),
        );
        if oldest_kept.is_some_and(|(at, sync_id)| position < (at, sync_id.as_str())) {
            return Ok(Recorded::NotRetained);
        }
        let entries = record.inventory.entries();
        transaction.execute(
            "INSERT INTO snapshot \
             (sync_id, audit_rowid, observed_at, game_build, source, item_count) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                record.sync_id.as_str(),
                record.audit_rowid,
                record.meta.observed_at().unix_seconds(),
                record.meta.game_build(),
                record.meta.source(),
                entries.len() as i64
            ],
        )?;
        let id = transaction.last_insert_rowid();
        {
            let mut item = transaction.prepare(
                "INSERT OR IGNORE INTO item (item_id, name, category) VALUES (?1, ?2, ?3)",
            )?;
            let mut row = transaction.prepare(
                "INSERT INTO snapshot_row (snapshot_id, item, quantity, mastered, rank, \
                 max_rank, equipped, pending) \
                 SELECT ?1, id, ?5, ?6, ?7, ?8, ?9, ?10 FROM item \
                 WHERE item_id = ?2 AND name = ?3 AND category = ?4",
            )?;
            for entry in entries {
                let item_id = entry.item.id.as_str();
                let category = encode_category(entry.item.category)?;
                item.execute(params![item_id, entry.item.name, category])?;
                row.execute(params![
                    id,
                    item_id,
                    entry.item.name,
                    category,
                    entry.quantity,
                    entry.mastered,
                    entry.rank,
                    entry.max_rank,
                    entry.equipped,
                    entry.pending
                ])?;
            }
        }
        insert_account(&transaction, id, record.account)?;
        before_commit()?;
        // Cascades to the rows and account fields of every dropped snapshot.
        transaction.execute(
            &format!(
                "DELETE FROM snapshot WHERE id IN (SELECT id FROM snapshot \
             {NEWEST_FIRST} LIMIT -1 OFFSET ?1)"
            ),
            [keep],
        )?;
        transaction.commit()?;
        Ok(Recorded::Stored(SnapshotId(id)))
    }

    /// Stored snapshots, oldest observation first.
    pub fn snapshots(&self) -> Result<Vec<SnapshotInfo>, PlannerError> {
        query_snapshots(&self.connection, OLDEST_FIRST)
    }

    /// The newest complete snapshot: its own time, inventory and account fields, read together.
    pub fn latest_sync(&self) -> Result<Option<SyncView>, PlannerError> {
        let transaction = self.connection.unchecked_transaction()?;
        let latest = query_snapshots(&transaction, &format!("{NEWEST_FIRST} LIMIT 1"))?;
        latest
            .into_iter()
            .next()
            .map(|info| load_view(&transaction, info))
            .transpose()
    }

    pub fn load_sync(&self, id: SnapshotId) -> Result<SyncView, PlannerError> {
        let transaction = self.connection.unchecked_transaction()?;
        let info = query_snapshots(&transaction, &format!("WHERE id = {}", id.0))?
            .into_iter()
            .next()
            .ok_or(PlannerError::UnknownSnapshot)?;
        load_view(&transaction, info)
    }

    /// The inventory of one stored sync, keyed by TennoScope's item id.
    pub fn snapshot_rows(
        &self,
        id: SnapshotId,
    ) -> Result<BTreeMap<String, SnapshotRow>, PlannerError> {
        Ok(self.load_sync(id)?.rows)
    }

    /// What changed from one stored sync to another, per item path (ranked copies of a mod are
    /// summed, so a rank-up is not a change), ordered by path.
    pub fn delta(&self, from: SnapshotId, to: SnapshotId) -> Result<Vec<ItemChange>, PlannerError> {
        let before = aggregate(self.snapshot_rows(from)?);
        let after = aggregate(self.snapshot_rows(to)?);
        let paths: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
        Ok(paths
            .into_iter()
            .filter_map(|path| {
                let (old, new) = (before.get(path), after.get(path));
                (old != new).then(|| ItemChange {
                    item: path.clone(),
                    before: old.cloned(),
                    after: new.cloned(),
                })
            })
            .collect())
    }
    // ---- F13: economy -----------------------------------------------------------------------

    /// The plat one farm run is worth to the player, for buy-against-farm. `None` until set.
    pub fn buy_plat_per_run(&self) -> Result<Option<f64>, PlannerError> {
        Ok(self.connection.query_row(
            "SELECT buy_plat_per_run FROM settings WHERE id = 1",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn set_buy_plat_per_run(&mut self, plat: Option<f64>) -> Result<(), PlannerError> {
        if plat.is_some_and(|plat| !plat.is_finite() || plat < 0.0) {
            return Err(PlannerError::InvalidRecord(format!(
                "plat per run {plat:?}"
            )));
        }
        self.connection.execute(
            "UPDATE settings SET buy_plat_per_run = ?1 WHERE id = 1",
            [plat],
        )?;
        Ok(())
    }

    /// Store one trade. `false` when its key is already stored, which is how a re-read of the same
    /// log stays idempotent.
    pub fn record_trade(&mut self, trade: &TradeRecord) -> Result<bool, PlannerError> {
        if trade.key.trim().is_empty() {
            return Err(PlannerError::InvalidRecord("blank trade key".to_owned()));
        }
        let transaction = self.connection.transaction()?;
        let inserted = transaction.execute(
            "INSERT OR IGNORE INTO trade (trade_key, observed_unix, platinum_delta) \
             VALUES (?1, ?2, ?3)",
            params![trade.key, trade.observed_unix, trade.platinum_delta],
        )?;
        if inserted == 0 {
            return Ok(false);
        }
        let id = transaction.last_insert_rowid();
        for (side, lines) in [("offered", &trade.offered), ("received", &trade.received)] {
            for (position, line) in lines.iter().enumerate() {
                if line.quantity == 0 {
                    return Err(PlannerError::InvalidRecord(
                        "zero trade quantity".to_owned(),
                    ));
                }
                transaction.execute(
                    "INSERT INTO trade_line (trade_id, side, position, item_path, quantity) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, side, position as i64, line.item.as_str(), line.quantity],
                )?;
            }
        }
        transaction.commit()?;
        Ok(true)
    }

    /// Every stored trade, newest first.
    pub fn trades(&self) -> Result<Vec<TradeRecord>, PlannerError> {
        let mut statement = self.connection.prepare(
            "SELECT id, trade_key, observed_unix, platinum_delta FROM trade \
             ORDER BY observed_unix DESC, id DESC",
        )?;
        let heads = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut lines = self.connection.prepare(
            "SELECT side, item_path, quantity FROM trade_line WHERE trade_id = ?1 \
             ORDER BY side, position",
        )?;
        heads
            .into_iter()
            .map(|(id, key, observed_unix, platinum_delta)| {
                let mut trade = TradeRecord {
                    key,
                    observed_unix,
                    offered: Vec::new(),
                    received: Vec::new(),
                    platinum_delta,
                };
                let rows = lines
                    .query_map([id], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, u32>(2)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                for (side, item, quantity) in rows {
                    let line = TradeLineRecord {
                        item: ItemPath::new(item)?,
                        quantity,
                    };
                    match side.as_str() {
                        "offered" => trade.offered.push(line),
                        _ => trade.received.push(line),
                    }
                }
                Ok(trade)
            })
            .collect()
    }
}

fn query_snapshots(connection: &Connection, tail: &str) -> Result<Vec<SnapshotInfo>, PlannerError> {
    let mut statement = connection.prepare(&format!(
        "SELECT id, sync_id, audit_rowid, observed_at, game_build, source, item_count \
         FROM snapshot {tail}"
    ))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, u32>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(
            |(id, sync_id, audit_rowid, observed_at, game_build, source, item_count)| {
                Ok(SnapshotInfo {
                    id: SnapshotId(id),
                    sync_id: SyncId::new(sync_id)?,
                    audit_rowid,
                    observed_at,
                    game_build,
                    source,
                    item_count,
                })
            },
        )
        .collect()
}

fn load_view(connection: &Connection, info: SnapshotInfo) -> Result<SyncView, PlannerError> {
    let mut statement = connection.prepare(
        "SELECT i.item_id, i.name, i.category, r.quantity, r.mastered, r.rank, r.max_rank, \
         r.equipped, r.pending \
         FROM snapshot_row r JOIN item i ON i.id = r.item WHERE r.snapshot_id = ?1",
    )?;
    let raw = statement
        .query_map([info.id.0], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, u32>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, Option<u32>>(5)?,
                row.get::<_, Option<u32>>(6)?,
                row.get::<_, Option<u32>>(7)?,
                row.get::<_, Option<u32>>(8)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let rows = raw
        .into_iter()
        .map(
            |(item_id, name, category, quantity, mastered, rank, max_rank, equipped, pending)| {
                Ok((
                    item_id,
                    SnapshotRow {
                        name,
                        category: decode_category(&category)?,
                        quantity,
                        mastered,
                        rank,
                        max_rank,
                        equipped,
                        pending,
                    },
                ))
            },
        )
        .collect::<Result<BTreeMap<_, _>, PlannerError>>()?;
    let account = read_account(connection, info.id.0)?;
    Ok(SyncView {
        info,
        account,
        rows,
    })
}

fn encode_category(category: Category) -> Result<String, PlannerError> {
    match serde_json::to_value(category) {
        Ok(serde_json::Value::String(wire)) => Ok(wire),
        _ => Err(PlannerError::Corrupt(format!("category {category:?}"))),
    }
}

fn decode_category(wire: &str) -> Result<Category, PlannerError> {
    serde_json::from_value(serde_json::Value::String(wire.to_owned()))
        .map_err(|_| PlannerError::Corrupt(format!("category {wire:?}")))
}

/// SQLite integers are signed; a count past `i64::MAX` is refused, never wrapped.
fn sql_u64(value: u64, what: &str) -> Result<i64, PlannerError> {
    i64::try_from(value).map_err(|_| PlannerError::InvalidRecord(format!("{what} = {value}")))
}

fn from_sql_u64(value: i64, what: &str) -> Result<u64, PlannerError> {
    u64::try_from(value).map_err(|_| PlannerError::Corrupt(format!("{what} = {value}")))
}

/// The account sections, in `snapshot_account`'s column order: `<name>_known` is 1 when the sync
/// carried the section (possibly empty), 0 when it did not say.
const SECTIONS: [&str; 16] = [
    "syndicates",
    "daily_standing",
    "nodes",
    "junctions",
    "intrinsics",
    "helminth",
    "helminth_subsumed",
    "helminth_resources",
    "foundry",
    "affinity",
    "rivens",
    "quests",
    "nemesis",
    "incarnon_evolution",
    "incarnon_installed",
    "shards",
];

fn known_columns() -> String {
    SECTIONS
        .iter()
        .map(|section| format!("{section}_known"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn insert_account(
    connection: &Connection,
    id: i64,
    account: &AccountRecord,
) -> Result<(), PlannerError> {
    let helminth = account.helminth.as_ref();
    let known = [
        account.syndicates.is_some(),
        account.daily_standing_left.is_some(),
        account.nodes.is_some(),
        account.junctions.is_some(),
        account.intrinsics.is_some(),
        helminth.is_some(),
        helminth.is_some_and(|helminth| helminth.subsumed.is_some()),
        helminth.is_some_and(|helminth| helminth.resources.is_some()),
        account.foundry_builds.is_some(),
        account.affinity.is_some(),
        account.rivens.is_some(),
        account.quests.is_some(),
        account.nemesis_weapons.is_some(),
        account.incarnon_evolution.is_some(),
        account.incarnon_installed.is_some(),
        account.installed_shards.is_some(),
    ];
    let optional = |value: Option<u64>, what| -> Result<Value, PlannerError> {
        Ok(value
            .map(|value| sql_u64(value, what))
            .transpose()?
            .map_or(Value::Null, Value::Integer))
    };
    let currencies = &account.currencies;
    let mut values = vec![
        Value::Integer(id),
        account
            .mastery_rank
            .map_or(Value::Null, |rank| Value::Integer(i64::from(rank))),
        optional(currencies.credits, "credits")?,
        optional(currencies.platinum, "platinum")?,
        optional(currencies.platinum_free, "free platinum")?,
        optional(currencies.endo, "endo")?,
        optional(currencies.regal_aya, "regal aya")?,
        optional(helminth.and_then(|helminth| helminth.xp), "helminth xp")?,
    ];
    values.extend(known.map(|known| Value::Integer(i64::from(known))));
    // An all-unknown week is NULL, as a snapshot from before version 5 is.
    values.push(if account.weekly.is_unknown() {
        Value::Null
    } else {
        Value::Text(
            serde_json::to_string(&account.weekly)
                .map_err(|error| PlannerError::InvalidRecord(format!("weekly: {error}")))?,
        )
    });
    let placeholders = (1..=values.len())
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    connection.execute(
        &format!(
            "INSERT INTO snapshot_account (snapshot_id, mastery_rank, credits, platinum, \
             platinum_free, endo, regal_aya, helminth_xp, {}, weekly) VALUES ({placeholders})",
            known_columns()
        ),
        params_from_iter(values),
    )?;

    // A repeated key violates the child table's primary key and fails the whole record: a
    // snapshot holding one of two conflicting values would be a guess.
    let insert = |section: &str, sql: &str, params: &[&dyn ToSql]| {
        connection
            .execute(sql, params)
            .map(drop)
            .map_err(|error| match error.sqlite_error_code() {
                Some(ErrorCode::ConstraintViolation) => PlannerError::InvalidRecord(format!(
                    "{section} lists an entry twice or holds an invalid value"
                )),
                _ => PlannerError::Database(error),
            })
    };
    for standing in account.syndicates.iter().flatten() {
        insert(
            "standing",
            "INSERT INTO snapshot_standing VALUES (?1, ?2, ?3, ?4)",
            &[&id, &standing.tag, &standing.standing, &standing.title],
        )?;
    }
    for (key, remaining) in account.daily_standing_left.iter().flatten() {
        insert(
            "daily standing",
            "INSERT INTO snapshot_daily_standing VALUES (?1, ?2, ?3)",
            &[&id, key, remaining],
        )?;
    }
    for (junction, nodes) in [(false, &account.nodes), (true, &account.junctions)] {
        for node in nodes.iter().flatten() {
            insert(
                "star chart",
                "INSERT INTO snapshot_node VALUES (?1, ?2, ?3, ?4, ?5)",
                &[&id, &junction, &node.tag, &node.completes, &node.steel_path],
            )?;
        }
    }
    for (key, points) in account.intrinsics.iter().flatten() {
        insert(
            "intrinsics",
            "INSERT INTO snapshot_intrinsic VALUES (?1, ?2, ?3)",
            &[&id, key, points],
        )?;
    }
    for item in helminth
        .and_then(|h| h.subsumed.as_ref())
        .into_iter()
        .flatten()
    {
        insert(
            "helminth",
            "INSERT INTO snapshot_helminth_subsumed VALUES (?1, ?2)",
            &[&id, item],
        )?;
    }
    for (key, amount) in helminth
        .and_then(|h| h.resources.as_ref())
        .into_iter()
        .flatten()
    {
        insert(
            "helminth",
            "INSERT INTO snapshot_helminth_resource VALUES (?1, ?2, ?3)",
            &[&id, key, &sql_u64(*amount, key)?],
        )?;
    }
    for (ordinal, build) in account.foundry_builds.iter().flatten().enumerate() {
        insert(
            "foundry",
            "INSERT INTO snapshot_foundry_build VALUES (?1, ?2, ?3, ?4)",
            &[
                &id,
                &(ordinal as i64),
                &build.recipe,
                &build.completes_at_ms,
            ],
        )?;
    }
    for (path, affinity) in account.affinity.iter().flatten() {
        insert(
            "affinity",
            "INSERT INTO snapshot_affinity VALUES (?1, ?2, ?3)",
            &[&id, path, &sql_u64(*affinity, path)?],
        )?;
    }
    for (ordinal, riven) in account.rivens.iter().flatten().enumerate() {
        let ordinal = ordinal as i64;
        insert(
            "rivens",
            "INSERT INTO snapshot_riven VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            &[
                &id,
                &ordinal,
                &riven.path,
                &riven.compat,
                &riven.level,
                &riven.rerolls,
            ],
        )?;
        for (curse, stats) in [(false, &riven.buffs), (true, &riven.curses)] {
            for (index, (tag, value)) in stats.iter().enumerate() {
                insert(
                    "rivens",
                    "INSERT INTO snapshot_riven_stat VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    &[&id, &ordinal, &curse, &(index as i64), tag, value],
                )?;
            }
        }
    }
    for (key, completed) in account.quests.iter().flatten() {
        insert(
            "quests",
            "INSERT INTO snapshot_quest VALUES (?1, ?2, ?3)",
            &[&id, key, completed],
        )?;
    }
    for (ordinal, weapon) in account.nemesis_weapons.iter().flatten().enumerate() {
        insert(
            "nemesis weapons",
            "INSERT INTO snapshot_nemesis_weapon VALUES (?1, ?2, ?3, ?4, ?5)",
            &[
                &id,
                &(ordinal as i64),
                &weapon.path,
                &weapon.element,
                &weapon.value,
            ],
        )?;
    }
    for (path, rank) in account.incarnon_evolution.iter().flatten() {
        insert(
            "incarnon",
            "INSERT INTO snapshot_incarnon_evolution VALUES (?1, ?2, ?3)",
            &[&id, path, rank],
        )?;
    }
    for (path, installed) in account.incarnon_installed.iter().flatten() {
        insert(
            "incarnon",
            "INSERT INTO snapshot_incarnon_installed VALUES (?1, ?2, ?3)",
            &[&id, path, installed],
        )?;
    }
    for (ordinal, shard) in account.installed_shards.iter().flatten().enumerate() {
        insert(
            "archon shards",
            "INSERT INTO snapshot_archon_shard VALUES (?1, ?2, ?3, ?4, ?5)",
            &[
                &id,
                &(ordinal as i64),
                &shard.suit,
                &shard.color,
                &shard.upgrade,
            ],
        )?;
    }
    Ok(())
}

/// Every row of one section of one snapshot, in the order `sql` gives.
fn section_rows<T>(
    connection: &Connection,
    id: i64,
    sql: &str,
    map: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, PlannerError> {
    let mut statement = connection.prepare(sql)?;
    let rows = statement
        .query_map([id], map)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn read_account(connection: &Connection, id: i64) -> Result<AccountRecord, PlannerError> {
    type Head = (Option<u32>, [Option<i64>; 6], [bool; SECTIONS.len()]);
    let head: Option<Head> = connection
        .query_row(
            &format!(
                "SELECT mastery_rank, credits, platinum, platinum_free, endo, regal_aya, \
                 helminth_xp, {} FROM snapshot_account WHERE snapshot_id = ?1",
                known_columns()
            ),
            [id],
            |row| {
                let mut known = [false; SECTIONS.len()];
                for (index, flag) in known.iter_mut().enumerate() {
                    *flag = row.get(7 + index)?;
                }
                Ok((
                    row.get(0)?,
                    [
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ],
                    known,
                ))
            },
        )
        .optional()?;
    // A snapshot from before version 2 has no account row: every field is unknown.
    let Some((mastery_rank, amounts, flags)) = head else {
        return Ok(AccountRecord::default());
    };
    let known = |section: &str| {
        SECTIONS
            .iter()
            .position(|name| *name == section)
            .is_some_and(|index| flags[index])
    };
    let weekly = connection
        .query_row(
            "SELECT weekly FROM snapshot_account WHERE snapshot_id = ?1",
            [id],
            |row| row.get::<_, Option<String>>(0),
        )?
        .map(|document| {
            serde_json::from_str(&document)
                .map_err(|error| PlannerError::InvalidRecord(format!("weekly: {error}")))
        })
        .transpose()?
        .unwrap_or_default();
    let unsigned = |value: Option<i64>, what| value.map(|v| from_sql_u64(v, what)).transpose();
    let [
        credits,
        platinum,
        platinum_free,
        endo,
        regal_aya,
        helminth_xp,
    ] = amounts;
    let rows = |sql: &str| {
        section_rows(connection, id, sql, |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
    };
    let nodes = |junction: bool| {
        section_rows(
            connection,
            id,
            if junction {
                "SELECT tag, completes, steel_path FROM snapshot_node \
                 WHERE snapshot_id = ?1 AND junction = 1 ORDER BY tag"
            } else {
                "SELECT tag, completes, steel_path FROM snapshot_node \
                 WHERE snapshot_id = ?1 AND junction = 0 ORDER BY tag"
            },
            |row| {
                Ok(NodeProgress {
                    tag: row.get(0)?,
                    completes: row.get(1)?,
                    steel_path: row.get(2)?,
                })
            },
        )
    };

    let syndicates = known("syndicates")
        .then(|| {
            section_rows(
                connection,
                id,
                "SELECT tag, standing, title FROM snapshot_standing \
                 WHERE snapshot_id = ?1 ORDER BY tag",
                |row| {
                    Ok(Standing {
                        tag: row.get(0)?,
                        standing: row.get(1)?,
                        title: row.get(2)?,
                    })
                },
            )
        })
        .transpose()?;
    let daily_standing_left = known("daily_standing")
        .then(|| {
            rows("SELECT key, remaining FROM snapshot_daily_standing WHERE snapshot_id = ?1")
                .map(|rows| rows.into_iter().collect())
        })
        .transpose()?;
    let helminth = known("helminth")
        .then(|| {
            let subsumed = known("helminth_subsumed")
                .then(|| {
                    section_rows(
                        connection,
                        id,
                        "SELECT item_path FROM snapshot_helminth_subsumed \
                         WHERE snapshot_id = ?1 ORDER BY item_path",
                        |row| row.get(0),
                    )
                })
                .transpose()?;
            let resources = known("helminth_resources")
                .then(|| {
                    rows(
                        "SELECT key, amount FROM snapshot_helminth_resource WHERE snapshot_id = ?1",
                    )?
                    .into_iter()
                    .map(|(key, amount)| Ok((from_sql_u64(amount, &key)?, key)))
                    .map(|pair: Result<_, PlannerError>| pair.map(|(amount, key)| (key, amount)))
                    .collect::<Result<BTreeMap<_, _>, PlannerError>>()
                })
                .transpose()?;
            Ok::<_, PlannerError>(Helminth {
                subsumed,
                resources,
                xp: unsigned(helminth_xp, "helminth xp")?,
            })
        })
        .transpose()?;
    let affinity = known("affinity")
        .then(|| {
            rows("SELECT item_path, affinity FROM snapshot_affinity WHERE snapshot_id = ?1")?
                .into_iter()
                .map(|(path, affinity)| Ok((from_sql_u64(affinity, &path)?, path)))
                .map(|pair: Result<_, PlannerError>| pair.map(|(affinity, path)| (path, affinity)))
                .collect::<Result<BTreeMap<_, _>, PlannerError>>()
        })
        .transpose()?;
    Ok(AccountRecord {
        mastery_rank,
        syndicates,
        daily_standing_left,
        nodes: known("nodes").then(|| nodes(false)).transpose()?,
        junctions: known("junctions").then(|| nodes(true)).transpose()?,
        intrinsics: known("intrinsics")
            .then(|| {
                section_rows(
                    connection,
                    id,
                    "SELECT key, points FROM snapshot_intrinsic WHERE snapshot_id = ?1",
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map(|rows| rows.into_iter().collect())
            })
            .transpose()?,
        helminth,
        foundry_builds: known("foundry")
            .then(|| {
                section_rows(
                    connection,
                    id,
                    "SELECT recipe, completes_at_ms FROM snapshot_foundry_build \
                     WHERE snapshot_id = ?1 ORDER BY ordinal",
                    |row| {
                        Ok(FoundryBuild {
                            recipe: row.get(0)?,
                            completes_at_ms: row.get(1)?,
                        })
                    },
                )
            })
            .transpose()?,
        currencies: Currencies {
            credits: unsigned(credits, "credits")?,
            platinum: unsigned(platinum, "platinum")?,
            platinum_free: unsigned(platinum_free, "free platinum")?,
            endo: unsigned(endo, "endo")?,
            regal_aya: unsigned(regal_aya, "regal aya")?,
        },
        affinity,
        rivens: known("rivens")
            .then(|| read_rivens(connection, id))
            .transpose()?,
        quests: known("quests")
            .then(|| {
                section_rows(
                    connection,
                    id,
                    "SELECT key, completed FROM snapshot_quest WHERE snapshot_id = ?1",
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map(|rows| rows.into_iter().collect())
            })
            .transpose()?,
        nemesis_weapons: known("nemesis")
            .then(|| {
                section_rows(
                    connection,
                    id,
                    "SELECT item_path, element, value FROM snapshot_nemesis_weapon \
                     WHERE snapshot_id = ?1 ORDER BY ordinal",
                    |row| {
                        Ok(NemesisWeapon {
                            path: row.get(0)?,
                            element: row.get(1)?,
                            value: row.get(2)?,
                        })
                    },
                )
            })
            .transpose()?,
        incarnon_evolution: known("incarnon_evolution")
            .then(|| {
                section_rows(
                    connection,
                    id,
                    "SELECT item_path, rank FROM snapshot_incarnon_evolution WHERE snapshot_id = ?1",
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map(|rows| rows.into_iter().collect())
            })
            .transpose()?,
        incarnon_installed: known("incarnon_installed")
            .then(|| {
                section_rows(
                    connection,
                    id,
                    "SELECT item_path, installed FROM snapshot_incarnon_installed \
                     WHERE snapshot_id = ?1",
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map(|rows| rows.into_iter().collect())
            })
            .transpose()?,
        installed_shards: known("shards")
            .then(|| {
                section_rows(
                    connection,
                    id,
                    "SELECT suit, color, upgrade FROM snapshot_archon_shard \
                     WHERE snapshot_id = ?1 ORDER BY ordinal",
                    |row| {
                        Ok(InstalledShard {
                            suit: row.get(0)?,
                            color: row.get(1)?,
                            upgrade: row.get(2)?,
                        })
                    },
                )
            })
            .transpose()?,
        weekly,
    })
}

fn read_rivens(connection: &Connection, id: i64) -> Result<Vec<Riven>, PlannerError> {
    let mut rivens = section_rows(
        connection,
        id,
        "SELECT item_path, compat, level, rerolls FROM snapshot_riven \
         WHERE snapshot_id = ?1 ORDER BY ordinal",
        |row| {
            Ok(Riven {
                path: row.get(0)?,
                compat: row.get(1)?,
                level: row.get(2)?,
                rerolls: row.get(3)?,
                buffs: Vec::new(),
                curses: Vec::new(),
            })
        },
    )?;
    let stats = section_rows(
        connection,
        id,
        "SELECT riven, curse, tag, value FROM snapshot_riven_stat \
         WHERE snapshot_id = ?1 ORDER BY riven, curse, ordinal",
        |row| {
            Ok((
                row.get::<_, usize>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        },
    )?;
    for (riven, curse, tag, value) in stats {
        let riven = rivens
            .get_mut(riven)
            .ok_or_else(|| PlannerError::Corrupt(format!("riven stat for riven {riven}")))?;
        let list = if curse {
            &mut riven.curses
        } else {
            &mut riven.buffs
        };
        list.push((tag, value));
    }
    Ok(rivens)
}

fn read_goals(connection: &Connection) -> Result<Vec<GoalEntry>, PlannerError> {
    let mut statement =
        connection.prepare("SELECT id, kind, argument FROM goal ORDER BY position")?;

    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(id, kind, argument)| {
            Ok(GoalEntry {
                id: GoalId(id),
                goal: Goal::decode(&kind, argument)?,
            })
        })
        .collect()
}

fn migrate(
    connection: &mut Connection,
    from: i64,
    migrations: &[&str],
) -> Result<(), PlannerError> {
    for (index, sql) in migrations.iter().enumerate().skip(from as usize) {
        // Each step commits with its version, so a crash mid-way resumes at the next step.
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
        transaction.pragma_update(None, "user_version", index as i64 + 1)?;
        transaction.commit()?;
    }
    Ok(())
}

fn aggregate(rows: BTreeMap<String, SnapshotRow>) -> BTreeMap<String, Counts> {
    let mut out: BTreeMap<String, Counts> = BTreeMap::new();
    for (item_id, row) in rows {
        let path = item_id.split('#').next().unwrap_or(&item_id).to_owned();
        let counts = out.entry(path).or_insert(Counts {
            quantity: 0,
            pending: None,
            mastered: false,
        });
        counts.quantity = counts.quantity.saturating_add(row.quantity);
        counts.pending = match (counts.pending, row.pending) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
        };
        counts.mastered |= row.mastered;
    }
    out
}

/// The snapshot "this session" is measured from, ported from history.py's `session_baseline`.
///
/// With a login time: the first snapshot at or after login (the login sync), unless that came
/// more than three minutes after login and an earlier one exists, in which case the last snapshot
/// before login, so the first mission still counts. Without one: the snapshot before the last gap
/// of two hours, or the oldest.
pub fn session_baseline(snapshots: &[SnapshotInfo], login: Option<i64>) -> Option<&SnapshotInfo> {
    let time = |snapshot: &SnapshotInfo| snapshot.observed_at;
    match login {
        Some(login) => {
            let first = snapshots
                .iter()
                .find(|snapshot| time(snapshot) >= login - LOGIN_TOLERANCE)?;
            let before = snapshots
                .iter()
                .rfind(|snapshot| time(snapshot) < login - LOGIN_TOLERANCE);
            match before {
                Some(before) if time(first) - login > LOGIN_SYNC_WINDOW => Some(before),
                _ => Some(first),
            }
        }
        None => snapshots
            .windows(2)
            .rfind(|pair| time(&pair[1]) - time(&pair[0]) >= SESSION_GAP)
            .map(|pair| &pair[0])
            .or_else(|| snapshots.first()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use warframe_domain::{CatalogItem, InventoryEntry, ItemId};

    const KUVA: &str = "/Lotus/Types/Items/MiscItems/Kuva";

    fn inventory(kuva: u32) -> InventorySnapshot {
        InventorySnapshot::coherent(vec![InventoryEntry::new(
            CatalogItem::new(ItemId::new(KUVA).unwrap(), "Kuva", Category::Resource).unwrap(),
            kuva,
        )])
        .unwrap()
    }

    fn account() -> AccountRecord {
        AccountRecord {
            mastery_rank: Some(27),
            syndicates: Some(vec![Standing {
                tag: "CephalonSudaSyndicate".to_owned(),
                standing: 12_000,
                title: Some(3),
            }]),
            ..AccountRecord::default()
        }
    }

    fn snapshot_count(state: &PlannerState) -> i64 {
        state
            .connection
            .query_row(
                "SELECT (SELECT count(*) FROM snapshot) + (SELECT count(*) FROM snapshot_row) \
                 + (SELECT count(*) FROM snapshot_account) \
                 + (SELECT count(*) FROM snapshot_standing)",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn a_failure_before_commit_stores_nothing_and_the_same_record_can_be_retried() {
        let directory = tempfile::tempdir().unwrap();
        let mut state = PlannerState::open(&path_in(directory.path())).unwrap();
        let meta = SnapshotMeta::fake("build").unwrap();
        let (inventory, account) = (inventory(1000), account());
        let record = SyncRecord {
            sync_id: SyncId::fresh(),
            audit_rowid: Some(1),
            meta: &meta,
            inventory: &inventory,
            account: &account,
        };
        // Inventory and account rows are written when the hook runs: a failure there must take
        // all of them back, not leave a snapshot without its account fields.
        let failed = state.record_sync_with_hook(&record, || {
            Err(PlannerError::InvalidRecord("disk full".to_owned()))
        });
        assert!(failed.is_err());
        assert_eq!(snapshot_count(&state), 0);
        assert!(state.latest_sync().unwrap().is_none());

        let Recorded::Stored(id) = state.record_sync(&record).unwrap() else {
            panic!("the retry stores the sync");
        };
        let view = state.load_sync(id).unwrap();
        assert_eq!(view.account, account);
        assert_eq!(view.rows[KUVA].quantity, 1000);
    }

    #[test]
    fn a_version_3_file_migrates_to_version_4_with_an_empty_ledger_and_no_rate() {
        let directory = tempfile::tempdir().unwrap();
        let path = path_in(directory.path());
        let mut connection = Connection::open(&path).unwrap();
        migrate(&mut connection, 0, &MIGRATIONS[..3]).unwrap();
        connection
            .execute_batch("UPDATE settings SET economy = 'ducats';")
            .unwrap();
        drop(connection);

        let mut state = PlannerState::open(&path).unwrap();
        let version: i64 = state
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        assert_eq!(state.settings().unwrap().economy, Economy::Ducats);
        assert_eq!(state.buy_plat_per_run().unwrap(), None);
        assert_eq!(state.trades().unwrap(), []);
        state.set_buy_plat_per_run(Some(2.5)).unwrap();
        assert_eq!(state.buy_plat_per_run().unwrap(), Some(2.5));
    }

    #[test]
    fn an_existing_planner_keeps_manual_marks_by_period_and_task_after_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = path_in(directory.path());
        let mut connection = Connection::open(&path).unwrap();
        migrate(&mut connection, 0, &MIGRATIONS[..5]).unwrap();
        drop(connection);

        let mut state = PlannerState::open(&path).unwrap();
        assert!(state.reset_marks().unwrap().is_empty());
        state.set_reset_mark(100, "sortie", true).unwrap();
        state.set_reset_mark(200, "sortie", true).unwrap();
        state.set_reset_mark(100, "kahl", true).unwrap();
        state.set_reset_mark(100, "sortie", false).unwrap();
        drop(state);
        let state = PlannerState::open(&path).unwrap();
        assert_eq!(
            state.reset_marks().unwrap(),
            BTreeSet::from([(100, "kahl".into()), (200, "sortie".into())])
        );
    }

    #[test]
    fn a_version_4_file_migrates_to_version_5_and_its_snapshots_have_an_unknown_week() {
        let directory = tempfile::tempdir().unwrap();
        let path = path_in(directory.path());
        let mut connection = Connection::open(&path).unwrap();
        migrate(&mut connection, 0, &MIGRATIONS[..4]).unwrap();
        // A snapshot as version 4 wrote it: Mastery Rank 31 and every section unknown.
        connection
            .execute_batch(&format!(
                "INSERT INTO snapshot (sync_id, audit_rowid, observed_at, game_build, source, \
                 item_count) VALUES ('old', NULL, 1796500000, 'b', 'warframe-memory', 0);
                 INSERT INTO snapshot_account (snapshot_id, mastery_rank, {}) \
                 VALUES (last_insert_rowid(), 31, {});",
                known_columns(),
                vec!["0"; SECTIONS.len()].join(", ")
            ))
            .unwrap();
        drop(connection);

        let state = PlannerState::open(&path).unwrap();
        let version: i64 = state
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        let account = state
            .latest_sync()
            .unwrap()
            .expect("the old snapshot")
            .account;
        assert_eq!(account.mastery_rank, Some(31));
        assert_eq!(account.weekly, warframe_domain::WeeklyProgress::default());
    }

    #[test]
    fn a_version_1_file_migrates_to_version_2_and_keeps_its_snapshots_as_unknown_accounts() {
        let directory = tempfile::tempdir().unwrap();
        let path = path_in(directory.path());
        // A file as the first planner build left it: version 1, one snapshot, a setting.
        let mut connection = Connection::open(&path).unwrap();
        migrate(&mut connection, 0, &MIGRATIONS[..1]).unwrap();
        connection
            .execute_batch(
                "UPDATE settings SET scoring = 'weighted';
                 INSERT INTO snapshot (sync_id, audit_rowid, observed_at, game_build, source, \
                 item_count) VALUES ('old', 7, 1796582769, 'unknown', 'warframe-memory', 1);
                 INSERT INTO item (item_id, name, category) \
                 VALUES ('/Lotus/Types/Items/MiscItems/Kuva', 'Kuva', 'resource');
                 INSERT INTO snapshot_row (snapshot_id, item, quantity, mastered) \
                 VALUES (1, 1, 1000, 0);",
            )
            .unwrap();
        drop(connection);

        let mut state = PlannerState::open(&path).unwrap();
        let version: i64 = state
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        assert_eq!(state.settings().unwrap().scoring, Scoring::Weighted);
        let old = state.latest_sync().unwrap().unwrap();
        assert_eq!(old.info.sync_id.as_str(), "old");
        assert_eq!(old.rows[KUVA].quantity, 1000);
        assert_eq!(old.account, AccountRecord::default(), "unknown, not zero");

        // A later sync on the migrated file carries its account fields.
        let meta = SnapshotMeta::new(
            local_store::SnapshotInstant::from_unix_seconds(1_796_583_000).unwrap(),
            "unknown".to_owned(),
            "warframe-memory".to_owned(),
        )
        .unwrap();
        let (inventory, account) = (inventory(1300), account());
        state
            .record_sync(&SyncRecord {
                sync_id: SyncId::fresh(),
                audit_rowid: Some(8),
                meta: &meta,
                inventory: &inventory,
                account: &account,
            })
            .unwrap();
        assert_eq!(state.latest_sync().unwrap().unwrap().account, account);
    }

    #[test]
    fn a_version_2_file_migrates_to_version_3_with_no_partner() {
        let directory = tempfile::tempdir().unwrap();
        let path = path_in(directory.path());
        let mut connection = Connection::open(&path).unwrap();
        migrate(&mut connection, 0, &MIGRATIONS[..2]).unwrap();
        connection
            .execute_batch("UPDATE settings SET scoring = 'weighted';")
            .unwrap();
        drop(connection);

        let mut state = PlannerState::open(&path).unwrap();
        let version: i64 = state
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        assert_eq!(state.settings().unwrap().scoring, Scoring::Weighted);
        assert_eq!(state.partner_needs().unwrap(), None);
        let part = ItemPath::new(KUVA).unwrap();
        state
            .set_partner_needs(&BTreeSet::from([part.clone()]), 1_796_583_000)
            .unwrap();
        assert_eq!(
            state.partner_needs().unwrap().unwrap().parts,
            BTreeSet::from([part])
        );
    }

    #[test]
    fn a_failed_migration_step_leaves_the_file_at_the_previous_version() {
        let directory = tempfile::tempdir().unwrap();
        let path = path_in(directory.path());
        PlannerState::open(&path).unwrap();
        let mut connection = Connection::open(&path).unwrap();
        let mut broken = MIGRATIONS.to_vec();
        broken.push("CREATE TABLE extra (x); CREATE TABLE goal (x);");
        assert!(migrate(&mut connection, MIGRATIONS.len() as i64, &broken).is_err());
        let tables: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'extra'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0, "the step rolled back as a whole");
        drop(connection);
        let state = PlannerState::open(&path).unwrap();
        assert_eq!(state.goals().unwrap().len(), 1);
    }
}
