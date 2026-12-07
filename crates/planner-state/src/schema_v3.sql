-- Planner state, version 3: the duo partner's needed parts (F16). The partner's file carries item
-- paths only, so nothing here identifies the partner. No `duo_partner` row means no partner; a
-- row with no parts means a partner who needs nothing.
CREATE TABLE duo_partner (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    imported_at INTEGER NOT NULL
);
CREATE TABLE duo_partner_part (
    item_path TEXT PRIMARY KEY NOT NULL
);
