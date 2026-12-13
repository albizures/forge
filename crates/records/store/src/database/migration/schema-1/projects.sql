-- One row per Project: a Slug in one Workspace, and an optional Remote URL, a label stored as
-- typed and never checked. The Workspace and Slug are the Project's identity, which Project
-- Scope refers to, and never change.
CREATE TABLE projects (
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    slug TEXT NOT NULL CHECK (length(slug) BETWEEN 1 AND 64),
    remote_url TEXT,
    PRIMARY KEY (workspace_id, slug)
);
CREATE TRIGGER project_identity_immutable
BEFORE UPDATE OF workspace_id, slug ON projects
BEGIN SELECT RAISE(ABORT, 'Project Workspace and Slug are immutable'); END;
