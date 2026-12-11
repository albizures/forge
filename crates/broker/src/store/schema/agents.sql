CREATE TABLE agents (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    retired_at INTEGER,
    -- The Principal of the Identity Token it is bound to, for good.
    principal TEXT UNIQUE
) STRICT;

-- A Name is held by one Agent until it is Retired.
CREATE UNIQUE INDEX agents_hold_names ON agents (name) WHERE retired_at IS NULL;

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
    -- When the period closed, which does not say that the Session stopped running.
    closed_at INTEGER,
    -- 'spawn' is history: no Session begins so any more.
    how_began TEXT NOT NULL CHECK (how_began IN ('register', 'continue', 'replace', 'spawn')),
    how_closed TEXT CHECK (how_closed IN ('displaced', 'moved', 'retired')),
    CHECK ((closed_at IS NULL) = (how_closed IS NULL))
) STRICT;

-- A vendor and session ID belong to at most one Agent at a time.
CREATE UNIQUE INDEX sessions_act_as_one_agent ON sessions (vendor, session_id)
    WHERE closed_at IS NULL;

-- An Agent has at most one current Session.
CREATE UNIQUE INDEX agents_have_one_current_session ON sessions (agent_id)
    WHERE closed_at IS NULL;
