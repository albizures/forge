-- One row per registration that was accepted, with what its Session was told, so that an attempt
-- that comes again is told the same and changes nothing.
CREATE TABLE registrations (
    id TEXT PRIMARY KEY NOT NULL,
    vendor TEXT NOT NULL CHECK (vendor IN ('claude', 'pi', 'token')),
    session_id TEXT NOT NULL,
    directory TEXT NOT NULL,
    wanted TEXT NOT NULL CHECK (wanted IN ('new', 'continue', 'replace')),
    wanted_name TEXT,
    name TEXT NOT NULL,
    change TEXT NOT NULL CHECK (change IN ('already', 'new', 'continued', 'replaced')),
    -- The Name of the Agent that the Session acted as before.
    left_name TEXT,
    -- The period of the Session that lost the Name, which is closed, and whether it appeared to run.
    previous INTEGER REFERENCES sessions (id),
    previous_running TEXT CHECK (previous_running IN ('unknown', 'shown', 'not_found')),
    CHECK (wanted = 'new' OR wanted_name IS NOT NULL),
    CHECK ((previous IS NULL) = (previous_running IS NULL)),
    CHECK (previous IS NULL OR change IN ('continued', 'replaced'))
) STRICT;
