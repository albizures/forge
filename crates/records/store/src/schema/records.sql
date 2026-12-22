CREATE TABLE records (
    id INTEGER PRIMARY KEY NOT NULL,
    -- Its type, and the Scheme Version that declares it: both fixed when it opens.
    record_type TEXT NOT NULL,
    scheme_name TEXT NOT NULL,
    scheme_version INTEGER NOT NULL,
    body TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'in_progress', 'done')),
    completion_resolution TEXT,
    -- A Checkout: where a Record's work happens, as opaque data. Both or neither; which types
    -- hold one is for the Record's Scheme Version.
    checkout_machine TEXT CHECK (checkout_machine IS NULL OR trim(checkout_machine) != ''),
    checkout_path TEXT CHECK (checkout_path IS NULL OR checkout_path != ''),
    CHECK ((checkout_machine IS NULL) = (checkout_path IS NULL)),
    FOREIGN KEY (scheme_name, scheme_version) REFERENCES scheme_versions(name, version)
);
-- Project Scope. A Project in any Record's scope cannot be removed.
CREATE TABLE record_projects (
    record_id INTEGER NOT NULL REFERENCES records(id),
    project_id TEXT NOT NULL REFERENCES projects(id),
    PRIMARY KEY (record_id, project_id)
);
-- A link read from its dependent side: `from_id` is the child, the blocked Record, the member or
-- the generated Record. A Kind keeps its Behaviour on a Board forever.
CREATE TABLE record_relationships (
    from_id INTEGER NOT NULL REFERENCES records(id),
    to_id INTEGER NOT NULL REFERENCES records(id),
    kind TEXT NOT NULL,
    behaviour TEXT NOT NULL CHECK (behaviour IN ('tree', 'prerequisite', 'group', 'origin')),
    PRIMARY KEY (from_id, to_id, kind)
);
-- One parent across every tree Kind, and one group per member per group Kind.
CREATE UNIQUE INDEX record_tree_parent ON record_relationships(from_id) WHERE behaviour = 'tree';
CREATE UNIQUE INDEX record_group_membership ON record_relationships(from_id, kind) WHERE behaviour = 'group';
-- The Update Log.
CREATE TABLE record_updates (
    id INTEGER PRIMARY KEY NOT NULL,
    record_id INTEGER NOT NULL REFERENCES records(id),
    created_at_millis INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('created', 'body-edited', 'status-transition', 'relationship-added', 'relationship-removed', 'comment-added', 'comment-deleted', 'reopened', 'check-added', 'check-deleted', 'finding-raised', 'finding-resolved', 'finding-reopened', 'checkout', 'project-added', 'project-removed')),
    from_status TEXT,
    to_status TEXT,
    related_record_id INTEGER REFERENCES records(id),
    comment_id INTEGER,
    relationship_kind TEXT,
    message TEXT,
    previous_resolution TEXT,
    check_id INTEGER,
    finding_id INTEGER,
    -- A Checkout entry's old and new values; either side may be empty, never half of one.
    from_machine TEXT,
    from_path TEXT,
    to_machine TEXT,
    to_path TEXT,
    -- The Project that joined or left the Record's scope. It is history, so it references nothing
    -- and doesn't keep the Project on the board.
    project_id TEXT,
    CHECK ((from_machine IS NULL) = (from_path IS NULL)),
    CHECK ((to_machine IS NULL) = (to_path IS NULL)),
    CHECK (kind = 'checkout' OR (from_machine IS NULL AND to_machine IS NULL)),
    CHECK ((kind IN ('project-added', 'project-removed')) = (project_id IS NOT NULL))
);
CREATE TABLE record_comments (
    id INTEGER PRIMARY KEY NOT NULL,
    record_id INTEGER NOT NULL REFERENCES records(id),
    created_at_millis INTEGER NOT NULL,
    author TEXT,
    body TEXT NOT NULL
);

-- A scope changes only by adding or removing a row, and what a link names never changes.
CREATE TRIGGER record_project_scope_immutable
BEFORE UPDATE ON record_projects
BEGIN SELECT RAISE(ABORT, 'Record Project scope is immutable'); END;
CREATE TRIGGER record_relationship_endpoints_immutable
BEFORE UPDATE ON record_relationships
BEGIN SELECT RAISE(ABORT, 'Record relationship endpoints are immutable'); END;
