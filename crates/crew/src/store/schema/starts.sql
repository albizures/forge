-- Every Start: what a Caller asked for, its State and where its Agent runs. No token, prompt,
-- Instructions or key is ever stored.
CREATE TABLE starts (
    -- The number in the Start id `s<n>`.
    number INTEGER PRIMARY KEY NOT NULL CHECK (number > 0),
    -- The CLI's key for the request, so that a retry finds the same Start.
    request_key TEXT NOT NULL UNIQUE,
    principal TEXT NOT NULL REFERENCES principals (principal),
    kind TEXT NOT NULL CHECK (kind IN ('claude', 'pi')),
    label TEXT NOT NULL,
    terminal TEXT NOT NULL CHECK (terminal IN ('herdr', 'headless')),
    -- The Workshop's name, or none for no Isolation.
    workshop TEXT,
    working_folder TEXT NOT NULL,
    -- The native flags, as a JSON array of strings.
    native_flags TEXT NOT NULL,
    -- The account folder, or none for the Kind's default.
    account_folder TEXT,
    -- Who asked: the Operator, a host agent crew did not start, or an Agent crew started.
    caller TEXT NOT NULL CHECK (caller IN ('operator', 'host-agent', 'agent')),
    -- A host agent's vendor Session id, when its environment gave one.
    caller_session TEXT,
    -- Whether a host agent sent a token crew could not check.
    caller_unchecked_token INTEGER NOT NULL DEFAULT 0 CHECK (caller_unchecked_token IN (0, 1)),
    -- The Parent: the calling Agent's Principal and its own Start.
    parent_principal TEXT,
    parent_start INTEGER REFERENCES starts (number),
    state TEXT NOT NULL
        CHECK (state IN ('reserved', 'started', 'uncertain', 'failed', 'stopped', 'ended')),
    reason TEXT,
    -- Times in milliseconds since the Unix epoch.
    reserved_at INTEGER NOT NULL,
    settled_at INTEGER,
    ended_at INTEGER,
    stopped_at INTEGER,
    -- The Place handle, filled in as the launch learns it.
    herdr_socket TEXT,
    herdr_workspace TEXT,
    herdr_tab TEXT,
    herdr_pane TEXT,
    process_group INTEGER,
    process_started TEXT,
    workshop_group INTEGER,
    workshop_started TEXT,
    workshop_program TEXT,
    project_folder TEXT,
    CHECK ((caller = 'agent') = (parent_principal IS NOT NULL AND parent_start IS NOT NULL)),
    CHECK (caller = 'host-agent' OR (caller_session IS NULL AND caller_unchecked_token = 0))
) STRICT;

-- Makes the check that a Label names one Running Agent fast.
CREATE INDEX starts_by_label_and_state ON starts (label, state);
