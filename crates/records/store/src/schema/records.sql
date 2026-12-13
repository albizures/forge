CREATE TABLE records (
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
-- Project Scope. A Project in any Record's scope cannot be removed.
CREATE TABLE record_projects (
    record_id INTEGER NOT NULL REFERENCES records(id),
    project_id TEXT NOT NULL REFERENCES projects(id),
    PRIMARY KEY (record_id, project_id)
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
    kind TEXT NOT NULL CHECK (kind IN ('created', 'body-edited', 'status-transition', 'relationship-added', 'relationship-removed', 'comment-added', 'comment-deleted', 'reopened', 'check-added', 'check-deleted', 'finding-raised', 'finding-resolved', 'finding-reopened', 'checkout')),
    from_status TEXT,
    to_status TEXT,
    related_record_id INTEGER REFERENCES records(id),
    comment_id INTEGER,
    relationship_kind TEXT CHECK (relationship_kind IN ('parent-child', 'waits-for', 'generated-by', 'initiative')),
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

-- What a Record's scope and links name never changes.
CREATE TRIGGER record_project_scope_immutable
BEFORE UPDATE ON record_projects
BEGIN SELECT RAISE(ABORT, 'Record Project scope is immutable'); END;
CREATE TRIGGER record_relationship_endpoints_immutable
BEFORE UPDATE ON record_relationships
BEGIN SELECT RAISE(ABORT, 'Record relationship endpoints are immutable'); END;
