-- Planner state, version 1. Applied once, in one transaction, by `migrate`; later versions append
-- their own file to MIGRATIONS instead of editing this one.

-- G1-G4 are a one-entry list and F17's wishlist is the same list, longer. `position` 0 is the
-- highest priority. `argument` is '' for the goals without one, so UNIQUE also catches a second
-- G1 (NULLs would never compare equal). G4 (max_value) reads its currency from settings.economy.
CREATE TABLE goal (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    position INTEGER NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('completion', 'target', 'next_of_type', 'max_value')),
    argument TEXT NOT NULL DEFAULT '',
    CHECK ((kind IN ('completion', 'max_value')) = (argument = '')),
    UNIQUE (kind, argument)
);
INSERT INTO goal (position, kind) VALUES (0, 'completion');

-- One row, so a later setting is an ALTER TABLE ... ADD COLUMN with a default.
CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    sources TEXT NOT NULL DEFAULT 'everything' CHECK (sources IN ('relics_only', 'everything')),
    scoring TEXT NOT NULL DEFAULT 'chance' CHECK (scoring IN ('chance', 'weighted')),
    -- G4 and F13's sell list: what a run or a spare part is worth in.
    economy TEXT NOT NULL DEFAULT 'both' CHECK (economy IN ('both', 'platinum', 'ducats'))
);
INSERT INTO settings (id) VALUES (1);

CREATE TABLE hidden_item (
    item_path TEXT PRIMARY KEY
) WITHOUT ROWID;

-- Replaces building.txt: the player's value wins over the synced one until cleared.
CREATE TABLE correction (
    item_path TEXT NOT NULL,
    field TEXT NOT NULL CHECK (field IN ('owned', 'building', 'mastered')),
    value INTEGER NOT NULL CHECK (value >= 0 AND (field <> 'mastered' OR value IN (0, 1))),
    note TEXT,
    set_at INTEGER NOT NULL,
    PRIMARY KEY (item_path, field)
) WITHOUT ROWID;

-- One row per TennoScope sync, written in-process right after TennoScope's own commit from the
-- same decoded response, in one transaction: a snapshot is complete or absent, never mixed.
-- `sync_id` is the planner's own opaque key (a retry with it is a no-op); `audit_rowid` is
-- TennoScope's snapshot_audit id, kept as provenance only and never joined against. Item paths are
-- interned so 300 snapshots of ~2,300 rows stay a few MB.
CREATE TABLE snapshot (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sync_id TEXT NOT NULL UNIQUE CHECK (length(trim(sync_id)) > 0),
    audit_rowid INTEGER,
    observed_at INTEGER NOT NULL,
    game_build TEXT NOT NULL,
    source TEXT NOT NULL,
    item_count INTEGER NOT NULL CHECK (item_count >= 0)
);
-- Snapshots are ordered by (observed_at, sync_id), never by insertion: a retry must land in the
-- same place whichever sync was written first.
CREATE INDEX snapshot_by_time ON snapshot (observed_at, sync_id);

-- Interned as immutable (item id, name, category) triples: a later sync that renames or
-- recategorises an item gets a new triple, so older snapshots keep reading what they recorded.
CREATE TABLE item (
    id INTEGER PRIMARY KEY,
    item_id TEXT NOT NULL,
    name TEXT NOT NULL,
    category TEXT NOT NULL,
    UNIQUE (item_id, name, category)
);

CREATE TABLE snapshot_row (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot (id) ON DELETE CASCADE,
    item INTEGER NOT NULL REFERENCES item (id),
    quantity INTEGER NOT NULL CHECK (quantity >= 0),
    mastered INTEGER NOT NULL CHECK (mastered IN (0, 1)),
    rank INTEGER CHECK (rank IS NULL OR rank >= 0),
    max_rank INTEGER CHECK (max_rank IS NULL OR max_rank >= 0),
    equipped INTEGER CHECK (equipped IS NULL OR equipped >= 0),
    pending INTEGER CHECK (pending IS NULL OR pending >= 0),
    PRIMARY KEY (snapshot_id, item)
) WITHOUT ROWID;
