-- One row per Workspace: its Workspace Id and nothing else. The id never changes.
CREATE TABLE workspaces (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 64)
);
CREATE TRIGGER workspace_identity_immutable
BEFORE UPDATE OF id ON workspaces
BEGIN SELECT RAISE(ABORT, 'Workspace Id is immutable'); END;
