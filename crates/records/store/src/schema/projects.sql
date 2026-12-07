-- slug is the immutable persistence reference that Project Scope refers to;
-- workspace_id/local_slug is the operator-facing routing identity.
CREATE TABLE projects (
    slug TEXT PRIMARY KEY NOT NULL,
    registered_folder TEXT UNIQUE NOT NULL,
    origin_url TEXT NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    local_slug TEXT NOT NULL
);
CREATE UNIQUE INDEX workspace_project_slugs ON projects(workspace_id, local_slug);
CREATE TRIGGER project_identity_immutable
BEFORE UPDATE OF slug, registered_folder, workspace_id, local_slug ON projects
BEGIN SELECT RAISE(ABORT, 'Project identity, root and Workspace are immutable'); END;
CREATE TRIGGER project_ownership_required
BEFORE INSERT ON projects
WHEN NEW.workspace_id IS NULL OR NEW.local_slug IS NULL OR length(trim(NEW.local_slug)) = 0
BEGIN SELECT RAISE(ABORT, 'Project requires Workspace ownership and a local slug'); END;
