-- Schema 2 to 3, the removal release: one step that each removal adds its part to, in order.

-- When this migration ran, in milliseconds since the Unix epoch, so that every part uses one time.
CREATE TEMP TABLE migrated (at INTEGER NOT NULL);
INSERT INTO temp.migrated
    VALUES (CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER));

-- Spawn leaves. A Child still reserving a Name is Retired now, as any Agent is: the period of its
-- Session closes, and the Agent that holds the Name keeps it. Sessions begun by Spawn stay as
-- history.
UPDATE sessions SET closed_at = (SELECT at FROM temp.migrated), how_closed = 'retired'
    WHERE closed_at IS NULL AND agent_id IN (SELECT id FROM agents WHERE reserved);

CREATE TABLE new_agents (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    retired_at INTEGER,
    principal TEXT UNIQUE
) STRICT;
INSERT INTO new_agents (id, name, retired_at, principal)
    SELECT id, name, iif(reserved, (SELECT at FROM temp.migrated), retired_at), principal
    FROM agents;
DROP TABLE agents;
ALTER TABLE new_agents RENAME TO agents;
CREATE UNIQUE INDEX agents_hold_names ON agents (name) WHERE retired_at IS NULL;

DROP TABLE failed_spawns;
DROP TABLE spawns;

DROP TABLE temp.migrated;
