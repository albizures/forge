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

-- herdr leaves. Sessions forget where herdr showed them and whether they were found to have Ended,
-- and registrations what herdr showed of the Session that lost its Name. The tables are rebuilt,
-- since the columns are in checks, and their indexes are made again.
CREATE TABLE new_sessions (
    id INTEGER PRIMARY KEY,
    agent_id TEXT NOT NULL REFERENCES agents (id),
    vendor TEXT NOT NULL CHECK (vendor IN ('claude', 'pi', 'token')),
    session_id TEXT NOT NULL,
    directory TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    closed_at INTEGER,
    how_began TEXT NOT NULL CHECK (how_began IN ('register', 'continue', 'replace', 'spawn')),
    how_closed TEXT CHECK (how_closed IN ('displaced', 'moved', 'retired')),
    CHECK ((closed_at IS NULL) = (how_closed IS NULL))
) STRICT;
INSERT INTO new_sessions (id, agent_id, vendor, session_id, directory, started_at, last_seen_at,
                          closed_at, how_began, how_closed)
    SELECT id, agent_id, vendor, session_id, directory, started_at, last_seen_at, closed_at,
           how_began, how_closed
    FROM sessions;
DROP TABLE sessions;
ALTER TABLE new_sessions RENAME TO sessions;
CREATE UNIQUE INDEX sessions_act_as_one_agent ON sessions (vendor, session_id)
    WHERE closed_at IS NULL;
CREATE UNIQUE INDEX agents_have_one_current_session ON sessions (agent_id)
    WHERE closed_at IS NULL;

CREATE TABLE new_registrations (
    id TEXT PRIMARY KEY NOT NULL,
    vendor TEXT NOT NULL CHECK (vendor IN ('claude', 'pi', 'token')),
    session_id TEXT NOT NULL,
    directory TEXT NOT NULL,
    wanted TEXT NOT NULL CHECK (wanted IN ('new', 'continue', 'replace')),
    wanted_name TEXT,
    name TEXT NOT NULL,
    change TEXT NOT NULL CHECK (change IN ('already', 'new', 'continued', 'replaced')),
    left_name TEXT,
    previous INTEGER REFERENCES sessions (id),
    CHECK (wanted = 'new' OR wanted_name IS NOT NULL),
    CHECK (previous IS NULL OR change IN ('continued', 'replaced'))
) STRICT;
INSERT INTO new_registrations (id, vendor, session_id, directory, wanted, wanted_name, name,
                               change, left_name, previous)
    SELECT id, vendor, session_id, directory, wanted, wanted_name, name, change, left_name,
           previous
    FROM registrations;
DROP TABLE registrations;
ALTER TABLE new_registrations RENAME TO registrations;

-- Agent is renamed Participant. The table of a Conversation's Participants gives up its name
-- first. Renaming changes every reference to a table or column, in other tables and in triggers
-- too; indexes keep their names, so those that name an Agent are made again.
ALTER TABLE participants RENAME TO conversation_participants;
ALTER TABLE conversation_participants RENAME COLUMN agent_id TO participant_id;
ALTER TABLE recipients RENAME COLUMN agent_id TO participant_id;
ALTER TABLE sessions RENAME COLUMN agent_id TO participant_id;
ALTER TABLE agents RENAME TO participants;
DROP INDEX participants_by_agent;
CREATE INDEX conversation_participants_by_participant
    ON conversation_participants (participant_id);
DROP INDEX agents_hold_names;
CREATE UNIQUE INDEX participants_hold_names ON participants (name) WHERE retired_at IS NULL;
DROP INDEX sessions_act_as_one_agent;
CREATE UNIQUE INDEX sessions_act_as_one_participant ON sessions (vendor, session_id)
    WHERE closed_at IS NULL;
DROP INDEX agents_have_one_current_session;
CREATE UNIQUE INDEX participants_have_one_current_session ON sessions (participant_id)
    WHERE closed_at IS NULL;

DROP TABLE temp.migrated;
