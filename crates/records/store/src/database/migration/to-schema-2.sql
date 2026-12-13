-- One board per Profile: Workspaces go, and a Project's Slug becomes its Project Id.
-- The step's check has refused the same Slug in two Workspaces, so every new id is unique: two
-- Projects are never made one.
CREATE TABLE new_projects (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 64),
    remote_url TEXT
);
INSERT INTO new_projects (id, remote_url) SELECT slug, remote_url FROM projects;

CREATE TABLE new_records (
    id INTEGER PRIMARY KEY NOT NULL,
    record_type TEXT NOT NULL CHECK (record_type IN ('generic', 'spec', 'task', 'wayfinder', 'grilling', 'initiative')),
    body TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'in_progress', 'done')),
    completion_resolution TEXT,
    -- A Task's Checkout: where its work happens, as opaque data. Both or neither, Tasks only.
    checkout_machine TEXT CHECK (checkout_machine IS NULL OR trim(checkout_machine) != ''),
    checkout_path TEXT CHECK (checkout_path IS NULL OR checkout_path != ''),
    CHECK ((checkout_machine IS NULL) = (checkout_path IS NULL)),
    CHECK (checkout_machine IS NULL OR record_type = 'task')
);
INSERT INTO new_records (id, record_type, body, status, completion_resolution, checkout_machine,
                         checkout_path)
    SELECT id, record_type, body, status, completion_resolution, checkout_machine, checkout_path
    FROM records;

CREATE TABLE new_record_projects (
    record_id INTEGER NOT NULL REFERENCES records(id),
    project_id TEXT NOT NULL REFERENCES projects(id),
    PRIMARY KEY (record_id, project_id)
);
INSERT INTO new_record_projects (record_id, project_id)
    SELECT record_id, project_slug FROM record_projects;

-- The other triggers go with their tables.
DROP TRIGGER record_relationship_workspace;
DROP TABLE record_projects;
DROP TABLE records;
DROP TABLE projects;
DROP TABLE workspaces;
ALTER TABLE new_projects RENAME TO projects;
ALTER TABLE new_records RENAME TO records;
ALTER TABLE new_record_projects RENAME TO record_projects;

CREATE TRIGGER project_identity_immutable
BEFORE UPDATE OF id ON projects
BEGIN SELECT RAISE(ABORT, 'Project Id is immutable'); END;
CREATE TRIGGER record_project_scope_immutable
BEFORE UPDATE ON record_projects
BEGIN SELECT RAISE(ABORT, 'Record Project scope is immutable'); END;
