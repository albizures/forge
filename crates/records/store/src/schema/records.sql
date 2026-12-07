CREATE TABLE records (
    id INTEGER PRIMARY KEY NOT NULL,
    record_type TEXT NOT NULL CHECK (record_type IN ('generic', 'spec', 'task', 'wayfinder', 'grilling', 'initiative')),
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    body TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'in_progress', 'done')),
    completion_resolution TEXT,
    -- A Task's Checkout: where its work happens, as opaque data. Both or neither, Tasks only.
    checkout_machine TEXT CHECK (checkout_machine IS NULL OR trim(checkout_machine) != ''),
    checkout_path TEXT CHECK (checkout_path IS NULL OR checkout_path != ''),
    CHECK ((checkout_machine IS NULL) = (checkout_path IS NULL)),
    CHECK (checkout_machine IS NULL OR record_type = 'task')
);
CREATE INDEX workspace_records ON records(workspace_id, id);
-- Project Scope. A Project in any Record's scope cannot be removed.
CREATE TABLE record_projects (
    record_id INTEGER NOT NULL REFERENCES records(id),
    workspace_id TEXT NOT NULL,
    project_slug TEXT NOT NULL,
    PRIMARY KEY (record_id, workspace_id, project_slug),
    FOREIGN KEY (workspace_id, project_slug) REFERENCES projects(workspace_id, slug)
);
CREATE TABLE record_relationships (
    from_id INTEGER NOT NULL REFERENCES records(id),
    to_id INTEGER NOT NULL REFERENCES records(id),
    parent_id INTEGER REFERENCES records(id),
    child_id INTEGER REFERENCES records(id) UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('parent-child', 'waits-for', 'generated-by', 'initiative')),
    PRIMARY KEY (from_id, to_id, kind)
);
CREATE UNIQUE INDEX record_initiative_membership ON record_relationships(from_id) WHERE kind = 'initiative';
-- The Update Log.
CREATE TABLE record_updates (
    id INTEGER PRIMARY KEY NOT NULL,
    record_id INTEGER NOT NULL REFERENCES records(id),
    created_at_millis INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('created', 'body-edited', 'status-transition', 'relationship-added', 'relationship-removed', 'comment-added', 'comment-deleted', 'check-assessed', 'check-invalidated', 'finding-activity', 'execution-mode-changed', 'reopened', 'check-added', 'check-deleted', 'finding-raised', 'finding-resolved', 'finding-reopened', 'checkout')),
    from_mode TEXT,
    to_mode TEXT,
    mode_actor TEXT,
    mode_message TEXT,
    assessment_id INTEGER,
    finding_activity_id INTEGER,
    from_status TEXT,
    to_status TEXT,
    related_record_id INTEGER REFERENCES records(id),
    comment_id INTEGER,
    relationship_kind TEXT CHECK (relationship_kind IN ('parent-child', 'depends-on', 'waits-for', 'generated-by', 'initiative')),
    message TEXT,
    previous_resolution TEXT,
    check_id INTEGER,
    finding_id INTEGER,
    -- A Checkout entry's old and new values; either side may be empty, never half of one.
    from_machine TEXT,
    from_path TEXT,
    to_machine TEXT,
    to_path TEXT,
    CHECK ((from_machine IS NULL) = (from_path IS NULL)),
    CHECK ((to_machine IS NULL) = (to_path IS NULL)),
    CHECK (kind = 'checkout' OR (from_machine IS NULL AND to_machine IS NULL))
);
CREATE TABLE record_comments (
    id INTEGER PRIMARY KEY NOT NULL,
    record_id INTEGER NOT NULL REFERENCES records(id),
    created_at_millis INTEGER NOT NULL,
    author TEXT,
    body TEXT NOT NULL
);

-- The Workspace partition: every Record belongs to one Workspace for good, and nothing links
-- Records or Projects of different Workspaces.
CREATE TRIGGER record_ownership_required
BEFORE INSERT ON records WHEN NEW.workspace_id IS NULL
BEGIN SELECT RAISE(ABORT, 'Record requires Workspace ownership'); END;
CREATE TRIGGER record_workspace_immutable
BEFORE UPDATE OF workspace_id ON records
BEGIN SELECT RAISE(ABORT, 'Record Workspace is immutable'); END;
CREATE TRIGGER record_project_workspace
BEFORE INSERT ON record_projects
WHEN (SELECT workspace_id FROM records WHERE id = NEW.record_id) != NEW.workspace_id
BEGIN SELECT RAISE(ABORT, 'cross-Workspace Record Project scope'); END;
CREATE TRIGGER record_relationship_workspace
BEFORE INSERT ON record_relationships
WHEN (SELECT workspace_id FROM records WHERE id = NEW.from_id) !=
     (SELECT workspace_id FROM records WHERE id = NEW.to_id)
BEGIN SELECT RAISE(ABORT, 'cross-Workspace Record relationship'); END;
CREATE TRIGGER record_project_scope_immutable
BEFORE UPDATE ON record_projects
BEGIN SELECT RAISE(ABORT, 'Record Project scope is immutable'); END;
CREATE TRIGGER record_relationship_endpoints_immutable
BEFORE UPDATE ON record_relationships
BEGIN SELECT RAISE(ABORT, 'Record relationship endpoints are immutable'); END;
