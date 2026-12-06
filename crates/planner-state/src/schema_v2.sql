-- Planner state, version 2: F2's account fields, per snapshot, while upstream's database does
-- not hold them (coordinator decision, option B). A snapshot from before this version has no
-- `snapshot_account` row and reads as "all unknown".
--
-- Three states are kept apart everywhere: NULL is unknown (the sync did not say), zero is zero,
-- and a section whose `*_known` flag is 1 with no child rows is known to be empty.
CREATE TABLE snapshot_account (
    snapshot_id INTEGER PRIMARY KEY REFERENCES snapshot (id) ON DELETE CASCADE,
    mastery_rank INTEGER CHECK (mastery_rank IS NULL OR mastery_rank >= 0),
    credits INTEGER CHECK (credits IS NULL OR credits >= 0),
    platinum INTEGER CHECK (platinum IS NULL OR platinum >= 0),
    platinum_free INTEGER CHECK (platinum_free IS NULL OR platinum_free >= 0),
    endo INTEGER CHECK (endo IS NULL OR endo >= 0),
    regal_aya INTEGER CHECK (regal_aya IS NULL OR regal_aya >= 0),
    helminth_xp INTEGER CHECK (helminth_xp IS NULL OR (helminth_known = 1 AND helminth_xp >= 0)),
    syndicates_known INTEGER NOT NULL CHECK (syndicates_known IN (0, 1)),
    daily_standing_known INTEGER NOT NULL CHECK (daily_standing_known IN (0, 1)),
    nodes_known INTEGER NOT NULL CHECK (nodes_known IN (0, 1)),
    junctions_known INTEGER NOT NULL CHECK (junctions_known IN (0, 1)),
    intrinsics_known INTEGER NOT NULL CHECK (intrinsics_known IN (0, 1)),
    helminth_known INTEGER NOT NULL CHECK (helminth_known IN (0, 1)),
    -- Each Helminth member is unknown on its own: {XP: 3} says nothing about what is subsumed.
    helminth_subsumed_known INTEGER NOT NULL
        CHECK (helminth_subsumed_known IN (0, 1) AND helminth_subsumed_known <= helminth_known),
    helminth_resources_known INTEGER NOT NULL
        CHECK (helminth_resources_known IN (0, 1) AND helminth_resources_known <= helminth_known),
    foundry_known INTEGER NOT NULL CHECK (foundry_known IN (0, 1)),
    affinity_known INTEGER NOT NULL CHECK (affinity_known IN (0, 1)),
    rivens_known INTEGER NOT NULL CHECK (rivens_known IN (0, 1)),
    quests_known INTEGER NOT NULL CHECK (quests_known IN (0, 1)),
    nemesis_known INTEGER NOT NULL CHECK (nemesis_known IN (0, 1)),
    incarnon_evolution_known INTEGER NOT NULL CHECK (incarnon_evolution_known IN (0, 1)),
    incarnon_installed_known INTEGER NOT NULL CHECK (incarnon_installed_known IN (0, 1)),
    shards_known INTEGER NOT NULL CHECK (shards_known IN (0, 1))
);

CREATE TABLE snapshot_standing (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    tag TEXT NOT NULL,
    standing INTEGER NOT NULL,
    title INTEGER,
    PRIMARY KEY (snapshot_id, tag)
) WITHOUT ROWID;

CREATE TABLE snapshot_daily_standing (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    remaining INTEGER NOT NULL,
    PRIMARY KEY (snapshot_id, key)
) WITHOUT ROWID;

-- Star chart nodes and junctions share a shape: a junction's Steel Path win pays its own mastery.
CREATE TABLE snapshot_node (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    junction INTEGER NOT NULL CHECK (junction IN (0, 1)),
    tag TEXT NOT NULL,
    completes INTEGER NOT NULL CHECK (completes >= 0),
    steel_path INTEGER CHECK (steel_path IS NULL OR steel_path IN (0, 1)),
    PRIMARY KEY (snapshot_id, junction, tag)
) WITHOUT ROWID;

