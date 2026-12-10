-- The Issuers whose Identity Tokens the broker accepts.
CREATE TABLE issuers (
    -- PASERK `k4.public`.
    key TEXT PRIMARY KEY NOT NULL,
    -- PASERK `k4.pid`, which a token's footer names.
    key_id TEXT NOT NULL UNIQUE,
    nickname TEXT UNIQUE,
    added_at INTEGER NOT NULL
) STRICT;

-- The Principals whose tokens are refused.
CREATE TABLE blocked_principals (
    principal TEXT PRIMARY KEY NOT NULL,
    blocked_at INTEGER NOT NULL
) STRICT;
