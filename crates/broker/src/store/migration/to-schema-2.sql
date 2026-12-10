-- Schema 1 to 2: trusted Issuers and Blocked Principals, an Agent's Principal, and Sessions and
-- registrations of the `token` kind. Tables that gain a column or a wider check are rebuilt, since
-- SQLite cannot change a check in place; their indexes go with them and are made again.

CREATE TABLE new_agents (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    reserved INTEGER NOT NULL DEFAULT 0 CHECK (reserved IN (0, 1)),
    retired_at INTEGER,
    principal TEXT UNIQUE,
    CHECK (retired_at IS NULL OR NOT reserved)
) STRICT;
INSERT INTO new_agents (id, name, reserved, retired_at)
    SELECT id, name, reserved, retired_at FROM agents;
DROP TABLE agents;
ALTER TABLE new_agents RENAME TO agents;
CREATE UNIQUE INDEX agents_hold_names ON agents (name) WHERE retired_at IS NULL AND NOT reserved;
CREATE UNIQUE INDEX agents_reserve_names ON agents (name) WHERE reserved;

CREATE TABLE new_sessions (
    id INTEGER PRIMARY KEY,
    agent_id TEXT NOT NULL REFERENCES agents (id),
    vendor TEXT NOT NULL CHECK (vendor IN ('claude', 'pi', 'token')),
    session_id TEXT NOT NULL,
    directory TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    herdr_socket TEXT,
    sighted_at INTEGER,
    pane TEXT,
    herdr_state TEXT CHECK (herdr_state IN
        ('idle', 'working', 'blocked', 'done', 'unknown', 'unrecognized')),
    absent_since INTEGER,
    stopped_at INTEGER,
    closed_at INTEGER,
    how_began TEXT NOT NULL CHECK (how_began IN ('register', 'continue', 'replace', 'spawn')),
    how_closed TEXT CHECK (how_closed IN ('displaced', 'moved', 'retired')),
    CHECK ((closed_at IS NULL) = (how_closed IS NULL)),
    CHECK (sighted_at IS NULL OR herdr_socket IS NOT NULL),
    CHECK ((pane IS NULL) = (herdr_state IS NULL)),
    CHECK (pane IS NULL OR sighted_at IS NOT NULL),
    CHECK (absent_since IS NULL OR sighted_at IS NOT NULL),
    CHECK (stopped_at IS NULL OR absent_since IS NOT NULL)
) STRICT;
INSERT INTO new_sessions SELECT * FROM sessions;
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
    previous_running TEXT CHECK (previous_running IN ('unknown', 'shown', 'not_found')),
    CHECK (wanted = 'new' OR wanted_name IS NOT NULL),
    CHECK ((previous IS NULL) = (previous_running IS NULL)),
    CHECK (previous IS NULL OR change IN ('continued', 'replaced'))
) STRICT;
INSERT INTO new_registrations SELECT * FROM registrations;
DROP TABLE registrations;
ALTER TABLE new_registrations RENAME TO registrations;

CREATE TABLE issuers (
    key TEXT PRIMARY KEY NOT NULL,
    key_id TEXT NOT NULL UNIQUE,
    nickname TEXT UNIQUE,
    added_at INTEGER NOT NULL
) STRICT;

CREATE TABLE blocked_principals (
    principal TEXT PRIMARY KEY NOT NULL,
    blocked_at INTEGER NOT NULL
) STRICT;