CREATE TABLE snapshot_intrinsic (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    points INTEGER NOT NULL CHECK (points >= 0),
    PRIMARY KEY (snapshot_id, key)
) WITHOUT ROWID;

CREATE TABLE snapshot_helminth_subsumed (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    item_path TEXT NOT NULL,
    PRIMARY KEY (snapshot_id, item_path)
) WITHOUT ROWID;

CREATE TABLE snapshot_helminth_resource (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    amount INTEGER NOT NULL CHECK (amount >= 0),
    PRIMARY KEY (snapshot_id, key)
) WITHOUT ROWID;

-- Several copies of one recipe can build at once, so builds are keyed by their order in the sync.
CREATE TABLE snapshot_foundry_build (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    recipe TEXT NOT NULL,
    completes_at_ms INTEGER,
    PRIMARY KEY (snapshot_id, ordinal)
) WITHOUT ROWID;

-- Each item's affinity from XPInfo, an input to F11's mastery total (coordinator decision,
-- option b). Gear XP lives only here, never in tennoscope.sqlite3 (review note 4).
CREATE TABLE snapshot_affinity (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    item_path TEXT NOT NULL,
    affinity INTEGER NOT NULL CHECK (affinity >= 0),
    PRIMARY KEY (snapshot_id, item_path)
) WITHOUT ROWID;

-- The player's own rivens, parsed fields only: no instance id, never the raw fingerprint. A veiled
-- riven has no level or rerolls yet, which is unknown, not zero.
CREATE TABLE snapshot_riven (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    item_path TEXT NOT NULL,
    compat TEXT,
    level INTEGER CHECK (level IS NULL OR level >= 0),
    rerolls INTEGER CHECK (rerolls IS NULL OR rerolls >= 0),
    PRIMARY KEY (snapshot_id, ordinal)
) WITHOUT ROWID;

CREATE TABLE snapshot_riven_stat (
    snapshot_id INTEGER NOT NULL,
    riven INTEGER NOT NULL,
    curse INTEGER NOT NULL CHECK (curse IN (0, 1)),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    tag TEXT NOT NULL,
    value INTEGER NOT NULL,
    PRIMARY KEY (snapshot_id, riven, curse, ordinal),
    FOREIGN KEY (snapshot_id, riven) REFERENCES snapshot_riven (snapshot_id, ordinal)
        ON DELETE CASCADE
) WITHOUT ROWID;

-- F11's sections (coordinator decision): quest completion, Kuva/Tenet/Coda innate buffs, Incarnon
-- evolution and installed adapters, and Archon shards in Warframes. A NULL value inside a known
-- section is one unreadable entry: the entry is kept, its value is unknown.
CREATE TABLE snapshot_quest (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    completed INTEGER CHECK (completed IS NULL OR completed IN (0, 1)),
    PRIMARY KEY (snapshot_id, key)
) WITHOUT ROWID;

CREATE TABLE snapshot_nemesis_weapon (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    item_path TEXT NOT NULL,
    element TEXT,
    value INTEGER CHECK (value IS NULL OR value >= 0),
    PRIMARY KEY (snapshot_id, ordinal)
) WITHOUT ROWID;

CREATE TABLE snapshot_incarnon_evolution (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    item_path TEXT NOT NULL,
    rank INTEGER CHECK (rank IS NULL OR rank >= 0),
    PRIMARY KEY (snapshot_id, item_path)
) WITHOUT ROWID;

-- One row per held weapon path: installed, not installed, or unknown (Features unreadable).
CREATE TABLE snapshot_incarnon_installed (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    item_path TEXT NOT NULL,
    installed INTEGER CHECK (installed IS NULL OR installed IN (0, 1)),
    PRIMARY KEY (snapshot_id, item_path)
) WITHOUT ROWID;

CREATE TABLE snapshot_archon_shard (
    snapshot_id INTEGER NOT NULL REFERENCES snapshot_account (snapshot_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    suit TEXT NOT NULL,
    color TEXT,
    upgrade TEXT,
    PRIMARY KEY (snapshot_id, ordinal)
) WITHOUT ROWID;
