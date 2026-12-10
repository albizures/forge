-- Every Principal crew has issued a token for, so that a later Start may reuse it.
CREATE TABLE principals (
    -- A canonical lowercase UUIDv4.
    principal TEXT PRIMARY KEY NOT NULL,
    -- When it was first issued, in milliseconds since the Unix epoch.
    issued INTEGER NOT NULL
) STRICT;
