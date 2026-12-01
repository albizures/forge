-- One row per Spawn.
CREATE TABLE spawns (
    id TEXT PRIMARY KEY NOT NULL,
    child TEXT NOT NULL UNIQUE REFERENCES agents (id),
    -- The period in which the chosen Session acts as the Child.
    session INTEGER NOT NULL UNIQUE REFERENCES sessions (id),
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
    -- Where it was launched, once herdr has opened the tab.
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
    CHECK ((parent IS NULL) = (parent_session IS NULL)),
    CHECK ((parent IS NULL) = (instructions IS NOT NULL)),
    CHECK ((parent IS NULL) = (message IS NULL)),
    CHECK ((tab IS NULL) = (pane IS NULL)),
    CHECK ((result IS NULL) = (result_at IS NULL)),
    CHECK (result IS NULL OR shown_at IS NOT NULL)
) STRICT;

CREATE TRIGGER started_is_final
BEFORE UPDATE OF result ON spawns WHEN old.result = 'started' AND new.result IS NOT 'started'
BEGIN
    SELECT raise(ABORT, 'a Spawn that is started stays so');
END;
