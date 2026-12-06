-- Planner state, version 4: F13's trade ledger and the player's own rate for a farm run.
--
-- The ledger holds what the player traded and nothing about whom with: no column exists for a
-- counterpart's name or id. Each trade is keyed by the session's UTC start and the dialog's log
-- offset, so re-reading EE.log after a restart is an INSERT OR IGNORE.
ALTER TABLE settings ADD COLUMN buy_plat_per_run REAL
    CHECK (buy_plat_per_run IS NULL OR buy_plat_per_run >= 0);

CREATE TABLE trade (
    id INTEGER PRIMARY KEY,
    trade_key TEXT NOT NULL UNIQUE CHECK (length(trade_key) > 0),
    observed_unix INTEGER NOT NULL,
    platinum_delta INTEGER NOT NULL
);

CREATE TABLE trade_line (
    trade_id INTEGER NOT NULL REFERENCES trade (id) ON DELETE CASCADE,
    side TEXT NOT NULL CHECK (side IN ('offered', 'received')),
    position INTEGER NOT NULL CHECK (position >= 0),
    item_path TEXT NOT NULL CHECK (item_path LIKE '/Lotus/%'),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    PRIMARY KEY (trade_id, side, position)
);
