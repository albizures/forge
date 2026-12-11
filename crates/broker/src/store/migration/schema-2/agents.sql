CREATE TABLE agents (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    -- Whether it does not hold its Name yet, as it is a hidden Child that is to replace the Agent
    -- that does.
    reserved INTEGER NOT NULL DEFAULT 0 CHECK (reserved IN (0, 1)),
    retired_at INTEGER,
    -- The Principal of the Identity Token it is bound to, for good.
    principal TEXT UNIQUE,
    CHECK (retired_at IS NULL OR NOT reserved)
) STRICT;

-- A Name is held by one Agent until it is Retired, and reserved by one at most.
CREATE UNIQUE INDEX agents_hold_names ON agents (name) WHERE retired_at IS NULL AND NOT reserved;
CREATE UNIQUE INDEX agents_reserve_names ON agents (name) WHERE reserved;

-- One row per period in which a Session acted as an Agent. A token-bound Agent has one, of the
-- vendor `token`, whose session ID is its Principal.
CREATE TABLE sessions (
    id INTEGER PRIMARY KEY,
    agent_id TEXT NOT NULL REFERENCES agents (id),
    vendor TEXT NOT NULL CHECK (vendor IN ('claude', 'pi', 'token')),
    session_id TEXT NOT NULL,
    directory TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    -- The herdr it says it runs in, and what that herdr showed of it last.
    herdr_socket TEXT,
    sighted_at INTEGER,
    pane TEXT,
    herdr_state TEXT CHECK (herdr_state IN
        ('idle', 'working', 'blocked', 'done', 'unknown', 'unrecognized')),
    -- Since when that herdr has not shown it, and when that was found to mean that it Ended. A
    -- sighting or a command of the Session clears both.
    absent_since INTEGER,
    stopped_at INTEGER,
    -- When the period closed, which does not say that the Session Ended.
    closed_at INTEGER,
    how_began TEXT NOT NULL CHECK (how_began IN ('register', 'continue', 'replace', 'spawn')),
    how_closed TEXT CHECK (how_closed IN ('displaced', 'moved', 'retired')),
    CHECK ((closed_at IS NULL) = (how_closed IS NULL)),
    CHECK (sighted_at IS NULL OR herdr_socket IS NOT NULL),
    -- Neither is known if it was in several panes.
    CHECK ((pane IS NULL) = (herdr_state IS NULL)),
    CHECK (pane IS NULL OR sighted_at IS NOT NULL),
    CHECK (absent_since IS NULL OR sighted_at IS NOT NULL),
    CHECK (stopped_at IS NULL OR absent_since IS NOT NULL)
) STRICT;

-- A vendor and session ID belong to at most one Agent at a time.
CREATE UNIQUE INDEX sessions_act_as_one_agent ON sessions (vendor, session_id)
    WHERE closed_at IS NULL;

-- An Agent has at most one current Session.
CREATE UNIQUE INDEX agents_have_one_current_session ON sessions (agent_id)
    WHERE closed_at IS NULL;
