CREATE TABLE workspaces (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    root TEXT UNIQUE NOT NULL
);
CREATE TRIGGER workspace_identity_immutable
BEFORE UPDATE OF id, root ON workspaces
BEGIN SELECT RAISE(ABORT, 'Workspace ID and root are immutable'); END;
