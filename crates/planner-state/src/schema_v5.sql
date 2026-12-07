-- Planner state, version 5: the week F14's reset checklist marks tasks done from.
--
-- One JSON document per sync (`warframe_domain::WeeklyProgress`), NULL when the sync carried
-- none of it and for every snapshot from before this version: both read as unknown. A document
-- rather than tables because the checklist is its only reader and always takes it whole. It
-- holds a sortie id and an Archon Hunt id from the worldstate, counts, flags and expiry times,
-- and nothing about a player.
ALTER TABLE snapshot_account ADD COLUMN weekly TEXT;
