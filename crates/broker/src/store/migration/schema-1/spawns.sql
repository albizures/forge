-- One row per Spawn.
CREATE TABLE spawns (
    id TEXT PRIMARY KEY NOT NULL,
    -- A digest of everything that was asked.
    asked TEXT NOT NULL,
    child TEXT NOT NULL UNIQUE REFERENCES agents (id),
    -- The period in which the chosen Session acts as the Child.
    session INTEGER NOT NULL UNIQUE REFERENCES sessions (id),
    -- The Agent that is Retired once the Child is no longer hidden.
    replaces TEXT REFERENCES agents (id),
    -- The Agent that is the Parent, as which Session; neither if the Operator is.
    parent TEXT REFERENCES agents (id),
    parent_session INTEGER REFERENCES sessions (id),
    vendor TEXT NOT NULL CHECK (vendor IN ('claude', 'pi')),
    directory TEXT NOT NULL,
    -- The native arguments, as a JSON array.
    arguments TEXT NOT NULL CHECK (json_type(arguments) = 'array'),
    account TEXT NOT NULL,
    herdr_socket TEXT NOT NULL,
    workspace TEXT NOT NULL,
    -- Where it was to start, once herdr has opened the tab.
    tab TEXT,
    pane TEXT,
    -- The Instructions: a Message, or what the Operator gave.
    message TEXT UNIQUE REFERENCES messages (id),
    instructions TEXT CHECK (length(CAST(instructions AS BLOB)) BETWEEN 1 AND 16384),
    began_at INTEGER NOT NULL,
    -- Since when the Child is no longer hidden.
    shown_at INTEGER,
    -- None until it is known or given up on. Uncertain may become started, never the reverse.
    result TEXT CHECK (result IN ('started', 'uncertain')),
    result_at INTEGER,
    -- Why it became uncertain. Kept if it is started after all.
    why TEXT CHECK (why IN
        ('lost', 'unclear', 'blocked', 'gone', 'idle', 'unseen', 'interrupted')),
    CHECK ((parent IS NULL) = (parent_session IS NULL)),
    CHECK ((parent IS NULL) = (instructions IS NOT NULL)),
    CHECK ((parent IS NULL) = (message IS NULL)),
    CHECK ((tab IS NULL) = (pane IS NULL)),
    CHECK ((result IS NULL) = (result_at IS NULL)),
    CHECK (result IS NULL OR shown_at IS NOT NULL),
    CHECK (result IS NOT 'uncertain' OR why IS NOT NULL),
    CHECK (why IS NULL OR result IS NOT NULL)
) STRICT;

CREATE TRIGGER started_is_final
BEFORE UPDATE OF result ON spawns WHEN old.result = 'started' AND new.result IS NOT 'started'
BEGIN
    SELECT raise(ABORT, 'a Spawn that is started stays so');
END;

-- What an attempt that comes again is told of a Spawn that failed. Nothing else is left of it: not
-- its Instructions, nor its native arguments.
CREATE TABLE failed_spawns (
    id TEXT PRIMARY KEY NOT NULL,
    asked TEXT NOT NULL,
    name TEXT NOT NULL,
    -- Whether it was to replace the Agent that holds the Name.
    replaces INTEGER NOT NULL CHECK (replaces IN (0, 1)),
    parent TEXT REFERENCES agents (id),
    vendor TEXT NOT NULL CHECK (vendor IN ('claude', 'pi')),
    directory TEXT NOT NULL,
    herdr_socket TEXT NOT NULL,
    workspace TEXT NOT NULL,
    failed_at INTEGER NOT NULL,
    because TEXT NOT NULL,
    -- The tab, if one was opened, and what became of it.
    tab TEXT,
    pane TEXT,
    tab_is TEXT CHECK (tab_is IN ('closed', 'open', 'unknown')),
    CHECK ((tab IS NULL) = (pane IS NULL)),
    CHECK ((tab IS NULL) = (tab_is IS NULL))
) STRICT;
