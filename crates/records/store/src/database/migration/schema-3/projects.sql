-- One row per Project: a Project Id and an optional Remote URL, a label stored as typed and never
-- checked. Project Scope refers to the id, which never changes.
CREATE TABLE projects (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 64),
    remote_url TEXT
);
CREATE TRIGGER project_identity_immutable
BEFORE UPDATE OF id ON projects
BEGIN SELECT RAISE(ABORT, 'Project Id is immutable'); END;
