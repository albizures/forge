-- One row per Workspace on this machine. Roots are canonical absolute paths, and no root lies
-- inside another; the daemon checks that in the transaction that adds one.
CREATE TABLE workspaces (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 64),
    root TEXT NOT NULL UNIQUE CHECK (substr(root, 1, 1) = '/')
) STRICT;
